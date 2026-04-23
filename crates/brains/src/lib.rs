use anyhow::{Result, anyhow};
use async_trait::async_trait;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use xagents_core::{
    AgentProfile, CriticReviewObservation, DelegationMergeDirective, DelegationObservation,
    DelegationResultKind, ExternalObservationRequest, Message, MessageRole, ModelFollowUpDirective,
    PermissionDeniedObservation, PlanControlKind, PlanControlMetadata, PlanDecision,
    PlannedExecutionPath, PlannerContextPacket, PlannerObservation, PlanningArtifact,
    QueueUpdateAction, ResumeConfirmationSource, ResumedAppendState, ReviewObservation, TaskQueue,
    TaskStep, TaskStepId, TaskStepKind, TaskStepStatus, TimeoutObservation, ToolFailureObservation,
};

#[derive(Clone, Debug, PartialEq)]
pub struct KnowledgeResponse {
    pub content: Value,
    pub merge_directive: Option<DelegationMergeDirective>,
}

impl KnowledgeResponse {
    #[must_use]
    pub fn new(content: Value) -> Self {
        Self {
            content,
            merge_directive: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActionResponse {
    pub content: Value,
    pub merge_directive: Option<DelegationMergeDirective>,
}

impl ActionResponse {
    #[must_use]
    pub fn new(content: Value) -> Self {
        Self {
            content,
            merge_directive: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModelResponseKind {
    Completion,
    PlannerArtifact(Box<PlanningArtifact>),
    CriticReview { critique: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelResponse {
    pub content: String,
    pub follow_up_directive: Option<ModelFollowUpDirective>,
    pub kind: ModelResponseKind,
}

impl ModelResponse {
    #[must_use]
    pub fn new(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            follow_up_directive: None,
            kind: ModelResponseKind::Completion,
        }
    }

    pub fn planner_artifact(artifact: &PlanningArtifact) -> Result<Self> {
        Ok(Self {
            content: serde_json::to_string(artifact)?,
            follow_up_directive: None,
            kind: ModelResponseKind::PlannerArtifact(Box::new(artifact.clone())),
        })
    }

    #[must_use]
    pub fn critic_review(critique: impl Into<String>) -> Self {
        let critique = critique.into();
        Self {
            content: critique.clone(),
            follow_up_directive: None,
            kind: ModelResponseKind::CriticReview { critique },
        }
    }
}

#[async_trait]
pub trait ModelProvider: Send + Sync {
    async fn complete(&self, messages: &[Message], profile: &AgentProfile)
    -> Result<ModelResponse>;

    async fn plan(
        &self,
        request: &str,
        planner_prompt: Option<&str>,
        profile: &AgentProfile,
    ) -> Result<Option<PlanningArtifact>> {
        let _ = (request, planner_prompt, profile);
        Ok(None)
    }

    async fn critique(&self, prompt: &str, profile: &AgentProfile) -> Result<Option<String>> {
        let _ = (prompt, profile);
        Ok(None)
    }
}

#[async_trait]
pub trait KnowledgeProvider: Send + Sync {
    async fn retrieve(&self, query: &str, profile: &AgentProfile) -> Result<KnowledgeResponse>;
}

#[async_trait]
pub trait ActionProvider: Send + Sync {
    async fn invoke(
        &self,
        action: &str,
        payload: Value,
        profile: &AgentProfile,
    ) -> Result<ActionResponse>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrainBindingKind {
    Model,
    Knowledge,
    Action,
}

type ModelProviderFactory = fn() -> Arc<dyn ModelProvider>;
type KnowledgeProviderFactory = fn() -> Arc<dyn KnowledgeProvider>;
type ActionProviderFactory = fn() -> Arc<dyn ActionProvider>;

struct FrontloadedControlFollowUpArtifactArgs<'a> {
    request: &'a str,
    logical_request: &'a str,
    follow_up_goal: &'a str,
    kind: PlanControlKind,
    queue_update_action: QueueUpdateAction,
    confirmation_source: Option<ResumeConfirmationSource>,
    status_answer_count: Option<usize>,
    resume_stop_reason: Option<xagents_core::ResumeStopReason>,
}

#[derive(Default)]
pub struct BrainProviders {
    pub model: Option<Arc<dyn ModelProvider>>,
    pub planner_model: Option<Arc<dyn ModelProvider>>,
    pub critic_model: Option<Arc<dyn ModelProvider>>,
    pub knowledge: Vec<Arc<dyn KnowledgeProvider>>,
    pub action: Vec<Arc<dyn ActionProvider>>,
}

#[derive(Clone, Debug, Default)]
pub struct BrainRegistry {
    model_factories: HashMap<String, ModelProviderFactory>,
    knowledge_factories: HashMap<String, KnowledgeProviderFactory>,
    action_factories: HashMap<String, ActionProviderFactory>,
}

impl BrainRegistry {
    #[must_use]
    pub fn with_builtins() -> Self {
        let mut registry = Self::default();
        registry.register_model("model.stub", || Arc::new(NullBrainProvider));
        registry.register_knowledge("knowledge.placeholder", || Arc::new(NullBrainProvider));
        registry.register_action("action.placeholder", || Arc::new(NullBrainProvider));
        registry
    }

    pub fn register_model(&mut self, binding: &str, factory: ModelProviderFactory) {
        self.model_factories.insert(binding.to_string(), factory);
    }

    pub fn register_knowledge(&mut self, binding: &str, factory: KnowledgeProviderFactory) {
        self.knowledge_factories
            .insert(binding.to_string(), factory);
    }

    pub fn register_action(&mut self, binding: &str, factory: ActionProviderFactory) {
        self.action_factories.insert(binding.to_string(), factory);
    }

    #[must_use]
    pub fn resolve(&self, binding: &str) -> Option<BrainBindingKind> {
        if self.model_factories.contains_key(binding) {
            Some(BrainBindingKind::Model)
        } else if self.knowledge_factories.contains_key(binding) {
            Some(BrainBindingKind::Knowledge)
        } else if self.action_factories.contains_key(binding) {
            Some(BrainBindingKind::Action)
        } else {
            None
        }
    }

    pub fn validate_bindings(&self, bindings: &[String]) -> Result<()> {
        for binding in bindings {
            self.resolve(binding)
                .ok_or_else(|| anyhow!("unknown brain binding `{binding}`"))?;
        }
        Ok(())
    }

    pub fn validate_model_binding(&self, binding: &str) -> Result<()> {
        match self.resolve(binding) {
            Some(BrainBindingKind::Model) => Ok(()),
            Some(other) => Err(anyhow!(
                "brain binding `{binding}` must resolve to a model provider, got {other:?}"
            )),
            None => Err(anyhow!("unknown brain binding `{binding}`")),
        }
    }

    pub fn resolve_bindings(&self, bindings: &[String]) -> Result<BrainProviders> {
        self.validate_bindings(bindings)?;
        let mut providers = BrainProviders::default();

        for binding in bindings {
            match self.resolve(binding).expect("binding validated above") {
                BrainBindingKind::Model => {
                    if providers.model.is_some() {
                        return Err(anyhow!(
                            "multiple model bindings are not supported yet; got duplicate model binding `{binding}`"
                        ));
                    }
                    let factory = self
                        .model_factories
                        .get(binding)
                        .expect("model binding should have a factory");
                    providers.model = Some(factory());
                }
                BrainBindingKind::Knowledge => {
                    let factory = self
                        .knowledge_factories
                        .get(binding)
                        .expect("knowledge binding should have a factory");
                    providers.knowledge.push(factory());
                }
                BrainBindingKind::Action => {
                    let factory = self
                        .action_factories
                        .get(binding)
                        .expect("action binding should have a factory");
                    providers.action.push(factory());
                }
            }
        }

        Ok(providers)
    }

    pub fn resolve_for_profile(&self, profile: &AgentProfile) -> Result<BrainProviders> {
        let mut providers = self.resolve_bindings(&profile.brain_bindings)?;

        providers.planner_model = self.resolve_profile_model_binding(
            profile.planner_brain_binding.as_deref(),
            providers.model.as_ref(),
        )?;
        providers.critic_model = self.resolve_profile_model_binding(
            profile.critic_brain_binding.as_deref(),
            providers.model.as_ref(),
        )?;

        Ok(providers)
    }

    fn resolve_profile_model_binding(
        &self,
        explicit_binding: Option<&str>,
        default_model: Option<&Arc<dyn ModelProvider>>,
    ) -> Result<Option<Arc<dyn ModelProvider>>> {
        match explicit_binding {
            Some(binding) => {
                self.validate_model_binding(binding)?;
                let factory = self
                    .model_factories
                    .get(binding)
                    .expect("validated model binding should have a factory");
                Ok(Some(factory()))
            }
            None => Ok(default_model.cloned()),
        }
    }
}

#[derive(Default)]
pub struct NullBrainProvider;

#[async_trait]
impl ModelProvider for NullBrainProvider {
    async fn complete(
        &self,
        messages: &[Message],
        profile: &AgentProfile,
    ) -> Result<ModelResponse> {
        let last_user_message = messages
            .iter()
            .rev()
            .find(|message| matches!(message.role, MessageRole::User))
            .map(|message| message.content.as_str())
            .unwrap_or("none");
        let planner_context = messages
            .iter()
            .rev()
            .find(|message| matches!(message.role, MessageRole::System))
            .map(|message| message.content.as_str())
            .unwrap_or("none");

        Ok(ModelResponse::new(format!(
            "model provider placeholder for {} | planner: {} | request: {}",
            profile.name, planner_context, last_user_message
        )))
    }

    async fn plan(
        &self,
        request: &str,
        planner_prompt: Option<&str>,
        profile: &AgentProfile,
    ) -> Result<Option<PlanningArtifact>> {
        let mut planner_context = "planner router mode: model-backed".to_string();
        if let Some(prompt) = planner_prompt {
            planner_context.push('\n');
            planner_context.push_str(prompt);
        }
        Ok(Some(serde_json::from_str::<PlanningArtifact>(
            &Self::planner_route(&planner_context, request, profile),
        )?))
    }

    async fn critique(&self, prompt: &str, profile: &AgentProfile) -> Result<Option<String>> {
        Ok(Some(format!(
            "critic review placeholder for {} | request: {}",
            profile.name, prompt
        )))
    }
}

#[async_trait]
impl KnowledgeProvider for NullBrainProvider {
    async fn retrieve(&self, query: &str, _profile: &AgentProfile) -> Result<KnowledgeResponse> {
        Ok(KnowledgeResponse::new(Value::String(format!(
            "knowledge placeholder for {query}"
        ))))
    }
}

#[async_trait]
impl ActionProvider for NullBrainProvider {
    async fn invoke(
        &self,
        action: &str,
        payload: Value,
        _profile: &AgentProfile,
    ) -> Result<ActionResponse> {
        Ok(ActionResponse::new(serde_json::json!({
            "action": action,
            "payload": payload,
            "status": "placeholder",
        })))
    }
}

impl NullBrainProvider {
    fn plan_control_label(kind: &PlanControlKind) -> &'static str {
        match kind {
            PlanControlKind::DelegationStep => "delegation-step",
            PlanControlKind::DelegationMergeDirective => "delegation-merge-directive",
            PlanControlKind::DelegationResultMerge => "delegation-result-merge",
            PlanControlKind::FrontloadedFollowUp => "frontloaded-follow-up",
            PlanControlKind::ControlFollowUp => "control-follow-up",
            PlanControlKind::ExternalResultFollowUp => "external-result-follow-up",
            PlanControlKind::ExplicitFollowUp => "explicit-follow-up",
            PlanControlKind::ResumedStatusFollowUp => "resumed-status-follow-up",
            PlanControlKind::ResumedResumeConfirmationFollowUp => {
                "resumed-resume-confirmation-follow-up"
            }
            PlanControlKind::ResumedHistoryConfirmationFollowUp => {
                "resumed-history-confirmation-follow-up"
            }
            PlanControlKind::ResumedLowBudgetConfirmationFollowUp => {
                "resumed-low-budget-confirmation-follow-up"
            }
        }
    }

    fn planner_route(planner_context: &str, request: &str, profile: &AgentProfile) -> String {
        let packet = serde_json::from_str::<PlannerContextPacket>(request).ok();
        let normalized = packet
            .as_ref()
            .map(|packet| packet.request.trim())
            .unwrap_or_else(|| request.trim());
        let lower = normalized.to_ascii_lowercase();
        let observation = packet.as_ref().map(|packet| &packet.observation);
        let should_frontload_follow_up = packet
            .as_ref()
            .is_some_and(|packet| packet.control_plane_budget.remaining_planner_rounds <= 1);
        let prior_status_answers = match observation {
            Some(PlannerObservation::ResumedInput {
                status_answer_count,
                ..
            }) => *status_answer_count,
            _ => packet
                .as_ref()
                .map_or(0, |packet| packet.status_answer_count),
        };
        let resume_provenance_history = match observation {
            Some(PlannerObservation::ResumedInput {
                resume_provenance_history,
                ..
            }) => resume_provenance_history.clone(),
            _ => packet
                .as_ref()
                .map_or_else(Vec::new, |packet| packet.resume_provenance_history.clone()),
        };
        let resume_confirmation_source_history = match observation {
            Some(PlannerObservation::ResumedInput {
                resume_confirmation_source_history,
                ..
            }) => resume_confirmation_source_history.clone(),
            _ => packet.as_ref().map_or_else(Vec::new, |packet| {
                packet.resume_confirmation_source_history.clone()
            }),
        };
        let plan_control_kind_history = match observation {
            Some(PlannerObservation::ResumedInput {
                plan_control_kind_history,
                ..
            }) => plan_control_kind_history.clone(),
            _ => packet
                .as_ref()
                .map_or_else(Vec::new, |packet| packet.plan_control_kind_history.clone()),
        };
        let dominant_resume_confirmation_pattern = match observation {
            Some(PlannerObservation::ResumedInput {
                dominant_resume_confirmation_pattern,
                ..
            }) => dominant_resume_confirmation_pattern.clone(),
            _ => packet
                .as_ref()
                .and_then(|packet| packet.dominant_resume_confirmation_pattern.clone()),
        };
        let dominant_resume_stop_reason = match observation {
            Some(PlannerObservation::ResumedInput {
                dominant_resume_stop_reason,
                ..
            }) => dominant_resume_stop_reason.clone(),
            _ => packet
                .as_ref()
                .and_then(|packet| packet.dominant_resume_stop_reason.clone()),
        };
        let resumed_append_state = match observation {
            Some(PlannerObservation::ResumedInput {
                resumed_append_state,
                ..
            }) => resumed_append_state.clone(),
            _ => packet.as_ref().map_or(ResumedAppendState::None, |packet| {
                packet.resumed_append_state.clone()
            }),
        };
        let prior_low_budget_status_resume_confirmations = resume_confirmation_source_history
            .iter()
            .any(|entry| entry.source == ResumeConfirmationSource::LowBudget && entry.count > 0);
        let prior_history_based_status_resume_confirmations = resume_confirmation_source_history
            .iter()
            .any(|entry| entry.source == ResumeConfirmationSource::HistoryBased && entry.count > 0);
        let prior_low_budget_confirmation_controls =
            plan_control_kind_history.iter().any(|entry| {
                matches!(
                    entry.kind,
                    PlanControlKind::ResumedLowBudgetConfirmationFollowUp
                        | PlanControlKind::ResumedResumeConfirmationFollowUp
                ) && entry.count > 0
            });
        let prior_history_based_confirmation_controls =
            plan_control_kind_history.iter().any(|entry| {
                entry.kind == PlanControlKind::ResumedHistoryConfirmationFollowUp && entry.count > 0
            });
        let has_dominant_resume_stop_reason = dominant_resume_stop_reason.is_some();
        let prior_status_resume_confirmations = prior_low_budget_status_resume_confirmations
            || prior_history_based_status_resume_confirmations
            || prior_low_budget_confirmation_controls
            || prior_history_based_confirmation_controls
            || has_dominant_resume_stop_reason;
        let dominant_resume_confirmation_source = dominant_resume_confirmation_pattern
            .as_ref()
            .map(|pattern| pattern.source.clone());
        let dominant_resume_confirmation_control_kind = dominant_resume_confirmation_pattern
            .as_ref()
            .map(|pattern| pattern.control_kind.clone());
        let effective_prior_low_budget_status_resume_confirmations =
            match dominant_resume_confirmation_source {
                Some(ResumeConfirmationSource::LowBudget) => true,
                Some(ResumeConfirmationSource::HistoryBased) => false,
                None => {
                    prior_low_budget_status_resume_confirmations
                        || prior_low_budget_confirmation_controls
                }
            };
        let effective_prior_history_based_status_resume_confirmations =
            match dominant_resume_confirmation_source {
                Some(ResumeConfirmationSource::HistoryBased) => true,
                Some(ResumeConfirmationSource::LowBudget) => false,
                None => {
                    prior_history_based_status_resume_confirmations
                        || prior_history_based_confirmation_controls
                }
            };
        let has_search = profile.tool_allowlist.iter().any(|tool| tool == "search");
        let has_filesystem = profile
            .tool_allowlist
            .iter()
            .any(|tool| tool == "filesystem");
        let has_shell = profile.tool_allowlist.iter().any(|tool| tool == "shell");
        let has_model = profile
            .brain_bindings
            .iter()
            .any(|binding| binding.starts_with("model."));
        let has_knowledge = profile
            .brain_bindings
            .iter()
            .any(|binding| binding.starts_with("knowledge."));
        let has_action = profile
            .brain_bindings
            .iter()
            .any(|binding| binding.starts_with("action."));

        if matches!(observation, Some(PlannerObservation::ResumedInput { .. }))
            && prior_status_answers > 0
            && has_model
            && matches!(
                lower.as_str(),
                "then what" | "what now" | "now what" | "next?" | "and then" | "anything else"
            )
        {
            return Self::serialize_plan_decision(PlanDecision {
                path: PlannedExecutionPath::Model,
                instruction: None,
                reason: "planner preserved resumed status follow-up after prior status answers"
                    .to_string(),
                confidence: 0.76,
                control: Some(PlanControlMetadata {
                    kind: PlanControlKind::ResumedStatusFollowUp,
                    frontloaded: false,
                    follow_up_goal: None,
                    delegation_result_kind: None,
                    confirmation_source: None,
                    status_answer_count: Some(prior_status_answers),
                    resume_stop_reason: None,
                }),
                payload: serde_json::json!({
                    "kind": "resumed-status-follow-up",
                    "status_answer_count": prior_status_answers,
                    "resume_confirmation_source_history": resume_confirmation_source_history,
                    "plan_control_kind_history": plan_control_kind_history,
                }),
            });
        }

        let strong_resumed_confirmation = matches!(
            lower.as_str(),
            "go ahead"
                | "do it"
                | "do that"
                | "continue then"
                | "go on then"
                | "carry on then"
                | "ok continue"
                | "okay continue"
        ) || matches!(
            request.trim(),
            "那就继续" | "继续吧" | "那就做吧" | "那就接着做" | "那继续"
        );
        let weak_resumed_confirmation = matches!(
            lower.as_str(),
            "ok" | "okay" | "sounds good" | "alright" | "fine" | "sure"
        );
        let resumed_wrap_up_request = matches!(
            lower.as_str(),
            "finish it"
                | "wrap up"
                | "wrap it up"
                | "finish the task"
                | "finish this"
                | "complete it"
                | "finalize it"
                | "close it out"
        ) || matches!(
            normalized,
            "收尾" | "收个尾" | "做完它" | "完成它" | "把它做完" | "把这个收掉"
        );
        let repeated_continuation_preserving_stop = matches!(
            dominant_resume_stop_reason,
            Some(xagents_core::ResumeStopReason::RepeatedContinuationPreservingConfirmation)
        );
        let history_based_stop = matches!(
            dominant_resume_stop_reason,
            Some(xagents_core::ResumeStopReason::HistoryBasedConfirmation)
        );

        if matches!(observation, Some(PlannerObservation::ResumedInput { .. }))
            && prior_status_answers > 0
            && has_model
            && resumed_wrap_up_request
            && repeated_continuation_preserving_stop
        {
            return Self::serialize_frontloaded_control_follow_up_artifact(
                FrontloadedControlFollowUpArtifactArgs {
                    request,
                    logical_request: normalized,
                    follow_up_goal: "finish the resumed confirmation flow and stop without extending the queue after repeated continuation-preserving confirms",
                    kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    queue_update_action: QueueUpdateAction::Stop,
                    confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    status_answer_count: Some(prior_status_answers),
                    resume_stop_reason: Some(
                        xagents_core::ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                },
            );
        }

        if matches!(observation, Some(PlannerObservation::ResumedInput { .. }))
            && prior_status_answers > 0
            && prior_status_resume_confirmations
            && has_model
            && resumed_wrap_up_request
            && history_based_stop
        {
            return Self::serialize_frontloaded_control_follow_up_artifact(
                FrontloadedControlFollowUpArtifactArgs {
                    request,
                    logical_request: normalized,
                    follow_up_goal: "finish the resumed confirmation flow and stop cleanly after history-based confirmation",
                    kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    queue_update_action: QueueUpdateAction::Stop,
                    confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                    status_answer_count: Some(prior_status_answers),
                    resume_stop_reason: Some(
                        xagents_core::ResumeStopReason::HistoryBasedConfirmation,
                    ),
                },
            );
        }

        if matches!(observation, Some(PlannerObservation::ResumedInput { .. }))
            && prior_status_answers > 0
            && prior_status_resume_confirmations
            && has_model
            && strong_resumed_confirmation
            && repeated_continuation_preserving_stop
            && resumed_append_state == ResumedAppendState::Multiple
        {
            return Self::serialize_frontloaded_control_follow_up_artifact(
                FrontloadedControlFollowUpArtifactArgs {
                    request,
                    logical_request: normalized,
                    follow_up_goal: "finish the resumed confirmation flow and stop after repeated continuation-preserving confirms",
                    kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    queue_update_action: QueueUpdateAction::Stop,
                    confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    status_answer_count: Some(prior_status_answers),
                    resume_stop_reason: Some(
                        xagents_core::ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                },
            );
        }

        if matches!(observation, Some(PlannerObservation::ResumedInput { .. }))
            && prior_status_answers > 0
            && prior_status_resume_confirmations
            && has_model
            && weak_resumed_confirmation
        {
            if repeated_continuation_preserving_stop
                || (dominant_resume_stop_reason.is_none()
                    && (effective_prior_low_budget_status_resume_confirmations
                        || matches!(
                            dominant_resume_confirmation_control_kind,
                            Some(PlanControlKind::ResumedResumeConfirmationFollowUp)
                        ))
                    && resumed_append_state == ResumedAppendState::Multiple)
            {
                return Self::serialize_frontloaded_control_follow_up_artifact(
                    FrontloadedControlFollowUpArtifactArgs {
                        request,
                        logical_request: normalized,
                        follow_up_goal: "finish the resumed confirmation flow and stop after repeated continuation-preserving confirms",
                        kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                        queue_update_action: QueueUpdateAction::Stop,
                        confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                        status_answer_count: Some(prior_status_answers),
                        resume_stop_reason: Some(
                            xagents_core::ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                        ),
                    },
                );
            }
            if history_based_stop
                || (should_frontload_follow_up
                    && effective_prior_history_based_status_resume_confirmations)
            {
                return Self::serialize_frontloaded_control_follow_up_artifact(
                    FrontloadedControlFollowUpArtifactArgs {
                        request,
                        logical_request: normalized,
                        follow_up_goal: "finish the resumed confirmation flow and stop cleanly",
                        kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                        queue_update_action: QueueUpdateAction::Stop,
                        confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                        status_answer_count: Some(prior_status_answers),
                        resume_stop_reason: Some(
                            xagents_core::ResumeStopReason::HistoryBasedConfirmation,
                        ),
                    },
                );
            }
            if should_frontload_follow_up && effective_prior_low_budget_status_resume_confirmations
            {
                let (low_budget_control_kind, low_budget_follow_up_goal, low_budget_queue_action) =
                    match dominant_resume_confirmation_control_kind {
                        Some(PlanControlKind::ResumedResumeConfirmationFollowUp) => (
                            PlanControlKind::ResumedResumeConfirmationFollowUp,
                            "finish the resumed confirmation flow while preserving continuation context",
                            QueueUpdateAction::Append,
                        ),
                        _ => (
                            PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                            "finish the resumed confirmation flow",
                            QueueUpdateAction::Replace,
                        ),
                    };
                return Self::serialize_frontloaded_control_follow_up_artifact(
                    FrontloadedControlFollowUpArtifactArgs {
                        request,
                        logical_request: normalized,
                        follow_up_goal: low_budget_follow_up_goal,
                        kind: low_budget_control_kind,
                        queue_update_action: low_budget_queue_action,
                        confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                        status_answer_count: Some(prior_status_answers),
                        resume_stop_reason: None,
                    },
                );
            }
            return Self::serialize_plan_decision(PlanDecision {
                path: PlannedExecutionPath::Model,
                instruction: None,
                reason:
                    "planner preserved resumed resume-confirmation follow-up after prior continuation history"
                        .to_string(),
                confidence: 0.74,
                control: Some(PlanControlMetadata {
                    kind: if effective_prior_history_based_status_resume_confirmations {
                        PlanControlKind::ResumedHistoryConfirmationFollowUp
                    } else {
                        PlanControlKind::ResumedResumeConfirmationFollowUp
                    },
                    frontloaded: false,
                    follow_up_goal: None,
                    delegation_result_kind: None,
                    confirmation_source: Some(if effective_prior_history_based_status_resume_confirmations {
                        ResumeConfirmationSource::HistoryBased
                    } else {
                        ResumeConfirmationSource::LowBudget
                    }),
                    status_answer_count: Some(prior_status_answers),
                    resume_stop_reason: None,
                }),
                payload: serde_json::json!({
                    "kind": if effective_prior_history_based_status_resume_confirmations {
                        "resumed-history-confirmation-follow-up"
                    } else {
                        "resumed-resume-confirmation-follow-up"
                    },
                    "status_answer_count": prior_status_answers,
                    "confirmation_source": if effective_prior_history_based_status_resume_confirmations {
                        "history-based"
                    } else {
                        "low-budget-history"
                    },
                    "resume_provenance_history": resume_provenance_history,
                    "resume_confirmation_source_history": resume_confirmation_source_history,
                    "plan_control_kind_history": plan_control_kind_history,
                }),
            });
        }

        if matches!(
            observation,
            None | Some(PlannerObservation::InitialInput | PlannerObservation::ResumedInput { .. })
        ) && let Some(delegated_request) = lower.strip_prefix("delegate ")
        {
            let delegated_request = delegated_request.trim();
            if !delegated_request.is_empty() && has_model {
                let delegated_instruction =
                    Self::delegation_instruction(delegated_request, has_knowledge, has_action);
                return Self::serialize_planning_artifact(PlanningArtifact {
                    goal: format!("delegate {delegated_request}"),
                    queue: TaskQueue {
                        steps: vec![TaskStep {
                            id: TaskStepId::new(),
                            kind: TaskStepKind::Delegation,
                            instruction: delegated_instruction.clone(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        }],
                    },
                    queue_update_action: None,
                    decision: PlanDecision {
                        path: Self::path_for_instruction(&delegated_instruction),
                        instruction: Some(delegated_instruction),
                        reason: "planner selected an explicit delegation step".to_string(),
                        confidence: 0.86,
                        control: Some(PlanControlMetadata {
                            kind: PlanControlKind::DelegationStep,
                            frontloaded: false,
                            follow_up_goal: None,
                            delegation_result_kind: None,
                            confirmation_source: None,
                            status_answer_count: None,
                            resume_stop_reason: None,
                        }),
                        payload: serde_json::json!({ "kind": "delegation-step" }),
                    },
                    done_condition: "delegation step completed or planner stops".to_string(),
                    replan_reason: "explicit delegation request".to_string(),
                });
            }
        }

        if (lower.starts_with("continue after ")
            || serde_json::from_str::<ExternalObservationRequest>(normalized).is_ok()
            || matches!(observation, Some(PlannerObservation::ExternalResult(_))))
            && has_model
        {
            if let Some(original) =
                Self::replan_original_request(request).filter(|original| original.contains(':'))
            {
                return Self::serialize_plan_decision(PlanDecision {
                    path: PlannedExecutionPath::Model,
                    instruction: Some(original.to_string()),
                    reason: "planner kept explicit execution follow-up unchanged".to_string(),
                    confidence: 0.3,
                    control: Some(PlanControlMetadata {
                        kind: PlanControlKind::ExplicitFollowUp,
                        frontloaded: false,
                        follow_up_goal: None,
                        delegation_result_kind: None,
                        confirmation_source: None,
                        status_answer_count: None,
                        resume_stop_reason: None,
                    }),
                    payload: serde_json::json!({ "kind": "explicit-follow-up" }),
                });
            }
            return Self::serialize_plan_decision(PlanDecision {
                path: PlannedExecutionPath::Model,
                instruction: None,
                reason: "planner selected model follow-up after external result".to_string(),
                confidence: 0.78,
                control: Some(PlanControlMetadata {
                    kind: PlanControlKind::ExternalResultFollowUp,
                    frontloaded: false,
                    follow_up_goal: None,
                    delegation_result_kind: None,
                    confirmation_source: None,
                    status_answer_count: None,
                    resume_stop_reason: None,
                }),
                payload: serde_json::json!({ "kind": "external-result-follow-up" }),
            });
        }

        if let Some(observation) = match observation {
            Some(PlannerObservation::DelegationCompleted(observation)) => Some(observation.clone()),
            _ => serde_json::from_str::<DelegationObservation>(normalized).ok(),
        } {
            if matches!(
                observation.result_contract.kind,
                DelegationResultKind::KnowledgeResult | DelegationResultKind::ActionResult
            ) && let Some(merge_directive) = observation.merge_directive.as_ref()
                && let Some(first_step) = merge_directive.steps.first()
            {
                return Self::serialize_planning_artifact(PlanningArtifact {
                    goal: observation.originating_request.clone(),
                    queue: TaskQueue {
                        steps: merge_directive.steps.clone(),
                    },
                    queue_update_action: Some(merge_directive.action.clone()),
                    decision: PlanDecision {
                        path: Self::path_for_instruction(&first_step.instruction),
                        instruction: Some(first_step.instruction.clone()),
                        reason: "planner accepted structured delegation merge directive"
                            .to_string(),
                        confidence: 0.9,
                        control: Some(PlanControlMetadata {
                            kind: PlanControlKind::DelegationMergeDirective,
                            frontloaded: false,
                            follow_up_goal: None,
                            delegation_result_kind: Some(observation.result_contract.kind.clone()),
                            confirmation_source: None,
                            status_answer_count: None,
                            resume_stop_reason: None,
                        }),
                        payload: serde_json::json!({
                            "kind": "delegation-merge-directive",
                            "delegation_kind": format!("{:?}", observation.result_contract.kind),
                        }),
                    },
                    done_condition: merge_directive.summary.clone().unwrap_or_else(|| {
                        "delegation merge queue exhausted or planner stops".to_string()
                    }),
                    replan_reason: "structured delegation merge directive".to_string(),
                });
            }
            if matches!(
                observation.result_contract.kind,
                DelegationResultKind::KnowledgeResult | DelegationResultKind::ActionResult
            ) && has_model
            {
                if should_frontload_follow_up {
                    return Self::serialize_frontloaded_control_follow_up_artifact(
                        FrontloadedControlFollowUpArtifactArgs {
                            request,
                            logical_request: &observation.originating_request,
                            follow_up_goal: "integrate the delegated result and finish the task",
                            kind: PlanControlKind::DelegationResultMerge,
                            queue_update_action: QueueUpdateAction::Append,
                            confirmation_source: None,
                            status_answer_count: None,
                            resume_stop_reason: None,
                        },
                    );
                }
                return Self::serialize_planning_artifact(PlanningArtifact {
                    goal: observation.originating_request.clone(),
                    queue: TaskQueue {
                        steps: vec![TaskStep {
                            id: TaskStepId::new(),
                            kind: TaskStepKind::Model,
                            instruction: request.to_string(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        }],
                    },
                    queue_update_action: None,
                    decision: PlanDecision {
                        path: PlannedExecutionPath::Model,
                        instruction: Some(request.to_string()),
                        reason: "planner selected model merge after structured delegation result"
                            .to_string(),
                        confidence: 0.81,
                        control: Some(PlanControlMetadata {
                            kind: PlanControlKind::DelegationResultMerge,
                            frontloaded: false,
                            follow_up_goal: None,
                            delegation_result_kind: Some(observation.result_contract.kind.clone()),
                            confirmation_source: None,
                            status_answer_count: None,
                            resume_stop_reason: None,
                        }),
                        payload: serde_json::json!({
                            "kind": "delegation-result-merge",
                            "delegation_kind": format!("{:?}", observation.result_contract.kind),
                        }),
                    },
                    done_condition: "delegation merge step completed or planner stops".to_string(),
                    replan_reason: "structured delegation result follow-up".to_string(),
                });
            }
        }

        if (serde_json::from_str::<ToolFailureObservation>(normalized).is_ok()
            || serde_json::from_str::<ReviewObservation>(normalized).is_ok()
            || serde_json::from_str::<DelegationObservation>(normalized).is_ok()
            || serde_json::from_str::<PermissionDeniedObservation>(normalized).is_ok()
            || matches!(
                observation,
                Some(PlannerObservation::ToolFailure(_))
                    | Some(PlannerObservation::ReviewRequest(_))
                    | Some(PlannerObservation::DelegationCompleted(_))
                    | Some(PlannerObservation::PermissionDenied(_))
            ))
            && has_model
        {
            if should_frontload_follow_up {
                let original_request = Self::replan_original_request(request)
                    .unwrap_or_else(|| normalized.to_string());
                return Self::serialize_frontloaded_control_follow_up_artifact(
                    FrontloadedControlFollowUpArtifactArgs {
                        request,
                        logical_request: &original_request,
                        follow_up_goal: "finish the control-path recovery",
                        kind: PlanControlKind::ControlFollowUp,
                        queue_update_action: QueueUpdateAction::Replace,
                        confirmation_source: None,
                        status_answer_count: None,
                        resume_stop_reason: None,
                    },
                );
            }
            return Self::serialize_plan_decision(PlanDecision {
                path: PlannedExecutionPath::Model,
                instruction: None,
                reason: "planner selected model follow-up after control observation".to_string(),
                confidence: 0.74,
                control: Some(PlanControlMetadata {
                    kind: PlanControlKind::ControlFollowUp,
                    frontloaded: false,
                    follow_up_goal: None,
                    delegation_result_kind: None,
                    confirmation_source: None,
                    status_answer_count: None,
                    resume_stop_reason: None,
                }),
                payload: serde_json::json!({ "kind": "control-follow-up" }),
            });
        }

        if (serde_json::from_str::<TimeoutObservation>(normalized).is_ok()
            || matches!(observation, Some(PlannerObservation::Timeout(_))))
            && has_model
        {
            if should_frontload_follow_up {
                let original_request = Self::replan_original_request(request)
                    .unwrap_or_else(|| normalized.to_string());
                return Self::serialize_frontloaded_control_follow_up_artifact(
                    FrontloadedControlFollowUpArtifactArgs {
                        request,
                        logical_request: &original_request,
                        follow_up_goal: "recover from the timeout and finish the task",
                        kind: PlanControlKind::ControlFollowUp,
                        queue_update_action: QueueUpdateAction::Replace,
                        confirmation_source: None,
                        status_answer_count: None,
                        resume_stop_reason: None,
                    },
                );
            }
            return Self::serialize_plan_decision(PlanDecision {
                path: PlannedExecutionPath::Model,
                instruction: None,
                reason: "planner selected model follow-up after timeout observation".to_string(),
                confidence: 0.72,
                control: Some(PlanControlMetadata {
                    kind: PlanControlKind::ControlFollowUp,
                    frontloaded: false,
                    follow_up_goal: None,
                    delegation_result_kind: None,
                    confirmation_source: None,
                    status_answer_count: None,
                    resume_stop_reason: None,
                }),
                payload: serde_json::json!({ "kind": "timeout-follow-up" }),
            });
        }

        if let Some(observation) = match observation {
            Some(PlannerObservation::CriticReview(observation)) => Some(observation.clone()),
            _ => serde_json::from_str::<CriticReviewObservation>(normalized).ok(),
        } {
            if should_frontload_follow_up {
                return Self::serialize_frontloaded_control_follow_up_artifact(
                    FrontloadedControlFollowUpArtifactArgs {
                        request,
                        logical_request: &observation.originating_request,
                        follow_up_goal: "integrate the critic review and finish the task",
                        kind: PlanControlKind::ControlFollowUp,
                        queue_update_action: QueueUpdateAction::Replace,
                        confirmation_source: None,
                        status_answer_count: None,
                        resume_stop_reason: None,
                    },
                );
            }
            return Self::serialize_plan_decision(PlanDecision {
                path: PlannedExecutionPath::Model,
                instruction: Some(observation.originating_request),
                reason: "planner recorded critic review without scheduling a new step".to_string(),
                confidence: 0.55,
                control: Some(PlanControlMetadata {
                    kind: PlanControlKind::ControlFollowUp,
                    frontloaded: false,
                    follow_up_goal: None,
                    delegation_result_kind: None,
                    confirmation_source: None,
                    status_answer_count: None,
                    resume_stop_reason: None,
                }),
                payload: serde_json::json!({ "kind": "critic-review-noop" }),
            });
        }

        if lower.contains(':') {
            return Self::serialize_plan_decision(PlanDecision {
                path: PlannedExecutionPath::Model,
                instruction: None,
                reason: "request already uses an explicit execution prefix".to_string(),
                confidence: 0.95,
                control: None,
                payload: serde_json::json!({ "kind": "explicit-prefix" }),
            });
        }

        if let Some(term) = lower
            .strip_prefix("search for ")
            .or_else(|| lower.strip_prefix("find "))
        {
            let term = term.trim();
            if has_search && !term.is_empty() {
                let decision = PlanDecision {
                    path: PlannedExecutionPath::Tool,
                    instruction: Some(format!("search:{term}:.")),
                    reason: "planner selected search tool for lookup-style request".to_string(),
                    confidence: 0.92,
                    control: None,
                    payload: serde_json::json!({
                        "tool_name": "search",
                        "pattern": term,
                        "path": "."
                    }),
                };
                if should_frontload_follow_up && has_model {
                    return Self::serialize_frontloaded_follow_up_artifact(
                        normalized,
                        decision,
                        "summarize the search results and finish the task",
                    );
                }
                return Self::serialize_plan_decision(decision);
            }
        }

        if let Some(path) = lower
            .strip_prefix("read ")
            .or_else(|| lower.strip_prefix("open "))
        {
            let path = path.trim();
            if has_filesystem && !path.is_empty() {
                let decision = PlanDecision {
                    path: PlannedExecutionPath::Tool,
                    instruction: Some(format!("fs:read:{path}")),
                    reason: "planner selected filesystem read for file-open request".to_string(),
                    confidence: 0.9,
                    control: None,
                    payload: serde_json::json!({
                        "tool_name": "filesystem",
                        "action": "read",
                        "path": path
                    }),
                };
                if should_frontload_follow_up && has_model {
                    return Self::serialize_frontloaded_follow_up_artifact(
                        normalized,
                        decision,
                        "summarize the file contents and finish the task",
                    );
                }
                return Self::serialize_plan_decision(decision);
            }
        }

        if let Some(path) = lower.strip_prefix("list ") {
            let path = path.trim();
            if has_filesystem && !path.is_empty() {
                let decision = PlanDecision {
                    path: PlannedExecutionPath::Tool,
                    instruction: Some(format!("fs:list:{path}")),
                    reason: "planner selected filesystem list for directory listing request"
                        .to_string(),
                    confidence: 0.9,
                    control: None,
                    payload: serde_json::json!({
                        "tool_name": "filesystem",
                        "action": "list",
                        "path": path
                    }),
                };
                if should_frontload_follow_up && has_model {
                    return Self::serialize_frontloaded_follow_up_artifact(
                        normalized,
                        decision,
                        "summarize the directory listing and finish the task",
                    );
                }
                return Self::serialize_plan_decision(decision);
            }
        }

        if let Some(query) = lower
            .strip_prefix("look up ")
            .or_else(|| lower.strip_prefix("research "))
            .or_else(|| lower.strip_prefix("recall "))
        {
            let query = query.trim();
            if has_knowledge && !query.is_empty() {
                let decision = PlanDecision {
                    path: PlannedExecutionPath::Knowledge,
                    instruction: Some(format!("knowledge:{query}")),
                    reason: "planner selected knowledge provider for research-style request"
                        .to_string(),
                    confidence: 0.88,
                    control: None,
                    payload: serde_json::json!({ "query": query }),
                };
                if should_frontload_follow_up && has_model {
                    return Self::serialize_frontloaded_follow_up_artifact(
                        normalized,
                        decision,
                        "summarize the knowledge result and finish the task",
                    );
                }
                return Self::serialize_plan_decision(decision);
            }
        }

        if let Some(name) = lower
            .strip_prefix("run action ")
            .or_else(|| lower.strip_prefix("invoke action "))
            .or_else(|| lower.strip_prefix("trigger action "))
        {
            let name = name.trim();
            if has_action && !name.is_empty() {
                let decision = PlanDecision {
                    path: PlannedExecutionPath::Action,
                    instruction: Some(format!("action:{name}:{{}}")),
                    reason: "planner selected action provider for explicit action request"
                        .to_string(),
                    confidence: 0.87,
                    control: None,
                    payload: serde_json::json!({ "action": name, "payload": {} }),
                };
                if should_frontload_follow_up && has_model {
                    return Self::serialize_frontloaded_follow_up_artifact(
                        normalized,
                        decision,
                        "summarize the action result and finish the task",
                    );
                }
                return Self::serialize_plan_decision(decision);
            }
        }

        if has_shell
            && matches!(
                lower.as_str(),
                "repeat last output" | "show last output" | "what was the last output"
            )
            && let Some(last_output) = planner_context
                .lines()
                .find_map(|line| line.strip_prefix("last final output:"))
                .map(str::trim)
                .filter(|value| !value.is_empty() && *value != "none")
        {
            let escaped = last_output.replace('\'', "'\"'\"'");
            return Self::serialize_plan_decision(PlanDecision {
                path: PlannedExecutionPath::Tool,
                instruction: Some(format!("shell:printf '{escaped}\\n'")),
                reason: "planner selected shell replay for repeat-last-output request".to_string(),
                confidence: 0.93,
                control: None,
                payload: serde_json::json!({
                    "tool_name": "shell",
                    "command": format!("printf '{escaped}\\n'")
                }),
            });
        }

        if has_model {
            Self::serialize_plan_decision(PlanDecision {
                path: PlannedExecutionPath::Model,
                instruction: None,
                reason: "planner kept request on model path".to_string(),
                confidence: 0.6,
                control: None,
                payload: serde_json::json!({ "fallback": "model" }),
            })
        } else if has_knowledge {
            Self::serialize_plan_decision(PlanDecision {
                path: PlannedExecutionPath::Knowledge,
                instruction: Some(format!("knowledge:{normalized}")),
                reason: "planner fell back to knowledge path because no model binding is available"
                    .to_string(),
                confidence: 0.45,
                control: None,
                payload: serde_json::json!({ "query": normalized }),
            })
        } else if profile.result_schema == "application/json" && has_action {
            Self::serialize_plan_decision(PlanDecision {
                path: PlannedExecutionPath::Action,
                instruction: Some("action:default:{}".to_string()),
                reason: "planner fell back to action path for json-oriented profile".to_string(),
                confidence: 0.35,
                control: None,
                payload: serde_json::json!({ "action": "default", "payload": {} }),
            })
        } else {
            Self::serialize_plan_decision(PlanDecision {
                path: PlannedExecutionPath::Model,
                instruction: None,
                reason: "planner produced no rewrite and left the request unchanged".to_string(),
                confidence: 0.2,
                control: None,
                payload: serde_json::json!({ "fallback": "unchanged" }),
            })
        }
    }

    fn serialize_plan_decision(decision: PlanDecision) -> String {
        let queue = if let Some(instruction) = decision.instruction.clone() {
            TaskQueue {
                steps: vec![TaskStep {
                    id: TaskStepId::new(),
                    kind: match decision.path {
                        PlannedExecutionPath::Tool => TaskStepKind::Tool,
                        PlannedExecutionPath::Model => TaskStepKind::Model,
                        PlannedExecutionPath::Knowledge => TaskStepKind::Knowledge,
                        PlannedExecutionPath::Action => TaskStepKind::Action,
                    },
                    instruction,
                    status: TaskStepStatus::Planned,
                    delegatable: matches!(
                        decision.path,
                        PlannedExecutionPath::Knowledge | PlannedExecutionPath::Model
                    ),
                }],
            }
        } else {
            TaskQueue { steps: vec![] }
        };
        let artifact = PlanningArtifact {
            goal: decision
                .instruction
                .clone()
                .unwrap_or_else(|| "model follow-up".to_string()),
            queue,
            queue_update_action: Some(QueueUpdateAction::Replace),
            decision,
            done_condition: "queue exhausted or planner stops".to_string(),
            replan_reason: "placeholder planner output".to_string(),
        };
        Self::serialize_planning_artifact(artifact)
    }

    fn serialize_planning_artifact(artifact: PlanningArtifact) -> String {
        serde_json::to_string(&artifact).expect("planning artifact should serialize")
    }

    fn serialize_frontloaded_follow_up_artifact(
        request: &str,
        decision: PlanDecision,
        follow_up_goal: &str,
    ) -> String {
        let primary_instruction = decision
            .instruction
            .clone()
            .expect("frontloaded artifact needs a primary instruction");
        let primary_kind = match decision.path {
            PlannedExecutionPath::Tool => TaskStepKind::Tool,
            PlannedExecutionPath::Model => TaskStepKind::Model,
            PlannedExecutionPath::Knowledge => TaskStepKind::Knowledge,
            PlannedExecutionPath::Action => TaskStepKind::Action,
        };
        let artifact = PlanningArtifact {
            goal: request.to_string(),
            queue: TaskQueue {
                steps: vec![
                    TaskStep {
                        id: TaskStepId::new(),
                        kind: primary_kind,
                        instruction: primary_instruction,
                        status: TaskStepStatus::Planned,
                        delegatable: matches!(
                            decision.path,
                            PlannedExecutionPath::Knowledge | PlannedExecutionPath::Model
                        ),
                    },
                    TaskStep {
                        id: TaskStepId::new(),
                        kind: TaskStepKind::Model,
                        instruction: format!("{follow_up_goal} for request `{request}`"),
                        status: TaskStepStatus::Planned,
                        delegatable: false,
                    },
                ],
            },
            queue_update_action: Some(QueueUpdateAction::Replace),
            decision: PlanDecision {
                control: Some(PlanControlMetadata {
                    kind: PlanControlKind::FrontloadedFollowUp,
                    frontloaded: true,
                    follow_up_goal: Some(follow_up_goal.to_string()),
                    delegation_result_kind: None,
                    confirmation_source: None,
                    status_answer_count: None,
                    resume_stop_reason: None,
                }),
                payload: serde_json::json!({
                    "kind": Self::plan_control_label(&PlanControlKind::FrontloadedFollowUp),
                    "follow_up_goal": follow_up_goal,
                }),
                ..decision
            },
            done_condition: "primary step and follow-up merge step completed".to_string(),
            replan_reason: "low planner budget front-loaded a follow-up step".to_string(),
        };
        Self::serialize_planning_artifact(artifact)
    }

    fn serialize_frontloaded_control_follow_up_artifact(
        args: FrontloadedControlFollowUpArtifactArgs<'_>,
    ) -> String {
        let FrontloadedControlFollowUpArtifactArgs {
            request,
            logical_request,
            follow_up_goal,
            kind,
            queue_update_action,
            confirmation_source,
            status_answer_count,
            resume_stop_reason,
        } = args;
        let control_kind = Self::plan_control_label(&kind);
        let confirmation_source_value = confirmation_source.as_ref().map(|source| match source {
            ResumeConfirmationSource::HistoryBased => "history-based",
            ResumeConfirmationSource::LowBudget => "low-budget",
        });
        let resume_stop_reason_value = resume_stop_reason.as_ref().map(|reason| match reason {
            xagents_core::ResumeStopReason::HistoryBasedConfirmation => {
                "history-based-confirmation"
            }
            xagents_core::ResumeStopReason::RepeatedContinuationPreservingConfirmation => {
                "repeated-continuation-preserving-confirmation"
            }
        });
        let (done_condition, replan_reason) = match resume_stop_reason.as_ref() {
            Some(xagents_core::ResumeStopReason::HistoryBasedConfirmation) => (
                "history-based confirmation flow acknowledged and stopped".to_string(),
                "history-based confirmation front-loaded a clean stop follow-up".to_string(),
            ),
            Some(xagents_core::ResumeStopReason::RepeatedContinuationPreservingConfirmation) => (
                "repeated continuation-preserving confirmation flow stopped without extending the queue"
                    .to_string(),
                "repeated continuation-preserving confirmation front-loaded a stop follow-up"
                    .to_string(),
            ),
            None => (
                "control recovery and follow-up steps completed".to_string(),
                "low planner budget front-loaded a control-path follow-up".to_string(),
            ),
        };
        let artifact = PlanningArtifact {
            goal: logical_request.to_string(),
            queue: TaskQueue {
                steps: vec![
                    TaskStep {
                        id: TaskStepId::new(),
                        kind: TaskStepKind::Model,
                        instruction: request.to_string(),
                        status: TaskStepStatus::Planned,
                        delegatable: false,
                    },
                    TaskStep {
                        id: TaskStepId::new(),
                        kind: TaskStepKind::Model,
                        instruction: format!("{follow_up_goal} for request `{logical_request}`"),
                        status: TaskStepStatus::Planned,
                        delegatable: false,
                    },
                ],
            },
            queue_update_action: Some(queue_update_action),
            decision: PlanDecision {
                path: PlannedExecutionPath::Model,
                instruction: Some(request.to_string()),
                reason: "planner front-loaded a control-path follow-up due to low planner budget"
                    .to_string(),
                confidence: 0.79,
                control: Some(PlanControlMetadata {
                    kind,
                    frontloaded: true,
                    follow_up_goal: Some(follow_up_goal.to_string()),
                    delegation_result_kind: None,
                    confirmation_source,
                    status_answer_count,
                    resume_stop_reason,
                }),
                payload: serde_json::json!({
                    "kind": control_kind,
                    "frontloaded": true,
                    "follow_up_goal": follow_up_goal,
                    "confirmation_source": confirmation_source_value,
                    "status_answer_count": status_answer_count,
                    "resume_stop_reason": resume_stop_reason_value,
                }),
            },
            done_condition,
            replan_reason,
        };
        Self::serialize_planning_artifact(artifact)
    }

    fn path_for_instruction(instruction: &str) -> PlannedExecutionPath {
        if instruction.starts_with("knowledge:") {
            PlannedExecutionPath::Knowledge
        } else if instruction.starts_with("action:") {
            PlannedExecutionPath::Action
        } else if instruction.contains(':') {
            PlannedExecutionPath::Tool
        } else {
            PlannedExecutionPath::Model
        }
    }

    fn delegation_instruction(
        delegated_request: &str,
        has_knowledge: bool,
        has_action: bool,
    ) -> String {
        let trimmed = delegated_request.trim();
        let lower = trimmed.to_ascii_lowercase();
        if has_knowledge
            && let Some(query) = lower
                .strip_prefix("look up ")
                .or_else(|| lower.strip_prefix("research "))
                .or_else(|| lower.strip_prefix("recall "))
        {
            return format!("knowledge:{}", query.trim());
        }
        if has_action
            && let Some(action_name) = lower
                .strip_prefix("run action ")
                .or_else(|| lower.strip_prefix("invoke action "))
                .or_else(|| lower.strip_prefix("trigger action "))
        {
            return format!("action:{}:{{}}", action_name.trim());
        }
        trimmed.to_string()
    }

    fn replan_original_request(request: &str) -> Option<String> {
        if let Ok(packet) = serde_json::from_str::<PlannerContextPacket>(request) {
            if let Some(original) = packet.originating_request.as_deref().map(str::trim)
                && !original.is_empty()
            {
                return Some(original.to_string());
            }
            match packet.observation {
                PlannerObservation::InitialInput | PlannerObservation::ResumedInput { .. } => {}
                PlannerObservation::ExternalResult(observation) => {
                    return Some(observation.originating_request);
                }
                PlannerObservation::ToolFailure(observation) => {
                    return Some(observation.originating_request);
                }
                PlannerObservation::ReviewRequest(observation) => {
                    return Some(observation.originating_request);
                }
                PlannerObservation::CriticReview(observation) => {
                    return Some(observation.originating_request);
                }
                PlannerObservation::DelegationCompleted(observation) => {
                    return Some(observation.originating_request);
                }
                PlannerObservation::PermissionDenied(observation) => {
                    return Some(observation.originating_request);
                }
                PlannerObservation::Timeout(observation) => {
                    return Some(observation.originating_request);
                }
            }
            let request = packet.request.trim();
            if !request.is_empty() {
                return Some(request.to_string());
            }
        }
        if let Ok(observation) = serde_json::from_str::<ExternalObservationRequest>(request) {
            let original = observation.originating_request.trim();
            if !original.is_empty() {
                return Some(original.to_string());
            }
        }
        if let Ok(observation) = serde_json::from_str::<ToolFailureObservation>(request) {
            let original = observation.originating_request.trim();
            if !original.is_empty() {
                return Some(original.to_string());
            }
        }
        if let Ok(observation) = serde_json::from_str::<ReviewObservation>(request) {
            let original = observation.originating_request.trim();
            if !original.is_empty() {
                return Some(original.to_string());
            }
        }
        if let Ok(observation) = serde_json::from_str::<DelegationObservation>(request) {
            let original = observation.originating_request.trim();
            if !original.is_empty() {
                return Some(original.to_string());
            }
        }
        if let Ok(observation) = serde_json::from_str::<PermissionDeniedObservation>(request) {
            let original = observation.originating_request.trim();
            if !original.is_empty() {
                return Some(original.to_string());
            }
        }
        if let Ok(observation) = serde_json::from_str::<TimeoutObservation>(request) {
            let original = observation.originating_request.trim();
            if !original.is_empty() {
                return Some(original.to_string());
            }
        }
        if let Ok(observation) = serde_json::from_str::<CriticReviewObservation>(request) {
            let original = observation.originating_request.trim();
            if !original.is_empty() {
                return Some(original.to_string());
            }
        }
        request
            .lines()
            .find_map(|line| line.strip_prefix("original request:"))
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string)
    }
}

#[cfg(test)]
mod tests {
    use super::{BrainBindingKind, BrainRegistry, NullBrainProvider};
    use xagents_core::ToolErrorKind;
    use xagents_core::{
        AgentProfile, ControlPlaneBudgetSnapshot, CriticReviewObservation, DelegationObservation,
        ExternalObservationRequest, PermissionDeniedObservation, PlanControlKind,
        PlannedExecutionPath, PlannerContextPacket, PlannerObservation, PlanningArtifact,
        QueueUpdateAction, RecoveryClass, ResumeConfirmationSource, ResumedAppendState,
        ReviewObservation, TaskStepId, TaskStepKind, TimeoutObservation, ToolFailureObservation,
    };

    fn decode_decision(output: &str) -> xagents_core::PlanDecision {
        serde_json::from_str::<PlanningArtifact>(output)
            .expect("decode planning artifact")
            .decision
    }

    #[test]
    fn builtin_brain_registry_resolves_bindings() {
        let registry = BrainRegistry::with_builtins();

        assert_eq!(
            registry.resolve("model.stub"),
            Some(BrainBindingKind::Model)
        );
        assert_eq!(
            registry.resolve("knowledge.placeholder"),
            Some(BrainBindingKind::Knowledge)
        );
        assert_eq!(
            registry.resolve("action.placeholder"),
            Some(BrainBindingKind::Action)
        );
        assert!(registry.resolve("missing").is_none());
    }

    #[test]
    fn builtin_brain_registry_validates_binding_lists() {
        let registry = BrainRegistry::with_builtins();

        assert!(
            registry
                .validate_bindings(&[
                    "model.stub".to_string(),
                    "knowledge.placeholder".to_string()
                ])
                .is_ok()
        );
        assert!(
            registry
                .validate_bindings(&["missing".to_string()])
                .is_err()
        );
    }

    #[test]
    fn builtin_brain_registry_resolves_provider_instances_for_profile() {
        let registry = BrainRegistry::with_builtins();
        let providers = registry
            .resolve_for_profile(&AgentProfile::coding_default())
            .expect("coding profile should resolve providers");

        assert!(providers.model.is_some());
        assert!(providers.planner_model.is_some());
        assert!(providers.critic_model.is_some());
        assert!(providers.knowledge.is_empty());
        assert!(providers.action.is_empty());
    }

    #[test]
    fn brain_registry_rejects_multiple_model_bindings() {
        let registry = BrainRegistry::with_builtins();

        let error = registry
            .resolve_bindings(&["model.stub".to_string(), "model.stub".to_string()])
            .err()
            .expect("duplicate model bindings should fail");
        assert!(
            error
                .to_string()
                .contains("multiple model bindings are not supported yet")
        );
    }

    #[test]
    fn brain_registry_rejects_non_model_planner_binding() {
        let registry = BrainRegistry::with_builtins();
        let profile = AgentProfile {
            planner_brain_binding: Some("knowledge.placeholder".to_string()),
            ..AgentProfile::coding_default()
        };

        let error = registry
            .resolve_for_profile(&profile)
            .err()
            .expect("non-model planner binding should fail");
        assert!(
            error
                .to_string()
                .contains("must resolve to a model provider")
        );
    }

    #[test]
    fn planner_route_understands_structured_external_observation() {
        let decision = decode_decision(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&ExternalObservationRequest {
                kind: "tool".to_string(),
                originating_request: "summarize workspace".to_string(),
                tool_name: Some("shell".to_string()),
                result_summary: "listed files".to_string(),
            })
            .expect("serialize observation"),
            &AgentProfile::coding_default(),
        ));

        assert_eq!(decision.path, PlannedExecutionPath::Model);
        assert_eq!(decision.instruction, None);
    }

    #[test]
    fn planner_route_understands_structured_tool_failure_observation() {
        let decision = decode_decision(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&ToolFailureObservation {
                originating_request: "inspect workspace".to_string(),
                failure_kind: "tool".to_string(),
                recovery_class: Some(RecoveryClass::ToolExecution),
                tool_name: Some("shell".to_string()),
                error_kind: Some(ToolErrorKind::ExecutionFailed),
                error_message: "tool execution failed: denied".to_string(),
            })
            .expect("serialize observation"),
            &AgentProfile::coding_default(),
        ));

        assert_eq!(decision.path, PlannedExecutionPath::Model);
        assert_eq!(decision.instruction, None);
    }

    #[test]
    fn planner_route_understands_structured_review_observation() {
        let decision = decode_decision(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&ReviewObservation {
                originating_request: "inspect workspace".to_string(),
                review_reason: "review successful worker turn".to_string(),
            })
            .expect("serialize observation"),
            &AgentProfile::coding_default(),
        ));

        assert_eq!(decision.path, PlannedExecutionPath::Model);
        assert_eq!(decision.instruction, None);
    }

    #[test]
    fn planner_route_understands_structured_delegation_observation() {
        let decision = decode_decision(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&DelegationObservation {
                originating_request: "summarize delegated work".to_string(),
                task_step_id: TaskStepId("step-1".to_string()),
                goal: "execute delegated step `summarize delegated work`".to_string(),
                expected_output: "delegated step result".to_string(),
                result_contract: xagents_core::DelegationResultContract {
                    kind: xagents_core::DelegationResultKind::SummaryText,
                    format: "text/plain".to_string(),
                },
                status: xagents_core::DelegationStatus::Completed,
                summary: "delegated step completed".to_string(),
                produced_output: Some("delegated step completed".to_string()),
                result_payload: Some(xagents_core::DelegationResultPayload {
                    kind: xagents_core::DelegationResultKind::SummaryText,
                    content: serde_json::Value::String("delegated step completed".to_string()),
                }),
                merge_directive: None,
            })
            .expect("serialize observation"),
            &AgentProfile::coding_default(),
        ));

        assert_eq!(decision.path, PlannedExecutionPath::Model);
        assert_eq!(decision.instruction, None);
    }

    #[test]
    fn planner_route_merges_structured_knowledge_delegation_result() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&DelegationObservation {
                originating_request: "delegate look up workspace layout".to_string(),
                task_step_id: TaskStepId("step-1".to_string()),
                goal: "execute delegated step `knowledge:workspace layout`".to_string(),
                expected_output: "delegated step result".to_string(),
                result_contract: xagents_core::DelegationResultContract {
                    kind: xagents_core::DelegationResultKind::KnowledgeResult,
                    format: "text/plain".to_string(),
                },
                status: xagents_core::DelegationStatus::Completed,
                summary: "delegated step completed".to_string(),
                produced_output: Some("knowledge placeholder for workspace layout".to_string()),
                result_payload: Some(xagents_core::DelegationResultPayload {
                    kind: xagents_core::DelegationResultKind::KnowledgeResult,
                    content: serde_json::Value::String(
                        "knowledge placeholder for workspace layout".to_string(),
                    ),
                }),
                merge_directive: None,
            })
            .expect("serialize observation"),
            &AgentProfile::coding_default(),
        ))
        .expect("decode planning artifact");

        assert_eq!(artifact.decision.path, PlannedExecutionPath::Model);
        assert_eq!(artifact.queue.steps.len(), 1);
        assert_eq!(artifact.queue.steps[0].kind, TaskStepKind::Model);
    }

    #[test]
    fn planner_route_uses_structured_action_delegation_merge_directive() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&DelegationObservation {
                originating_request: "delegate run action sync".to_string(),
                task_step_id: TaskStepId("step-1".to_string()),
                goal: "execute delegated step `action:sync:{}`".to_string(),
                expected_output: "delegated step result".to_string(),
                result_contract: xagents_core::DelegationResultContract {
                    kind: xagents_core::DelegationResultKind::ActionResult,
                    format: "application/json".to_string(),
                },
                status: xagents_core::DelegationStatus::Completed,
                summary: "delegated step completed".to_string(),
                produced_output: Some("{\"action\":\"sync\"}".to_string()),
                result_payload: Some(xagents_core::DelegationResultPayload {
                    kind: xagents_core::DelegationResultKind::ActionResult,
                    content: serde_json::json!({
                        "action": "sync",
                        "status": "placeholder",
                    }),
                }),
                merge_directive: Some(xagents_core::DelegationMergeDirective {
                    action: xagents_core::QueueUpdateAction::Replace,
                    steps: vec![xagents_core::TaskStep {
                        id: TaskStepId("step-merge".to_string()),
                        kind: xagents_core::TaskStepKind::Tool,
                        instruction: "shell:printf 'merged from action directive\\n'".to_string(),
                        status: xagents_core::TaskStepStatus::Planned,
                        delegatable: false,
                    }],
                    summary: Some("execute action merge directive".to_string()),
                }),
            })
            .expect("serialize observation"),
            &AgentProfile::coding_default(),
        ))
        .expect("decode planning artifact");

        assert_eq!(artifact.decision.path, PlannedExecutionPath::Tool);
        assert_eq!(
            artifact.decision.instruction.as_deref(),
            Some("shell:printf 'merged from action directive\\n'")
        );
        assert_eq!(artifact.queue.steps[0].kind, TaskStepKind::Tool);
        assert_eq!(
            artifact.queue_update_action,
            Some(QueueUpdateAction::Replace)
        );
    }

    #[test]
    fn planner_route_uses_structured_knowledge_delegation_merge_directive() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&DelegationObservation {
                originating_request: "delegate look up workspace layout".to_string(),
                task_step_id: TaskStepId("step-1".to_string()),
                goal: "execute delegated step `knowledge:workspace layout`".to_string(),
                expected_output: "delegated step result".to_string(),
                result_contract: xagents_core::DelegationResultContract {
                    kind: xagents_core::DelegationResultKind::KnowledgeResult,
                    format: "application/json".to_string(),
                },
                status: xagents_core::DelegationStatus::Completed,
                summary: "delegated step completed".to_string(),
                produced_output: Some("{\"query\":\"workspace layout\"}".to_string()),
                result_payload: Some(xagents_core::DelegationResultPayload {
                    kind: xagents_core::DelegationResultKind::KnowledgeResult,
                    content: serde_json::json!({
                        "query": "workspace layout",
                        "status": "placeholder",
                    }),
                }),
                merge_directive: Some(xagents_core::DelegationMergeDirective {
                    action: xagents_core::QueueUpdateAction::Append,
                    steps: vec![xagents_core::TaskStep {
                        id: TaskStepId("step-merge".to_string()),
                        kind: xagents_core::TaskStepKind::Tool,
                        instruction: "shell:printf 'merged from knowledge directive\\n'"
                            .to_string(),
                        status: xagents_core::TaskStepStatus::Planned,
                        delegatable: false,
                    }],
                    summary: Some("execute knowledge merge directive".to_string()),
                }),
            })
            .expect("serialize observation"),
            &AgentProfile::coding_default(),
        ))
        .expect("decode planning artifact");

        assert_eq!(artifact.decision.path, PlannedExecutionPath::Tool);
        assert_eq!(
            artifact.decision.instruction.as_deref(),
            Some("shell:printf 'merged from knowledge directive\\n'")
        );
        assert_eq!(artifact.queue.steps[0].kind, TaskStepKind::Tool);
        assert_eq!(
            artifact.queue_update_action,
            Some(QueueUpdateAction::Append)
        );
    }

    #[test]
    fn planner_route_can_emit_explicit_delegation_step() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            "delegate look up workspace layout",
            &AgentProfile {
                brain_bindings: vec![
                    "model.stub".to_string(),
                    "knowledge.placeholder".to_string(),
                ],
                ..AgentProfile::coding_default()
            },
        ))
        .expect("decode planning artifact");

        assert_eq!(artifact.queue.steps.len(), 1);
        assert_eq!(artifact.queue.steps[0].kind, TaskStepKind::Delegation);
        assert_eq!(
            artifact.queue.steps[0].instruction,
            "knowledge:workspace layout"
        );
        assert_eq!(artifact.decision.path, PlannedExecutionPath::Knowledge);
    }

    #[test]
    fn planner_route_understands_structured_permission_denied_observation() {
        let decision = decode_decision(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PermissionDeniedObservation {
                originating_request: "inspect workspace".to_string(),
                tool_name: "shell".to_string(),
                denial_reason: "tool shell is not auto-approved".to_string(),
            })
            .expect("serialize observation"),
            &AgentProfile::coding_default(),
        ));

        assert_eq!(decision.path, PlannedExecutionPath::Model);
        assert_eq!(decision.instruction, None);
    }

    #[test]
    fn planner_route_understands_structured_timeout_observation() {
        let decision = decode_decision(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&TimeoutObservation {
                originating_request: "inspect workspace".to_string(),
                timeout_kind: "brain".to_string(),
                recovery_class: Some(RecoveryClass::Timeout),
                detail: "brain execution timed out".to_string(),
            })
            .expect("serialize observation"),
            &AgentProfile::coding_default(),
        ));

        assert_eq!(decision.path, PlannedExecutionPath::Model);
        assert_eq!(decision.instruction, None);
    }

    #[test]
    fn planner_route_understands_structured_critic_review_observation() {
        let decision = decode_decision(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&CriticReviewObservation {
                originating_request: "shell:exit 1".to_string(),
                critique: "critic review: investigate failure path".to_string(),
            })
            .expect("serialize observation"),
            &AgentProfile::coding_default(),
        ));

        assert_eq!(decision.path, PlannedExecutionPath::Model);
        assert_eq!(decision.instruction.as_deref(), Some("shell:exit 1"));
    }

    #[test]
    fn planner_route_understands_context_packet_wrapped_timeout_observation() {
        let decision = decode_decision(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "inspect workspace".to_string(),
                originating_request: Some("inspect workspace".to_string()),
                observation: PlannerObservation::Timeout(TimeoutObservation {
                    originating_request: "inspect workspace".to_string(),
                    timeout_kind: "brain".to_string(),
                    recovery_class: Some(RecoveryClass::Timeout),
                    detail: "brain execution timed out".to_string(),
                }),
                memory_packet: None,
                status_answer_count: 0,
                resume_provenance_history: vec![],
                resume_confirmation_source_history: vec![],
                plan_control_kind_history: vec![],
                dominant_resume_confirmation_pattern: None,
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 4,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile::coding_default(),
        ));

        assert_eq!(decision.path, PlannedExecutionPath::Model);
        assert_eq!(decision.instruction, None);
    }

    #[test]
    fn planner_route_accepts_context_packet_with_nested_legacy_memory_packet() {
        let decision = decode_decision(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&serde_json::json!({
                "request": "inspect workspace",
                "originating_request": "inspect workspace",
                "observation": {
                    "Timeout": {
                        "originating_request": "inspect workspace",
                        "timeout_kind": "brain",
                        "detail": "brain execution timed out"
                    }
                },
                "memory_packet": {
                    "session_goal": "inspect workspace",
                    "completed_steps": ["search workspace"],
                    "open_steps": ["summarize findings"],
                    "important_outputs": ["planner file found"]
                },
                "status_answer_count": 0,
                "resume_provenance_history": [],
                "resume_confirmation_source_history": [],
                "plan_control_kind_history": [],
                "dominant_resume_confirmation_pattern": null,
                "dominant_resume_stop_reason": null,
                "resumed_append_state": "None",
                "remaining_steps": 7,
                "remaining_tool_calls": 3,
                "timeout_secs": 5,
                "critic_review_mode": "OnFailure",
                "control_plane_budget": {
                    "remaining_planner_rounds": 4,
                    "remaining_critic_reviews": 1,
                    "planner_timeout_secs": 5,
                    "critic_timeout_secs": 3
                }
            }))
            .expect("serialize legacy packet"),
            &AgentProfile::coding_default(),
        ));

        assert_eq!(decision.path, PlannedExecutionPath::Model);
        assert_eq!(decision.instruction, None);
    }

    #[test]
    fn planner_route_frontloads_knowledge_follow_up_when_planner_budget_is_low() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "look up workspace layout".to_string(),
                originating_request: None,
                observation: PlannerObservation::InitialInput,
                memory_packet: None,
                status_answer_count: 0,
                resume_provenance_history: vec![],
                resume_confirmation_source_history: vec![],
                plan_control_kind_history: vec![],
                dominant_resume_confirmation_pattern: None,
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 1,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile {
                brain_bindings: vec![
                    "model.stub".to_string(),
                    "knowledge.placeholder".to_string(),
                ],
                ..AgentProfile::coding_default()
            },
        ))
        .expect("decode planning artifact");

        assert_eq!(artifact.decision.path, PlannedExecutionPath::Knowledge);
        assert_eq!(artifact.queue.steps.len(), 2);
        assert_eq!(artifact.queue.steps[0].kind, TaskStepKind::Knowledge);
        assert_eq!(
            artifact.queue.steps[0].instruction,
            "knowledge:workspace layout"
        );
        assert_eq!(artifact.queue.steps[1].kind, TaskStepKind::Model);
        assert!(
            artifact.queue.steps[1]
                .instruction
                .contains("summarize the knowledge result and finish the task")
        );
        assert_eq!(
            artifact
                .decision
                .control
                .as_ref()
                .map(|control| &control.kind),
            Some(&PlanControlKind::FrontloadedFollowUp)
        );
    }

    #[test]
    fn planner_route_keeps_single_step_when_planner_budget_is_not_low() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "look up workspace layout".to_string(),
                originating_request: None,
                observation: PlannerObservation::InitialInput,
                memory_packet: None,
                status_answer_count: 0,
                resume_provenance_history: vec![],
                resume_confirmation_source_history: vec![],
                plan_control_kind_history: vec![],
                dominant_resume_confirmation_pattern: None,
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 2,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile {
                brain_bindings: vec![
                    "model.stub".to_string(),
                    "knowledge.placeholder".to_string(),
                ],
                ..AgentProfile::coding_default()
            },
        ))
        .expect("decode planning artifact");

        assert_eq!(artifact.queue.steps.len(), 1);
        assert_eq!(artifact.queue.steps[0].kind, TaskStepKind::Knowledge);
    }

    #[test]
    fn planner_route_frontloads_permission_denied_follow_up_when_budget_is_low() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "shell:printf 'deny recovery\\n'".to_string(),
                originating_request: Some("shell:printf 'deny recovery\\n'".to_string()),
                observation: PlannerObservation::PermissionDenied(PermissionDeniedObservation {
                    originating_request: "shell:printf 'deny recovery\\n'".to_string(),
                    tool_name: "shell".to_string(),
                    denial_reason: "tool shell is not auto-approved".to_string(),
                }),
                memory_packet: None,
                status_answer_count: 0,
                resume_provenance_history: vec![],
                resume_confirmation_source_history: vec![],
                plan_control_kind_history: vec![],
                dominant_resume_confirmation_pattern: None,
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 1,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile::coding_default(),
        ))
        .expect("decode planning artifact");

        assert_eq!(artifact.decision.path, PlannedExecutionPath::Model);
        assert_eq!(artifact.queue.steps.len(), 2);
        assert_eq!(artifact.queue.steps[0].kind, TaskStepKind::Model);
        assert!(
            artifact.queue.steps[0]
                .instruction
                .contains("\"PermissionDenied\"")
        );
        assert_eq!(artifact.queue.steps[1].kind, TaskStepKind::Model);
        assert!(
            artifact.queue.steps[1]
                .instruction
                .contains("finish the control-path recovery")
        );
        assert!(
            artifact
                .decision
                .control
                .as_ref()
                .is_some_and(|control| control.frontloaded)
        );
    }

    #[test]
    fn planner_route_uses_explicit_status_answer_history_for_resumed_follow_up() {
        let decision = decode_decision(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "then what".to_string(),
                originating_request: Some("then what".to_string()),
                observation: PlannerObservation::ResumedInput {
                    memory_present: true,
                    active_event_count: 2,
                    prior_turns_completed: 3,
                    status_answer_count: 2,
                    resume_provenance_history: vec![],
                    resume_confirmation_source_history: vec![],
                    plan_control_kind_history: vec![],
                    dominant_resume_confirmation_pattern: None,
                    dominant_resume_stop_reason: None,
                    resumed_append_state: ResumedAppendState::None,
                },
                memory_packet: None,
                status_answer_count: 2,
                resume_provenance_history: vec![],
                resume_confirmation_source_history: vec![],
                plan_control_kind_history: vec![],
                dominant_resume_confirmation_pattern: None,
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 2,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile::coding_default(),
        ));

        assert_eq!(decision.path, PlannedExecutionPath::Model);
        assert_eq!(decision.instruction, None);
        assert_eq!(
            decision.reason,
            "planner preserved resumed status follow-up after prior status answers"
        );
        assert_eq!(
            decision.control.as_ref().map(|control| &control.kind),
            Some(&PlanControlKind::ResumedStatusFollowUp)
        );
        assert_eq!(
            decision
                .control
                .as_ref()
                .and_then(|control| control.status_answer_count),
            Some(2)
        );
    }

    #[test]
    fn planner_route_uses_resume_provenance_history_for_weak_resumed_confirmation() {
        let decision = decode_decision(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "ok".to_string(),
                originating_request: Some("ok".to_string()),
                observation: PlannerObservation::ResumedInput {
                    memory_present: true,
                    active_event_count: 2,
                    prior_turns_completed: 4,
                    status_answer_count: 2,
                    resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                        provenance:
                            xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                        count: 1,
                    }],
                    resume_confirmation_source_history: vec![
                        xagents_core::ResumeConfirmationSourceHistoryEntry {
                            source: xagents_core::ResumeConfirmationSource::LowBudget,
                            count: 1,
                        },
                    ],
                    plan_control_kind_history: vec![],
                    dominant_resume_confirmation_pattern: None,
                    dominant_resume_stop_reason: None,
                    resumed_append_state: ResumedAppendState::None,
                },
                memory_packet: None,
                status_answer_count: 2,
                resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                    provenance: xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    count: 1,
                }],
                resume_confirmation_source_history: vec![
                    xagents_core::ResumeConfirmationSourceHistoryEntry {
                        source: xagents_core::ResumeConfirmationSource::LowBudget,
                        count: 1,
                    },
                ],
                plan_control_kind_history: vec![],
                dominant_resume_confirmation_pattern: None,
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 2,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile::coding_default(),
        ));

        assert_eq!(decision.path, PlannedExecutionPath::Model);
        assert_eq!(decision.instruction, None);
        assert_eq!(
            decision.control.as_ref().map(|control| &control.kind),
            Some(&PlanControlKind::ResumedResumeConfirmationFollowUp)
        );
        assert_eq!(
            decision
                .control
                .as_ref()
                .and_then(|control| control.confirmation_source.clone()),
            Some(ResumeConfirmationSource::LowBudget)
        );
    }

    #[test]
    fn planner_route_uses_plan_control_kind_history_for_weak_resumed_confirmation_fallback() {
        let decision = decode_decision(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "ok".to_string(),
                originating_request: Some("ok".to_string()),
                observation: PlannerObservation::ResumedInput {
                    memory_present: true,
                    active_event_count: 2,
                    prior_turns_completed: 4,
                    status_answer_count: 2,
                    resume_provenance_history: vec![],
                    resume_confirmation_source_history: vec![],
                    plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                        count: 1,
                    }],
                    dominant_resume_confirmation_pattern: None,
                    dominant_resume_stop_reason: None,
                    resumed_append_state: ResumedAppendState::None,
                },
                memory_packet: None,
                status_answer_count: 2,
                resume_provenance_history: vec![],
                resume_confirmation_source_history: vec![],
                plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    count: 1,
                }],
                dominant_resume_confirmation_pattern: None,
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 2,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile::coding_default(),
        ));

        assert_eq!(decision.path, PlannedExecutionPath::Model);
        assert_eq!(decision.instruction, None);
        assert_eq!(
            decision.control.as_ref().map(|control| &control.kind),
            Some(&PlanControlKind::ResumedHistoryConfirmationFollowUp)
        );
        assert_eq!(
            decision
                .control
                .as_ref()
                .and_then(|control| control.confirmation_source.clone()),
            Some(ResumeConfirmationSource::HistoryBased)
        );
    }

    #[test]
    fn planner_route_frontloads_history_based_weak_resumed_confirmation_when_budget_is_low() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "ok".to_string(),
                originating_request: Some("ok".to_string()),
                observation: PlannerObservation::ResumedInput {
                    memory_present: true,
                    active_event_count: 2,
                    prior_turns_completed: 4,
                    status_answer_count: 2,
                    resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                        provenance:
                            xagents_core::ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                        count: 1,
                    }],
                    resume_confirmation_source_history: vec![
                        xagents_core::ResumeConfirmationSourceHistoryEntry {
                            source: xagents_core::ResumeConfirmationSource::HistoryBased,
                            count: 1,
                        },
                    ],
                    plan_control_kind_history: vec![],
                    dominant_resume_confirmation_pattern: None,
                    dominant_resume_stop_reason: None,
                    resumed_append_state: ResumedAppendState::None,
                },
                memory_packet: None,
                status_answer_count: 2,
                resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                    provenance:
                        xagents_core::ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                    count: 1,
                }],
                resume_confirmation_source_history: vec![
                    xagents_core::ResumeConfirmationSourceHistoryEntry {
                        source: xagents_core::ResumeConfirmationSource::HistoryBased,
                        count: 1,
                    },
                ],
                plan_control_kind_history: vec![],
                dominant_resume_confirmation_pattern: None,
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 1,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile::coding_default(),
        ))
        .expect("decode planning artifact");

        assert_eq!(artifact.decision.path, PlannedExecutionPath::Model);
        assert_eq!(artifact.queue.steps.len(), 2);
        assert_eq!(artifact.queue.steps[0].kind, TaskStepKind::Model);
        assert!(
            artifact.queue.steps[1]
                .instruction
                .contains("finish the resumed confirmation flow and stop cleanly")
        );
        assert_eq!(
            artifact
                .decision
                .control
                .as_ref()
                .map(|control| &control.kind),
            Some(&PlanControlKind::ResumedHistoryConfirmationFollowUp)
        );
        assert!(
            artifact
                .decision
                .control
                .as_ref()
                .is_some_and(|control| control.frontloaded)
        );
        assert_eq!(
            artifact
                .decision
                .control
                .as_ref()
                .and_then(|control| control.confirmation_source.clone()),
            Some(ResumeConfirmationSource::HistoryBased)
        );
        assert_eq!(
            artifact
                .decision
                .control
                .as_ref()
                .and_then(|control| control.status_answer_count),
            Some(2)
        );
        assert_eq!(artifact.queue_update_action, Some(QueueUpdateAction::Stop));
    }

    #[test]
    fn planner_route_frontloads_dominant_history_based_stop_reason_without_history_vectors() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "ok".to_string(),
                originating_request: Some("ok".to_string()),
                observation: PlannerObservation::ResumedInput {
                    memory_present: true,
                    active_event_count: 2,
                    prior_turns_completed: 4,
                    status_answer_count: 2,
                    resume_provenance_history: vec![],
                    resume_confirmation_source_history: vec![],
                    plan_control_kind_history: vec![],
                    dominant_resume_confirmation_pattern: None,
                    dominant_resume_stop_reason: Some(
                        xagents_core::ResumeStopReason::HistoryBasedConfirmation,
                    ),
                    resumed_append_state: ResumedAppendState::None,
                },
                memory_packet: None,
                status_answer_count: 2,
                resume_provenance_history: vec![],
                resume_confirmation_source_history: vec![],
                plan_control_kind_history: vec![],
                dominant_resume_confirmation_pattern: None,
                dominant_resume_stop_reason: Some(
                    xagents_core::ResumeStopReason::HistoryBasedConfirmation,
                ),
                resumed_append_state: ResumedAppendState::None,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 3,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile::coding_default(),
        ))
        .expect("decode planning artifact");

        assert_eq!(
            artifact
                .decision
                .control
                .as_ref()
                .map(|control| &control.kind),
            Some(&PlanControlKind::ResumedHistoryConfirmationFollowUp)
        );
        assert!(
            artifact
                .decision
                .control
                .as_ref()
                .is_some_and(|control| control.frontloaded)
        );
        assert_eq!(
            artifact
                .decision
                .control
                .as_ref()
                .and_then(|control| control.confirmation_source.clone()),
            Some(ResumeConfirmationSource::HistoryBased)
        );
        assert_eq!(
            artifact
                .decision
                .control
                .as_ref()
                .and_then(|control| control.status_answer_count),
            Some(2)
        );
        assert_eq!(artifact.queue.steps.len(), 2);
        assert_eq!(artifact.queue_update_action, Some(QueueUpdateAction::Stop));
        assert_eq!(
            artifact
                .decision
                .control
                .as_ref()
                .and_then(|control| control.resume_stop_reason.clone()),
            Some(xagents_core::ResumeStopReason::HistoryBasedConfirmation)
        );
    }

    #[test]
    fn planner_route_frontloads_dominant_history_stop_over_mixed_confirmation_history() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "ok".to_string(),
                originating_request: Some("ok".to_string()),
                observation: PlannerObservation::ResumedInput {
                    memory_present: true,
                    active_event_count: 2,
                    prior_turns_completed: 4,
                    status_answer_count: 2,
                    resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                        provenance:
                            xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                        count: 2,
                    }],
                    resume_confirmation_source_history: vec![
                        xagents_core::ResumeConfirmationSourceHistoryEntry {
                            source: xagents_core::ResumeConfirmationSource::LowBudget,
                            count: 2,
                        },
                    ],
                    plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                        count: 2,
                    }],
                    dominant_resume_confirmation_pattern: Some(
                        xagents_core::ResumeConfirmationPattern {
                            source: ResumeConfirmationSource::LowBudget,
                            control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                        },
                    ),
                    dominant_resume_stop_reason: Some(
                        xagents_core::ResumeStopReason::HistoryBasedConfirmation,
                    ),
                    resumed_append_state: ResumedAppendState::None,
                },
                memory_packet: None,
                status_answer_count: 2,
                resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                    provenance: xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    count: 2,
                }],
                resume_confirmation_source_history: vec![
                    xagents_core::ResumeConfirmationSourceHistoryEntry {
                        source: xagents_core::ResumeConfirmationSource::LowBudget,
                        count: 2,
                    },
                ],
                plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    count: 2,
                }],
                dominant_resume_confirmation_pattern: Some(
                    xagents_core::ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::LowBudget,
                        control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    },
                ),
                dominant_resume_stop_reason: Some(
                    xagents_core::ResumeStopReason::HistoryBasedConfirmation,
                ),
                resumed_append_state: ResumedAppendState::None,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 3,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile::coding_default(),
        ))
        .expect("decode planning artifact");

        assert_eq!(
            artifact
                .decision
                .control
                .as_ref()
                .map(|control| &control.kind),
            Some(&PlanControlKind::ResumedHistoryConfirmationFollowUp)
        );
        assert!(
            artifact
                .decision
                .control
                .as_ref()
                .is_some_and(|control| control.frontloaded)
        );
        assert_eq!(
            artifact
                .decision
                .control
                .as_ref()
                .and_then(|control| control.confirmation_source.clone()),
            Some(ResumeConfirmationSource::HistoryBased)
        );
        assert_eq!(
            artifact
                .decision
                .control
                .as_ref()
                .and_then(|control| control.resume_stop_reason.clone()),
            Some(xagents_core::ResumeStopReason::HistoryBasedConfirmation)
        );
        assert!(
            artifact.queue.steps[1]
                .instruction
                .contains("finish the resumed confirmation flow and stop cleanly")
        );
        assert_eq!(artifact.queue_update_action, Some(QueueUpdateAction::Stop));
    }

    #[test]
    fn planner_route_frontloads_low_budget_weak_resumed_confirmation_when_budget_is_low() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "ok".to_string(),
                originating_request: Some("ok".to_string()),
                observation: PlannerObservation::ResumedInput {
                    memory_present: true,
                    active_event_count: 2,
                    prior_turns_completed: 4,
                    status_answer_count: 2,
                    resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                        provenance:
                            xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                        count: 1,
                    }],
                    resume_confirmation_source_history: vec![
                        xagents_core::ResumeConfirmationSourceHistoryEntry {
                            source: xagents_core::ResumeConfirmationSource::LowBudget,
                            count: 1,
                        },
                    ],
                    plan_control_kind_history: vec![],
                    dominant_resume_confirmation_pattern: None,
                    dominant_resume_stop_reason: None,
                    resumed_append_state: ResumedAppendState::None,
                },
                memory_packet: None,
                status_answer_count: 2,
                resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                    provenance: xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    count: 1,
                }],
                resume_confirmation_source_history: vec![
                    xagents_core::ResumeConfirmationSourceHistoryEntry {
                        source: xagents_core::ResumeConfirmationSource::LowBudget,
                        count: 1,
                    },
                ],
                plan_control_kind_history: vec![],
                dominant_resume_confirmation_pattern: None,
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 1,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile::coding_default(),
        ))
        .expect("decode planning artifact");

        assert_eq!(artifact.decision.path, PlannedExecutionPath::Model);
        assert_eq!(artifact.queue.steps.len(), 2);
        assert_eq!(artifact.queue.steps[0].kind, TaskStepKind::Model);
        assert!(
            artifact.queue.steps[1]
                .instruction
                .contains("finish the resumed confirmation flow")
        );
        assert_eq!(
            artifact
                .decision
                .control
                .as_ref()
                .map(|control| &control.kind),
            Some(&PlanControlKind::ResumedLowBudgetConfirmationFollowUp)
        );
        assert_eq!(
            artifact
                .decision
                .control
                .as_ref()
                .and_then(|control| control.confirmation_source.clone()),
            Some(ResumeConfirmationSource::LowBudget)
        );
        assert_eq!(
            artifact
                .decision
                .control
                .as_ref()
                .and_then(|control| control.status_answer_count),
            Some(2)
        );
        assert_eq!(
            artifact.queue_update_action,
            Some(QueueUpdateAction::Replace)
        );
    }

    #[test]
    fn planner_route_uses_dominant_resume_confirmation_pattern_when_history_is_mixed() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "ok".to_string(),
                originating_request: Some("ok".to_string()),
                observation: PlannerObservation::ResumedInput {
                    memory_present: true,
                    active_event_count: 2,
                    prior_turns_completed: 4,
                    status_answer_count: 2,
                    resume_provenance_history: vec![
                        xagents_core::ResumeProvenanceHistoryEntry {
                            provenance:
                                xagents_core::ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                            count: 1,
                        },
                        xagents_core::ResumeProvenanceHistoryEntry {
                            provenance:
                                xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                            count: 2,
                        },
                    ],
                    resume_confirmation_source_history: vec![
                        xagents_core::ResumeConfirmationSourceHistoryEntry {
                            source: xagents_core::ResumeConfirmationSource::HistoryBased,
                            count: 1,
                        },
                        xagents_core::ResumeConfirmationSourceHistoryEntry {
                            source: xagents_core::ResumeConfirmationSource::LowBudget,
                            count: 2,
                        },
                    ],
                    plan_control_kind_history: vec![
                        xagents_core::PlanControlKindHistoryEntry {
                            kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                            count: 1,
                        },
                        xagents_core::PlanControlKindHistoryEntry {
                            kind: PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                            count: 2,
                        },
                    ],
                    dominant_resume_confirmation_pattern: Some(
                        xagents_core::ResumeConfirmationPattern {
                            source: ResumeConfirmationSource::LowBudget,
                            control_kind: PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                        },
                    ),
                    dominant_resume_stop_reason: None,
                    resumed_append_state: ResumedAppendState::None,
                },
                memory_packet: None,
                status_answer_count: 2,
                resume_provenance_history: vec![
                    xagents_core::ResumeProvenanceHistoryEntry {
                        provenance:
                            xagents_core::ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                        count: 1,
                    },
                    xagents_core::ResumeProvenanceHistoryEntry {
                        provenance:
                            xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                        count: 2,
                    },
                ],
                resume_confirmation_source_history: vec![
                    xagents_core::ResumeConfirmationSourceHistoryEntry {
                        source: xagents_core::ResumeConfirmationSource::HistoryBased,
                        count: 1,
                    },
                    xagents_core::ResumeConfirmationSourceHistoryEntry {
                        source: xagents_core::ResumeConfirmationSource::LowBudget,
                        count: 2,
                    },
                ],
                plan_control_kind_history: vec![
                    xagents_core::PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                        count: 1,
                    },
                    xagents_core::PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                        count: 2,
                    },
                ],
                dominant_resume_confirmation_pattern: Some(
                    xagents_core::ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::LowBudget,
                        control_kind: PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                    },
                ),
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 1,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile::coding_default(),
        ))
        .expect("decode planning artifact");

        assert_eq!(
            artifact
                .decision
                .control
                .as_ref()
                .map(|control| &control.kind),
            Some(&PlanControlKind::ResumedLowBudgetConfirmationFollowUp)
        );
        assert_eq!(
            artifact.queue_update_action,
            Some(QueueUpdateAction::Replace)
        );
    }

    #[test]
    fn planner_route_preserves_dominant_low_budget_control_kind_in_frontloaded_artifact() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "ok".to_string(),
                originating_request: Some("ok".to_string()),
                observation: PlannerObservation::ResumedInput {
                    memory_present: true,
                    active_event_count: 2,
                    prior_turns_completed: 4,
                    status_answer_count: 2,
                    resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                        provenance:
                            xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                        count: 2,
                    }],
                    resume_confirmation_source_history: vec![
                        xagents_core::ResumeConfirmationSourceHistoryEntry {
                            source: xagents_core::ResumeConfirmationSource::LowBudget,
                            count: 2,
                        },
                    ],
                    plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                        count: 2,
                    }],
                    dominant_resume_confirmation_pattern: Some(
                        xagents_core::ResumeConfirmationPattern {
                            source: ResumeConfirmationSource::LowBudget,
                            control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                        },
                    ),
                    dominant_resume_stop_reason: None,
                    resumed_append_state: ResumedAppendState::None,
                },
                memory_packet: None,
                status_answer_count: 2,
                resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                    provenance: xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    count: 2,
                }],
                resume_confirmation_source_history: vec![
                    xagents_core::ResumeConfirmationSourceHistoryEntry {
                        source: xagents_core::ResumeConfirmationSource::LowBudget,
                        count: 2,
                    },
                ],
                plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    count: 2,
                }],
                dominant_resume_confirmation_pattern: Some(
                    xagents_core::ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::LowBudget,
                        control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    },
                ),
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 1,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile::coding_default(),
        ))
        .expect("decode planning artifact");

        assert_eq!(
            artifact
                .decision
                .control
                .as_ref()
                .map(|control| &control.kind),
            Some(&PlanControlKind::ResumedResumeConfirmationFollowUp)
        );
        assert!(artifact.queue.steps[1].instruction.contains(
            "finish the resumed confirmation flow while preserving continuation context"
        ));
        assert_eq!(
            artifact.queue_update_action,
            Some(QueueUpdateAction::Append)
        );
    }

    #[test]
    fn planner_route_stops_repeated_resumed_append_confirmations() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "ok".to_string(),
                originating_request: Some("ok".to_string()),
                observation: PlannerObservation::ResumedInput {
                    memory_present: true,
                    active_event_count: 2,
                    prior_turns_completed: 4,
                    status_answer_count: 2,
                    resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                        provenance:
                            xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                        count: 2,
                    }],
                    resume_confirmation_source_history: vec![
                        xagents_core::ResumeConfirmationSourceHistoryEntry {
                            source: xagents_core::ResumeConfirmationSource::LowBudget,
                            count: 2,
                        },
                    ],
                    plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                        count: 2,
                    }],
                    dominant_resume_confirmation_pattern: Some(
                        xagents_core::ResumeConfirmationPattern {
                            source: ResumeConfirmationSource::LowBudget,
                            control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                        },
                    ),
                    dominant_resume_stop_reason: None,
                    resumed_append_state: ResumedAppendState::Multiple,
                },
                memory_packet: None,
                status_answer_count: 2,
                resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                    provenance: xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    count: 2,
                }],
                resume_confirmation_source_history: vec![
                    xagents_core::ResumeConfirmationSourceHistoryEntry {
                        source: xagents_core::ResumeConfirmationSource::LowBudget,
                        count: 2,
                    },
                ],
                plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    count: 2,
                }],
                dominant_resume_confirmation_pattern: Some(
                    xagents_core::ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::LowBudget,
                        control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    },
                ),
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::Multiple,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 1,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile::coding_default(),
        ))
        .expect("decode planning artifact");

        assert_eq!(
            artifact
                .decision
                .control
                .as_ref()
                .map(|control| &control.kind),
            Some(&PlanControlKind::ResumedResumeConfirmationFollowUp)
        );
        assert!(
            artifact.queue.steps[1]
                .instruction
                .contains("stop after repeated continuation-preserving confirms")
        );
        assert_eq!(artifact.queue_update_action, Some(QueueUpdateAction::Stop));
        assert_eq!(
            artifact.done_condition,
            "repeated continuation-preserving confirmation flow stopped without extending the queue"
        );
        assert_eq!(
            artifact.replan_reason,
            "repeated continuation-preserving confirmation front-loaded a stop follow-up"
        );
    }

    #[test]
    fn planner_route_stops_repeated_resumed_append_confirmations_even_without_low_budget() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "ok".to_string(),
                originating_request: Some("ok".to_string()),
                observation: PlannerObservation::ResumedInput {
                    memory_present: true,
                    active_event_count: 2,
                    prior_turns_completed: 4,
                    status_answer_count: 2,
                    resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                        provenance:
                            xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                        count: 2,
                    }],
                    resume_confirmation_source_history: vec![
                        xagents_core::ResumeConfirmationSourceHistoryEntry {
                            source: xagents_core::ResumeConfirmationSource::LowBudget,
                            count: 2,
                        },
                    ],
                    plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                        count: 2,
                    }],
                    dominant_resume_confirmation_pattern: Some(
                        xagents_core::ResumeConfirmationPattern {
                            source: ResumeConfirmationSource::LowBudget,
                            control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                        },
                    ),
                    dominant_resume_stop_reason: None,
                    resumed_append_state: ResumedAppendState::Multiple,
                },
                memory_packet: None,
                status_answer_count: 2,
                resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                    provenance: xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    count: 2,
                }],
                resume_confirmation_source_history: vec![
                    xagents_core::ResumeConfirmationSourceHistoryEntry {
                        source: xagents_core::ResumeConfirmationSource::LowBudget,
                        count: 2,
                    },
                ],
                plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    count: 2,
                }],
                dominant_resume_confirmation_pattern: Some(
                    xagents_core::ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::LowBudget,
                        control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    },
                ),
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::Multiple,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 3,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile::coding_default(),
        ))
        .expect("decode planning artifact");

        assert_eq!(
            artifact
                .decision
                .control
                .as_ref()
                .map(|control| &control.kind),
            Some(&PlanControlKind::ResumedResumeConfirmationFollowUp)
        );
        assert!(
            artifact.queue.steps[1]
                .instruction
                .contains("stop after repeated continuation-preserving confirms")
        );
        assert_eq!(artifact.queue_update_action, Some(QueueUpdateAction::Stop));
        assert_eq!(
            artifact.done_condition,
            "repeated continuation-preserving confirmation flow stopped without extending the queue"
        );
        assert_eq!(
            artifact.replan_reason,
            "repeated continuation-preserving confirmation front-loaded a stop follow-up"
        );
    }

    #[test]
    fn planner_route_stops_repeated_resumed_append_strong_confirmations() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "continue then".to_string(),
                originating_request: Some("continue then".to_string()),
                observation: PlannerObservation::ResumedInput {
                    memory_present: true,
                    active_event_count: 2,
                    prior_turns_completed: 4,
                    status_answer_count: 2,
                    resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                        provenance:
                            xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                        count: 2,
                    }],
                    resume_confirmation_source_history: vec![
                        xagents_core::ResumeConfirmationSourceHistoryEntry {
                            source: xagents_core::ResumeConfirmationSource::LowBudget,
                            count: 2,
                        },
                    ],
                    plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                        count: 2,
                    }],
                    dominant_resume_confirmation_pattern: Some(
                        xagents_core::ResumeConfirmationPattern {
                            source: ResumeConfirmationSource::LowBudget,
                            control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                        },
                    ),
                    dominant_resume_stop_reason: Some(
                        xagents_core::ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    resumed_append_state: ResumedAppendState::Multiple,
                },
                memory_packet: None,
                status_answer_count: 2,
                resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                    provenance: xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    count: 2,
                }],
                resume_confirmation_source_history: vec![
                    xagents_core::ResumeConfirmationSourceHistoryEntry {
                        source: xagents_core::ResumeConfirmationSource::LowBudget,
                        count: 2,
                    },
                ],
                plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    count: 2,
                }],
                dominant_resume_confirmation_pattern: Some(
                    xagents_core::ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::LowBudget,
                        control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    },
                ),
                dominant_resume_stop_reason: Some(
                    xagents_core::ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                ),
                resumed_append_state: ResumedAppendState::Multiple,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 3,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile::coding_default(),
        ))
        .expect("decode planning artifact");

        let control = artifact
            .decision
            .control
            .as_ref()
            .expect("frontloaded control metadata");
        assert_eq!(
            control.kind,
            PlanControlKind::ResumedResumeConfirmationFollowUp
        );
        assert_eq!(
            control.confirmation_source,
            Some(ResumeConfirmationSource::LowBudget)
        );
        assert_eq!(
            control.resume_stop_reason,
            Some(xagents_core::ResumeStopReason::RepeatedContinuationPreservingConfirmation)
        );
        assert!(
            artifact.queue.steps[1]
                .instruction
                .contains("stop after repeated continuation-preserving confirms")
        );
        assert_eq!(artifact.queue_update_action, Some(QueueUpdateAction::Stop));
    }

    #[test]
    fn planner_route_does_not_frontload_history_based_strong_confirmation_stop() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "continue then".to_string(),
                originating_request: Some("continue then".to_string()),
                observation: PlannerObservation::ResumedInput {
                    memory_present: true,
                    active_event_count: 2,
                    prior_turns_completed: 4,
                    status_answer_count: 2,
                    resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                        provenance:
                            xagents_core::ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                        count: 2,
                    }],
                    resume_confirmation_source_history: vec![
                        xagents_core::ResumeConfirmationSourceHistoryEntry {
                            source: xagents_core::ResumeConfirmationSource::HistoryBased,
                            count: 2,
                        },
                    ],
                    plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                        count: 2,
                    }],
                    dominant_resume_confirmation_pattern: Some(
                        xagents_core::ResumeConfirmationPattern {
                            source: ResumeConfirmationSource::HistoryBased,
                            control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                        },
                    ),
                    dominant_resume_stop_reason: Some(
                        xagents_core::ResumeStopReason::HistoryBasedConfirmation,
                    ),
                    resumed_append_state: ResumedAppendState::Multiple,
                },
                memory_packet: None,
                status_answer_count: 2,
                resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                    provenance:
                        xagents_core::ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                    count: 2,
                }],
                resume_confirmation_source_history: vec![
                    xagents_core::ResumeConfirmationSourceHistoryEntry {
                        source: xagents_core::ResumeConfirmationSource::HistoryBased,
                        count: 2,
                    },
                ],
                plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    count: 2,
                }],
                dominant_resume_confirmation_pattern: Some(
                    xagents_core::ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::HistoryBased,
                        control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    },
                ),
                dominant_resume_stop_reason: Some(
                    xagents_core::ResumeStopReason::HistoryBasedConfirmation,
                ),
                resumed_append_state: ResumedAppendState::Multiple,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 3,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile::coding_default(),
        ))
        .expect("decode planning artifact");

        assert_eq!(artifact.decision.path, PlannedExecutionPath::Model);
        assert_ne!(artifact.queue_update_action, Some(QueueUpdateAction::Stop));
    }

    #[test]
    fn planner_route_frontloads_repeated_stop_wrap_up_request() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "finish it".to_string(),
                originating_request: Some("finish it".to_string()),
                observation: PlannerObservation::ResumedInput {
                    memory_present: true,
                    active_event_count: 2,
                    prior_turns_completed: 4,
                    status_answer_count: 2,
                    resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                        provenance:
                            xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                        count: 2,
                    }],
                    resume_confirmation_source_history: vec![
                        xagents_core::ResumeConfirmationSourceHistoryEntry {
                            source: xagents_core::ResumeConfirmationSource::LowBudget,
                            count: 2,
                        },
                    ],
                    plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                        count: 2,
                    }],
                    dominant_resume_confirmation_pattern: Some(
                        xagents_core::ResumeConfirmationPattern {
                            source: ResumeConfirmationSource::LowBudget,
                            control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                        },
                    ),
                    dominant_resume_stop_reason: Some(
                        xagents_core::ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    resumed_append_state: ResumedAppendState::Multiple,
                },
                memory_packet: None,
                status_answer_count: 2,
                resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                    provenance: xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    count: 2,
                }],
                resume_confirmation_source_history: vec![
                    xagents_core::ResumeConfirmationSourceHistoryEntry {
                        source: xagents_core::ResumeConfirmationSource::LowBudget,
                        count: 2,
                    },
                ],
                plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    count: 2,
                }],
                dominant_resume_confirmation_pattern: Some(
                    xagents_core::ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::LowBudget,
                        control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    },
                ),
                dominant_resume_stop_reason: Some(
                    xagents_core::ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                ),
                resumed_append_state: ResumedAppendState::Multiple,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 3,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile::coding_default(),
        ))
        .expect("decode planning artifact");

        assert_eq!(artifact.queue_update_action, Some(QueueUpdateAction::Stop));
        assert!(artifact.queue.steps[1].instruction.contains(
            "stop without extending the queue after repeated continuation-preserving confirms"
        ));
    }

    #[test]
    fn planner_route_frontloads_history_based_wrap_up_request() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "finish it".to_string(),
                originating_request: Some("finish it".to_string()),
                observation: PlannerObservation::ResumedInput {
                    memory_present: true,
                    active_event_count: 2,
                    prior_turns_completed: 4,
                    status_answer_count: 2,
                    resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                        provenance:
                            xagents_core::ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                        count: 2,
                    }],
                    resume_confirmation_source_history: vec![
                        xagents_core::ResumeConfirmationSourceHistoryEntry {
                            source: xagents_core::ResumeConfirmationSource::HistoryBased,
                            count: 2,
                        },
                    ],
                    plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                        count: 2,
                    }],
                    dominant_resume_confirmation_pattern: Some(
                        xagents_core::ResumeConfirmationPattern {
                            source: ResumeConfirmationSource::HistoryBased,
                            control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                        },
                    ),
                    dominant_resume_stop_reason: Some(
                        xagents_core::ResumeStopReason::HistoryBasedConfirmation,
                    ),
                    resumed_append_state: ResumedAppendState::Single,
                },
                memory_packet: None,
                status_answer_count: 2,
                resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                    provenance:
                        xagents_core::ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                    count: 2,
                }],
                resume_confirmation_source_history: vec![
                    xagents_core::ResumeConfirmationSourceHistoryEntry {
                        source: xagents_core::ResumeConfirmationSource::HistoryBased,
                        count: 2,
                    },
                ],
                plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    count: 2,
                }],
                dominant_resume_confirmation_pattern: Some(
                    xagents_core::ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::HistoryBased,
                        control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    },
                ),
                dominant_resume_stop_reason: Some(
                    xagents_core::ResumeStopReason::HistoryBasedConfirmation,
                ),
                resumed_append_state: ResumedAppendState::Single,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 3,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile::coding_default(),
        ))
        .expect("decode planning artifact");

        assert_eq!(artifact.queue_update_action, Some(QueueUpdateAction::Stop));
        assert!(
            artifact.queue.steps[1]
                .instruction
                .contains("stop cleanly after history-based confirmation")
        );
        assert_eq!(
            artifact.done_condition,
            "history-based confirmation flow acknowledged and stopped"
        );
        assert_eq!(
            artifact.replan_reason,
            "history-based confirmation front-loaded a clean stop follow-up"
        );
    }

    #[test]
    fn planner_route_frontloads_repeated_stop_wrap_up_request_without_history_vectors() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "finish it".to_string(),
                originating_request: Some("finish it".to_string()),
                observation: PlannerObservation::ResumedInput {
                    memory_present: true,
                    active_event_count: 2,
                    prior_turns_completed: 4,
                    status_answer_count: 2,
                    resume_provenance_history: vec![],
                    resume_confirmation_source_history: vec![],
                    plan_control_kind_history: vec![],
                    dominant_resume_confirmation_pattern: None,
                    dominant_resume_stop_reason: Some(
                        xagents_core::ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    resumed_append_state: ResumedAppendState::Single,
                },
                memory_packet: None,
                status_answer_count: 2,
                resume_provenance_history: vec![],
                resume_confirmation_source_history: vec![],
                plan_control_kind_history: vec![],
                dominant_resume_confirmation_pattern: None,
                dominant_resume_stop_reason: Some(
                    xagents_core::ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                ),
                resumed_append_state: ResumedAppendState::Single,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 3,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile::coding_default(),
        ))
        .expect("decode planning artifact");

        let control = artifact
            .decision
            .control
            .as_ref()
            .expect("frontloaded control metadata");
        assert!(control.frontloaded);
        assert_eq!(artifact.queue_update_action, Some(QueueUpdateAction::Stop));
        assert_eq!(
            control.kind,
            PlanControlKind::ResumedResumeConfirmationFollowUp
        );
        assert_eq!(
            control.confirmation_source,
            Some(ResumeConfirmationSource::LowBudget)
        );
        assert_eq!(control.status_answer_count, Some(2));
        assert_eq!(
            control.resume_stop_reason,
            Some(xagents_core::ResumeStopReason::RepeatedContinuationPreservingConfirmation)
        );
        assert_eq!(
            artifact
                .decision
                .payload
                .get("kind")
                .and_then(|kind| kind.as_str()),
            Some("resumed-resume-confirmation-follow-up")
        );
        assert!(artifact.queue.steps[1].instruction.contains(
            "stop without extending the queue after repeated continuation-preserving confirms"
        ));
        assert_eq!(
            artifact.done_condition,
            "repeated continuation-preserving confirmation flow stopped without extending the queue"
        );
    }

    #[test]
    fn planner_route_frontloads_history_based_wrap_up_request_over_mixed_low_budget_history() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "finish it".to_string(),
                originating_request: Some("finish it".to_string()),
                observation: PlannerObservation::ResumedInput {
                    memory_present: true,
                    active_event_count: 2,
                    prior_turns_completed: 4,
                    status_answer_count: 2,
                    resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                        provenance:
                            xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                        count: 2,
                    }],
                    resume_confirmation_source_history: vec![
                        xagents_core::ResumeConfirmationSourceHistoryEntry {
                            source: xagents_core::ResumeConfirmationSource::LowBudget,
                            count: 2,
                        },
                    ],
                    plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                        count: 2,
                    }],
                    dominant_resume_confirmation_pattern: Some(
                        xagents_core::ResumeConfirmationPattern {
                            source: ResumeConfirmationSource::HistoryBased,
                            control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                        },
                    ),
                    dominant_resume_stop_reason: Some(
                        xagents_core::ResumeStopReason::HistoryBasedConfirmation,
                    ),
                    resumed_append_state: ResumedAppendState::Multiple,
                },
                memory_packet: None,
                status_answer_count: 2,
                resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                    provenance: xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    count: 2,
                }],
                resume_confirmation_source_history: vec![
                    xagents_core::ResumeConfirmationSourceHistoryEntry {
                        source: xagents_core::ResumeConfirmationSource::LowBudget,
                        count: 2,
                    },
                ],
                plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    count: 2,
                }],
                dominant_resume_confirmation_pattern: Some(
                    xagents_core::ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::HistoryBased,
                        control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    },
                ),
                dominant_resume_stop_reason: Some(
                    xagents_core::ResumeStopReason::HistoryBasedConfirmation,
                ),
                resumed_append_state: ResumedAppendState::Multiple,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 3,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile::coding_default(),
        ))
        .expect("decode planning artifact");

        let control = artifact
            .decision
            .control
            .as_ref()
            .expect("frontloaded control metadata");
        assert!(control.frontloaded);
        assert_eq!(artifact.queue_update_action, Some(QueueUpdateAction::Stop));
        assert_eq!(
            control.kind,
            PlanControlKind::ResumedHistoryConfirmationFollowUp
        );
        assert_eq!(
            control.confirmation_source,
            Some(ResumeConfirmationSource::HistoryBased)
        );
        assert_eq!(
            control.resume_stop_reason,
            Some(xagents_core::ResumeStopReason::HistoryBasedConfirmation)
        );
        assert_eq!(control.status_answer_count, Some(2));
        assert_eq!(
            artifact
                .decision
                .payload
                .get("kind")
                .and_then(|kind| kind.as_str()),
            Some("resumed-history-confirmation-follow-up")
        );
        assert!(
            artifact.queue.steps[1]
                .instruction
                .contains("stop cleanly after history-based confirmation")
        );
    }

    #[test]
    fn planner_route_frontloads_repeated_stop_weak_confirmation_even_without_multiple_append() {
        let artifact = serde_json::from_str::<PlanningArtifact>(&NullBrainProvider::planner_route(
            "planner router mode: model-backed",
            &serde_json::to_string(&PlannerContextPacket {
                request: "ok".to_string(),
                originating_request: Some("ok".to_string()),
                observation: PlannerObservation::ResumedInput {
                    memory_present: true,
                    active_event_count: 2,
                    prior_turns_completed: 4,
                    status_answer_count: 2,
                    resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                        provenance:
                            xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                        count: 2,
                    }],
                    resume_confirmation_source_history: vec![
                        xagents_core::ResumeConfirmationSourceHistoryEntry {
                            source: xagents_core::ResumeConfirmationSource::LowBudget,
                            count: 2,
                        },
                    ],
                    plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                        count: 2,
                    }],
                    dominant_resume_confirmation_pattern: Some(
                        xagents_core::ResumeConfirmationPattern {
                            source: ResumeConfirmationSource::LowBudget,
                            control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                        },
                    ),
                    dominant_resume_stop_reason: Some(
                        xagents_core::ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    resumed_append_state: ResumedAppendState::Single,
                },
                memory_packet: None,
                status_answer_count: 2,
                resume_provenance_history: vec![xagents_core::ResumeProvenanceHistoryEntry {
                    provenance: xagents_core::ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    count: 2,
                }],
                resume_confirmation_source_history: vec![
                    xagents_core::ResumeConfirmationSourceHistoryEntry {
                        source: xagents_core::ResumeConfirmationSource::LowBudget,
                        count: 2,
                    },
                ],
                plan_control_kind_history: vec![xagents_core::PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    count: 2,
                }],
                dominant_resume_confirmation_pattern: Some(
                    xagents_core::ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::LowBudget,
                        control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    },
                ),
                dominant_resume_stop_reason: Some(
                    xagents_core::ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                ),
                resumed_append_state: ResumedAppendState::Single,
                remaining_steps: 7,
                remaining_tool_calls: 3,
                timeout_secs: 5,
                critic_review_mode: xagents_core::CriticReviewMode::OnFailure,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 1,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 3,
                },
            })
            .expect("serialize packet"),
            &AgentProfile::coding_default(),
        ))
        .expect("decode planning artifact");

        let control = artifact
            .decision
            .control
            .as_ref()
            .expect("frontloaded control metadata");
        assert!(control.frontloaded);
        assert_eq!(
            control.kind,
            PlanControlKind::ResumedResumeConfirmationFollowUp
        );
        assert_eq!(
            control.confirmation_source,
            Some(ResumeConfirmationSource::LowBudget)
        );
        assert_eq!(control.status_answer_count, Some(2));
        assert_eq!(
            control.resume_stop_reason,
            Some(xagents_core::ResumeStopReason::RepeatedContinuationPreservingConfirmation)
        );
        assert_eq!(artifact.queue_update_action, Some(QueueUpdateAction::Stop));
        assert_eq!(
            artifact
                .decision
                .payload
                .get("kind")
                .and_then(|kind| kind.as_str()),
            Some("resumed-resume-confirmation-follow-up")
        );
        assert!(
            artifact.queue.steps[1]
                .instruction
                .contains("stop after repeated continuation-preserving confirms")
        );
        assert_eq!(
            artifact.done_condition,
            "repeated continuation-preserving confirmation flow stopped without extending the queue"
        );
        assert_eq!(
            artifact.replan_reason,
            "repeated continuation-preserving confirmation front-loaded a stop follow-up"
        );
    }

    #[tokio::test]
    async fn null_brain_provider_exposes_typed_planner_capability() {
        let provider = NullBrainProvider;
        let artifact = <NullBrainProvider as super::ModelProvider>::plan(
            &provider,
            "look up workspace layout",
            None,
            &AgentProfile::coding_default(),
        )
        .await
        .expect("planner route")
        .expect("planner artifact");

        assert_eq!(artifact.decision.path, PlannedExecutionPath::Model);
    }

    #[tokio::test]
    async fn null_brain_provider_exposes_typed_critic_capability() {
        let provider = NullBrainProvider;
        let critique = <NullBrainProvider as super::ModelProvider>::critique(
            &provider,
            "shell:false",
            &AgentProfile::coding_default(),
        )
        .await
        .expect("critic route")
        .expect("critic critique");

        assert!(critique.contains("critic review placeholder"));
    }
}
