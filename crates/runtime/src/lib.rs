use anyhow::{Result, anyhow, bail};
use async_trait::async_trait;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use tokio::task::JoinHandle;
use tokio::time::{Duration, timeout};
use tracing::instrument;
use xagents_brains::{
    ActionResponse, BrainProviders, BrainRegistry, KnowledgeResponse, ModelResponse,
    ModelResponseKind,
};
use xagents_core::{
    AgentId, AgentProfile, AgentRole, ApprovalDecision, CancelSessionCommandOutput,
    CompactionArtifactV2, ControlPlaneBudgetSnapshot, ControlRequestId, ControlRequestKind,
    ControlRequestRecord, ControlRequestResolutionSummary, CriticReviewMode,
    CriticReviewObservation, DelegationMemoryEntry, DelegationMergeDirective,
    DelegationObservation, DelegationRequest, DelegationResult, DelegationResultContract,
    DelegationResultKind, DelegationResultPayload, DelegationStatus, ExecutionEvent,
    ExecutionState, ExternalObservationRequest, Message, MessageRole, ModelFollowUpDirective,
    PendingToolApproval, PendingToolApprovalId, PermissionDeniedObservation, PlanControlKind,
    PlanControlKindHistoryEntry, PlanControlMetadata, PlanDecision, PlannedExecutionPath,
    PlannerContextPacket, PlannerObservation, PlanningArtifact, PlanningTraceId, QueueUpdateAction,
    RecoveryClass, ResumeConfirmationPattern, ResumeConfirmationSource,
    ResumeConfirmationSourceHistoryEntry, ResumeProvenance, ResumeProvenanceHistoryEntry,
    ResumeStopReason, ResumedAppendState, ReviewObservation, RuntimeCommand, RuntimeCommandId,
    RuntimeCommandMetadata, RuntimeCommandOutput, RuntimeCommandResult, SessionCompaction,
    SessionId, SessionMemoryPacket, SessionSnapshot, StatusAnswerSource, TaskId, TaskQueue,
    TaskStep, TaskStepId, TaskStepKind, TaskStepStatus, TimeoutObservation, ToolCall, ToolCallId,
    ToolError, ToolErrorKind, ToolFailureObservation, ToolResult, WorkerSpawnStrategy,
};
use xagents_session::{ResumedContext, SessionRecord, SessionStore};
use xagents_tools::{
    ToolCancellation, ToolCancellationHandle, ToolContext, ToolExecutor, ToolOutputStream,
};

#[derive(Clone, Debug)]
pub struct SessionHandle {
    pub session_id: SessionId,
    pub task_id: TaskId,
    pub final_output: String,
    pub state: ExecutionState,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiveSessionHandle {
    pub session_id: SessionId,
    pub task_id: TaskId,
    pub generation: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReconnectOwnershipClaim {
    pub session_id: SessionId,
    pub generation: u64,
    claim_id: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttachedReconnectHandle {
    pub live: LiveSessionHandle,
    pub claim: ReconnectOwnershipClaim,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReconnectOwnershipConflict {
    pub session_id: SessionId,
    pub task_id: TaskId,
    pub generation: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LiveSessionAttachResult {
    Attached(LiveSessionHandle),
    NotLive,
    Cancelled { task_id: TaskId, generation: u64 },
    Terminalizing { task_id: TaskId, generation: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum PendingToolApprovalInspection {
    Waiting(PendingToolApprovalHandle),
    NotWaiting,
    Cancelled { task_id: TaskId },
}

#[derive(Clone, Debug, PartialEq)]
pub struct PendingToolApprovalHandle {
    pub session_id: SessionId,
    pub task_id: Option<TaskId>,
    pub pending_approval: PendingToolApproval,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PendingToolApprovalResolutionInspection {
    Resolvable {
        task_id: Option<TaskId>,
    },
    MissingSnapshot,
    NotWaiting,
    Cancelled {
        task_id: TaskId,
    },
    StaleHandle {
        current_request_id: Option<PendingToolApprovalId>,
        current_call_id: ToolCallId,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct CancelledSessionBoundary {
    pub session_id: SessionId,
    pub task_id: TaskId,
    pub live_generation: Option<u64>,
    pub final_output: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PersistedTerminalSessionBoundary {
    pub session_id: SessionId,
    pub task_id: TaskId,
    pub final_output: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SessionControlBoundaryInspection {
    Attached(LiveSessionHandle),
    WaitingForApproval(PendingToolApprovalHandle),
    Cancelled(CancelledSessionBoundary),
    Terminalizing(LiveSessionHandle),
    Completed(PersistedTerminalSessionBoundary),
    Failed(PersistedTerminalSessionBoundary),
    TimedOut(PersistedTerminalSessionBoundary),
    Missing,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AttachReconnectAdmissionInspection {
    Attachable(LiveSessionHandle),
    BlockedByWaitingForApproval(PendingToolApprovalHandle),
    BlockedByTerminalizing(LiveSessionHandle),
    Cancelled(CancelledSessionBoundary),
    Completed(PersistedTerminalSessionBoundary),
    Failed(PersistedTerminalSessionBoundary),
    TimedOut(PersistedTerminalSessionBoundary),
    Missing,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ClaimAwareReconnectAdmissionInspection {
    Attachable(LiveSessionHandle),
    OwnershipConflict(ReconnectOwnershipConflict),
    BlockedByWaitingForApproval(PendingToolApprovalHandle),
    BlockedByTerminalizing(LiveSessionHandle),
    Cancelled(CancelledSessionBoundary),
    Completed(PersistedTerminalSessionBoundary),
    Failed(PersistedTerminalSessionBoundary),
    TimedOut(PersistedTerminalSessionBoundary),
    Missing,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AttachedReconnectHandleInspection {
    CurrentOwner(AttachedReconnectHandle),
    Released(LiveSessionHandle),
    Reclaimed(ReconnectOwnershipConflict),
    StaleLiveGeneration(LiveSessionHandle),
    WaitingForApproval(PendingToolApprovalHandle),
    Terminalizing(LiveSessionHandle),
    Cancelled(CancelledSessionBoundary),
    Completed(PersistedTerminalSessionBoundary),
    Failed(PersistedTerminalSessionBoundary),
    TimedOut(PersistedTerminalSessionBoundary),
    Missing,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ControlRequestInspectionMatrix {
    pub request: Option<ControlRequestRecord>,
    pub boundary: ControlRequestBoundaryMatrix,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AttachedReconnectHandleInspectionMatrix {
    pub request: Option<ControlRequestRecord>,
    pub boundary: AttachedReconnectHandleInspection,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AttachedReconnectActionAvailability {
    Available,
    Blocked(AttachedReconnectHandleInspection),
}

#[derive(Clone, Debug, PartialEq)]
pub struct AttachedReconnectActionAvailabilityInspection {
    pub request: Option<ControlRequestRecord>,
    pub boundary: AttachedReconnectHandleInspection,
    pub interrupt: AttachedReconnectActionAvailability,
    pub deferred_cancel: AttachedReconnectActionAvailability,
    pub release: AttachedReconnectActionAvailability,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ControlRequestBoundaryMatrix {
    Attachable(LiveSessionHandle),
    OwnershipConflict(ReconnectOwnershipConflict),
    WaitingForApproval(PendingToolApprovalHandle),
    Terminalizing(LiveSessionHandle),
    Cancelled(CancelledSessionBoundary),
    Completed(PersistedTerminalSessionBoundary),
    Failed(PersistedTerminalSessionBoundary),
    TimedOut(PersistedTerminalSessionBoundary),
    Missing,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PendingControlRequestHandleInspectionMatrix {
    Current {
        request: ControlRequestRecord,
        current_handle: PendingToolApprovalHandle,
    },
    MissingSnapshot {
        request: ControlRequestRecord,
        current_handle: PendingToolApprovalHandle,
    },
    StaleHandle {
        current_request: ControlRequestRecord,
        current_handle: PendingToolApprovalHandle,
    },
    NotWaiting {
        request: Option<ControlRequestRecord>,
    },
    Cancelled {
        request: Option<ControlRequestRecord>,
        task_id: TaskId,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum AttachReconnectAttemptResult {
    Attached(AttachedReconnectHandle),
    OwnershipConflict(ReconnectOwnershipConflict),
    BlockedByWaitingForApproval(PendingToolApprovalHandle),
    BlockedByTerminalizing(LiveSessionHandle),
    Cancelled(CancelledSessionBoundary),
    Completed(PersistedTerminalSessionBoundary),
    Failed(PersistedTerminalSessionBoundary),
    TimedOut(PersistedTerminalSessionBoundary),
    Missing,
}

#[derive(Clone, Debug)]
pub enum AttachedReconnectInterruptAttemptResult {
    Interrupted(SessionHandle),
    Blocked(AttachedReconnectHandleInspection),
}

#[derive(Clone, Debug, PartialEq)]
pub enum AttachedReconnectDeferredCancelAttemptResult {
    Queued,
    Blocked(AttachedReconnectHandleInspection),
}

#[derive(Clone, Debug, PartialEq)]
pub enum AttachedReconnectReleaseAttemptResult {
    Released,
    Blocked(AttachedReconnectHandleInspection),
}

#[derive(Clone, Debug, PartialEq)]
pub enum AttachedReconnectAction {
    Interrupt { reason: String },
    DeferredCancel { reason: String },
    Release,
}

#[derive(Clone, Debug)]
pub enum AttachedReconnectActionAttemptResult {
    Interrupted(SessionHandle),
    Queued,
    Released,
    Blocked(AttachedReconnectHandleInspection),
}

#[derive(Clone, Debug, PartialEq)]
enum PendingToolApprovalHandleAdmission {
    Matched {
        current_request_id: Option<PendingToolApprovalId>,
        current_call_id: ToolCallId,
        task_id: Option<TaskId>,
    },
    Stale {
        current_request_id: Option<PendingToolApprovalId>,
        current_call_id: ToolCallId,
    },
}

#[derive(Clone, Debug, PartialEq)]
enum PendingToolApprovalResolutionSelector {
    CallId(ToolCallId),
    RequestId(PendingToolApprovalId),
}

#[derive(Clone, Debug, PartialEq)]
enum PendingToolApprovalResolutionAction {
    Approve,
    Deny { reason: String },
}

#[derive(Debug)]
struct PreparedPendingToolApprovalResolution {
    session_id: SessionId,
    task_id: TaskId,
    pending: PendingToolApproval,
    events: Vec<ExecutionEvent>,
    turns_completed: u32,
    last_compacted_turns_completed: Option<u32>,
    last_compaction_seq: Option<u64>,
}

#[derive(Debug)]
enum PreparedSessionCancelResolution {
    AlreadyCancelled(SessionHandle),
    Pending(PendingSessionCancelResolution),
}

#[derive(Debug)]
struct PendingSessionCancelResolution {
    session_id: SessionId,
    task_id: TaskId,
    events: Vec<ExecutionEvent>,
    turns_completed: u32,
    last_compaction_seq: Option<u64>,
    running_cancellation: Option<ToolCancellationHandle>,
}

#[derive(Clone, Copy, Debug)]
struct SessionBookkeeping {
    turns_completed: u32,
    last_compaction_seq: Option<u64>,
}

struct SessionControlObservation {
    record: SessionRecord,
    boundary: SessionControlBoundaryInspection,
    claim_aware_boundary: ClaimAwareReconnectAdmissionInspection,
    reconnect_ownership: Option<ReconnectOwnershipState>,
}

struct PendingToolApprovalObservation {
    request: Option<ControlRequestRecord>,
    inspection: PendingToolApprovalInspection,
}

impl PreparedPendingToolApprovalResolution {
    fn turn_index(&self) -> u32 {
        self.pending.turn_index.unwrap_or(self.turns_completed)
    }

    fn worker_prompt(&self) -> String {
        self.pending
            .worker_prompt
            .clone()
            .unwrap_or_else(|| self.pending.call.tool_name.clone())
    }

    fn worker_source_request(&self) -> String {
        self.pending
            .worker_source_request
            .clone()
            .unwrap_or_else(|| self.worker_prompt())
    }
}

#[derive(Debug)]
pub struct StartedLiveSession {
    pub live: LiveSessionHandle,
    pub completion: JoinHandle<Result<SessionHandle>>,
}

#[derive(Clone, Debug)]
struct BrainCallOutput {
    display_output: String,
    delegation_payload: Option<Value>,
    merge_directive: Option<DelegationMergeDirective>,
    model_follow_up_directive: Option<ModelFollowUpDirective>,
}

#[derive(Clone, Debug)]
enum PlannedTurn {
    Coordinator(CoordinatorTurn),
    PreparedCoordinator {
        coordinator: CoordinatorTurn,
        decision: Box<CoordinatorDecision>,
    },
    Worker {
        prompt: String,
        source_request: String,
        resumed_planner_prompt: Option<String>,
        resumed_active_event_count: Option<usize>,
        planning_trace_id: Option<PlanningTraceId>,
        task_step: Option<TaskStep>,
        suppress_active_queue_follow_up: bool,
    },
    Critic {
        prompt: String,
        task_step: Option<TaskStep>,
    },
}

enum WorkerExecution {
    Tool(ToolCall),
    Model,
    Knowledge {
        query: String,
    },
    Action {
        name: String,
        payload: serde_json::Value,
    },
    PlaceholderTool(ToolCall),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WeakStatusResumeShortcutPolicy {
    DirectResume,
    PlannerFallback,
}

#[derive(Clone, Debug)]
struct CoordinatorTurn {
    prompt: String,
    observation: CoordinatorObservation,
}

#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug)]
enum CoordinatorObservation {
    InitialInput,
    ResumedInput {
        memory_present: bool,
        memory_packet: Option<SessionMemoryPacket>,
        active_event_count: usize,
        prior_turns_completed: u32,
        status_answer_count: usize,
        resume_provenance_history: Vec<ResumeProvenanceHistoryEntry>,
        resume_confirmation_source_history: Vec<ResumeConfirmationSourceHistoryEntry>,
        plan_control_kind_history: Vec<xagents_core::PlanControlKindHistoryEntry>,
        dominant_resume_confirmation_pattern: Option<ResumeConfirmationPattern>,
        dominant_resume_stop_reason: Option<ResumeStopReason>,
        resumed_append_state: ResumedAppendState,
        planner_prompt: String,
    },
    ToolSuccess {
        originating_prompt: String,
        tool_name: String,
        result: ToolResult,
    },
    ReviewRequest {
        observation: ReviewObservation,
    },
    CriticReviewCompleted {
        observation: CriticReviewObservation,
    },
    DelegationCompleted {
        observation: DelegationObservation,
    },
    PermissionDenied {
        observation: PermissionDeniedObservation,
    },
    ToolFailure {
        observation: ToolFailureObservation,
    },
    Timeout {
        observation: TimeoutObservation,
    },
    BrainSuccess {
        originating_prompt: String,
        result_kind: &'static str,
        content: String,
    },
    ModelFollowUp {
        originating_prompt: String,
        directive: ModelFollowUpDirective,
        content: String,
    },
}

#[derive(Clone, Debug)]
struct CoordinatorDecision {
    next_turn: PlannedTurn,
    reason: String,
    planner_request: Option<String>,
    planner_artifact: Option<PlanningArtifact>,
    planning_trace_id: Option<PlanningTraceId>,
    queue_update_action: Option<QueueUpdateAction>,
    resume_provenance: Option<ResumeProvenance>,
    control_plane_budget: ControlPlaneBudgetSnapshot,
    preplanned: bool,
    consumed_planner_round: bool,
    non_consuming_resumed: bool,
}

#[derive(Clone, Debug)]
struct ActiveQueueState {
    source_request: String,
    planning_trace_id: Option<PlanningTraceId>,
    queue: TaskQueue,
    resumed_planner_prompt: Option<String>,
    resumed_active_event_count: Option<usize>,
}

impl ActiveQueueState {
    fn from_queue(
        source_request: String,
        planning_trace_id: Option<PlanningTraceId>,
        queue: TaskQueue,
        resumed_planner_prompt: Option<String>,
        resumed_active_event_count: Option<usize>,
    ) -> Option<Self> {
        if queue.steps.iter().any(|step| {
            matches!(
                step.status,
                TaskStepStatus::Planned | TaskStepStatus::InProgress
            )
        }) {
            Some(Self {
                source_request,
                planning_trace_id,
                queue,
                resumed_planner_prompt,
                resumed_active_event_count,
            })
        } else {
            None
        }
    }

    fn unfinished_steps(&self) -> Vec<TaskStep> {
        self.queue
            .steps
            .iter()
            .filter(|step| {
                matches!(
                    step.status,
                    TaskStepStatus::Planned | TaskStepStatus::InProgress
                )
            })
            .cloned()
            .collect()
    }

    fn next_worker_turn(&mut self) -> Option<PlannedTurn> {
        let step = self
            .queue
            .steps
            .iter_mut()
            .find(|step| matches!(step.status, TaskStepStatus::Planned))?;
        step.status = TaskStepStatus::InProgress;
        let task_step = step.clone();
        Some(PlannedTurn::Worker {
            prompt: task_step.instruction.clone(),
            source_request: self.source_request.clone(),
            resumed_planner_prompt: self.resumed_planner_prompt.take(),
            resumed_active_event_count: self.resumed_active_event_count.take(),
            planning_trace_id: self.planning_trace_id.clone(),
            task_step: Some(task_step),
            suppress_active_queue_follow_up: false,
        })
    }

    fn mark_step_status(&mut self, task_step_id: &TaskStepId, status: TaskStepStatus) {
        if let Some(step) = self
            .queue
            .steps
            .iter_mut()
            .find(|step| &step.id == task_step_id)
        {
            step.status = status;
        }
    }

    fn is_exhausted(&self) -> bool {
        !self.queue.steps.iter().any(|step| {
            matches!(
                step.status,
                TaskStepStatus::Planned | TaskStepStatus::InProgress
            )
        })
    }

    fn unfinished_step_count(&self) -> usize {
        self.queue
            .steps
            .iter()
            .filter(|step| {
                matches!(
                    step.status,
                    TaskStepStatus::Planned | TaskStepStatus::InProgress
                )
            })
            .count()
    }
}

#[async_trait]
pub trait PermissionGate: Send + Sync {
    async fn evaluate(&self, tool_call: &ToolCall, profile: &AgentProfile) -> ApprovalDecision;
}

#[async_trait]
pub trait CompactionHook: Send + Sync {
    async fn compact(
        &self,
        events: &[ExecutionEvent],
        turns_completed: u32,
        final_output: &str,
    ) -> Result<Option<CompactionPlan>>;
}

#[derive(Clone, Debug)]
pub struct CompactionPlan {
    pub active_events_from_seq: u64,
    pub summary: String,
    pub memory_packet: SessionMemoryPacket,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PostTurnHookDecision {
    Continue,
    StopAfterTurn,
    DispatchCommand(RuntimeCommand),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PostTurnToolIdentity {
    pub call_id: ToolCallId,
    pub tool_name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PostTurnHookContext {
    pub session_id: SessionId,
    pub actor: AgentRole,
    pub turn_index: u32,
    pub outcome: String,
    pub continue_to_next: bool,
    pub tool: Option<PostTurnToolIdentity>,
}

#[async_trait]
pub trait PostTurnHook: Send + Sync {
    async fn after_turn(&self, context: &PostTurnHookContext) -> Result<PostTurnHookDecision>;
}

#[async_trait]
pub trait PlannerRouter: Send + Sync {
    async fn route_request(
        &self,
        request: &str,
        planner_prompt: Option<&str>,
        profile: &AgentProfile,
        brains: Option<&BrainProviders>,
    ) -> Option<PlanningArtifact>;
}

type PlannerRouterFactory = fn() -> Arc<dyn PlannerRouter>;

#[derive(Default)]
pub struct StaticPermissionGate;

#[derive(Default)]
pub struct HeuristicPlannerRouter;

#[derive(Default)]
pub struct DisabledPlannerRouter;

#[derive(Default)]
pub struct ModelBackedPlannerRouter;

#[derive(Default)]
pub struct NoopPostTurnHook;

#[derive(Clone, Default)]
pub struct PlannerRouterRegistry {
    factories: HashMap<String, PlannerRouterFactory>,
}

impl PlannerRouterRegistry {
    #[must_use]
    pub fn with_builtins() -> Self {
        let mut registry = Self::default();
        registry.register("heuristic", || Arc::new(HeuristicPlannerRouter));
        registry.register("model-backed", || Arc::new(ModelBackedPlannerRouter));
        registry.register("disabled", || Arc::new(DisabledPlannerRouter));
        registry
    }

    pub fn register(&mut self, name: &str, factory: PlannerRouterFactory) {
        self.factories.insert(name.to_string(), factory);
    }

    pub fn resolve(&self, binding: &str) -> Result<Arc<dyn PlannerRouter>> {
        let factory = self
            .factories
            .get(binding)
            .ok_or_else(|| anyhow!("unknown planner router binding `{binding}`"))?;
        Ok(factory())
    }
}

#[derive(Clone, Default)]
pub struct CapabilityRegistry {
    planner_routers: PlannerRouterRegistry,
    brains: BrainRegistry,
}

impl CapabilityRegistry {
    #[must_use]
    pub fn with_builtins() -> Self {
        Self {
            planner_routers: PlannerRouterRegistry::with_builtins(),
            brains: BrainRegistry::with_builtins(),
        }
    }

    pub fn validate_profile(&self, profile: &AgentProfile) -> Result<()> {
        self.planner_routers
            .resolve(&profile.planner_router_binding)?;
        self.brains.validate_bindings(&profile.brain_bindings)?;
        if let Some(binding) = profile.planner_brain_binding.as_deref() {
            self.brains.validate_model_binding(binding)?;
        }
        if let Some(binding) = profile.critic_brain_binding.as_deref() {
            self.brains.validate_model_binding(binding)?;
        }
        for tool in &profile.permission_policy.allowlist {
            if !profile.tool_allowlist.contains(tool) {
                return Err(anyhow!(
                    "permission allowlist contains tool `{tool}` that is not enabled in tool_allowlist"
                ));
            }
        }
        Ok(())
    }

    pub fn resolve_planner_router(&self, profile: &AgentProfile) -> Result<Arc<dyn PlannerRouter>> {
        self.planner_routers
            .resolve(&profile.planner_router_binding)
    }
}

#[derive(Default)]
pub struct NoopCompactionHook;

#[async_trait]
impl CompactionHook for NoopCompactionHook {
    async fn compact(
        &self,
        _events: &[ExecutionEvent],
        _turns_completed: u32,
        _final_output: &str,
    ) -> Result<Option<CompactionPlan>> {
        Ok(None)
    }
}

#[async_trait]
impl PostTurnHook for NoopPostTurnHook {
    async fn after_turn(&self, _context: &PostTurnHookContext) -> Result<PostTurnHookDecision> {
        Ok(PostTurnHookDecision::Continue)
    }
}

#[derive(Clone, Debug)]
pub struct HistoryWindowCompactionHook {
    min_turns: u32,
    retain_recent_events: usize,
}

impl HistoryWindowCompactionHook {
    #[must_use]
    pub fn new(min_turns: u32, retain_recent_events: usize) -> Self {
        Self {
            min_turns,
            retain_recent_events,
        }
    }

    fn preview_final_output(final_output: &str) -> String {
        let preview = final_output.lines().next().unwrap_or_default().trim();
        let mut chars = preview.chars();
        let truncated: String = chars.by_ref().take(80).collect();
        if chars.next().is_some() {
            format!("{truncated}...")
        } else {
            truncated
        }
    }
}

#[async_trait]
impl CompactionHook for HistoryWindowCompactionHook {
    async fn compact(
        &self,
        events: &[ExecutionEvent],
        turns_completed: u32,
        final_output: &str,
    ) -> Result<Option<CompactionPlan>> {
        if turns_completed < self.min_turns || events.len() <= self.retain_recent_events {
            return Ok(None);
        }

        let split_index = events.len().saturating_sub(self.retain_recent_events);
        if split_index == 0 {
            return Ok(None);
        }
        let compacted_slice = &events[..split_index];
        let tool_calls = compacted_slice
            .iter()
            .filter(|event| matches!(event, ExecutionEvent::ToolCallCompleted { .. }))
            .count();
        let merged_messages = compacted_slice
            .iter()
            .filter(|event| matches!(event, ExecutionEvent::MessageMerged { .. }))
            .count();
        let preview = Self::preview_final_output(final_output);
        let memory_packet = AgentRuntime::session_memory_packet(events, final_output);
        Ok(Some(CompactionPlan {
            active_events_from_seq: split_index as u64 + 1,
            summary: format!(
                "compacted {} events across {turns_completed} turns; kept last {} pre-compaction events active; older window had {tool_calls} tool completions and {merged_messages} merged messages; final output preview: {preview}",
                compacted_slice.len(),
                self.retain_recent_events
            ),
            memory_packet,
        }))
    }
}

#[async_trait]
impl PermissionGate for StaticPermissionGate {
    async fn evaluate(&self, tool_call: &ToolCall, profile: &AgentProfile) -> ApprovalDecision {
        let allowed = profile
            .permission_policy
            .allowlist
            .contains(&tool_call.tool_name)
            && profile.tool_allowlist.contains(&tool_call.tool_name);
        if allowed && profile.permission_policy.auto_allow {
            ApprovalDecision::Allow
        } else if allowed {
            ApprovalDecision::Pending {
                reason: format!("tool {} requires approval", tool_call.tool_name),
            }
        } else {
            ApprovalDecision::Deny {
                reason: format!("tool {} is not auto-approved", tool_call.tool_name),
            }
        }
    }
}

#[async_trait]
impl PlannerRouter for HeuristicPlannerRouter {
    async fn route_request(
        &self,
        request: &str,
        planner_prompt: Option<&str>,
        _profile: &AgentProfile,
        _brains: Option<&BrainProviders>,
    ) -> Option<PlanningArtifact> {
        let packet = AgentRuntime::planner_context_packet_from_request(request);
        let normalized = packet
            .as_ref()
            .map(|packet| packet.request.trim())
            .unwrap_or_else(|| request.trim());
        if AgentRuntime::is_external_result_follow_up(request) {
            if AgentRuntime::replan_original_request(request)
                .is_some_and(|original| original.contains(':'))
            {
                return None;
            }
            return Some(AgentRuntime::planning_artifact(
                normalized,
                PlannedExecutionPath::Model,
                None,
                "heuristic planner selected model follow-up after external result",
                0.58,
                json!({ "kind": "external-result-follow-up" }),
                "external result follow-up",
            ));
        }

        if normalized.contains(':') {
            return None;
        }

        let lower = normalized.to_ascii_lowercase();

        if let Some(term) = lower
            .strip_prefix("search for ")
            .or_else(|| lower.strip_prefix("find "))
        {
            let term = term.trim();
            if !term.is_empty() {
                return Some(AgentRuntime::planning_artifact(
                    normalized,
                    PlannedExecutionPath::Tool,
                    Some(format!("search:{term}:.")),
                    "heuristic planner selected search tool",
                    0.92,
                    json!({ "tool_name": "search", "pattern": term, "path": "." }),
                    "initial search request",
                ));
            }
        }

        if let Some(path) = lower
            .strip_prefix("read ")
            .or_else(|| lower.strip_prefix("open "))
        {
            let path = path.trim();
            if !path.is_empty() {
                return Some(AgentRuntime::planning_artifact(
                    normalized,
                    PlannedExecutionPath::Tool,
                    Some(format!("fs:read:{path}")),
                    "heuristic planner selected filesystem read",
                    0.9,
                    json!({ "tool_name": "filesystem", "action": "read", "path": path }),
                    "file read request",
                ));
            }
        }

        if let Some(path) = lower.strip_prefix("list ") {
            let path = path.trim();
            if !path.is_empty() {
                return Some(AgentRuntime::planning_artifact(
                    normalized,
                    PlannedExecutionPath::Tool,
                    Some(format!("fs:list:{path}")),
                    "heuristic planner selected filesystem list",
                    0.9,
                    json!({ "tool_name": "filesystem", "action": "list", "path": path }),
                    "directory listing request",
                ));
            }
        }

        if let Some(query) = lower
            .strip_prefix("look up ")
            .or_else(|| lower.strip_prefix("research "))
            .or_else(|| lower.strip_prefix("recall "))
        {
            let query = query.trim();
            if !query.is_empty() {
                return Some(AgentRuntime::planning_artifact(
                    normalized,
                    PlannedExecutionPath::Knowledge,
                    Some(format!("knowledge:{query}")),
                    "heuristic planner selected knowledge path",
                    0.88,
                    json!({ "query": query }),
                    "knowledge request",
                ));
            }
        }

        if let Some(name) = lower
            .strip_prefix("run action ")
            .or_else(|| lower.strip_prefix("invoke action "))
            .or_else(|| lower.strip_prefix("trigger action "))
        {
            let name = name.trim();
            if !name.is_empty() {
                return Some(AgentRuntime::planning_artifact(
                    normalized,
                    PlannedExecutionPath::Action,
                    Some(format!("action:{name}:{{}}")),
                    "heuristic planner selected action path",
                    0.87,
                    json!({ "action": name, "payload": {} }),
                    "action request",
                ));
            }
        }

        if matches!(
            lower.as_str(),
            "repeat last output" | "show last output" | "what was the last output"
        ) && let Some(last_output) = planner_prompt
            .and_then(|prompt| AgentRuntime::planner_prompt_line(prompt, "last final output:"))
        {
            let command = AgentRuntime::shell_printf_line_command(last_output);
            return Some(AgentRuntime::planning_artifact(
                normalized,
                PlannedExecutionPath::Tool,
                Some(format!("shell:{command}")),
                "heuristic planner selected shell replay",
                0.93,
                json!({
                    "tool_name": "shell",
                    "command": command,
                }),
                "repeat last output",
            ));
        }

        None
    }
}

#[async_trait]
impl PlannerRouter for ModelBackedPlannerRouter {
    async fn route_request(
        &self,
        request: &str,
        planner_prompt: Option<&str>,
        profile: &AgentProfile,
        brains: Option<&BrainProviders>,
    ) -> Option<PlanningArtifact> {
        let logical_request = AgentRuntime::planner_context_packet_from_request(request)
            .map(|packet| packet.request)
            .unwrap_or_else(|| request.to_string());
        if logical_request.contains(':')
            && !AgentRuntime::is_external_result_follow_up(request.trim())
        {
            return None;
        }

        let model_provider = brains.and_then(|providers| providers.planner_model.as_ref())?;
        if let Some(artifact) = model_provider
            .plan(request, planner_prompt, profile)
            .await
            .ok()
            .flatten()
        {
            return Some(artifact);
        }

        let mut system_lines = vec![
            "planner router mode: model-backed".to_string(),
            format!("profile: {}", profile.name),
            format!("result schema: {}", profile.result_schema),
            format!("tool allowlist: {}", profile.tool_allowlist.join(",")),
            format!("brain bindings: {}", profile.brain_bindings.join(",")),
        ];
        if let Some(prompt) = planner_prompt {
            system_lines.push(prompt.to_string());
        }
        let messages = vec![
            Message {
                role: MessageRole::System,
                content: system_lines.join("\n"),
            },
            Message {
                role: MessageRole::User,
                content: request.to_string(),
            },
        ];
        let completion = model_provider.complete(&messages, profile).await.ok()?;
        match completion.kind {
            ModelResponseKind::PlannerArtifact(artifact) => Some(*artifact),
            _ => serde_json::from_str::<PlanningArtifact>(&completion.content)
                .ok()
                .or_else(|| {
                    serde_json::from_str::<PlanDecision>(&completion.content)
                        .ok()
                        .map(|decision| {
                            AgentRuntime::planning_artifact(
                                logical_request.clone(),
                                decision.path.clone(),
                                decision.instruction.clone(),
                                decision.reason.clone(),
                                decision.confidence,
                                decision.payload.clone(),
                                "model-backed fallback artifact",
                            )
                        })
                }),
        }
    }
}

#[async_trait]
impl PlannerRouter for DisabledPlannerRouter {
    async fn route_request(
        &self,
        _request: &str,
        _planner_prompt: Option<&str>,
        _profile: &AgentProfile,
        _brains: Option<&BrainProviders>,
    ) -> Option<PlanningArtifact> {
        None
    }
}

pub struct AgentRuntime {
    session_store: Arc<dyn SessionStore>,
    tool_executor: Arc<dyn ToolExecutor>,
    permission_gate: Arc<dyn PermissionGate>,
    compaction_hook: Arc<dyn CompactionHook>,
    post_turn_hook: Arc<dyn PostTurnHook>,
    planner_router: Arc<dyn PlannerRouter>,
    brain_registry: BrainRegistry,
    working_dir: PathBuf,
    running_cancellations: Arc<Mutex<HashMap<SessionId, ToolCancellationHandle>>>,
    session_cancel_resolution_locks: Arc<Mutex<HashMap<SessionId, Arc<tokio::sync::Mutex<()>>>>>,
    live_sessions: Arc<Mutex<HashMap<SessionId, LiveSessionState>>>,
    reconnect_ownership: Arc<Mutex<HashMap<SessionId, ReconnectOwnershipState>>>,
    session_command_queues: Arc<Mutex<HashMap<SessionCommandQueueKey, VecDeque<RuntimeCommand>>>>,
    pending_deferred_live_cancels: Arc<Mutex<HashSet<SessionCommandQueueKey>>>,
    command_registry: RuntimeCommandRegistry,
    next_live_session_generation: AtomicU64,
    next_reconnect_claim_id: AtomicU64,
}

enum RecordedPostTurnOutcome {
    Continue,
    StopAfterTurn,
    DispatchCommand(RuntimeCommand),
    HookFailed { message: String },
}

struct RecordedTurnCompleted {
    outcome: RecordedPostTurnOutcome,
    live_boundary_commands: VecDeque<RuntimeCommand>,
}

enum ResolvedPostTurnOutcome {
    Continue,
    Break,
    Return(SessionHandle),
}

struct RuntimeToolOutputStream<'a> {
    runtime: &'a AgentRuntime,
    session_id: &'a SessionId,
    events: &'a mut Vec<ExecutionEvent>,
    trace_id: Option<PlanningTraceId>,
    task_step_id: Option<TaskStepId>,
    call_id: ToolCallId,
}

#[derive(Clone, Debug)]
struct LiveSessionState {
    generation: u64,
    task_id: TaskId,
    cancelled: bool,
    terminalizing: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct LiveSessionLease {
    generation: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
struct SessionCommandQueueKey {
    session_id: SessionId,
    generation: u64,
}

#[derive(Clone, Debug)]
struct ReservedLiveSession {
    task_id: TaskId,
    lease: LiveSessionLease,
}

struct SessionCancelResolutionGuard {
    session_id: SessionId,
    lock: Arc<tokio::sync::Mutex<()>>,
    guard: Option<tokio::sync::OwnedMutexGuard<()>>,
    registry: Arc<Mutex<HashMap<SessionId, Arc<tokio::sync::Mutex<()>>>>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ReconnectOwnershipState {
    generation: u64,
    task_id: TaskId,
    claim_id: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum ReconnectOwnershipClaimResult {
    Claimed(ReconnectOwnershipClaim),
    Conflict(ReconnectOwnershipConflict),
    RequiresReinspection,
}

#[derive(Clone, Debug, Default)]
pub struct RuntimeCommandRegistry {
    built_ins: Vec<RuntimeCommandMetadata>,
}

impl RuntimeCommandRegistry {
    #[must_use]
    pub fn with_builtins() -> Self {
        Self {
            built_ins: vec![RuntimeCommandMetadata::builtin(
                RuntimeCommandId::CancelSession,
            )],
        }
    }

    #[must_use]
    pub fn built_ins(&self) -> &[RuntimeCommandMetadata] {
        &self.built_ins
    }

    #[must_use]
    pub fn metadata(&self, id: RuntimeCommandId) -> Option<&RuntimeCommandMetadata> {
        self.built_ins.iter().find(|metadata| metadata.id == id)
    }
}

#[async_trait]
impl ToolOutputStream for RuntimeToolOutputStream<'_> {
    async fn stdout_chunk(&mut self, chunk: &str) -> Result<()> {
        if chunk.trim().is_empty() {
            return Ok(());
        }
        self.runtime
            .persist_event(
                self.session_id,
                self.events,
                ExecutionEvent::ToolCallStdoutChunk {
                    trace_id: self.trace_id.clone(),
                    task_step_id: self.task_step_id.clone(),
                    call_id: self.call_id.clone(),
                    chunk: chunk.to_string(),
                },
            )
            .await?;
        Ok(())
    }
}

impl AgentRuntime {
    #[must_use]
    pub fn new(
        session_store: Arc<dyn SessionStore>,
        tool_executor: Arc<dyn ToolExecutor>,
        permission_gate: Arc<dyn PermissionGate>,
        working_dir: impl Into<PathBuf>,
    ) -> Self {
        Self {
            session_store,
            tool_executor,
            permission_gate,
            compaction_hook: Arc::new(NoopCompactionHook),
            post_turn_hook: Arc::new(NoopPostTurnHook),
            planner_router: Arc::new(HeuristicPlannerRouter),
            brain_registry: BrainRegistry::with_builtins(),
            working_dir: working_dir.into(),
            running_cancellations: Arc::new(Mutex::new(HashMap::new())),
            session_cancel_resolution_locks: Arc::new(Mutex::new(HashMap::new())),
            live_sessions: Arc::new(Mutex::new(HashMap::new())),
            reconnect_ownership: Arc::new(Mutex::new(HashMap::new())),
            session_command_queues: Arc::new(Mutex::new(HashMap::new())),
            pending_deferred_live_cancels: Arc::new(Mutex::new(HashSet::new())),
            command_registry: RuntimeCommandRegistry::with_builtins(),
            next_live_session_generation: AtomicU64::new(1),
            next_reconnect_claim_id: AtomicU64::new(1),
        }
    }

    #[must_use]
    pub fn with_compaction_hook(mut self, compaction_hook: Arc<dyn CompactionHook>) -> Self {
        self.compaction_hook = compaction_hook;
        self
    }

    #[must_use]
    pub fn with_post_turn_hook(mut self, post_turn_hook: Arc<dyn PostTurnHook>) -> Self {
        self.post_turn_hook = post_turn_hook;
        self
    }

    #[must_use]
    pub fn with_planner_router(mut self, planner_router: Arc<dyn PlannerRouter>) -> Self {
        self.planner_router = planner_router;
        self
    }

    #[must_use]
    pub fn with_brain_registry(mut self, brain_registry: BrainRegistry) -> Self {
        self.brain_registry = brain_registry;
        self
    }

    pub fn planner_router_for_profile(
        profile: &AgentProfile,
        registry: &PlannerRouterRegistry,
    ) -> Result<Arc<dyn PlannerRouter>> {
        registry.resolve(&profile.planner_router_binding)
    }

    #[must_use]
    pub fn capability_registry_with_builtins() -> CapabilityRegistry {
        CapabilityRegistry::with_builtins()
    }

    #[must_use]
    pub fn command_registry(&self) -> &RuntimeCommandRegistry {
        &self.command_registry
    }

    pub async fn dispatch_command(&self, command: RuntimeCommand) -> Result<RuntimeCommandResult> {
        self.dispatch_command_with_bookkeeping(command, None).await
    }

    async fn dispatch_command_with_bookkeeping(
        &self,
        command: RuntimeCommand,
        session_bookkeeping: Option<SessionBookkeeping>,
    ) -> Result<RuntimeCommandResult> {
        let metadata = self
            .command_registry
            .metadata(command.id())
            .cloned()
            .ok_or_else(|| {
                anyhow!(
                    "runtime command `{}` is not registered",
                    command.id().as_str()
                )
            })?;
        match command {
            RuntimeCommand::CancelSession(input) => {
                let handle = self
                    .run_session_cancel_resolution(
                        input.session_id,
                        input.reason,
                        None,
                        session_bookkeeping,
                    )
                    .await?;
                Ok(RuntimeCommandResult {
                    metadata,
                    output: RuntimeCommandOutput::CancelSession(CancelSessionCommandOutput {
                        session_id: handle.session_id,
                        task_id: handle.task_id,
                        state: handle.state,
                        final_output: handle.final_output,
                    }),
                })
            }
        }
    }

    fn validate_execution_profile(&self, profile: &AgentProfile) -> Result<()> {
        let available_tools = self.tool_executor.specs();
        for tool in &profile.tool_allowlist {
            if !available_tools.iter().any(|spec| spec.name == *tool) {
                return Err(anyhow!(
                    "tool allowlist contains unknown tool `{tool}` for this runtime"
                ));
            }
        }
        for tool in &profile.permission_policy.allowlist {
            if !profile.tool_allowlist.contains(tool) {
                return Err(anyhow!(
                    "permission allowlist contains tool `{tool}` that is not enabled in tool_allowlist"
                ));
            }
        }
        Ok(())
    }

    fn tool_supports_streaming(&self, tool_name: &str) -> bool {
        self.tool_executor
            .specs()
            .iter()
            .any(|spec| spec.name == tool_name && spec.streaming)
    }

    fn register_running_tool_cancellation(
        &self,
        session_id: &SessionId,
    ) -> (ToolCancellationHandle, ToolCancellation) {
        let (handle, cancellation) = ToolCancellation::new_pair();
        self.running_cancellations
            .lock()
            .expect("running cancellation registry")
            .insert(session_id.clone(), handle.clone());
        (handle, cancellation)
    }

    fn clear_running_tool_cancellation(&self, session_id: &SessionId) {
        self.running_cancellations
            .lock()
            .expect("running cancellation registry")
            .remove(session_id);
    }

    async fn lock_session_cancel_resolution(
        &self,
        session_id: &SessionId,
    ) -> SessionCancelResolutionGuard {
        let lock = {
            let mut locks = self
                .session_cancel_resolution_locks
                .lock()
                .expect("session cancel resolution lock registry");
            locks
                .entry(session_id.clone())
                .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
                .clone()
        };
        let guard = lock.clone().lock_owned().await;
        SessionCancelResolutionGuard {
            session_id: session_id.clone(),
            lock,
            guard: Some(guard),
            registry: Arc::clone(&self.session_cancel_resolution_locks),
        }
    }

    #[cfg(test)]
    fn session_cancel_resolution_lock_count(&self) -> usize {
        self.session_cancel_resolution_locks
            .lock()
            .expect("session cancel resolution lock registry")
            .len()
    }

    fn running_tool_cancellation(&self, session_id: &SessionId) -> Option<ToolCancellationHandle> {
        self.running_cancellations
            .lock()
            .expect("running cancellation registry")
            .get(session_id)
            .cloned()
    }

    fn register_live_session(&self, session_id: &SessionId, task_id: &TaskId) -> LiveSessionLease {
        let generation = self
            .next_live_session_generation
            .fetch_add(1, Ordering::Relaxed);
        self.live_sessions
            .lock()
            .expect("live session registry")
            .insert(
                session_id.clone(),
                LiveSessionState {
                    generation,
                    task_id: task_id.clone(),
                    cancelled: false,
                    terminalizing: false,
                },
            );
        LiveSessionLease { generation }
    }

    fn unregister_live_session(&self, session_id: &SessionId, lease: LiveSessionLease) {
        let mut live_sessions = self.live_sessions.lock().expect("live session registry");
        if live_sessions
            .get(session_id)
            .is_some_and(|live| live.generation == lease.generation)
        {
            live_sessions.remove(session_id);
            self.clear_reconnect_ownership_for_generation(session_id, lease.generation);
            self.clear_live_session_command_queue(session_id, lease);
        }
    }

    fn cancel_live_session(&self, session_id: &SessionId) -> Option<LiveSessionState> {
        let mut live_sessions = self.live_sessions.lock().expect("live session registry");
        let live = live_sessions.get_mut(session_id)?;
        live.cancelled = true;
        Some(live.clone())
    }

    fn prepare_live_session_cancel(
        &self,
        session_id: &SessionId,
        expected_generation: Option<u64>,
        running_cancellation_present: bool,
        snapshot_state: Option<ExecutionState>,
    ) -> Result<Option<LiveSessionState>> {
        let mut live_sessions = self.live_sessions.lock().expect("live session registry");
        let live = live_sessions.get_mut(session_id);

        if let Some(expected_generation) = expected_generation {
            let Some(current_live) = live.as_ref() else {
                bail!(
                    "cannot interrupt stale live session handle for `{}`",
                    session_id.0
                );
            };
            if current_live.generation != expected_generation {
                bail!(
                    "cannot interrupt stale live session handle for `{}`",
                    session_id.0
                );
            }
        }

        if live
            .as_ref()
            .is_some_and(|current_live| current_live.terminalizing)
            && !running_cancellation_present
        {
            bail!("cannot cancel session while terminalizing");
        }

        if snapshot_state.as_ref().is_some_and(|state| {
            matches!(
                state,
                ExecutionState::Completed | ExecutionState::Failed | ExecutionState::TimedOut
            )
        }) && live
            .as_ref()
            .is_none_or(|current_live| !current_live.terminalizing)
            && !running_cancellation_present
        {
            bail!(
                "cannot cancel terminal session in state {:?}",
                snapshot_state.expect("terminal snapshot state")
            );
        }

        let Some(current_live) = live else {
            return Ok(None);
        };
        current_live.cancelled = true;
        Ok(Some(current_live.clone()))
    }

    fn live_session_state(&self, session_id: &SessionId) -> Option<LiveSessionState> {
        self.live_sessions
            .lock()
            .expect("live session registry")
            .get(session_id)
            .cloned()
    }

    fn claim_reconnect_ownership(&self, live: &LiveSessionHandle) -> ReconnectOwnershipClaimResult {
        let live_sessions = self.live_sessions.lock().expect("live session registry");
        let Some(current_live) = live_sessions.get(&live.session_id) else {
            return ReconnectOwnershipClaimResult::RequiresReinspection;
        };
        if current_live.generation != live.generation
            || current_live.task_id != live.task_id
            || current_live.cancelled
            || current_live.terminalizing
        {
            return ReconnectOwnershipClaimResult::RequiresReinspection;
        }
        let mut reconnect_ownership = self
            .reconnect_ownership
            .lock()
            .expect("reconnect ownership registry");
        if let Some(existing) = reconnect_ownership.get(&live.session_id)
            && existing.generation == live.generation
        {
            return ReconnectOwnershipClaimResult::Conflict(ReconnectOwnershipConflict {
                session_id: live.session_id.clone(),
                task_id: existing.task_id.clone(),
                generation: existing.generation,
            });
        }
        let claim_id = self.next_reconnect_claim_id.fetch_add(1, Ordering::Relaxed);
        reconnect_ownership.insert(
            live.session_id.clone(),
            ReconnectOwnershipState {
                generation: live.generation,
                task_id: live.task_id.clone(),
                claim_id,
            },
        );
        ReconnectOwnershipClaimResult::Claimed(ReconnectOwnershipClaim {
            session_id: live.session_id.clone(),
            generation: live.generation,
            claim_id,
        })
    }

    fn current_reconnect_ownership_conflict(
        &self,
        live: &LiveSessionHandle,
    ) -> Option<ReconnectOwnershipConflict> {
        self.reconnect_ownership
            .lock()
            .expect("reconnect ownership registry")
            .get(&live.session_id)
            .filter(|claim| claim.generation == live.generation && claim.task_id == live.task_id)
            .map(|claim| ReconnectOwnershipConflict {
                session_id: live.session_id.clone(),
                task_id: claim.task_id.clone(),
                generation: claim.generation,
            })
    }

    fn current_reconnect_ownership_state(
        &self,
        session_id: &SessionId,
    ) -> Option<ReconnectOwnershipState> {
        self.reconnect_ownership
            .lock()
            .expect("reconnect ownership registry")
            .get(session_id)
            .cloned()
    }

    fn clear_reconnect_ownership_for_generation(&self, session_id: &SessionId, generation: u64) {
        let mut reconnect_ownership = self
            .reconnect_ownership
            .lock()
            .expect("reconnect ownership registry");
        if reconnect_ownership
            .get(session_id)
            .is_some_and(|claim| claim.generation == generation)
        {
            reconnect_ownership.remove(session_id);
        }
    }

    pub fn release_attach_reconnect_claim(&self, claim: &ReconnectOwnershipClaim) -> bool {
        let mut reconnect_ownership = self
            .reconnect_ownership
            .lock()
            .expect("reconnect ownership registry");
        if reconnect_ownership
            .get(&claim.session_id)
            .is_some_and(|current| {
                current.generation == claim.generation && current.claim_id == claim.claim_id
            })
        {
            reconnect_ownership.remove(&claim.session_id);
            true
        } else {
            false
        }
    }

    fn validate_reconnect_claim_action(
        &self,
        attached_handle: &AttachedReconnectHandle,
        action: &str,
    ) -> Result<()> {
        if attached_handle.claim.session_id != attached_handle.live.session_id
            || attached_handle.claim.generation != attached_handle.live.generation
        {
            bail!(
                "cannot {action} with stale reconnect ownership claim for `{}`",
                attached_handle.live.session_id.0
            );
        }

        let live_sessions = self.live_sessions.lock().expect("live session registry");
        let Some(current_live) = live_sessions.get(&attached_handle.live.session_id) else {
            bail!(
                "cannot {action} with stale reconnect ownership claim for `{}`",
                attached_handle.live.session_id.0
            );
        };
        if current_live.generation != attached_handle.live.generation
            || current_live.task_id != attached_handle.live.task_id
        {
            bail!(
                "cannot {action} with stale reconnect ownership claim for `{}`",
                attached_handle.live.session_id.0
            );
        }

        let reconnect_ownership = self
            .reconnect_ownership
            .lock()
            .expect("reconnect ownership registry");
        let Some(current_claim) = reconnect_ownership.get(&attached_handle.live.session_id) else {
            bail!(
                "cannot {action} without current reconnect ownership for `{}`",
                attached_handle.live.session_id.0
            );
        };
        if current_claim.generation != attached_handle.claim.generation
            || current_claim.task_id != attached_handle.live.task_id
        {
            bail!(
                "cannot {action} with stale reconnect ownership claim for `{}`",
                attached_handle.live.session_id.0
            );
        }
        if current_claim.claim_id != attached_handle.claim.claim_id {
            bail!(
                "cannot {action} without current reconnect ownership for `{}`",
                attached_handle.live.session_id.0
            );
        }
        Ok(())
    }

    fn inspect_live_session_attach(&self, session_id: &SessionId) -> LiveSessionAttachResult {
        let Some(live) = self.live_session_state(session_id) else {
            return LiveSessionAttachResult::NotLive;
        };
        if live.cancelled {
            return LiveSessionAttachResult::Cancelled {
                task_id: live.task_id,
                generation: live.generation,
            };
        }
        if live.terminalizing {
            return LiveSessionAttachResult::Terminalizing {
                task_id: live.task_id,
                generation: live.generation,
            };
        }
        LiveSessionAttachResult::Attached(LiveSessionHandle {
            session_id: session_id.clone(),
            task_id: live.task_id,
            generation: live.generation,
        })
    }

    fn deferred_live_session_command_lease(
        live_handle: &LiveSessionHandle,
        live_sessions: &HashMap<SessionId, LiveSessionState>,
    ) -> Result<LiveSessionLease> {
        let Some(current_live) = live_sessions.get(&live_handle.session_id) else {
            bail!(
                "cannot queue deferred cancel for stale live session handle for `{}`",
                live_handle.session_id.0
            );
        };
        if current_live.generation != live_handle.generation
            || current_live.task_id != live_handle.task_id
        {
            bail!(
                "cannot queue deferred cancel for stale live session handle for `{}`",
                live_handle.session_id.0
            );
        }
        Ok(LiveSessionLease {
            generation: live_handle.generation,
        })
    }

    fn enqueue_deferred_live_session_command(
        &self,
        live_handle: &LiveSessionHandle,
        command: RuntimeCommand,
    ) -> Result<()> {
        if !Self::post_turn_command_targets_session(&command, &live_handle.session_id) {
            bail!(
                "cannot queue deferred runtime command `{}` for a different session",
                command.id().as_str()
            );
        }
        let mut live_sessions = self.live_sessions.lock().expect("live session registry");
        Self::deferred_live_session_command_lease(live_handle, &live_sessions)?;
        #[cfg(test)]
        run_deferred_live_session_command_admission_test_hook(
            self,
            live_handle,
            &mut live_sessions,
        );
        let lease = Self::deferred_live_session_command_lease(live_handle, &live_sessions)?;
        let queue_key = Self::session_command_queue_key(&live_handle.session_id, lease);
        let mut pending_deferred_live_cancels = self
            .pending_deferred_live_cancels
            .lock()
            .expect("pending deferred live cancels");
        if pending_deferred_live_cancels.contains(&queue_key) {
            return Ok(());
        }
        let current_live = live_sessions
            .get(&live_handle.session_id)
            .expect("validated live session should remain present");
        if current_live.cancelled || current_live.terminalizing {
            bail!(
                "cannot queue deferred cancel while session `{}` is not attachable",
                live_handle.session_id.0
            );
        }
        pending_deferred_live_cancels.insert(queue_key);
        drop(pending_deferred_live_cancels);
        self.enqueue_live_session_command(&live_handle.session_id, lease, command);
        Ok(())
    }

    fn live_session_cancelled_handle(
        &self,
        session_id: &SessionId,
        lease: LiveSessionLease,
    ) -> Option<SessionHandle> {
        let live = self
            .live_sessions
            .lock()
            .expect("live session registry")
            .get(session_id)
            .cloned()?;
        if live.generation != lease.generation || !live.cancelled {
            return None;
        }
        Some(self.cancelled_handle(session_id.clone(), live.task_id))
    }

    fn mark_live_session_terminalizing(&self, session_id: &SessionId, lease: LiveSessionLease) {
        if let Some(live) = self
            .live_sessions
            .lock()
            .expect("live session registry")
            .get_mut(session_id)
            .filter(|live| live.generation == lease.generation)
        {
            live.terminalizing = true;
        }
    }

    #[must_use]
    pub fn can_spawn_child(profile: &AgentProfile, current_depth: u8) -> bool {
        current_depth < profile.budget.max_spawn_depth
    }

    #[must_use]
    pub fn can_spawn_more_children(profile: &AgentProfile, spawned_children: u8) -> bool {
        spawned_children < profile.sub_agent_policy.max_children_per_task
    }

    fn should_delegate_step(
        profile: &AgentProfile,
        task_step: &TaskStep,
        spawned_children: u8,
    ) -> bool {
        (matches!(task_step.kind, TaskStepKind::Delegation) || task_step.delegatable)
            && !matches!(
                profile.sub_agent_policy.worker_spawn_strategy,
                WorkerSpawnStrategy::Never
            )
            && Self::can_spawn_child(profile, 0)
            && Self::can_spawn_more_children(profile, spawned_children)
    }

    async fn persist_event(
        &self,
        session_id: &SessionId,
        events: &mut Vec<ExecutionEvent>,
        event: ExecutionEvent,
    ) -> Result<ExecutionState> {
        let next_state = events
            .last()
            .map_or(ExecutionState::Idle, |previous| {
                ExecutionState::Idle.transition(previous)
            })
            .transition(&event);
        self.session_store.append(session_id, &event).await?;
        events.push(event);
        Ok(next_state)
    }

    fn take_live_session_commands_for_boundary(
        &self,
        session_id: &SessionId,
        lease: LiveSessionLease,
    ) -> VecDeque<RuntimeCommand> {
        self.session_command_queues
            .lock()
            .expect("session command queues")
            .remove(&Self::session_command_queue_key(session_id, lease))
            .unwrap_or_default()
    }

    async fn record_turn_completed(
        &self,
        session_id: &SessionId,
        live_session_lease: Option<LiveSessionLease>,
        events: &mut Vec<ExecutionEvent>,
        context: PostTurnHookContext,
    ) -> Result<RecordedTurnCompleted> {
        let recorded_outcome = match self.post_turn_hook.after_turn(&context).await {
            Ok(PostTurnHookDecision::Continue) => RecordedPostTurnOutcome::Continue,
            Ok(PostTurnHookDecision::StopAfterTurn) => RecordedPostTurnOutcome::StopAfterTurn,
            Ok(PostTurnHookDecision::DispatchCommand(command)) => {
                if !Self::post_turn_command_targets_session(&command, &context.session_id) {
                    RecordedPostTurnOutcome::HookFailed {
                        message: format!(
                            "post-turn hook dispatched command `{}` for a different session",
                            command.id().as_str()
                        ),
                    }
                } else {
                    RecordedPostTurnOutcome::DispatchCommand(command)
                }
            }
            Err(error) => RecordedPostTurnOutcome::HookFailed {
                message: format!("post-turn hook failed: {error}"),
            },
        };
        let live_boundary_commands = if live_session_lease.is_some()
            && matches!(
                recorded_outcome,
                RecordedPostTurnOutcome::Continue | RecordedPostTurnOutcome::DispatchCommand(_)
            ) {
            #[cfg(test)]
            wait_for_live_session_command_boundary_test_hook(session_id).await;
            self.take_live_session_commands_for_boundary(
                session_id,
                live_session_lease.expect("checked above"),
            )
        } else {
            VecDeque::new()
        };
        let continue_to_next = context.continue_to_next
            && matches!(recorded_outcome, RecordedPostTurnOutcome::Continue)
            && live_boundary_commands.is_empty();
        self.persist_event(
            session_id,
            events,
            ExecutionEvent::TurnCompleted {
                turn_index: context.turn_index,
                actor: context.actor.clone(),
                outcome: context.outcome.clone(),
                continue_to_next,
            },
        )
        .await?;
        Ok(RecordedTurnCompleted {
            outcome: recorded_outcome,
            live_boundary_commands,
        })
    }

    fn post_turn_command_targets_session(command: &RuntimeCommand, session_id: &SessionId) -> bool {
        match command {
            RuntimeCommand::CancelSession(input) => &input.session_id == session_id,
        }
    }

    fn post_turn_tool_identity(tool_call: &ToolCall) -> PostTurnToolIdentity {
        PostTurnToolIdentity {
            call_id: tool_call.id.clone(),
            tool_name: tool_call.tool_name.clone(),
        }
    }

    fn session_command_queue_key(
        session_id: &SessionId,
        lease: LiveSessionLease,
    ) -> SessionCommandQueueKey {
        SessionCommandQueueKey {
            session_id: session_id.clone(),
            generation: lease.generation,
        }
    }

    fn enqueue_live_session_command(
        &self,
        session_id: &SessionId,
        lease: LiveSessionLease,
        command: RuntimeCommand,
    ) {
        self.session_command_queues
            .lock()
            .expect("session command queues")
            .entry(Self::session_command_queue_key(session_id, lease))
            .or_default()
            .push_back(command);
    }

    fn pop_next_live_session_command(
        &self,
        session_id: &SessionId,
        lease: LiveSessionLease,
    ) -> Option<RuntimeCommand> {
        let mut queues = self
            .session_command_queues
            .lock()
            .expect("session command queues");
        let key = Self::session_command_queue_key(session_id, lease);
        let mut should_remove = false;
        let command = if let Some(queue) = queues.get_mut(&key) {
            let command = queue.pop_front();
            should_remove = queue.is_empty();
            command
        } else {
            None
        };
        if should_remove {
            queues.remove(&key);
            self.pending_deferred_live_cancels
                .lock()
                .expect("pending deferred live cancels")
                .remove(&key);
        }
        command
    }

    fn clear_live_session_command_queue(&self, session_id: &SessionId, lease: LiveSessionLease) {
        self.session_command_queues
            .lock()
            .expect("session command queues")
            .remove(&Self::session_command_queue_key(session_id, lease));
        self.pending_deferred_live_cancels
            .lock()
            .expect("pending deferred live cancels")
            .remove(&Self::session_command_queue_key(session_id, lease));
    }

    fn apply_post_turn_failure(final_output: &mut String, message: String) {
        if final_output.is_empty() {
            *final_output = message;
        } else {
            *final_output = format!("{final_output}\n{message}");
        }
    }

    async fn drain_session_command_queue(
        &self,
        session_id: &SessionId,
        live_session_lease: LiveSessionLease,
        mut queued_commands: VecDeque<RuntimeCommand>,
        last_state: &mut ExecutionState,
        final_output: &mut String,
        session_bookkeeping: SessionBookkeeping,
    ) -> ResolvedPostTurnOutcome {
        while let Some(command) = queued_commands.pop_front() {
            match self
                .dispatch_command_with_bookkeeping(command, Some(session_bookkeeping))
                .await
            {
                Ok(result) => match result.output {
                    RuntimeCommandOutput::CancelSession(output) => {
                        self.clear_live_session_command_queue(session_id, live_session_lease);
                        *last_state = output.state.clone();
                        *final_output = output.final_output.clone();
                        return ResolvedPostTurnOutcome::Return(SessionHandle {
                            session_id: output.session_id,
                            task_id: output.task_id,
                            final_output: output.final_output,
                            state: output.state,
                        });
                    }
                },
                Err(error) => {
                    self.clear_live_session_command_queue(session_id, live_session_lease);
                    *last_state = ExecutionState::Failed;
                    Self::apply_post_turn_failure(
                        final_output,
                        format!("post-turn command dispatch failed: {error}"),
                    );
                    return ResolvedPostTurnOutcome::Break;
                }
            }
        }
        ResolvedPostTurnOutcome::Continue
    }

    async fn resolve_recorded_post_turn_outcome(
        &self,
        session_id: &SessionId,
        live_session_lease: Option<LiveSessionLease>,
        recorded_turn: RecordedTurnCompleted,
        last_state: &mut ExecutionState,
        final_output: &mut String,
        session_bookkeeping: SessionBookkeeping,
    ) -> ResolvedPostTurnOutcome {
        let RecordedTurnCompleted {
            outcome: recorded_outcome,
            mut live_boundary_commands,
        } = recorded_turn;
        let resolved = match recorded_outcome {
            RecordedPostTurnOutcome::Continue => ResolvedPostTurnOutcome::Continue,
            RecordedPostTurnOutcome::StopAfterTurn => ResolvedPostTurnOutcome::Break,
            RecordedPostTurnOutcome::HookFailed { message } => {
                *last_state = ExecutionState::Failed;
                Self::apply_post_turn_failure(final_output, message);
                ResolvedPostTurnOutcome::Break
            }
            RecordedPostTurnOutcome::DispatchCommand(command) => {
                if live_session_lease.is_some() {
                    live_boundary_commands.push_back(command);
                    ResolvedPostTurnOutcome::Continue
                } else {
                    match self
                        .dispatch_command_with_bookkeeping(command, Some(session_bookkeeping))
                        .await
                    {
                        Ok(result) => match result.output {
                            RuntimeCommandOutput::CancelSession(output) => {
                                *last_state = output.state.clone();
                                *final_output = output.final_output.clone();
                                ResolvedPostTurnOutcome::Return(SessionHandle {
                                    session_id: output.session_id,
                                    task_id: output.task_id,
                                    final_output: output.final_output,
                                    state: output.state,
                                })
                            }
                        },
                        Err(error) => {
                            *last_state = ExecutionState::Failed;
                            Self::apply_post_turn_failure(
                                final_output,
                                format!("post-turn command dispatch failed: {error}"),
                            );
                            ResolvedPostTurnOutcome::Break
                        }
                    }
                }
            }
        };
        match resolved {
            ResolvedPostTurnOutcome::Continue if live_session_lease.is_some() => {
                if live_boundary_commands.is_empty() {
                    return ResolvedPostTurnOutcome::Continue;
                }
                self.drain_session_command_queue(
                    session_id,
                    live_session_lease.expect("checked above"),
                    live_boundary_commands,
                    last_state,
                    final_output,
                    session_bookkeeping,
                )
                .await
            }
            other => other,
        }
    }

    fn planner_observation_from_coordinator(
        observation: &CoordinatorObservation,
    ) -> PlannerObservation {
        match observation {
            CoordinatorObservation::InitialInput => PlannerObservation::InitialInput,
            CoordinatorObservation::ResumedInput {
                memory_present,
                memory_packet: _,
                active_event_count,
                prior_turns_completed,
                status_answer_count,
                resume_provenance_history,
                resume_confirmation_source_history,
                plan_control_kind_history,
                dominant_resume_confirmation_pattern,
                dominant_resume_stop_reason,
                resumed_append_state,
                ..
            } => PlannerObservation::ResumedInput {
                memory_present: *memory_present,
                active_event_count: *active_event_count,
                prior_turns_completed: *prior_turns_completed,
                status_answer_count: *status_answer_count,
                resume_provenance_history: resume_provenance_history.clone(),
                resume_confirmation_source_history: resume_confirmation_source_history.clone(),
                plan_control_kind_history: plan_control_kind_history.clone(),
                dominant_resume_confirmation_pattern: dominant_resume_confirmation_pattern.clone(),
                dominant_resume_stop_reason: dominant_resume_stop_reason.clone(),
                resumed_append_state: resumed_append_state.clone(),
            },
            CoordinatorObservation::ToolSuccess {
                originating_prompt,
                tool_name,
                result,
            } => PlannerObservation::ExternalResult(Self::replan_request_from_tool_result(
                originating_prompt,
                tool_name,
                result,
            )),
            CoordinatorObservation::ReviewRequest { observation } => {
                PlannerObservation::ReviewRequest(observation.clone())
            }
            CoordinatorObservation::CriticReviewCompleted { observation } => {
                PlannerObservation::CriticReview(observation.clone())
            }
            CoordinatorObservation::DelegationCompleted { observation } => {
                PlannerObservation::DelegationCompleted(observation.clone())
            }
            CoordinatorObservation::PermissionDenied { observation } => {
                PlannerObservation::PermissionDenied(observation.clone())
            }
            CoordinatorObservation::ToolFailure { observation } => {
                PlannerObservation::ToolFailure(observation.clone())
            }
            CoordinatorObservation::Timeout { observation } => {
                PlannerObservation::Timeout(observation.clone())
            }
            CoordinatorObservation::BrainSuccess {
                originating_prompt,
                result_kind,
                content,
            } => PlannerObservation::ExternalResult(Self::replan_request_from_brain_result(
                originating_prompt,
                result_kind,
                content,
            )),
            CoordinatorObservation::ModelFollowUp {
                originating_prompt,
                directive,
                content,
            } => PlannerObservation::ExternalResult(ExternalObservationRequest {
                kind: "model-follow-up".to_string(),
                originating_request: originating_prompt.clone(),
                tool_name: None,
                result_summary: format!(
                    "action={:?}; steps={}; summary={}",
                    directive.action,
                    directive.steps.len(),
                    content.lines().next().unwrap_or_default()
                ),
            }),
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn plan_next_turn(
        &self,
        turn: &CoordinatorTurn,
        profile: &AgentProfile,
        spawned_children: u8,
        turns_completed: u32,
        tool_calls_used: u32,
        planner_rounds_used: &mut u32,
        critic_reviews_used: u32,
    ) -> Option<CoordinatorDecision> {
        let resolved_brains = self.resolve_brains_for_profile(profile).ok();
        let control_plane_budget =
            Self::control_plane_budget_snapshot(profile, *planner_rounds_used, critic_reviews_used);
        match &turn.observation {
            CoordinatorObservation::InitialInput => {
                let planner_request = Self::planner_context_packet(
                    &turn.prompt,
                    None,
                    PlannerObservation::InitialInput,
                    None,
                    profile,
                    turns_completed,
                    tool_calls_used,
                    *planner_rounds_used,
                    critic_reviews_used,
                );
                let routed = self
                    .route_request_with_policy(
                        &planner_request,
                        None,
                        profile,
                        resolved_brains.as_ref(),
                        planner_rounds_used,
                    )
                    .await;
                let reason = if let Some(ref artifact) = routed {
                    format!(
                        "route initial request via planner; path={:?}; confidence={:.2}; reason={}",
                        artifact.decision.path,
                        artifact.decision.confidence,
                        artifact.decision.reason
                    )
                } else {
                    "dispatch initial worker turn".to_string()
                };
                let planning_trace_id = routed.as_ref().map(|_| PlanningTraceId::new());
                let queue_update_action = routed.as_ref().map(|artifact| {
                    Self::queue_update_action_for_artifact(artifact)
                        .unwrap_or(QueueUpdateAction::Replace)
                });
                Some(CoordinatorDecision {
                    next_turn: routed.as_ref().map_or_else(
                        || PlannedTurn::Worker {
                            prompt: turn.prompt.clone(),
                            source_request: turn.prompt.clone(),
                            resumed_planner_prompt: None,
                            resumed_active_event_count: None,
                            planning_trace_id: planning_trace_id.clone(),
                            task_step: None,
                            suppress_active_queue_follow_up: false,
                        },
                        |artifact| {
                            Self::worker_turn_from_artifact(
                                &planner_request,
                                turn.prompt.clone(),
                                artifact,
                                planning_trace_id.clone(),
                                None,
                                None,
                            )
                        },
                    ),
                    reason,
                    planner_request: Some(planner_request),
                    planner_artifact: routed,
                    planning_trace_id,
                    queue_update_action,
                    resume_provenance: None,
                    control_plane_budget,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                })
            }
            CoordinatorObservation::ResumedInput {
                memory_present,
                memory_packet,
                active_event_count,
                prior_turns_completed,
                status_answer_count,
                resume_provenance_history,
                resume_confirmation_source_history,
                plan_control_kind_history,
                dominant_resume_confirmation_pattern,
                dominant_resume_stop_reason,
                resumed_append_state,
                planner_prompt,
            } => {
                if Self::request_prefers_resumed_status_check(&turn.prompt, *status_answer_count) {
                    return Some(CoordinatorDecision {
                        next_turn: PlannedTurn::Worker {
                            prompt: turn.prompt.clone(),
                            source_request: turn.prompt.clone(),
                            resumed_planner_prompt: Some(planner_prompt.clone()),
                            resumed_active_event_count: Some(*active_event_count),
                            planning_trace_id: None,
                            task_step: None,
                            suppress_active_queue_follow_up: true,
                        },
                        reason: format!(
                            "dispatch resumed status-check worker turn from session context; memory_present={memory_present}, active_event_count={active_event_count}, prior_turns_completed={prior_turns_completed}"
                        ),
                        planner_request: None,
                        planner_artifact: None,
                        planning_trace_id: None,
                        queue_update_action: None,
                        resume_provenance: None,
                        control_plane_budget,
                        preplanned: false,
                        consumed_planner_round: false,
                        non_consuming_resumed: true,
                    });
                }
                let low_budget_preplanned_wrap_up =
                    memory_packet.as_ref().is_some_and(|memory_packet| {
                        control_plane_budget.remaining_planner_rounds <= 1
                            && memory_packet.active_queue_preplanned.unwrap_or(false)
                            && dominant_resume_stop_reason.is_none()
                            && Self::request_prefers_preplanned_queue_wrap_up(&turn.prompt)
                    });
                let confirmation_request = Self::request_prefers_status_answer_resume_confirmation(
                    &turn.prompt,
                    *status_answer_count,
                    resume_confirmation_source_history,
                    plan_control_kind_history,
                    dominant_resume_stop_reason.as_ref(),
                    resumed_append_state,
                );
                let has_low_budget_status_resume_history =
                    resume_confirmation_source_history.iter().any(|entry| {
                        entry.source == ResumeConfirmationSource::LowBudget && entry.count > 0
                    });
                let has_history_based_status_resume_history =
                    resume_confirmation_source_history.iter().any(|entry| {
                        entry.source == ResumeConfirmationSource::HistoryBased && entry.count > 0
                    });
                let has_low_budget_confirmation_control_history =
                    plan_control_kind_history.iter().any(|entry| {
                        matches!(
                            entry.kind,
                            PlanControlKind::ResumedLowBudgetConfirmationFollowUp
                                | PlanControlKind::ResumedResumeConfirmationFollowUp
                        ) && entry.count > 0
                    });
                let has_history_based_confirmation_control_history =
                    plan_control_kind_history.iter().any(|entry| {
                        entry.kind == PlanControlKind::ResumedHistoryConfirmationFollowUp
                            && entry.count > 0
                    });
                let effective_low_budget_status_resume_history =
                    has_low_budget_status_resume_history
                        || has_low_budget_confirmation_control_history;
                let effective_history_based_status_resume_history =
                    has_history_based_status_resume_history
                        || has_history_based_confirmation_control_history;
                let dominant_resume_confirmation_source = dominant_resume_confirmation_pattern
                    .as_ref()
                    .map(|pattern| pattern.source.clone())
                    .or_else(|| {
                        memory_packet.as_ref().and_then(|packet| {
                            packet
                                .dominant_resume_confirmation_pattern
                                .as_ref()
                                .map(|pattern| pattern.source.clone())
                        })
                    });
                let history_based_status_resume_confirmation = confirmation_request
                    && match dominant_resume_confirmation_source {
                        Some(ResumeConfirmationSource::HistoryBased) => true,
                        Some(ResumeConfirmationSource::LowBudget) => false,
                        None => effective_history_based_status_resume_history,
                    };
                let low_budget_status_resume_confirmation = control_plane_budget
                    .remaining_planner_rounds
                    <= 1
                    && confirmation_request
                    && match dominant_resume_confirmation_source {
                        Some(ResumeConfirmationSource::LowBudget) => true,
                        Some(ResumeConfirmationSource::HistoryBased) => false,
                        None => {
                            if Self::request_is_weak_status_answer_resume_confirmation(&turn.prompt)
                            {
                                effective_low_budget_status_resume_history
                                    && !history_based_status_resume_confirmation
                            } else {
                                true
                            }
                        }
                    };
                if let Some(memory_packet) = memory_packet
                    && (Self::request_prefers_resume_queue(&turn.prompt)
                        || history_based_status_resume_confirmation
                        || low_budget_preplanned_wrap_up
                        || low_budget_status_resume_confirmation)
                    && let Some((artifact, restored_trace_id)) =
                        Self::planning_artifact_from_memory(&turn.prompt, memory_packet)
                {
                    let planning_trace_id = restored_trace_id.unwrap_or_else(PlanningTraceId::new);
                    let source_request = memory_packet
                        .last_user_intent
                        .clone()
                        .or_else(|| memory_packet.session_goal.clone())
                        .unwrap_or_else(|| turn.prompt.clone());
                    let resume_provenance = if history_based_status_resume_confirmation
                        && !low_budget_status_resume_confirmation
                    {
                        Some(ResumeProvenance::HistoryBasedStatusFollowUpConfirmation)
                    } else if low_budget_status_resume_confirmation {
                        Some(ResumeProvenance::LowBudgetStatusFollowUpConfirmation)
                    } else if low_budget_preplanned_wrap_up {
                        Some(ResumeProvenance::LowBudgetPreplannedWrapUp)
                    } else {
                        Some(ResumeProvenance::ExplicitContinue)
                    };
                    return Some(CoordinatorDecision {
                        next_turn: Self::worker_turn_from_artifact(
                            &turn.prompt,
                            source_request,
                            &artifact,
                            Some(planning_trace_id.clone()),
                            Some(planner_prompt.clone()),
                            Some(*active_event_count),
                        ),
                        reason: format!(
                            "resume unfinished queue directly from session memory; active_event_count={active_event_count}, prior_turns_completed={prior_turns_completed}, history_based_status_resume_confirmation={history_based_status_resume_confirmation}, low_budget_preplanned_wrap_up={low_budget_preplanned_wrap_up}, low_budget_status_resume_confirmation={low_budget_status_resume_confirmation}"
                        ),
                        planner_request: Some(turn.prompt.clone()),
                        planner_artifact: Some(artifact),
                        planning_trace_id: Some(planning_trace_id),
                        queue_update_action: Some(QueueUpdateAction::Resume),
                        resume_provenance,
                        control_plane_budget: control_plane_budget.clone(),
                        preplanned: memory_packet.active_queue_preplanned.unwrap_or(false),
                        consumed_planner_round: false,
                        non_consuming_resumed: true,
                    });
                }
                let planner_request = Self::planner_context_packet(
                    &turn.prompt,
                    None,
                    PlannerObservation::ResumedInput {
                        memory_present: *memory_present,
                        active_event_count: *active_event_count,
                        prior_turns_completed: *prior_turns_completed,
                        status_answer_count: *status_answer_count,
                        resume_provenance_history: resume_provenance_history.clone(),
                        resume_confirmation_source_history: resume_confirmation_source_history
                            .clone(),
                        plan_control_kind_history: plan_control_kind_history.clone(),
                        dominant_resume_confirmation_pattern: dominant_resume_confirmation_pattern
                            .clone(),
                        dominant_resume_stop_reason: dominant_resume_stop_reason.clone(),
                        resumed_append_state: resumed_append_state.clone(),
                    },
                    memory_packet.clone(),
                    profile,
                    turns_completed,
                    tool_calls_used,
                    *planner_rounds_used,
                    critic_reviews_used,
                );
                let routed = self
                    .route_request_with_policy(
                        &planner_request,
                        Some(planner_prompt),
                        profile,
                        resolved_brains.as_ref(),
                        planner_rounds_used,
                    )
                    .await;
                let reason = if let Some(ref artifact) = routed {
                    format!(
                        "route resumed request via planner; path={:?}; confidence={:.2}; memory_present={memory_present}, active_event_count={active_event_count}, prior_turns_completed={prior_turns_completed}; reason={}",
                        artifact.decision.path,
                        artifact.decision.confidence,
                        artifact.decision.reason
                    )
                } else {
                    format!(
                        "dispatch resumed worker turn with rebuilt planner prompt, memory_present={memory_present}, active_event_count={active_event_count}, prior_turns_completed={prior_turns_completed}"
                    )
                };
                let planning_trace_id = routed.as_ref().map(|_| PlanningTraceId::new());
                let queue_update_action = routed.as_ref().map(|artifact| {
                    Self::queue_update_action_for_artifact(artifact)
                        .unwrap_or(QueueUpdateAction::Replace)
                });
                Some(CoordinatorDecision {
                    next_turn: routed.as_ref().map_or_else(
                        || PlannedTurn::Worker {
                            prompt: turn.prompt.clone(),
                            source_request: turn.prompt.clone(),
                            resumed_planner_prompt: Some(planner_prompt.clone()),
                            resumed_active_event_count: Some(*active_event_count),
                            planning_trace_id: planning_trace_id.clone(),
                            task_step: None,
                            suppress_active_queue_follow_up: false,
                        },
                        |artifact| {
                            Self::worker_turn_from_artifact(
                                &planner_request,
                                turn.prompt.clone(),
                                artifact,
                                planning_trace_id.clone(),
                                Some(planner_prompt.clone()),
                                Some(*active_event_count),
                            )
                        },
                    ),
                    reason,
                    planner_request: Some(planner_request),
                    planner_artifact: routed,
                    planning_trace_id,
                    queue_update_action,
                    resume_provenance: None,
                    control_plane_budget,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                })
            }
            CoordinatorObservation::ToolSuccess {
                originating_prompt,
                tool_name,
                result,
            } => {
                if tool_name == "search" {
                    let stdout = result.output.get("stdout")?.as_str()?;
                    let first_line = stdout.lines().find(|line| !line.trim().is_empty())?;
                    let path = first_line.split(':').next()?.trim();
                    if !path.is_empty() {
                        return Some(CoordinatorDecision {
                            next_turn: PlannedTurn::Worker {
                                prompt: format!("fs:read:{path}"),
                                source_request: format!("fs:read:{path}"),
                                resumed_planner_prompt: None,
                                resumed_active_event_count: None,
                                planning_trace_id: None,
                                task_step: None,
                                suppress_active_queue_follow_up: false,
                            },
                            reason: format!(
                                "inspect first search hit produced by `{originating_prompt}`"
                            ),
                            planner_request: None,
                            planner_artifact: None,
                            planning_trace_id: None,
                            queue_update_action: None,
                            resume_provenance: None,
                            control_plane_budget: control_plane_budget.clone(),
                            preplanned: false,
                            consumed_planner_round: false,
                            non_consuming_resumed: false,
                        });
                    }
                }
                let observation =
                    Self::replan_request_from_tool_result(originating_prompt, tool_name, result);
                let replan_request = Self::planner_context_packet(
                    originating_prompt,
                    Some(originating_prompt),
                    PlannerObservation::ExternalResult(observation),
                    None,
                    profile,
                    turns_completed,
                    tool_calls_used,
                    *planner_rounds_used,
                    critic_reviews_used,
                );
                let routed = self
                    .route_request_with_policy(
                        &replan_request,
                        None,
                        profile,
                        resolved_brains.as_ref(),
                        planner_rounds_used,
                    )
                    .await;
                routed.and_then(|artifact| {
                    let routed_prompt = Self::routed_prompt_from_artifact(&replan_request, &artifact);
                    if routed_prompt == *originating_prompt {
                        return None;
                    }
                    let planning_trace_id = PlanningTraceId::new();
                    let queue_update_action = Self::queue_update_action_for_artifact(&artifact)
                        .unwrap_or(QueueUpdateAction::Replace);
                    Some(CoordinatorDecision {
                        next_turn: Self::worker_turn_from_artifact(
                            &replan_request,
                            routed_prompt.clone(),
                            &artifact,
                            Some(planning_trace_id.clone()),
                            None,
                            None,
                        ),
                        reason: format!(
                            "replan after successful tool `{tool_name}`; confidence={:.2}; reason={}",
                            artifact.decision.confidence, artifact.decision.reason
                        ),
                        planner_request: Some(replan_request),
                        planner_artifact: Some(artifact),
                        planning_trace_id: Some(planning_trace_id),
                        queue_update_action: Some(queue_update_action),
                        resume_provenance: None,
                        control_plane_budget: control_plane_budget.clone(),
                        preplanned: false,
                        consumed_planner_round: true,
                        non_consuming_resumed: false,
                    })
                })
            }
            CoordinatorObservation::ReviewRequest { observation } => {
                if critic_reviews_used < profile.control_plane_policy.max_critic_reviews
                    && Self::can_spawn_child(profile, 0)
                    && Self::can_spawn_more_children(profile, spawned_children)
                {
                    return Some(CoordinatorDecision {
                        next_turn: PlannedTurn::Critic {
                            prompt: observation.originating_request.clone(),
                            task_step: Some(TaskStep {
                                id: TaskStepId::new(),
                                kind: TaskStepKind::CriticReview,
                                instruction: observation.originating_request.clone(),
                                status: TaskStepStatus::Planned,
                                delegatable: false,
                            }),
                        },
                        reason: observation.review_reason.clone(),
                        planner_request: None,
                        planner_artifact: None,
                        planning_trace_id: None,
                        queue_update_action: None,
                        resume_provenance: None,
                        control_plane_budget: control_plane_budget.clone(),
                        preplanned: false,
                        consumed_planner_round: false,
                        non_consuming_resumed: false,
                    });
                }

                let review_request = Self::planner_context_packet(
                    &observation.originating_request,
                    Some(&observation.originating_request),
                    PlannerObservation::ReviewRequest(observation.clone()),
                    None,
                    profile,
                    turns_completed,
                    tool_calls_used,
                    *planner_rounds_used,
                    critic_reviews_used,
                );
                let routed = self
                    .route_request_with_policy(
                        &review_request,
                        None,
                        profile,
                        resolved_brains.as_ref(),
                        planner_rounds_used,
                    )
                    .await;
                routed.and_then(|artifact| {
                    let routed_prompt =
                        Self::routed_prompt_from_artifact(&review_request, &artifact);
                    if routed_prompt == observation.originating_request {
                        return None;
                    }
                    let planning_trace_id = PlanningTraceId::new();
                    let queue_update_action = Self::queue_update_action_for_artifact(&artifact)
                        .unwrap_or(QueueUpdateAction::Replace);
                    Some(CoordinatorDecision {
                        next_turn: Self::worker_turn_from_artifact(
                            &review_request,
                            routed_prompt.clone(),
                            &artifact,
                            Some(planning_trace_id.clone()),
                            None,
                            None,
                        ),
                        reason: format!(
                            "replan after review observation; confidence={:.2}; reason={}",
                            artifact.decision.confidence, artifact.decision.reason
                        ),
                        planner_request: Some(review_request),
                        planner_artifact: Some(artifact),
                        planning_trace_id: Some(planning_trace_id),
                        queue_update_action: Some(queue_update_action),
                        resume_provenance: None,
                        control_plane_budget: control_plane_budget.clone(),
                        preplanned: false,
                        consumed_planner_round: true,
                        non_consuming_resumed: false,
                    })
                })
            }
            CoordinatorObservation::CriticReviewCompleted { observation } => {
                let review_request = Self::planner_context_packet(
                    &observation.originating_request,
                    Some(&observation.originating_request),
                    PlannerObservation::CriticReview(observation.clone()),
                    None,
                    profile,
                    turns_completed,
                    tool_calls_used,
                    *planner_rounds_used,
                    critic_reviews_used,
                );
                let routed = self
                    .route_request_with_policy(
                        &review_request,
                        None,
                        profile,
                        resolved_brains.as_ref(),
                        planner_rounds_used,
                    )
                    .await;
                routed.and_then(|artifact| {
                    let routed_prompt =
                        Self::routed_prompt_from_artifact(&review_request, &artifact);
                    if routed_prompt == observation.originating_request {
                        return None;
                    }
                    let planning_trace_id = PlanningTraceId::new();
                    let queue_update_action = Self::queue_update_action_for_artifact(&artifact)
                        .unwrap_or(QueueUpdateAction::Replace);
                    Some(CoordinatorDecision {
                        next_turn: Self::worker_turn_from_artifact(
                            &review_request,
                            routed_prompt.clone(),
                            &artifact,
                            Some(planning_trace_id.clone()),
                            None,
                            None,
                        ),
                        reason: format!(
                            "replan after critic review; confidence={:.2}; reason={}",
                            artifact.decision.confidence, artifact.decision.reason
                        ),
                        planner_request: Some(review_request),
                        planner_artifact: Some(artifact),
                        planning_trace_id: Some(planning_trace_id),
                        queue_update_action: Some(queue_update_action),
                        resume_provenance: None,
                        control_plane_budget: control_plane_budget.clone(),
                        preplanned: false,
                        consumed_planner_round: true,
                        non_consuming_resumed: false,
                    })
                })
            }
            CoordinatorObservation::DelegationCompleted { observation } => {
                let delegation_request = Self::planner_context_packet(
                    &observation.originating_request,
                    Some(&observation.originating_request),
                    PlannerObservation::DelegationCompleted(observation.clone()),
                    None,
                    profile,
                    turns_completed,
                    tool_calls_used,
                    *planner_rounds_used,
                    critic_reviews_used,
                );
                let routed = self
                    .route_request_with_policy(
                        &delegation_request,
                        None,
                        profile,
                        resolved_brains.as_ref(),
                        planner_rounds_used,
                    )
                    .await;
                routed.and_then(|artifact| {
                    let routed_prompt =
                        Self::routed_prompt_from_artifact(&delegation_request, &artifact);
                    if matches!(
                        observation.status,
                        DelegationStatus::Completed | DelegationStatus::Skipped
                    ) && routed_prompt == observation.originating_request
                    {
                        return None;
                    }
                    let default_queue_update_action = match observation.result_contract.kind {
                        DelegationResultKind::KnowledgeResult
                        | DelegationResultKind::ActionResult => QueueUpdateAction::Append,
                        DelegationResultKind::SummaryText | DelegationResultKind::CriticReview => {
                            QueueUpdateAction::Replace
                        }
                    };
                    let queue_update_action = Self::queue_update_action_for_artifact(&artifact)
                        .unwrap_or(default_queue_update_action);
                    let planning_trace_id = PlanningTraceId::new();
                    Some(CoordinatorDecision {
                        next_turn: Self::worker_turn_from_artifact(
                            &delegation_request,
                            observation.originating_request.clone(),
                            &artifact,
                            Some(planning_trace_id.clone()),
                            None,
                            None,
                        ),
                        reason: format!(
                            "replan after delegation {:?}; confidence={:.2}; reason={}",
                            observation.status,
                            artifact.decision.confidence,
                            artifact.decision.reason
                        ),
                        planner_request: Some(delegation_request),
                        planner_artifact: Some(artifact),
                        planning_trace_id: Some(planning_trace_id),
                        queue_update_action: Some(queue_update_action),
                        resume_provenance: None,
                        control_plane_budget: control_plane_budget.clone(),
                        preplanned: false,
                        consumed_planner_round: true,
                        non_consuming_resumed: false,
                    })
                })
            }
            CoordinatorObservation::PermissionDenied { observation } => {
                let deny_request = Self::planner_context_packet(
                    &observation.originating_request,
                    Some(&observation.originating_request),
                    PlannerObservation::PermissionDenied(observation.clone()),
                    None,
                    profile,
                    turns_completed,
                    tool_calls_used,
                    *planner_rounds_used,
                    critic_reviews_used,
                );
                let routed = self
                    .route_request_with_policy(
                        &deny_request,
                        None,
                        profile,
                        resolved_brains.as_ref(),
                        planner_rounds_used,
                    )
                    .await;
                routed.and_then(|artifact| {
                    let routed_prompt = Self::routed_prompt_from_artifact(&deny_request, &artifact);
                    if routed_prompt == observation.originating_request {
                        return None;
                    }
                    let planning_trace_id = PlanningTraceId::new();
                    let queue_update_action = Self::queue_update_action_for_artifact(&artifact)
                        .unwrap_or(QueueUpdateAction::Replace);
                    Some(CoordinatorDecision {
                        next_turn: Self::worker_turn_from_artifact(
                            &deny_request,
                            routed_prompt.clone(),
                            &artifact,
                            Some(planning_trace_id.clone()),
                            None,
                            None,
                        ),
                        reason: format!(
                            "replan after permission denial; confidence={:.2}; reason={}",
                            artifact.decision.confidence, artifact.decision.reason
                        ),
                        planner_request: Some(deny_request),
                        planner_artifact: Some(artifact),
                        planning_trace_id: Some(planning_trace_id),
                        queue_update_action: Some(queue_update_action),
                        resume_provenance: None,
                        control_plane_budget: control_plane_budget.clone(),
                        preplanned: false,
                        consumed_planner_round: true,
                        non_consuming_resumed: false,
                    })
                })
            }
            CoordinatorObservation::ToolFailure { observation } => {
                let should_spawn_critic = match profile.sub_agent_policy.critic_review_mode {
                    CriticReviewMode::Never => false,
                    CriticReviewMode::OnFailure => true,
                    CriticReviewMode::Always => true,
                };

                if should_spawn_critic {
                    if critic_reviews_used < profile.control_plane_policy.max_critic_reviews
                        && Self::can_spawn_child(profile, 0)
                        && Self::can_spawn_more_children(profile, spawned_children)
                    {
                        return Some(CoordinatorDecision {
                            next_turn: PlannedTurn::Critic {
                                prompt: observation.originating_request.clone(),
                                task_step: Some(TaskStep {
                                    id: TaskStepId::new(),
                                    kind: TaskStepKind::CriticReview,
                                    instruction: observation.originating_request.clone(),
                                    status: TaskStepStatus::Planned,
                                    delegatable: false,
                                }),
                            },
                            reason: format!("review failure `{}`", observation.error_message),
                            planner_request: None,
                            planner_artifact: None,
                            planning_trace_id: None,
                            queue_update_action: None,
                            resume_provenance: None,
                            control_plane_budget: control_plane_budget.clone(),
                            preplanned: false,
                            consumed_planner_round: false,
                            non_consuming_resumed: false,
                        });
                    }
                    return None;
                }

                let failure_request = Self::planner_context_packet(
                    &observation.originating_request,
                    Some(&observation.originating_request),
                    PlannerObservation::ToolFailure(observation.clone()),
                    None,
                    profile,
                    turns_completed,
                    tool_calls_used,
                    *planner_rounds_used,
                    critic_reviews_used,
                );
                let routed = self
                    .route_request_with_policy(
                        &failure_request,
                        None,
                        profile,
                        resolved_brains.as_ref(),
                        planner_rounds_used,
                    )
                    .await;
                routed.and_then(|artifact| {
                    let routed_prompt =
                        Self::routed_prompt_from_artifact(&failure_request, &artifact);
                    if routed_prompt == observation.originating_request {
                        return None;
                    }
                    let planning_trace_id = PlanningTraceId::new();
                    let queue_update_action = Self::queue_update_action_for_artifact(&artifact)
                        .unwrap_or(QueueUpdateAction::Replace);
                    Some(CoordinatorDecision {
                        next_turn: Self::worker_turn_from_artifact(
                            &failure_request,
                            routed_prompt.clone(),
                            &artifact,
                            Some(planning_trace_id.clone()),
                            None,
                            None,
                        ),
                        reason: format!(
                            "replan after {} failure; confidence={:.2}; reason={}",
                            observation.failure_kind,
                            artifact.decision.confidence,
                            artifact.decision.reason
                        ),
                        planner_request: Some(failure_request),
                        planner_artifact: Some(artifact),
                        planning_trace_id: Some(planning_trace_id),
                        queue_update_action: Some(queue_update_action),
                        resume_provenance: None,
                        control_plane_budget: control_plane_budget.clone(),
                        preplanned: false,
                        consumed_planner_round: true,
                        non_consuming_resumed: false,
                    })
                })
            }
            CoordinatorObservation::Timeout { observation } => {
                let should_spawn_critic = match profile.sub_agent_policy.critic_review_mode {
                    CriticReviewMode::Never => false,
                    CriticReviewMode::OnFailure => true,
                    CriticReviewMode::Always => true,
                };

                if should_spawn_critic {
                    if critic_reviews_used < profile.control_plane_policy.max_critic_reviews
                        && Self::can_spawn_child(profile, 0)
                        && Self::can_spawn_more_children(profile, spawned_children)
                    {
                        return Some(CoordinatorDecision {
                            next_turn: PlannedTurn::Critic {
                                prompt: observation.originating_request.clone(),
                                task_step: Some(TaskStep {
                                    id: TaskStepId::new(),
                                    kind: TaskStepKind::CriticReview,
                                    instruction: observation.originating_request.clone(),
                                    status: TaskStepStatus::Planned,
                                    delegatable: false,
                                }),
                            },
                            reason: format!("review timeout `{}`", observation.detail),
                            planner_request: None,
                            planner_artifact: None,
                            planning_trace_id: None,
                            queue_update_action: None,
                            resume_provenance: None,
                            control_plane_budget: control_plane_budget.clone(),
                            preplanned: false,
                            consumed_planner_round: false,
                            non_consuming_resumed: false,
                        });
                    }
                    return None;
                }

                let timeout_request = Self::planner_context_packet(
                    &observation.originating_request,
                    Some(&observation.originating_request),
                    PlannerObservation::Timeout(observation.clone()),
                    None,
                    profile,
                    turns_completed,
                    tool_calls_used,
                    *planner_rounds_used,
                    critic_reviews_used,
                );
                let routed = self
                    .route_request_with_policy(
                        &timeout_request,
                        None,
                        profile,
                        resolved_brains.as_ref(),
                        planner_rounds_used,
                    )
                    .await;
                routed.and_then(|artifact| {
                    let routed_prompt =
                        Self::routed_prompt_from_artifact(&timeout_request, &artifact);
                    if routed_prompt == observation.originating_request {
                        return None;
                    }
                    let planning_trace_id = PlanningTraceId::new();
                    let queue_update_action = Self::queue_update_action_for_artifact(&artifact)
                        .unwrap_or(QueueUpdateAction::Replace);
                    Some(CoordinatorDecision {
                        next_turn: Self::worker_turn_from_artifact(
                            &timeout_request,
                            routed_prompt.clone(),
                            &artifact,
                            Some(planning_trace_id.clone()),
                            None,
                            None,
                        ),
                        reason: format!(
                            "replan after {} timeout; confidence={:.2}; reason={}",
                            observation.timeout_kind,
                            artifact.decision.confidence,
                            artifact.decision.reason
                        ),
                        planner_request: Some(timeout_request),
                        planner_artifact: Some(artifact),
                        planning_trace_id: Some(planning_trace_id),
                        queue_update_action: Some(queue_update_action),
                        resume_provenance: None,
                        control_plane_budget: control_plane_budget.clone(),
                        preplanned: false,
                        consumed_planner_round: true,
                        non_consuming_resumed: false,
                    })
                })
            }
            CoordinatorObservation::BrainSuccess {
                originating_prompt,
                result_kind,
                content,
            } => {
                let observation = Self::replan_request_from_brain_result(
                    originating_prompt,
                    result_kind,
                    content,
                );
                let replan_request = Self::planner_context_packet(
                    originating_prompt,
                    Some(originating_prompt),
                    PlannerObservation::ExternalResult(observation),
                    None,
                    profile,
                    turns_completed,
                    tool_calls_used,
                    *planner_rounds_used,
                    critic_reviews_used,
                );
                let routed = self
                    .route_request_with_policy(
                        &replan_request,
                        None,
                        profile,
                        resolved_brains.as_ref(),
                        planner_rounds_used,
                    )
                    .await;
                routed.and_then(|artifact| {
                    let routed_prompt = Self::routed_prompt_from_artifact(&replan_request, &artifact);
                    if routed_prompt == *originating_prompt {
                        return None;
                    }
                    let planning_trace_id = PlanningTraceId::new();
                    let queue_update_action = Self::queue_update_action_for_artifact(&artifact)
                        .unwrap_or(QueueUpdateAction::Replace);
                    Some(CoordinatorDecision {
                        next_turn: Self::worker_turn_from_artifact(
                            &replan_request,
                            routed_prompt.clone(),
                            &artifact,
                            Some(planning_trace_id.clone()),
                            None,
                            None,
                        ),
                        reason: format!(
                            "replan after successful {result_kind} result; confidence={:.2}; reason={}",
                            artifact.decision.confidence, artifact.decision.reason
                        ),
                        planner_request: Some(replan_request),
                        planner_artifact: Some(artifact),
                        planning_trace_id: Some(planning_trace_id),
                        queue_update_action: Some(queue_update_action),
                        resume_provenance: None,
                        control_plane_budget: control_plane_budget.clone(),
                        preplanned: false,
                        consumed_planner_round: true,
                        non_consuming_resumed: false,
                    })
                })
            }
            CoordinatorObservation::ModelFollowUp {
                originating_prompt,
                directive,
                content,
            } => {
                let next_step = directive.steps.first().cloned()?;
                if next_step.instruction == originating_prompt.as_str() {
                    return None;
                }
                let planning_trace_id = PlanningTraceId::new();
                let decision = Self::plan_decision(
                    Self::planning_path_for_step(&next_step),
                    Some(next_step.instruction.clone()),
                    "model emitted explicit queue follow-up after external result",
                    0.84,
                    json!({
                        "kind": "model-follow-up-directive",
                        "originating_prompt": originating_prompt,
                        "content_preview": content.lines().next().unwrap_or_default(),
                        "action": format!("{:?}", directive.action),
                    }),
                );
                let artifact = PlanningArtifact {
                    goal: originating_prompt.clone(),
                    queue: TaskQueue {
                        steps: directive.steps.clone(),
                    },
                    queue_update_action: Some(directive.action.clone()),
                    decision,
                    done_condition: "queue exhausted or directive stops".to_string(),
                    replan_reason: "model follow-up directive".to_string(),
                };
                Some(CoordinatorDecision {
                    next_turn: Self::worker_turn_from_artifact(
                        originating_prompt,
                        next_step.instruction.clone(),
                        &artifact,
                        Some(planning_trace_id.clone()),
                        None,
                        None,
                    ),
                    reason: format!(
                        "model requested explicit follow-up after observation; next={}; summary={}",
                        next_step.instruction,
                        content.lines().next().unwrap_or_default()
                    ),
                    planner_request: None,
                    planner_artifact: Some(artifact),
                    planning_trace_id: Some(planning_trace_id),
                    queue_update_action: Some(directive.action.clone()),
                    resume_provenance: None,
                    control_plane_budget: control_plane_budget.clone(),
                    preplanned: false,
                    consumed_planner_round: false,
                    non_consuming_resumed: false,
                })
            }
        }
    }

    fn terminal_state(state: ExecutionState) -> ExecutionState {
        match state {
            ExecutionState::Running | ExecutionState::RunningTool => ExecutionState::Completed,
            other => other,
        }
    }

    fn shell_escape_single_quoted(input: &str) -> String {
        input.replace('\'', "'\"'\"'")
    }

    fn shell_printf_line_command(input: &str) -> String {
        let escaped = Self::shell_escape_single_quoted(input);
        format!("printf '%s\\n' '{escaped}'")
    }

    fn planner_prompt_line<'a>(planner_prompt: &'a str, prefix: &str) -> Option<&'a str> {
        planner_prompt
            .lines()
            .find_map(|line| line.strip_prefix(prefix))
            .map(str::trim)
            .filter(|value| !value.is_empty() && *value != "none")
    }

    fn resumed_status_reply_from_memory(
        active_queue: Option<&ActiveQueueState>,
        planner_prompt: &str,
        parsed_memory_packet: Option<&SessionMemoryPacket>,
    ) -> Option<String> {
        let next_step = active_queue
            .map(|queue| queue.unfinished_steps())
            .or_else(|| {
                parsed_memory_packet.and_then(|packet| {
                    packet.active_queue.as_ref().map(|queue| {
                        queue
                            .steps
                            .iter()
                            .filter(|step| {
                                matches!(
                                    step.status,
                                    TaskStepStatus::Planned | TaskStepStatus::InProgress
                                )
                            })
                            .cloned()
                            .collect::<Vec<_>>()
                    })
                })
            })
            .and_then(|steps| steps.into_iter().next())
            .map(|step| step.instruction)
            .unwrap_or_else(|| "none".to_string());
        let goal = active_queue
            .map(|queue| queue.source_request.clone())
            .or_else(|| {
                parsed_memory_packet
                    .and_then(|packet| packet.active_queue_goal.clone())
                    .or_else(|| parsed_memory_packet.and_then(|packet| packet.session_goal.clone()))
            })
            .unwrap_or_else(|| "none".to_string());
        let remaining_queue_steps = active_queue
            .map(|queue| queue.unfinished_step_count())
            .or_else(|| {
                parsed_memory_packet.and_then(|packet| {
                    packet.active_queue.as_ref().map(|queue| {
                        queue
                            .steps
                            .iter()
                            .filter(|step| {
                                matches!(
                                    step.status,
                                    TaskStepStatus::Planned | TaskStepStatus::InProgress
                                )
                            })
                            .count()
                    })
                })
            })
            .unwrap_or(0);
        let summary = Self::planner_prompt_line(planner_prompt, "summary: ")
            .unwrap_or("none")
            .to_string();
        let last_final_output = Self::planner_prompt_line(planner_prompt, "last final output: ")
            .unwrap_or("none")
            .to_string();
        let latest_tool_finding = parsed_memory_packet
            .and_then(|packet| packet.tool_findings.last())
            .map_or("none", String::as_str)
            .to_string();
        let delegation_results = parsed_memory_packet.map_or(0, |packet| {
            packet
                .delegation_history
                .iter()
                .filter(|entry| entry.status.is_some() || entry.summary.is_some())
                .count()
        });
        let latest_delegation_summary = parsed_memory_packet
            .and_then(|packet| {
                packet.delegation_history.iter().rev().find_map(|entry| {
                    entry.summary.as_deref().or_else(|| {
                        entry.status.as_ref().map(|status| match status {
                            DelegationStatus::Completed => "completed",
                            DelegationStatus::Failed => "failed",
                            DelegationStatus::Skipped => "skipped",
                        })
                    })
                })
            })
            .unwrap_or("none")
            .to_string();
        let trace_id = active_queue
            .and_then(|queue| queue.planning_trace_id.as_ref())
            .map(|trace_id| trace_id.0.clone())
            .or_else(|| {
                parsed_memory_packet
                    .and_then(|packet| packet.active_queue_trace_id.as_ref())
                    .map(|trace_id| trace_id.0.clone())
            })
            .unwrap_or_else(|| "none".to_string());
        Some(format!(
            "status-check answer from session memory\nactive_queue_goal: {}\nremaining_queue_steps: {}\nnext_step: {}\nactive_trace_id: {}\nlast_summary: {}\nlast_final_output: {}\nlatest_tool_finding: {}\ndelegation_results: {}\nlatest_delegation_summary: {}",
            goal,
            remaining_queue_steps,
            next_step,
            trace_id,
            summary,
            last_final_output,
            latest_tool_finding,
            delegation_results,
            latest_delegation_summary
        ))
    }

    fn plan_decision(
        path: PlannedExecutionPath,
        instruction: Option<String>,
        reason: impl Into<String>,
        confidence: f32,
        payload: serde_json::Value,
    ) -> PlanDecision {
        PlanDecision {
            path,
            instruction,
            reason: reason.into(),
            confidence,
            control: None,
            payload,
        }
    }

    fn queue_kind_for_path(path: &PlannedExecutionPath) -> TaskStepKind {
        match path {
            PlannedExecutionPath::Tool => TaskStepKind::Tool,
            PlannedExecutionPath::Model => TaskStepKind::Model,
            PlannedExecutionPath::Knowledge => TaskStepKind::Knowledge,
            PlannedExecutionPath::Action => TaskStepKind::Action,
        }
    }

    fn planning_path_for_step(step: &TaskStep) -> PlannedExecutionPath {
        match step.kind {
            TaskStepKind::Tool => PlannedExecutionPath::Tool,
            TaskStepKind::Model => PlannedExecutionPath::Model,
            TaskStepKind::Knowledge => PlannedExecutionPath::Knowledge,
            TaskStepKind::Action => PlannedExecutionPath::Action,
            TaskStepKind::Delegation => Self::planned_path_for_prompt(&step.instruction),
            TaskStepKind::CriticReview => PlannedExecutionPath::Model,
        }
    }

    fn planning_artifact(
        goal: impl Into<String>,
        path: PlannedExecutionPath,
        instruction: Option<String>,
        reason: impl Into<String>,
        confidence: f32,
        payload: serde_json::Value,
        replan_reason: impl Into<String>,
    ) -> PlanningArtifact {
        let decision = Self::plan_decision(
            path.clone(),
            instruction.clone(),
            reason,
            confidence,
            payload,
        );
        let step_instruction = instruction.unwrap_or_default();
        let steps = if step_instruction.is_empty() {
            Vec::new()
        } else {
            vec![TaskStep {
                id: TaskStepId::new(),
                kind: Self::queue_kind_for_path(&path),
                instruction: step_instruction,
                status: TaskStepStatus::Planned,
                delegatable: matches!(
                    path,
                    PlannedExecutionPath::Knowledge | PlannedExecutionPath::Model
                ),
            }]
        };
        PlanningArtifact {
            goal: goal.into(),
            queue: TaskQueue { steps },
            queue_update_action: Some(QueueUpdateAction::Replace),
            decision,
            done_condition: "queue exhausted or planner stops".to_string(),
            replan_reason: replan_reason.into(),
        }
    }

    fn request_prefers_resume_queue(request: &str) -> bool {
        let normalized = request.trim().to_ascii_lowercase();
        matches!(
            normalized.as_str(),
            "continue"
                | "resume"
                | "continue working"
                | "continue the task"
                | "continue previous task"
                | "continue previous work"
                | "resume task"
                | "resume work"
                | "carry on"
                | "go on"
                | "proceed"
                | "keep going"
        ) || matches!(
            request.trim(),
            "继续" | "继续执行" | "继续任务" | "接着" | "接着做" | "继续上次任务"
        )
    }

    fn request_prefers_resumed_status_check(request: &str, prior_status_answers: usize) -> bool {
        let normalized = request.trim().to_ascii_lowercase();
        let direct_status_request = matches!(
            normalized.as_str(),
            "what next"
                | "what's next"
                | "what should we do next"
                | "current state"
                | "summarize the current state"
                | "where are we"
                | "status"
                | "status update"
                | "what's left"
                | "what is left"
        ) || matches!(
            request.trim(),
            "现在到哪了" | "当前状态" | "还剩什么" | "接下来做什么" | "现在什么情况"
        );
        if direct_status_request {
            return true;
        }
        if prior_status_answers == 0 {
            return false;
        }
        matches!(
            normalized.as_str(),
            "then what" | "what now" | "now what" | "next?" | "and then" | "anything else"
        ) || matches!(
            request.trim(),
            "然后呢" | "接着呢" | "还有呢" | "下一步呢" | "然后"
        )
    }

    fn parsed_memory_packet_from_planner_prompt(
        planner_prompt: &str,
    ) -> Option<SessionMemoryPacket> {
        Self::planner_prompt_line(planner_prompt, "memory_packet: ")
            .and_then(|payload| serde_json::from_str::<SessionMemoryPacket>(payload).ok())
    }

    fn request_prefers_preplanned_queue_wrap_up(request: &str) -> bool {
        let normalized = request.trim().to_ascii_lowercase();
        matches!(
            normalized.as_str(),
            "finish it"
                | "wrap up"
                | "wrap it up"
                | "finish the task"
                | "finish this"
                | "complete it"
                | "finalize it"
                | "close it out"
        ) || matches!(
            request.trim(),
            "收尾" | "收个尾" | "做完它" | "完成它" | "把它做完" | "把这个收掉"
        )
    }

    fn request_prefers_status_answer_resume_confirmation(
        request: &str,
        prior_status_answers: usize,
        resume_confirmation_source_history: &[ResumeConfirmationSourceHistoryEntry],
        plan_control_kind_history: &[PlanControlKindHistoryEntry],
        dominant_resume_stop_reason: Option<&ResumeStopReason>,
        resumed_append_state: &ResumedAppendState,
    ) -> bool {
        if prior_status_answers == 0 {
            return false;
        }
        let normalized = request.trim().to_ascii_lowercase();
        if matches!(
            normalized.as_str(),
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
        ) {
            return !matches!(
                dominant_resume_stop_reason,
                Some(ResumeStopReason::RepeatedContinuationPreservingConfirmation)
            ) && (matches!(
                dominant_resume_stop_reason,
                Some(ResumeStopReason::HistoryBasedConfirmation)
            ) || *resumed_append_state != ResumedAppendState::Multiple);
        }
        let prior_status_resume_confirmations = resume_confirmation_source_history
            .iter()
            .any(|entry| entry.count > 0)
            || plan_control_kind_history.iter().any(|entry| {
                matches!(
                    entry.kind,
                    PlanControlKind::ResumedLowBudgetConfirmationFollowUp
                        | PlanControlKind::ResumedResumeConfirmationFollowUp
                        | PlanControlKind::ResumedHistoryConfirmationFollowUp
                ) && entry.count > 0
            });
        if !prior_status_resume_confirmations {
            return false;
        }
        if !Self::request_is_weak_status_answer_resume_confirmation(request) {
            return false;
        }
        Self::weak_status_resume_shortcut_policy(dominant_resume_stop_reason, resumed_append_state)
            == WeakStatusResumeShortcutPolicy::DirectResume
    }

    fn request_is_weak_status_answer_resume_confirmation(request: &str) -> bool {
        let normalized = request.trim().to_ascii_lowercase();
        matches!(
            normalized.as_str(),
            "ok" | "okay" | "sounds good" | "alright" | "fine" | "sure"
        ) || matches!(request.trim(), "好" | "好的" | "行" | "可以" | "那好")
    }

    fn weak_status_resume_shortcut_policy(
        dominant_resume_stop_reason: Option<&ResumeStopReason>,
        resumed_append_state: &ResumedAppendState,
    ) -> WeakStatusResumeShortcutPolicy {
        if matches!(
            dominant_resume_stop_reason,
            Some(
                ResumeStopReason::HistoryBasedConfirmation
                    | ResumeStopReason::RepeatedContinuationPreservingConfirmation
            )
        ) || *resumed_append_state == ResumedAppendState::Multiple
        {
            WeakStatusResumeShortcutPolicy::PlannerFallback
        } else {
            WeakStatusResumeShortcutPolicy::DirectResume
        }
    }

    fn planning_artifact_from_memory(
        request: &str,
        memory_packet: &SessionMemoryPacket,
    ) -> Option<(PlanningArtifact, Option<PlanningTraceId>)> {
        let queue = memory_packet.active_queue.as_ref()?;
        let mut resumed_steps: Vec<TaskStep> = queue
            .steps
            .iter()
            .filter(|step| {
                matches!(
                    step.status,
                    TaskStepStatus::Planned | TaskStepStatus::InProgress
                )
            })
            .cloned()
            .collect();
        if resumed_steps.is_empty() {
            return None;
        }
        for step in &mut resumed_steps {
            if matches!(step.status, TaskStepStatus::InProgress) {
                step.status = TaskStepStatus::Planned;
            }
        }
        let first_step = resumed_steps.first()?.clone();
        Some((
            PlanningArtifact {
                goal: memory_packet
                    .active_queue_goal
                    .clone()
                    .or_else(|| memory_packet.session_goal.clone())
                    .unwrap_or_else(|| request.to_string()),
                queue: TaskQueue {
                    steps: resumed_steps,
                },
                queue_update_action: Some(QueueUpdateAction::Resume),
                decision: Self::plan_decision(
                    Self::planning_path_for_step(&first_step),
                    Some(first_step.instruction.clone()),
                    "resume unfinished queue from session memory",
                    0.91,
                    json!({
                        "kind": "resume-active-queue",
                        "request": request,
                        "last_queue_update_action": memory_packet.last_queue_update_action,
                        "active_queue_resume_provenance": memory_packet.active_queue_resume_provenance,
                        "active_queue_resume_confirmation_source": memory_packet.active_queue_resume_confirmation_source,
                        "active_queue_trace_id": memory_packet.active_queue_trace_id,
                        "active_queue_preplanned": memory_packet.active_queue_preplanned,
                    }),
                ),
                done_condition: memory_packet
                    .active_queue_done_condition
                    .clone()
                    .unwrap_or_else(|| "queue exhausted".to_string()),
                replan_reason: "resume active queue from session memory".to_string(),
            },
            memory_packet.active_queue_trace_id.clone(),
        ))
    }

    fn routed_prompt_from_artifact(request: &str, artifact: &PlanningArtifact) -> String {
        let decision = &artifact.decision;
        if let Some(instruction) = decision.instruction.clone() {
            return instruction;
        }
        if let Some(packet) = Self::planner_context_packet_from_request(request) {
            if matches!(decision.path, PlannedExecutionPath::Model)
                && !matches!(
                    packet.observation,
                    PlannerObservation::InitialInput | PlannerObservation::ResumedInput { .. }
                )
            {
                return request.to_string();
            }
            return packet.request;
        }
        request.to_string()
    }

    fn first_planned_step(artifact: &PlanningArtifact) -> Option<TaskStep> {
        artifact
            .queue
            .steps
            .iter()
            .find(|step| matches!(step.status, TaskStepStatus::Planned))
            .cloned()
    }

    fn worker_turn_from_artifact(
        request: &str,
        source_request: String,
        artifact: &PlanningArtifact,
        planning_trace_id: Option<PlanningTraceId>,
        resumed_planner_prompt: Option<String>,
        resumed_active_event_count: Option<usize>,
    ) -> PlannedTurn {
        let task_step = Self::first_planned_step(artifact);
        let prompt = task_step
            .as_ref()
            .map(|step| step.instruction.clone())
            .unwrap_or_else(|| Self::routed_prompt_from_artifact(request, artifact));
        PlannedTurn::Worker {
            prompt,
            source_request,
            resumed_planner_prompt,
            resumed_active_event_count,
            planning_trace_id,
            task_step,
            suppress_active_queue_follow_up: false,
        }
    }

    fn apply_queue_update(
        active_queue: &mut Option<ActiveQueueState>,
        action: QueueUpdateAction,
        queue: TaskQueue,
        source_request: String,
        planning_trace_id: Option<PlanningTraceId>,
        resumed_planner_prompt: Option<String>,
        resumed_active_event_count: Option<usize>,
    ) {
        let next_state = match action {
            QueueUpdateAction::Stop => None,
            QueueUpdateAction::Resume | QueueUpdateAction::Replace => ActiveQueueState::from_queue(
                source_request,
                planning_trace_id,
                queue,
                resumed_planner_prompt,
                resumed_active_event_count,
            ),
            QueueUpdateAction::Append => {
                let mut merged_steps = active_queue
                    .as_ref()
                    .map(ActiveQueueState::unfinished_steps)
                    .unwrap_or_default();
                merged_steps.extend(queue.steps);
                ActiveQueueState::from_queue(
                    source_request,
                    planning_trace_id,
                    TaskQueue {
                        steps: merged_steps,
                    },
                    resumed_planner_prompt,
                    resumed_active_event_count,
                )
            }
        };
        *active_queue = next_state;
    }

    fn next_worker_turn_from_active_queue(
        active_queue: &mut Option<ActiveQueueState>,
    ) -> Option<PlannedTurn> {
        let next_turn = active_queue
            .as_mut()
            .and_then(ActiveQueueState::next_worker_turn);
        if active_queue
            .as_ref()
            .is_some_and(ActiveQueueState::is_exhausted)
        {
            *active_queue = None;
        }
        next_turn
    }

    fn mark_active_queue_step_status(
        active_queue: &mut Option<ActiveQueueState>,
        task_step_id: Option<&TaskStepId>,
        status: TaskStepStatus,
    ) {
        let Some(task_step_id) = task_step_id else {
            return;
        };
        if let Some(queue) = active_queue.as_mut() {
            queue.mark_step_status(task_step_id, status);
            if queue.is_exhausted() {
                *active_queue = None;
            }
        }
    }

    fn queue_follow_up_turn(active_queue: &mut Option<ActiveQueueState>) -> Option<PlannedTurn> {
        Self::next_worker_turn_from_active_queue(active_queue)
    }

    fn session_memory_packet(events: &[ExecutionEvent], final_output: &str) -> SessionMemoryPacket {
        let mut completed_steps = Vec::new();
        let mut tool_findings = Vec::new();
        let mut critic_findings = Vec::new();
        let mut last_user_intent = None;
        let mut session_goal = None;
        let mut current_queue_steps = Vec::new();
        let mut current_queue_goal = None;
        let mut current_queue_done_condition = None;
        let mut last_queue_update_action = None;
        let mut current_queue_resume_provenance = None;
        let mut current_queue_resume_confirmation_source = None;
        let mut last_planner_resume_confirmation_source = None;
        let mut current_queue_trace_id = None;
        let mut current_queue_preplanned = None;
        let mut status_answer_count = 0usize;
        let mut resumed_append_count = 0usize;
        let mut resume_provenance_counts: HashMap<ResumeProvenance, usize> = HashMap::new();
        let mut resume_confirmation_source_counts: HashMap<ResumeConfirmationSource, usize> =
            HashMap::new();
        let mut resume_stop_reason_counts: HashMap<ResumeStopReason, usize> = HashMap::new();
        let mut plan_control_kind_counts: HashMap<PlanControlKind, usize> = HashMap::new();
        let mut delegation_history: HashMap<TaskStepId, DelegationMemoryEntry> = HashMap::new();

        for event in events {
            match event {
                ExecutionEvent::SessionStarted { input, .. } => {
                    last_user_intent = Some(input.clone());
                    session_goal = Some(input.clone());
                }
                ExecutionEvent::PlannerDecisionRecorded {
                    decision,
                    planning_artifact,
                    ..
                } => {
                    if session_goal.is_none() {
                        session_goal = Some(planning_artifact.goal.clone());
                    }
                    if let Some(control) = &decision.control {
                        *plan_control_kind_counts
                            .entry(control.kind.clone())
                            .or_insert(0) += 1;
                        if let Some(reason) = control.resume_stop_reason.clone() {
                            *resume_stop_reason_counts.entry(reason).or_insert(0) += 1;
                        }
                        last_planner_resume_confirmation_source =
                            Self::resume_confirmation_source_from_plan_control(control);
                        if let Some(source) = &last_planner_resume_confirmation_source {
                            *resume_confirmation_source_counts
                                .entry(source.clone())
                                .or_insert(0) += 1;
                        }
                    }
                }
                ExecutionEvent::TaskQueueRecorded {
                    trace_id,
                    preplanned,
                    queue_update_action,
                    resume_provenance,
                    plan_control_kind,
                    resume_stop_reason,
                    queue,
                    goal,
                    done_condition,
                    ..
                } => {
                    current_queue_trace_id = trace_id.clone();
                    current_queue_preplanned = Some(*preplanned);
                    last_queue_update_action = Some(queue_update_action.clone());
                    current_queue_resume_provenance = resume_provenance.clone();
                    current_queue_resume_confirmation_source = resume_provenance
                        .as_ref()
                        .and_then(Self::resume_confirmation_source_from_provenance)
                        .or_else(|| {
                            if *queue_update_action == QueueUpdateAction::Resume {
                                last_planner_resume_confirmation_source.clone()
                            } else {
                                None
                            }
                        });
                    if *queue_update_action == QueueUpdateAction::Resume
                        && let Some(provenance) = resume_provenance.clone()
                    {
                        *resume_provenance_counts.entry(provenance).or_insert(0) += 1;
                        if let Some(source) = resume_provenance
                            .as_ref()
                            .and_then(Self::resume_confirmation_source_from_provenance)
                        {
                            *resume_confirmation_source_counts.entry(source).or_insert(0) += 1;
                        }
                    }
                    if *queue_update_action == QueueUpdateAction::Append
                        && matches!(
                            plan_control_kind,
                            Some(
                                PlanControlKind::ResumedResumeConfirmationFollowUp
                                    | PlanControlKind::ResumedLowBudgetConfirmationFollowUp
                                    | PlanControlKind::ResumedHistoryConfirmationFollowUp
                            )
                        )
                    {
                        resumed_append_count += 1;
                    }
                    if *queue_update_action == QueueUpdateAction::Stop
                        && let Some(reason) = resume_stop_reason.clone()
                    {
                        *resume_stop_reason_counts.entry(reason).or_insert(0) += 1;
                    }
                    current_queue_goal = Some(goal.clone());
                    current_queue_done_condition = Some(done_condition.clone());
                    match queue_update_action {
                        QueueUpdateAction::Resume | QueueUpdateAction::Replace => {
                            current_queue_steps = queue.steps.clone();
                        }
                        QueueUpdateAction::Append => {
                            current_queue_steps.retain(|step| {
                                !matches!(
                                    step.status,
                                    TaskStepStatus::Completed
                                        | TaskStepStatus::Failed
                                        | TaskStepStatus::Skipped
                                )
                            });
                            current_queue_steps.extend(queue.steps.clone());
                        }
                        QueueUpdateAction::Stop => {
                            current_queue_steps.clear();
                        }
                    }
                }
                ExecutionEvent::TaskStepStarted { task_step_id, .. } => {
                    if let Some(step) = current_queue_steps
                        .iter_mut()
                        .find(|step| step.id == *task_step_id)
                    {
                        step.status = TaskStepStatus::InProgress;
                    }
                }
                ExecutionEvent::TaskStepCompleted {
                    task_step_id,
                    summary,
                    ..
                } => {
                    if let Some(step) = current_queue_steps
                        .iter_mut()
                        .find(|step| step.id == *task_step_id)
                    {
                        step.status = TaskStepStatus::Completed;
                    }
                    completed_steps.push(summary.clone());
                }
                ExecutionEvent::TaskStepFailed {
                    task_step_id,
                    reason,
                    ..
                } => {
                    if let Some(step) = current_queue_steps
                        .iter_mut()
                        .find(|step| step.id == *task_step_id)
                    {
                        step.status = TaskStepStatus::Failed;
                    }
                    critic_findings.push(reason.clone());
                }
                ExecutionEvent::ToolCallCompleted { result, .. } => {
                    if let Some(stdout) =
                        result.output.get("stdout").and_then(|value| value.as_str())
                    {
                        let preview = stdout.lines().next().unwrap_or_default().trim();
                        if !preview.is_empty() {
                            tool_findings.push(preview.to_string());
                        }
                    }
                }
                ExecutionEvent::MessageMerged { content, .. }
                    if content.starts_with("critic review:") =>
                {
                    critic_findings.push(content.clone());
                }
                ExecutionEvent::StatusAnswerRecorded { .. } => {
                    status_answer_count += 1;
                }
                ExecutionEvent::DelegationRequested {
                    task_step_id,
                    request,
                    ..
                } => {
                    delegation_history.insert(
                        task_step_id.clone(),
                        DelegationMemoryEntry {
                            task_step_id: task_step_id.clone(),
                            goal: request.goal.clone(),
                            expected_output: request.expected_output.clone(),
                            result_contract: request.result_contract.clone(),
                            status: None,
                            summary: None,
                        },
                    );
                }
                ExecutionEvent::DelegationCompleted {
                    task_step_id,
                    result,
                    ..
                } => {
                    let entry = delegation_history
                        .entry(task_step_id.clone())
                        .or_insert_with(|| DelegationMemoryEntry {
                            task_step_id: task_step_id.clone(),
                            goal: "delegated step".to_string(),
                            expected_output: "delegated step result".to_string(),
                            result_contract: DelegationResultContract {
                                kind: DelegationResultKind::SummaryText,
                                format: "text/plain".to_string(),
                            },
                            status: None,
                            summary: None,
                        });
                    entry.status = Some(result.status.clone());
                    entry.summary = Some(result.summary.clone());
                }
                _ => {}
            }
        }

        let open_steps = current_queue_steps
            .iter()
            .filter(|step| {
                matches!(
                    step.status,
                    TaskStepStatus::Planned | TaskStepStatus::InProgress
                )
            })
            .map(|step| step.instruction.clone())
            .collect();

        let dominant_resume_confirmation_pattern = Self::dominant_resume_confirmation_pattern(
            &resume_confirmation_source_counts,
            &plan_control_kind_counts,
            current_queue_resume_confirmation_source
                .clone()
                .or_else(|| last_planner_resume_confirmation_source.clone()),
        );
        let dominant_resume_stop_reason =
            Self::dominant_resume_stop_reason(&resume_stop_reason_counts);
        let resumed_append_state = Self::resumed_append_state(resumed_append_count);

        SessionMemoryPacket {
            session_goal,
            completed_steps,
            open_steps,
            important_outputs: if final_output.is_empty() {
                Vec::new()
            } else {
                vec![final_output.lines().next().unwrap_or_default().to_string()]
            },
            tool_findings,
            critic_findings,
            pending_questions: Vec::new(),
            last_user_intent,
            active_queue: if current_queue_steps.is_empty() {
                None
            } else {
                Some(TaskQueue {
                    steps: current_queue_steps,
                })
            },
            active_queue_goal: current_queue_goal,
            active_queue_done_condition: current_queue_done_condition,
            last_queue_update_action,
            active_queue_resume_provenance: current_queue_resume_provenance,
            active_queue_resume_confirmation_source: current_queue_resume_confirmation_source,
            active_queue_trace_id: current_queue_trace_id,
            active_queue_preplanned: current_queue_preplanned,
            status_answer_count,
            resume_provenance_history: Self::resume_provenance_history_entries(
                &resume_provenance_counts,
            ),
            resume_confirmation_source_history: Self::resume_confirmation_source_history_entries(
                &resume_confirmation_source_counts,
            ),
            plan_control_kind_history: Self::plan_control_kind_history_entries(
                &plan_control_kind_counts,
            ),
            dominant_resume_confirmation_pattern,
            dominant_resume_stop_reason,
            resumed_append_state,
            delegation_history: delegation_history.into_values().collect(),
        }
    }

    fn dominant_resume_stop_reason(
        counts: &HashMap<ResumeStopReason, usize>,
    ) -> Option<ResumeStopReason> {
        counts
            .iter()
            .max_by(|(left_reason, left_count), (right_reason, right_count)| {
                left_count
                    .cmp(right_count)
                    .then_with(|| format!("{:?}", left_reason).cmp(&format!("{:?}", right_reason)))
            })
            .map(|(reason, _)| reason.clone())
    }

    fn resumed_append_state(count: usize) -> ResumedAppendState {
        match count {
            0 => ResumedAppendState::None,
            1 => ResumedAppendState::Single,
            _ => ResumedAppendState::Multiple,
        }
    }

    fn resume_provenance_history_entries(
        counts: &HashMap<ResumeProvenance, usize>,
    ) -> Vec<ResumeProvenanceHistoryEntry> {
        let mut entries: Vec<_> = counts
            .iter()
            .map(|(provenance, count)| ResumeProvenanceHistoryEntry {
                provenance: provenance.clone(),
                count: *count,
            })
            .collect();
        entries.sort_by(|left, right| {
            format!("{:?}", left.provenance).cmp(&format!("{:?}", right.provenance))
        });
        entries
    }

    fn resume_confirmation_source_from_provenance(
        provenance: &ResumeProvenance,
    ) -> Option<ResumeConfirmationSource> {
        match provenance {
            ResumeProvenance::LowBudgetStatusFollowUpConfirmation => {
                Some(ResumeConfirmationSource::LowBudget)
            }
            ResumeProvenance::HistoryBasedStatusFollowUpConfirmation => {
                Some(ResumeConfirmationSource::HistoryBased)
            }
            _ => None,
        }
    }

    fn resume_confirmation_source_from_plan_control(
        control: &PlanControlMetadata,
    ) -> Option<ResumeConfirmationSource> {
        control.confirmation_source.clone().or(match control.kind {
            PlanControlKind::ResumedHistoryConfirmationFollowUp => {
                Some(ResumeConfirmationSource::HistoryBased)
            }
            PlanControlKind::ResumedLowBudgetConfirmationFollowUp
            | PlanControlKind::ResumedResumeConfirmationFollowUp => {
                Some(ResumeConfirmationSource::LowBudget)
            }
            _ => None,
        })
    }

    fn resume_confirmation_source_history_entries(
        counts: &HashMap<ResumeConfirmationSource, usize>,
    ) -> Vec<ResumeConfirmationSourceHistoryEntry> {
        let mut entries: Vec<_> = counts
            .iter()
            .map(|(source, count)| ResumeConfirmationSourceHistoryEntry {
                source: source.clone(),
                count: *count,
            })
            .collect();
        entries.sort_by(|left, right| {
            format!("{:?}", left.source).cmp(&format!("{:?}", right.source))
        });
        entries
    }

    fn dominant_resume_confirmation_pattern(
        source_counts: &HashMap<ResumeConfirmationSource, usize>,
        control_kind_counts: &HashMap<PlanControlKind, usize>,
        preferred_source: Option<ResumeConfirmationSource>,
    ) -> Option<ResumeConfirmationPattern> {
        let dominant_source = preferred_source.or_else(|| {
            source_counts
                .iter()
                .max_by(|(left_source, left_count), (right_source, right_count)| {
                    left_count.cmp(right_count).then_with(|| {
                        format!("{:?}", left_source).cmp(&format!("{:?}", right_source))
                    })
                })
                .map(|(source, _)| source.clone())
        })?;
        let dominant_control_kind = control_kind_counts
            .iter()
            .filter(|(kind, count)| {
                **count > 0
                    && Self::resume_confirmation_source_for_control_kind(kind)
                        .is_some_and(|source| source == dominant_source)
            })
            .max_by(|(left_kind, left_count), (right_kind, right_count)| {
                left_count
                    .cmp(right_count)
                    .then_with(|| format!("{:?}", left_kind).cmp(&format!("{:?}", right_kind)))
            })
            .map(|(kind, _)| kind.clone())
            .unwrap_or_else(|| match dominant_source {
                ResumeConfirmationSource::HistoryBased => {
                    PlanControlKind::ResumedHistoryConfirmationFollowUp
                }
                ResumeConfirmationSource::LowBudget => {
                    PlanControlKind::ResumedLowBudgetConfirmationFollowUp
                }
            });
        Some(ResumeConfirmationPattern {
            source: dominant_source,
            control_kind: dominant_control_kind,
        })
    }

    fn plan_control_kind_history_entries(
        counts: &HashMap<PlanControlKind, usize>,
    ) -> Vec<xagents_core::PlanControlKindHistoryEntry> {
        let mut entries: Vec<_> = counts
            .iter()
            .map(|(kind, count)| xagents_core::PlanControlKindHistoryEntry {
                kind: kind.clone(),
                count: *count,
            })
            .collect();
        entries.sort_by(|left, right| format!("{:?}", left.kind).cmp(&format!("{:?}", right.kind)));
        entries
    }

    fn resume_confirmation_source_for_control_kind(
        kind: &PlanControlKind,
    ) -> Option<ResumeConfirmationSource> {
        match kind {
            PlanControlKind::ResumedHistoryConfirmationFollowUp => {
                Some(ResumeConfirmationSource::HistoryBased)
            }
            PlanControlKind::ResumedLowBudgetConfirmationFollowUp
            | PlanControlKind::ResumedResumeConfirmationFollowUp => {
                Some(ResumeConfirmationSource::LowBudget)
            }
            _ => None,
        }
    }

    fn critic_delegation_request(
        task_step_id: Option<&TaskStepId>,
        prompt: &str,
        profile: &AgentProfile,
    ) -> Option<DelegationRequest> {
        Some(DelegationRequest {
            parent_step_id: task_step_id?.clone(),
            goal: format!("review result for `{prompt}`"),
            expected_output: "critic review summary".to_string(),
            result_contract: DelegationResultContract {
                kind: DelegationResultKind::CriticReview,
                format: "text/plain".to_string(),
            },
            allowed_tools: profile.tool_allowlist.clone(),
            budget: profile.budget.clone(),
            timeout_secs: profile.timeout_secs,
        })
    }

    fn critic_delegation_result(summary: String) -> DelegationResult {
        DelegationResult {
            status: DelegationStatus::Completed,
            summary: summary.clone(),
            produced_output: Some(summary.clone()),
            result_payload: Some(DelegationResultPayload {
                kind: DelegationResultKind::CriticReview,
                content: Value::String(summary),
            }),
            merge_directive: None,
            critic_notes: Vec::new(),
        }
    }

    fn delegation_result_contract_for_step(task_step: &TaskStep) -> DelegationResultContract {
        match task_step.kind {
            TaskStepKind::Knowledge => DelegationResultContract {
                kind: DelegationResultKind::KnowledgeResult,
                format: "text/plain".to_string(),
            },
            TaskStepKind::Action => DelegationResultContract {
                kind: DelegationResultKind::ActionResult,
                format: "application/json".to_string(),
            },
            TaskStepKind::Delegation => match Self::planned_path_for_prompt(&task_step.instruction)
            {
                PlannedExecutionPath::Knowledge => DelegationResultContract {
                    kind: DelegationResultKind::KnowledgeResult,
                    format: "text/plain".to_string(),
                },
                PlannedExecutionPath::Action => DelegationResultContract {
                    kind: DelegationResultKind::ActionResult,
                    format: "application/json".to_string(),
                },
                PlannedExecutionPath::Tool | PlannedExecutionPath::Model => {
                    DelegationResultContract {
                        kind: DelegationResultKind::SummaryText,
                        format: "text/plain".to_string(),
                    }
                }
            },
            TaskStepKind::Tool | TaskStepKind::Model | TaskStepKind::CriticReview => {
                DelegationResultContract {
                    kind: DelegationResultKind::SummaryText,
                    format: "text/plain".to_string(),
                }
            }
        }
    }

    fn worker_delegation_request(
        task_step: &TaskStep,
        profile: &AgentProfile,
    ) -> DelegationRequest {
        DelegationRequest {
            parent_step_id: task_step.id.clone(),
            goal: format!("execute delegated step `{}`", task_step.instruction),
            expected_output: "delegated step result".to_string(),
            result_contract: Self::delegation_result_contract_for_step(task_step),
            allowed_tools: profile.tool_allowlist.clone(),
            budget: profile.budget.clone(),
            timeout_secs: profile.timeout_secs,
        }
    }

    fn worker_delegation_result(
        status: DelegationStatus,
        summary: String,
        produced_output: Option<String>,
        result_contract: &DelegationResultContract,
        delegation_payload: Option<Value>,
        merge_directive: Option<DelegationMergeDirective>,
    ) -> DelegationResult {
        let payload_content = delegation_payload.unwrap_or_else(|| {
            let payload_source = produced_output
                .as_deref()
                .filter(|output| !output.trim().is_empty())
                .unwrap_or(summary.as_str());
            Self::delegation_result_payload_content(result_contract, payload_source)
        });
        DelegationResult {
            status,
            summary: summary.clone(),
            produced_output,
            result_payload: Some(DelegationResultPayload {
                kind: result_contract.kind.clone(),
                content: payload_content,
            }),
            merge_directive,
            critic_notes: Vec::new(),
        }
    }

    fn delegation_result_payload_content(
        result_contract: &DelegationResultContract,
        payload_source: &str,
    ) -> Value {
        match result_contract.kind {
            DelegationResultKind::KnowledgeResult | DelegationResultKind::ActionResult => {
                serde_json::from_str(payload_source)
                    .unwrap_or_else(|_| Value::String(payload_source.to_string()))
            }
            DelegationResultKind::SummaryText | DelegationResultKind::CriticReview => {
                Value::String(payload_source.to_string())
            }
        }
    }

    fn queue_update_action_from_decision_payload(payload: &Value) -> Option<QueueUpdateAction> {
        match payload.get("queue_update_action").and_then(Value::as_str) {
            Some("Append") => Some(QueueUpdateAction::Append),
            Some("Resume") => Some(QueueUpdateAction::Resume),
            Some("Replace") => Some(QueueUpdateAction::Replace),
            Some("Stop") => Some(QueueUpdateAction::Stop),
            _ => None,
        }
    }

    fn queue_update_action_for_artifact(artifact: &PlanningArtifact) -> Option<QueueUpdateAction> {
        artifact
            .queue_update_action
            .clone()
            .or_else(|| Self::queue_update_action_from_decision_payload(&artifact.decision.payload))
    }

    fn summarize_result_output(result: &ToolResult) -> String {
        result
            .output
            .get("stdout")
            .and_then(|value| value.as_str())
            .or_else(|| {
                result
                    .output
                    .get("content")
                    .and_then(|value| value.as_str())
            })
            .or_else(|| result.output.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| result.output.to_string())
    }

    fn replan_request_from_tool_result(
        originating_prompt: &str,
        tool_name: &str,
        result: &ToolResult,
    ) -> ExternalObservationRequest {
        let output = Self::summarize_result_output(result);
        ExternalObservationRequest {
            kind: "tool".to_string(),
            originating_request: originating_prompt.to_string(),
            tool_name: Some(tool_name.to_string()),
            result_summary: output,
        }
    }

    fn replan_request_from_brain_result(
        originating_prompt: &str,
        result_kind: &str,
        content: &str,
    ) -> ExternalObservationRequest {
        ExternalObservationRequest {
            kind: result_kind.to_string(),
            originating_request: originating_prompt.to_string(),
            tool_name: None,
            result_summary: content.trim().to_string(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn planner_context_packet(
        request: &str,
        originating_request: Option<&str>,
        observation: PlannerObservation,
        memory_packet: Option<SessionMemoryPacket>,
        profile: &AgentProfile,
        turns_completed: u32,
        tool_calls_used: u32,
        planner_rounds_used: u32,
        critic_reviews_used: u32,
    ) -> String {
        let status_answer_count = memory_packet
            .as_ref()
            .map_or(0, |packet| packet.status_answer_count);
        let resume_provenance_history = memory_packet
            .as_ref()
            .map_or_else(Vec::new, |packet| packet.resume_provenance_history.clone());
        let resume_confirmation_source_history =
            memory_packet.as_ref().map_or_else(Vec::new, |packet| {
                packet.resume_confirmation_source_history.clone()
            });
        let plan_control_kind_history = memory_packet
            .as_ref()
            .map_or_else(Vec::new, |packet| packet.plan_control_kind_history.clone());
        let dominant_resume_confirmation_pattern = memory_packet
            .as_ref()
            .and_then(|packet| packet.dominant_resume_confirmation_pattern.clone());
        let dominant_resume_stop_reason = memory_packet
            .as_ref()
            .and_then(|packet| packet.dominant_resume_stop_reason.clone());
        let resumed_append_state = memory_packet
            .as_ref()
            .map_or(ResumedAppendState::None, |packet| {
                packet.resumed_append_state.clone()
            });
        serde_json::to_string(&PlannerContextPacket {
            request: request.to_string(),
            originating_request: originating_request.map(ToString::to_string),
            observation,
            memory_packet,
            status_answer_count,
            resume_provenance_history,
            resume_confirmation_source_history,
            plan_control_kind_history,
            dominant_resume_confirmation_pattern,
            dominant_resume_stop_reason,
            resumed_append_state,
            remaining_steps: profile.budget.max_steps.saturating_sub(turns_completed),
            remaining_tool_calls: profile
                .budget
                .max_tool_calls
                .saturating_sub(tool_calls_used),
            timeout_secs: profile.timeout_secs,
            critic_review_mode: profile.sub_agent_policy.critic_review_mode.clone(),
            control_plane_budget: Self::control_plane_budget_snapshot(
                profile,
                planner_rounds_used,
                critic_reviews_used,
            ),
        })
        .expect("planner context packet should serialize")
    }

    fn planner_context_packet_from_request(request: &str) -> Option<PlannerContextPacket> {
        serde_json::from_str::<PlannerContextPacket>(request).ok()
    }

    fn control_plane_budget_snapshot(
        profile: &AgentProfile,
        planner_rounds_used: u32,
        critic_reviews_used: u32,
    ) -> ControlPlaneBudgetSnapshot {
        ControlPlaneBudgetSnapshot {
            remaining_planner_rounds: profile
                .control_plane_policy
                .max_planner_rounds
                .saturating_sub(planner_rounds_used),
            remaining_critic_reviews: profile
                .control_plane_policy
                .max_critic_reviews
                .saturating_sub(critic_reviews_used),
            planner_timeout_secs: profile.control_plane_policy.planner_timeout_secs,
            critic_timeout_secs: profile.control_plane_policy.critic_timeout_secs,
        }
    }

    fn planner_exhausted_recovery_class_for_observation(
        observation: &CoordinatorObservation,
        decision: Option<&CoordinatorDecision>,
        control_plane_budget: &ControlPlaneBudgetSnapshot,
    ) -> Option<RecoveryClass> {
        if decision.is_some() || control_plane_budget.remaining_planner_rounds > 0 {
            return None;
        }
        match observation {
            CoordinatorObservation::ReviewRequest { .. }
            | CoordinatorObservation::CriticReviewCompleted { .. }
            | CoordinatorObservation::DelegationCompleted { .. }
            | CoordinatorObservation::PermissionDenied { .. }
            | CoordinatorObservation::ToolFailure { .. }
            | CoordinatorObservation::Timeout { .. } => Some(RecoveryClass::PlannerExhausted),
            CoordinatorObservation::InitialInput
            | CoordinatorObservation::ResumedInput { .. }
            | CoordinatorObservation::ToolSuccess { .. }
            | CoordinatorObservation::BrainSuccess { .. }
            | CoordinatorObservation::ModelFollowUp { .. } => None,
        }
    }

    fn tool_failure_observation(
        originating_request: &str,
        failure_kind: &str,
        recovery_class: RecoveryClass,
        tool_name: Option<&str>,
        error_kind: Option<&ToolErrorKind>,
        error_message: &str,
    ) -> ToolFailureObservation {
        ToolFailureObservation {
            originating_request: originating_request.to_string(),
            failure_kind: failure_kind.to_string(),
            recovery_class: Some(recovery_class),
            tool_name: tool_name.map(ToString::to_string),
            error_kind: error_kind.cloned(),
            error_message: error_message.to_string(),
        }
    }

    fn review_observation(originating_request: &str, review_reason: &str) -> ReviewObservation {
        ReviewObservation {
            originating_request: originating_request.to_string(),
            review_reason: review_reason.to_string(),
        }
    }

    fn critic_review_observation(
        originating_request: &str,
        critique: &str,
    ) -> CriticReviewObservation {
        CriticReviewObservation {
            originating_request: originating_request.to_string(),
            critique: critique.to_string(),
        }
    }

    fn delegation_observation(
        originating_request: &str,
        request: &DelegationRequest,
        result: &DelegationResult,
    ) -> DelegationObservation {
        DelegationObservation {
            originating_request: originating_request.to_string(),
            task_step_id: request.parent_step_id.clone(),
            goal: request.goal.clone(),
            expected_output: request.expected_output.clone(),
            result_contract: request.result_contract.clone(),
            status: result.status.clone(),
            summary: result.summary.clone(),
            produced_output: result.produced_output.clone(),
            result_payload: result.result_payload.clone(),
            merge_directive: result.merge_directive.clone(),
        }
    }

    fn permission_denied_observation(
        originating_request: &str,
        tool_name: &str,
        denial_reason: &str,
    ) -> PermissionDeniedObservation {
        PermissionDeniedObservation {
            originating_request: originating_request.to_string(),
            tool_name: tool_name.to_string(),
            denial_reason: denial_reason.to_string(),
        }
    }

    fn timeout_observation(
        originating_request: &str,
        timeout_kind: &str,
        recovery_class: RecoveryClass,
        detail: &str,
    ) -> TimeoutObservation {
        TimeoutObservation {
            originating_request: originating_request.to_string(),
            timeout_kind: timeout_kind.to_string(),
            recovery_class: Some(recovery_class),
            detail: detail.to_string(),
        }
    }

    fn replan_original_request(replan_request: &str) -> Option<String> {
        if let Some(packet) = Self::planner_context_packet_from_request(replan_request) {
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
        if let Ok(observation) = serde_json::from_str::<ExternalObservationRequest>(replan_request)
        {
            let original = observation.originating_request.trim();
            if !original.is_empty() {
                return Some(original.to_string());
            }
        }
        if let Ok(observation) = serde_json::from_str::<ToolFailureObservation>(replan_request) {
            let original = observation.originating_request.trim();
            if !original.is_empty() {
                return Some(original.to_string());
            }
        }
        if let Ok(observation) = serde_json::from_str::<ReviewObservation>(replan_request) {
            let original = observation.originating_request.trim();
            if !original.is_empty() {
                return Some(original.to_string());
            }
        }
        if let Ok(observation) = serde_json::from_str::<DelegationObservation>(replan_request) {
            let original = observation.originating_request.trim();
            if !original.is_empty() {
                return Some(original.to_string());
            }
        }
        if let Ok(observation) = serde_json::from_str::<PermissionDeniedObservation>(replan_request)
        {
            let original = observation.originating_request.trim();
            if !original.is_empty() {
                return Some(original.to_string());
            }
        }
        if let Ok(observation) = serde_json::from_str::<TimeoutObservation>(replan_request) {
            let original = observation.originating_request.trim();
            if !original.is_empty() {
                return Some(original.to_string());
            }
        }
        if let Ok(observation) = serde_json::from_str::<CriticReviewObservation>(replan_request) {
            let original = observation.originating_request.trim();
            if !original.is_empty() {
                return Some(original.to_string());
            }
        }
        replan_request
            .lines()
            .find_map(|line| line.strip_prefix("original request:"))
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string)
    }

    fn is_external_result_follow_up(request: &str) -> bool {
        if request.trim().starts_with("continue after ") {
            return true;
        }
        if let Some(packet) = Self::planner_context_packet_from_request(request) {
            return !matches!(
                packet.observation,
                PlannerObservation::InitialInput | PlannerObservation::ResumedInput { .. }
            );
        }
        serde_json::from_str::<ExternalObservationRequest>(request).is_ok()
            || serde_json::from_str::<ToolFailureObservation>(request).is_ok()
            || serde_json::from_str::<ReviewObservation>(request).is_ok()
            || serde_json::from_str::<PermissionDeniedObservation>(request).is_ok()
            || serde_json::from_str::<TimeoutObservation>(request).is_ok()
            || serde_json::from_str::<CriticReviewObservation>(request).is_ok()
    }

    fn parse_model_follow_up_directive(content: &str) -> Option<ModelFollowUpDirective> {
        serde_json::from_str::<ModelFollowUpDirective>(content)
            .ok()
            .or_else(|| {
                content
                    .lines()
                    .find_map(|line| {
                        line.trim()
                            .strip_prefix("next:")
                            .or_else(|| line.trim().strip_prefix("continue with:"))
                            .map(str::trim)
                    })
                    .filter(|value| !value.is_empty())
                    .map(|next_instruction| ModelFollowUpDirective {
                        action: QueueUpdateAction::Replace,
                        steps: vec![TaskStep {
                            id: TaskStepId::new(),
                            kind: Self::queue_kind_for_path(&Self::planned_path_for_prompt(
                                next_instruction,
                            )),
                            instruction: next_instruction.to_string(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        }],
                        summary: content
                            .lines()
                            .find(|line| {
                                let trimmed = line.trim();
                                !trimmed.is_empty()
                                    && !trimmed.starts_with("next:")
                                    && !trimmed.starts_with("continue with:")
                            })
                            .map(|line| line.trim().to_string()),
                    })
            })
    }

    fn planned_path_for_prompt(prompt: &str) -> PlannedExecutionPath {
        if prompt.starts_with("knowledge:") {
            PlannedExecutionPath::Knowledge
        } else if prompt.starts_with("action:") {
            PlannedExecutionPath::Action
        } else if prompt.contains(':') {
            PlannedExecutionPath::Tool
        } else {
            PlannedExecutionPath::Model
        }
    }

    fn parse_tool_call(&self, input: &str, worker_id: AgentId) -> Option<ToolCall> {
        if let Some(rest) = input.strip_prefix("search:") {
            let mut parts = rest.splitn(2, ':');
            let pattern = parts.next().unwrap_or_default();
            let path = parts.next().unwrap_or_default();
            Some(ToolCall {
                id: ToolCallId::new(),
                tool_name: "search".to_string(),
                arguments: json!({ "pattern": pattern, "path": path }),
                requested_by: worker_id,
            })
        } else if let Some(path) = input.strip_prefix("fs:read:") {
            Some(ToolCall {
                id: ToolCallId::new(),
                tool_name: "filesystem".to_string(),
                arguments: json!({ "action": "read", "path": path }),
                requested_by: worker_id,
            })
        } else if let Some(path) = input.strip_prefix("fs:list:") {
            Some(ToolCall {
                id: ToolCallId::new(),
                tool_name: "filesystem".to_string(),
                arguments: json!({ "action": "list", "path": path }),
                requested_by: worker_id,
            })
        } else {
            input.strip_prefix("shell:").map(|command| ToolCall {
                id: ToolCallId::new(),
                tool_name: "shell".to_string(),
                arguments: json!({ "command": command }),
                requested_by: worker_id,
            })
        }
    }

    fn parse_action_payload(raw: &str) -> serde_json::Value {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            json!({})
        } else {
            serde_json::from_str(trimmed).unwrap_or_else(|_| json!(trimmed))
        }
    }

    fn fallback_placeholder_tool_call(
        &self,
        input: &str,
        worker_id: AgentId,
        resumed_planner_prompt: Option<&str>,
        resumed_active_event_count: Option<usize>,
    ) -> ToolCall {
        let command = if let Some(planner_prompt) = resumed_planner_prompt {
            let active_events = resumed_active_event_count.unwrap_or(0);
            let content = format!(
                "planner prompt: {planner_prompt}\nactive events: {active_events}\nrequest: {input}"
            );
            Self::shell_printf_line_command(&content)
        } else {
            "printf 'runtime placeholder task executed\\n'".to_string()
        };
        ToolCall {
            id: ToolCallId::new(),
            tool_name: "shell".to_string(),
            arguments: json!({ "command": command }),
            requested_by: worker_id,
        }
    }

    fn worker_messages(
        worker_prompt: &str,
        resumed_planner_prompt: Option<&str>,
        resumed_active_event_count: Option<usize>,
    ) -> Vec<Message> {
        let mut messages = Vec::new();
        if let Some(planner_prompt) = resumed_planner_prompt {
            let active_events = resumed_active_event_count.unwrap_or(0);
            messages.push(Message {
                role: MessageRole::System,
                content: format!(
                    "resumed planner prompt\nactive events: {active_events}\n{planner_prompt}"
                ),
            });
        }
        messages.push(Message {
            role: MessageRole::User,
            content: worker_prompt.to_string(),
        });
        messages
    }

    fn resolve_brains_for_profile(&self, profile: &AgentProfile) -> Result<BrainProviders> {
        self.brain_registry.resolve_for_profile(profile)
    }

    fn resolve_worker_execution(
        &self,
        profile: &AgentProfile,
        worker_prompt: &str,
        worker_id: AgentId,
        resumed_planner_prompt: Option<&str>,
        resumed_active_event_count: Option<usize>,
        brains: Option<&BrainProviders>,
    ) -> Result<WorkerExecution> {
        if let Some(tool_call) = self.parse_tool_call(worker_prompt, worker_id.clone()) {
            return Ok(WorkerExecution::Tool(tool_call));
        }

        if let Some(query) = worker_prompt.strip_prefix("knowledge:") {
            let query = query.trim();
            if query.is_empty() {
                return Err(anyhow!("knowledge prompt requires a non-empty query"));
            }
            if brains.is_some_and(|providers| !providers.knowledge.is_empty()) {
                return Ok(WorkerExecution::Knowledge {
                    query: query.to_string(),
                });
            }
            return Err(anyhow!(
                "profile `{}` does not provide a knowledge binding",
                profile.name
            ));
        }

        if let Some(rest) = worker_prompt.strip_prefix("action:") {
            let mut parts = rest.splitn(2, ':');
            let name = parts.next().unwrap_or_default().trim();
            if name.is_empty() {
                return Err(anyhow!("action prompt requires a non-empty action name"));
            }
            if brains.is_some_and(|providers| !providers.action.is_empty()) {
                return Ok(WorkerExecution::Action {
                    name: name.to_string(),
                    payload: Self::parse_action_payload(parts.next().unwrap_or_default()),
                });
            }
            return Err(anyhow!(
                "profile `{}` does not provide an action binding",
                profile.name
            ));
        }

        if brains
            .and_then(|providers| providers.model.as_ref())
            .is_some()
        {
            return Ok(WorkerExecution::Model);
        }

        Ok(WorkerExecution::PlaceholderTool(
            self.fallback_placeholder_tool_call(
                worker_prompt,
                worker_id,
                resumed_planner_prompt,
                resumed_active_event_count,
            ),
        ))
    }

    async fn execute_brain_call(
        &self,
        execution: &WorkerExecution,
        profile: &AgentProfile,
        brains: &BrainProviders,
        worker_prompt: &str,
        resumed_planner_prompt: Option<&str>,
        resumed_active_event_count: Option<usize>,
    ) -> Result<BrainCallOutput> {
        match execution {
            WorkerExecution::Model => {
                let messages = Self::worker_messages(
                    worker_prompt,
                    resumed_planner_prompt,
                    resumed_active_event_count,
                );
                let model_provider = brains.model.as_ref().ok_or_else(|| {
                    anyhow!(
                        "profile `{}` does not provide a model binding",
                        profile.name
                    )
                })?;
                let response = model_provider.complete(&messages, profile).await?;
                Ok(Self::brain_call_output_from_model_response(response))
            }
            WorkerExecution::Knowledge { query } => {
                let provider = brains.knowledge.first().ok_or_else(|| {
                    anyhow!(
                        "profile `{}` does not provide a knowledge binding",
                        profile.name
                    )
                })?;
                let response = provider.retrieve(query, profile).await?;
                Ok(Self::brain_call_output_from_knowledge_response(response)?)
            }
            WorkerExecution::Action { name, payload } => {
                let provider = brains.action.first().ok_or_else(|| {
                    anyhow!(
                        "profile `{}` does not provide an action binding",
                        profile.name
                    )
                })?;
                let response = provider.invoke(name, payload.clone(), profile).await?;
                Ok(Self::brain_call_output_from_action_response(response)?)
            }
            WorkerExecution::Tool(_) | WorkerExecution::PlaceholderTool(_) => Err(anyhow!(
                "brain execution requested for non-brain worker path"
            )),
        }
    }

    fn brain_call_output_from_knowledge_response(
        response: KnowledgeResponse,
    ) -> Result<BrainCallOutput> {
        Ok(BrainCallOutput {
            display_output: Self::display_output_from_value(&response.content)?,
            delegation_payload: Some(response.content),
            merge_directive: response.merge_directive,
            model_follow_up_directive: None,
        })
    }

    fn brain_call_output_from_action_response(response: ActionResponse) -> Result<BrainCallOutput> {
        Ok(BrainCallOutput {
            display_output: Self::display_output_from_value(&response.content)?,
            delegation_payload: Some(response.content),
            merge_directive: response.merge_directive,
            model_follow_up_directive: None,
        })
    }

    fn brain_call_output_from_model_response(response: ModelResponse) -> BrainCallOutput {
        BrainCallOutput {
            display_output: response.content,
            delegation_payload: None,
            merge_directive: None,
            model_follow_up_directive: response.follow_up_directive,
        }
    }

    fn display_output_from_value(value: &Value) -> Result<String> {
        Ok(match value {
            Value::String(content) => content.clone(),
            other => serde_json::to_string_pretty(other)?,
        })
    }

    fn critic_messages(prompt: &str) -> Vec<Message> {
        vec![
            Message {
                role: MessageRole::System,
                content: "critic review mode: review the request, identify the main risk or failure mode, and return a concise critique".to_string(),
            },
            Message {
                role: MessageRole::User,
                content: prompt.to_string(),
            },
        ]
    }

    async fn execute_critic_review(
        &self,
        profile: &AgentProfile,
        brains: &BrainProviders,
        prompt: &str,
    ) -> Result<String> {
        let model_provider = brains.critic_model.as_ref().ok_or_else(|| {
            anyhow!(
                "profile `{}` does not provide a critic-capable model binding",
                profile.name
            )
        })?;
        if let Some(critique) = model_provider.critique(prompt, profile).await? {
            return Ok(critique);
        }
        let response = model_provider
            .complete(&Self::critic_messages(prompt), profile)
            .await?;
        Ok(match response.kind {
            ModelResponseKind::CriticReview { critique } => critique,
            _ => response.content,
        })
    }

    async fn route_request_with_policy(
        &self,
        planner_request: &str,
        planner_prompt: Option<&str>,
        profile: &AgentProfile,
        resolved_brains: Option<&BrainProviders>,
        planner_rounds_used: &mut u32,
    ) -> Option<PlanningArtifact> {
        if *planner_rounds_used >= profile.control_plane_policy.max_planner_rounds {
            return None;
        }
        let routed = timeout(
            Duration::from_secs(profile.control_plane_policy.planner_timeout_secs),
            self.planner_router.route_request(
                planner_request,
                planner_prompt,
                profile,
                resolved_brains,
            ),
        )
        .await
        .ok()
        .flatten();
        if routed.is_some() {
            *planner_rounds_used += 1;
        }
        routed
    }

    #[allow(clippy::too_many_arguments)]
    async fn preplan_coordinator_turn(
        &self,
        coordinator: CoordinatorTurn,
        profile: &AgentProfile,
        spawned_children: u8,
        turns_completed: u32,
        tool_calls_used: u32,
        planner_rounds_used: &mut u32,
        critic_reviews_used: u32,
    ) -> Option<PlannedTurn> {
        let decision = self
            .plan_next_turn(
                &coordinator,
                profile,
                spawned_children,
                turns_completed,
                tool_calls_used,
                planner_rounds_used,
                critic_reviews_used,
            )
            .await?;
        Some(PlannedTurn::PreparedCoordinator {
            coordinator,
            decision: Box::new(decision),
        })
    }

    #[allow(clippy::too_many_arguments)]
    async fn persist_coordinator_decision(
        &self,
        session_id: &SessionId,
        events: &mut Vec<ExecutionEvent>,
        turn_queue: &mut VecDeque<PlannedTurn>,
        active_queue: &mut Option<ActiveQueueState>,
        spawned_children: &mut u8,
        turn_index: u32,
        coordinator_prompt: &str,
        decision: CoordinatorDecision,
        spawned_by: AgentId,
        preplanned: bool,
    ) -> Result<()> {
        let mut next_turn = decision.next_turn;
        if let Some(planning_artifact) = decision.planner_artifact.clone()
            && let PlannedTurn::Worker {
                source_request,
                resumed_planner_prompt,
                resumed_active_event_count,
                ..
            } = &next_turn
        {
            Self::apply_queue_update(
                active_queue,
                decision
                    .queue_update_action
                    .clone()
                    .unwrap_or(QueueUpdateAction::Replace),
                planning_artifact.queue.clone(),
                source_request.clone(),
                decision.planning_trace_id.clone(),
                resumed_planner_prompt.clone(),
                *resumed_active_event_count,
            );
            if let Some(queue_turn) = Self::next_worker_turn_from_active_queue(active_queue) {
                next_turn = queue_turn;
            }
        }
        let (next_actor, next_prompt) = match &next_turn {
            PlannedTurn::Coordinator(next) => (AgentRole::Coordinator, next.prompt.clone()),
            PlannedTurn::PreparedCoordinator { coordinator, .. } => {
                (AgentRole::Coordinator, coordinator.prompt.clone())
            }
            PlannedTurn::Worker { prompt, .. } => (AgentRole::Worker, prompt.clone()),
            PlannedTurn::Critic { prompt, .. } => (AgentRole::Critic, prompt.clone()),
        };
        if matches!(next_turn, PlannedTurn::Critic { .. }) {
            let critic_id = AgentId::new();
            self.persist_event(
                session_id,
                events,
                ExecutionEvent::AgentSpawned {
                    agent_id: critic_id,
                    role: AgentRole::Critic,
                    depth: 1,
                    spawned_by: Some(spawned_by),
                },
            )
            .await?;
            *spawned_children += 1;
        }
        if let Some(planning_artifact) = decision.planner_artifact.clone() {
            self.persist_event(
                session_id,
                events,
                ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: decision
                        .planning_trace_id
                        .clone()
                        .expect("planner decision should have a trace id"),
                    turn_index,
                    preplanned,
                    consumed_planner_round: decision.consumed_planner_round,
                    non_consuming_resumed: decision.non_consuming_resumed,
                    request: decision
                        .planner_request
                        .clone()
                        .unwrap_or_else(|| coordinator_prompt.to_string()),
                    planning_artifact: planning_artifact.clone(),
                    decision: planning_artifact.decision.clone(),
                    control_plane_budget: decision.control_plane_budget.clone(),
                },
            )
            .await?;
            self.persist_event(
                session_id,
                events,
                ExecutionEvent::TaskQueueRecorded {
                    trace_id: decision.planning_trace_id.clone(),
                    turn_index,
                    preplanned,
                    queue_update_action: decision
                        .queue_update_action
                        .clone()
                        .unwrap_or(QueueUpdateAction::Replace),
                    resume_provenance: decision.resume_provenance.clone(),
                    resume_confirmation_source: planning_artifact
                        .decision
                        .control
                        .as_ref()
                        .and_then(|control| control.confirmation_source.clone()),
                    plan_control_kind: planning_artifact
                        .decision
                        .control
                        .as_ref()
                        .map(|control| control.kind.clone()),
                    resume_stop_reason: planning_artifact
                        .decision
                        .control
                        .as_ref()
                        .and_then(|control| control.resume_stop_reason.clone()),
                    queue: planning_artifact.queue.clone(),
                    goal: planning_artifact.goal.clone(),
                    done_condition: planning_artifact.done_condition.clone(),
                    replan_reason: planning_artifact.replan_reason.clone(),
                },
            )
            .await?;
        }
        self.persist_event(
            session_id,
            events,
            ExecutionEvent::CoordinatorPlanned {
                trace_id: decision.planning_trace_id.clone(),
                task_step_id: match &next_turn {
                    PlannedTurn::Worker { task_step, .. } => {
                        task_step.as_ref().map(|step| step.id.clone())
                    }
                    PlannedTurn::Critic { task_step, .. } => {
                        task_step.as_ref().map(|step| step.id.clone())
                    }
                    PlannedTurn::Coordinator(_) | PlannedTurn::PreparedCoordinator { .. } => None,
                },
                turn_index,
                preplanned,
                non_consuming_resumed: decision.non_consuming_resumed,
                next_actor,
                instruction: next_prompt,
                reason: decision.reason,
            },
        )
        .await?;
        turn_queue.push_back(next_turn);
        Ok(())
    }

    fn count_prior_planner_rounds(events: &[ExecutionEvent]) -> u32 {
        events
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    ExecutionEvent::PlannerDecisionRecorded {
                        consumed_planner_round: true,
                        ..
                    }
                )
            })
            .count() as u32
    }

    fn count_prior_critic_reviews(events: &[ExecutionEvent]) -> u32 {
        events
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    ExecutionEvent::TurnStarted {
                        actor: AgentRole::Critic,
                        ..
                    }
                )
            })
            .count() as u32
    }

    #[instrument(skip(self, profile))]
    pub async fn start_task(&self, input: String, profile: AgentProfile) -> Result<SessionHandle> {
        let session_id = self.allocate_session_id();
        self.start_task_with_session_id(session_id, input, profile)
            .await
    }

    #[must_use]
    pub fn allocate_session_id(&self) -> SessionId {
        SessionId::new()
    }

    async fn ensure_session_id_available_for_start(&self, session_id: &SessionId) -> Result<()> {
        if self
            .live_sessions
            .lock()
            .expect("live session registry")
            .contains_key(session_id)
        {
            bail!(
                "cannot start session `{}` while it is already live",
                session_id.0
            );
        }
        let record = self.session_store.resume(session_id).await?;
        if !record.events.is_empty()
            || record.latest_snapshot.is_some()
            || record.latest_compaction.is_some()
        {
            bail!(
                "cannot start session `{}` because it already exists",
                session_id.0
            );
        }
        Ok(())
    }

    async fn reserve_live_session_for_start(
        &self,
        session_id: &SessionId,
    ) -> Result<ReservedLiveSession> {
        self.ensure_session_id_available_for_start(session_id)
            .await?;
        let task_id = TaskId::new();
        let lease = self.register_live_session(session_id, &task_id);
        Ok(ReservedLiveSession { task_id, lease })
    }

    #[instrument(skip(self, profile))]
    pub async fn start_task_with_session_id(
        &self,
        session_id: SessionId,
        input: String,
        profile: AgentProfile,
    ) -> Result<SessionHandle> {
        self.validate_execution_profile(&profile)?;
        let reserved_live = self.reserve_live_session_for_start(&session_id).await?;
        self.run_session(
            session_id,
            reserved_live.task_id,
            input,
            profile,
            Vec::new(),
            None,
            0,
            None,
            Some(reserved_live.lease),
        )
        .await
    }

    #[instrument(skip(self, profile))]
    pub async fn start_task_live(
        self: &Arc<Self>,
        input: String,
        profile: AgentProfile,
    ) -> Result<StartedLiveSession> {
        let session_id = self.allocate_session_id();
        self.start_task_live_with_session_id(session_id, input, profile)
            .await
    }

    #[instrument(skip(self, profile))]
    pub async fn start_task_live_with_session_id(
        self: &Arc<Self>,
        session_id: SessionId,
        input: String,
        profile: AgentProfile,
    ) -> Result<StartedLiveSession> {
        self.validate_execution_profile(&profile)?;
        let reserved_live = self.reserve_live_session_for_start(&session_id).await?;
        let live = LiveSessionHandle {
            session_id: session_id.clone(),
            task_id: reserved_live.task_id.clone(),
            generation: reserved_live.lease.generation,
        };
        let runtime = Arc::clone(self);
        let completion = tokio::spawn(async move {
            runtime
                .run_session(
                    session_id,
                    reserved_live.task_id,
                    input,
                    profile,
                    Vec::new(),
                    None,
                    0,
                    None,
                    Some(reserved_live.lease),
                )
                .await
        });
        Ok(StartedLiveSession { live, completion })
    }

    #[instrument(skip(self, profile))]
    pub async fn continue_session(
        &self,
        session_id: SessionId,
        input: String,
        profile: AgentProfile,
    ) -> Result<SessionHandle> {
        self.validate_execution_profile(&profile)?;
        let record = self.session_store.resume(&session_id).await?;
        if record
            .latest_snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.state == ExecutionState::Cancelled)
        {
            bail!("cannot continue cancelled session");
        }
        let context = record.resumed_context();
        let task_id = record
            .latest_snapshot
            .as_ref()
            .map_or_else(TaskId::new, |snapshot| snapshot.task_id.clone());
        self.run_session(
            session_id,
            task_id,
            input,
            profile,
            record.events,
            Some(context.clone()),
            context.turns_completed,
            record
                .latest_compaction
                .as_ref()
                .map(|compaction| compaction.seq),
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_session(
        &self,
        session_id: SessionId,
        task_id: TaskId,
        input: String,
        profile: AgentProfile,
        mut events: Vec<ExecutionEvent>,
        resumed_context: Option<ResumedContext>,
        initial_turns_completed: u32,
        initial_last_compaction_seq: Option<u64>,
        reserved_live_session_lease: Option<LiveSessionLease>,
    ) -> Result<SessionHandle> {
        let coordinator_id = AgentId::new();
        let worker_id = AgentId::new();
        let mut spawned_children = 0_u8;
        let mut tool_calls_used = 0_u32;
        let mut turns_completed = initial_turns_completed;
        let mut last_compacted_turns_completed = resumed_context
            .as_ref()
            .and_then(|context| context.summary.as_ref().map(|_| context.turns_completed));
        let mut last_compaction_seq = initial_last_compaction_seq;
        let initial_observation = if let Some(context) = &resumed_context {
            self.persist_event(
                &session_id,
                &mut events,
                ExecutionEvent::SessionResumed {
                    session_id: session_id.clone(),
                },
            )
            .await?;
            self.persist_event(
                &session_id,
                &mut events,
                ExecutionEvent::ContextWindowRestored {
                    active_events_from_seq: context.active_window_start_seq,
                    active_event_count: context.active_events.len() as u32,
                    summary_present: context.summary.is_some(),
                    turns_completed: context.turns_completed,
                },
            )
            .await?;
            CoordinatorObservation::ResumedInput {
                memory_present: context.memory_packet.is_some() || context.summary.is_some(),
                memory_packet: context.memory_packet.clone(),
                active_event_count: context.active_events.len(),
                prior_turns_completed: context.turns_completed,
                status_answer_count: context
                    .memory_packet
                    .as_ref()
                    .map_or(0, |packet| packet.status_answer_count),
                resume_provenance_history: context
                    .memory_packet
                    .as_ref()
                    .map_or_else(Vec::new, |packet| packet.resume_provenance_history.clone()),
                resume_confirmation_source_history: context
                    .memory_packet
                    .as_ref()
                    .map_or_else(Vec::new, |packet| {
                        packet.resume_confirmation_source_history.clone()
                    }),
                plan_control_kind_history: context
                    .memory_packet
                    .as_ref()
                    .map_or_else(Vec::new, |packet| packet.plan_control_kind_history.clone()),
                dominant_resume_confirmation_pattern: context
                    .memory_packet
                    .as_ref()
                    .and_then(|packet| packet.dominant_resume_confirmation_pattern.clone()),
                dominant_resume_stop_reason: context
                    .memory_packet
                    .as_ref()
                    .and_then(|packet| packet.dominant_resume_stop_reason.clone()),
                resumed_append_state: context
                    .memory_packet
                    .as_ref()
                    .map_or(ResumedAppendState::None, |packet| {
                        packet.resumed_append_state.clone()
                    }),
                planner_prompt: context.planner_prompt_for(&input),
            }
        } else {
            self.persist_event(
                &session_id,
                &mut events,
                ExecutionEvent::SessionStarted {
                    session_id: session_id.clone(),
                    task_id: task_id.clone(),
                    input: input.clone(),
                },
            )
            .await?;
            CoordinatorObservation::InitialInput
        };
        let mut turn_queue = VecDeque::from([PlannedTurn::Coordinator(CoordinatorTurn {
            prompt: input.clone(),
            observation: initial_observation,
        })]);
        let mut active_queue: Option<ActiveQueueState> = None;
        let live_session_lease = reserved_live_session_lease
            .unwrap_or_else(|| self.register_live_session(&session_id, &task_id));

        self.persist_event(
            &session_id,
            &mut events,
            ExecutionEvent::AgentSpawned {
                agent_id: coordinator_id.clone(),
                role: AgentRole::Coordinator,
                depth: 0,
                spawned_by: None,
            },
        )
        .await?;

        if matches!(
            profile.sub_agent_policy.worker_spawn_strategy,
            WorkerSpawnStrategy::Never
        ) {
            if let Some(handle) =
                self.live_session_cancelled_handle(&session_id, live_session_lease)
            {
                self.unregister_live_session(&session_id, live_session_lease);
                return Ok(handle);
            }
            let state = self
                .persist_event(
                    &session_id,
                    &mut events,
                    ExecutionEvent::ToolCallDenied {
                        trace_id: None,
                        task_step_id: None,
                        call_id: ToolCallId::new(),
                        reason: "worker spawning disabled by profile".to_string(),
                    },
                )
                .await?;
            let final_output = "worker spawning disabled by profile".to_string();
            self.mark_live_session_terminalizing(&session_id, live_session_lease);
            self.finalize_session(
                &session_id,
                &task_id,
                &mut events,
                Self::terminal_state(state.clone()),
                final_output.clone(),
                turns_completed,
                &mut last_compacted_turns_completed,
                &mut last_compaction_seq,
            )
            .await?;
            self.unregister_live_session(&session_id, live_session_lease);
            return Ok(SessionHandle {
                session_id,
                task_id,
                final_output,
                state: Self::terminal_state(state),
            });
        }

        if !Self::can_spawn_child(&profile, 0)
            || !Self::can_spawn_more_children(&profile, spawned_children)
        {
            if let Some(handle) =
                self.live_session_cancelled_handle(&session_id, live_session_lease)
            {
                self.unregister_live_session(&session_id, live_session_lease);
                return Ok(handle);
            }
            let state = self
                .persist_event(
                    &session_id,
                    &mut events,
                    ExecutionEvent::ToolCallDenied {
                        trace_id: None,
                        task_step_id: None,
                        call_id: ToolCallId::new(),
                        reason: if !Self::can_spawn_child(&profile, 0) {
                            "worker spawn depth exceeded".to_string()
                        } else {
                            "worker spawn budget exceeded".to_string()
                        },
                    },
                )
                .await?;
            let final_output = if !Self::can_spawn_child(&profile, 0) {
                "spawn denied by max depth".to_string()
            } else {
                "spawn denied by child budget".to_string()
            };
            self.mark_live_session_terminalizing(&session_id, live_session_lease);
            self.finalize_session(
                &session_id,
                &task_id,
                &mut events,
                Self::terminal_state(state.clone()),
                final_output.clone(),
                turns_completed,
                &mut last_compacted_turns_completed,
                &mut last_compaction_seq,
            )
            .await?;
            self.unregister_live_session(&session_id, live_session_lease);
            return Ok(SessionHandle {
                session_id,
                task_id,
                final_output,
                state: Self::terminal_state(state),
            });
        }

        self.persist_event(
            &session_id,
            &mut events,
            ExecutionEvent::AgentSpawned {
                agent_id: worker_id.clone(),
                role: AgentRole::Worker,
                depth: 1,
                spawned_by: Some(coordinator_id.clone()),
            },
        )
        .await?;
        spawned_children += 1;

        if profile.budget.max_tool_calls == 0 {
            if let Some(handle) =
                self.live_session_cancelled_handle(&session_id, live_session_lease)
            {
                self.unregister_live_session(&session_id, live_session_lease);
                return Ok(handle);
            }
            let state = self
                .persist_event(
                    &session_id,
                    &mut events,
                    ExecutionEvent::BudgetExhausted {
                        remaining: 0,
                        recovery_class: Some(RecoveryClass::BudgetExhausted),
                    },
                )
                .await?;
            let final_output = "budget exhausted before tool call".to_string();
            self.mark_live_session_terminalizing(&session_id, live_session_lease);
            self.finalize_session(
                &session_id,
                &task_id,
                &mut events,
                Self::terminal_state(state.clone()),
                final_output.clone(),
                turns_completed,
                &mut last_compacted_turns_completed,
                &mut last_compaction_seq,
            )
            .await?;
            self.unregister_live_session(&session_id, live_session_lease);
            return Ok(SessionHandle {
                session_id,
                task_id,
                final_output,
                state: Self::terminal_state(state),
            });
        }

        let mut last_state = ExecutionState::Running;
        let mut final_output = String::new();
        let mut planner_rounds_used = Self::count_prior_planner_rounds(&events);
        let mut critic_reviews_used = Self::count_prior_critic_reviews(&events);

        while let Some(turn) = turn_queue.pop_front() {
            if let Some(handle) =
                self.live_session_cancelled_handle(&session_id, live_session_lease)
            {
                self.unregister_live_session(&session_id, live_session_lease);
                return Ok(handle);
            }
            if turns_completed >= profile.budget.max_steps {
                last_state = self
                    .persist_event(
                        &session_id,
                        &mut events,
                        ExecutionEvent::BudgetExhausted {
                            remaining: 0,
                            recovery_class: Some(RecoveryClass::BudgetExhausted),
                        },
                    )
                    .await?;
                final_output = "step budget exhausted".to_string();
                break;
            }

            let turn_index = turns_completed + 1;
            let (actor, prompt) = match &turn {
                PlannedTurn::Coordinator(coordinator) => {
                    (AgentRole::Coordinator, coordinator.prompt.clone())
                }
                PlannedTurn::PreparedCoordinator { coordinator, .. } => {
                    (AgentRole::Coordinator, coordinator.prompt.clone())
                }
                PlannedTurn::Worker { prompt, .. } => (AgentRole::Worker, prompt.clone()),
                PlannedTurn::Critic { prompt, .. } => (AgentRole::Critic, prompt.clone()),
            };
            self.persist_event(
                &session_id,
                &mut events,
                ExecutionEvent::TurnStarted {
                    turn_index,
                    actor: actor.clone(),
                    prompt: prompt.clone(),
                },
            )
            .await?;

            match turn {
                PlannedTurn::Coordinator(coordinator) => {
                    let decision = self
                        .plan_next_turn(
                            &coordinator,
                            &profile,
                            spawned_children,
                            turns_completed,
                            tool_calls_used,
                            &mut planner_rounds_used,
                            critic_reviews_used,
                        )
                        .await;
                    let decision_preplanned = decision
                        .as_ref()
                        .is_some_and(|decision| decision.preplanned);
                    let observation_control_plane_budget = decision
                        .as_ref()
                        .map(|decision| decision.control_plane_budget.clone())
                        .unwrap_or_else(|| {
                            Self::control_plane_budget_snapshot(
                                &profile,
                                planner_rounds_used,
                                critic_reviews_used,
                            )
                        });
                    let observation_recovery_class =
                        Self::planner_exhausted_recovery_class_for_observation(
                            &coordinator.observation,
                            decision.as_ref(),
                            &observation_control_plane_budget,
                        );
                    self.persist_event(
                        &session_id,
                        &mut events,
                        ExecutionEvent::CoordinatorObservationRecorded {
                            trace_id: decision
                                .as_ref()
                                .and_then(|decision| decision.planning_trace_id.clone()),
                            task_step_id: match decision
                                .as_ref()
                                .map(|decision| &decision.next_turn)
                            {
                                Some(PlannedTurn::Worker { task_step, .. }) => {
                                    task_step.as_ref().map(|step| step.id.clone())
                                }
                                Some(PlannedTurn::Critic { task_step, .. }) => {
                                    task_step.as_ref().map(|step| step.id.clone())
                                }
                                _ => None,
                            },
                            turn_index,
                            preplanned: decision_preplanned,
                            non_consuming_resumed: decision
                                .as_ref()
                                .is_some_and(|decision| decision.non_consuming_resumed),
                            observation: Self::planner_observation_from_coordinator(
                                &coordinator.observation,
                            ),
                            control_plane_budget: observation_control_plane_budget,
                        },
                    )
                    .await?;
                    let continue_to_next = decision.is_some();
                    if let Some(decision) = decision {
                        self.persist_coordinator_decision(
                            &session_id,
                            &mut events,
                            &mut turn_queue,
                            &mut active_queue,
                            &mut spawned_children,
                            turn_index,
                            &coordinator.prompt,
                            decision,
                            coordinator_id.clone(),
                            decision_preplanned,
                        )
                        .await?;
                    } else if let Some(recovery_class) = observation_recovery_class {
                        last_state = self
                            .persist_event(
                                &session_id,
                                &mut events,
                                ExecutionEvent::BudgetExhausted {
                                    remaining: 0,
                                    recovery_class: Some(recovery_class),
                                },
                            )
                            .await?;
                        if final_output.is_empty() {
                            final_output =
                                "planner budget exhausted before recovery planning".to_string();
                        }
                    }
                    let post_turn_decision = self
                        .record_turn_completed(
                            &session_id,
                            Some(live_session_lease),
                            &mut events,
                            PostTurnHookContext {
                                session_id: session_id.clone(),
                                actor: AgentRole::Coordinator,
                                turn_index,
                                outcome: "planned".to_string(),
                                continue_to_next,
                                tool: None,
                            },
                        )
                        .await?;
                    turns_completed += 1;
                    let _ = self
                        .try_compaction_checkpoint(
                            &session_id,
                            &mut events,
                            turns_completed,
                            &final_output,
                            "runtime turn compaction checkpoint",
                            &mut last_compacted_turns_completed,
                            &mut last_compaction_seq,
                        )
                        .await;
                    match self
                        .resolve_recorded_post_turn_outcome(
                            &session_id,
                            Some(live_session_lease),
                            post_turn_decision,
                            &mut last_state,
                            &mut final_output,
                            SessionBookkeeping {
                                turns_completed,
                                last_compaction_seq,
                            },
                        )
                        .await
                    {
                        ResolvedPostTurnOutcome::Continue => {}
                        ResolvedPostTurnOutcome::Break => break,
                        ResolvedPostTurnOutcome::Return(handle) => {
                            self.unregister_live_session(&session_id, live_session_lease);
                            return Ok(handle);
                        }
                    }
                    continue;
                }
                PlannedTurn::PreparedCoordinator {
                    coordinator,
                    decision,
                } => {
                    self.persist_event(
                        &session_id,
                        &mut events,
                        ExecutionEvent::CoordinatorObservationRecorded {
                            trace_id: decision.planning_trace_id.clone(),
                            task_step_id: match &decision.next_turn {
                                PlannedTurn::Worker { task_step, .. } => {
                                    task_step.as_ref().map(|step| step.id.clone())
                                }
                                PlannedTurn::Critic { task_step, .. } => {
                                    task_step.as_ref().map(|step| step.id.clone())
                                }
                                _ => None,
                            },
                            turn_index,
                            preplanned: true,
                            non_consuming_resumed: decision.non_consuming_resumed,
                            observation: Self::planner_observation_from_coordinator(
                                &coordinator.observation,
                            ),
                            control_plane_budget: decision.control_plane_budget.clone(),
                        },
                    )
                    .await?;
                    self.persist_coordinator_decision(
                        &session_id,
                        &mut events,
                        &mut turn_queue,
                        &mut active_queue,
                        &mut spawned_children,
                        turn_index,
                        &coordinator.prompt,
                        *decision,
                        coordinator_id.clone(),
                        true,
                    )
                    .await?;
                    let post_turn_decision = self
                        .record_turn_completed(
                            &session_id,
                            Some(live_session_lease),
                            &mut events,
                            PostTurnHookContext {
                                session_id: session_id.clone(),
                                actor: AgentRole::Coordinator,
                                turn_index,
                                outcome: "planned".to_string(),
                                continue_to_next: true,
                                tool: None,
                            },
                        )
                        .await?;
                    turns_completed += 1;
                    let _ = self
                        .try_compaction_checkpoint(
                            &session_id,
                            &mut events,
                            turns_completed,
                            &final_output,
                            "runtime turn compaction checkpoint",
                            &mut last_compacted_turns_completed,
                            &mut last_compaction_seq,
                        )
                        .await;
                    match self
                        .resolve_recorded_post_turn_outcome(
                            &session_id,
                            Some(live_session_lease),
                            post_turn_decision,
                            &mut last_state,
                            &mut final_output,
                            SessionBookkeeping {
                                turns_completed,
                                last_compaction_seq,
                            },
                        )
                        .await
                    {
                        ResolvedPostTurnOutcome::Continue => {}
                        ResolvedPostTurnOutcome::Break => break,
                        ResolvedPostTurnOutcome::Return(handle) => {
                            self.unregister_live_session(&session_id, live_session_lease);
                            return Ok(handle);
                        }
                    }
                    continue;
                }
                PlannedTurn::Critic { prompt, task_step } => {
                    critic_reviews_used += 1;
                    let _delegation_request = Self::critic_delegation_request(
                        task_step.as_ref().map(|step| &step.id),
                        &prompt,
                        &profile,
                    );
                    let critique = if let Ok(providers) = self.resolve_brains_for_profile(&profile)
                    {
                        if providers.critic_model.is_some() {
                            match timeout(
                                Duration::from_secs(
                                    profile.control_plane_policy.critic_timeout_secs,
                                ),
                                self.execute_critic_review(&profile, &providers, &prompt),
                            )
                            .await
                            {
                                Ok(Ok(content)) => content,
                                Ok(Err(_)) | Err(_) => format!(
                                    "critic review: investigate failure path for input `{prompt}`"
                                ),
                            }
                        } else {
                            format!("critic review: investigate failure path for input `{prompt}`")
                        }
                    } else {
                        format!("critic review: investigate failure path for input `{prompt}`")
                    };
                    let _delegation_result = Self::critic_delegation_result(critique.clone());
                    self.persist_event(
                        &session_id,
                        &mut events,
                        ExecutionEvent::MessageMerged {
                            trace_id: None,
                            task_step_id: None,
                            content: critique.clone(),
                        },
                    )
                    .await?;
                    let next_coord_turn = CoordinatorTurn {
                        prompt: prompt.clone(),
                        observation: CoordinatorObservation::CriticReviewCompleted {
                            observation: Self::critic_review_observation(&prompt, &critique),
                        },
                    };
                    let prepared_turn = self
                        .preplan_coordinator_turn(
                            next_coord_turn,
                            &profile,
                            spawned_children,
                            turns_completed,
                            tool_calls_used,
                            &mut planner_rounds_used,
                            critic_reviews_used,
                        )
                        .await;
                    let should_continue = prepared_turn.is_some();
                    let post_turn_decision = self
                        .record_turn_completed(
                            &session_id,
                            Some(live_session_lease),
                            &mut events,
                            PostTurnHookContext {
                                session_id: session_id.clone(),
                                actor: AgentRole::Critic,
                                turn_index,
                                outcome: "critic_review".to_string(),
                                continue_to_next: should_continue,
                                tool: None,
                            },
                        )
                        .await?;
                    final_output = if final_output.is_empty() {
                        critique
                    } else {
                        format!("{final_output}\n{critique}")
                    };
                    if let Some(prepared_turn) = prepared_turn {
                        turn_queue.push_back(prepared_turn);
                    }
                    turns_completed += 1;
                    let _ = self
                        .try_compaction_checkpoint(
                            &session_id,
                            &mut events,
                            turns_completed,
                            &final_output,
                            "runtime turn compaction checkpoint",
                            &mut last_compacted_turns_completed,
                            &mut last_compaction_seq,
                        )
                        .await;
                    match self
                        .resolve_recorded_post_turn_outcome(
                            &session_id,
                            Some(live_session_lease),
                            post_turn_decision,
                            &mut last_state,
                            &mut final_output,
                            SessionBookkeeping {
                                turns_completed,
                                last_compaction_seq,
                            },
                        )
                        .await
                    {
                        ResolvedPostTurnOutcome::Continue => {}
                        ResolvedPostTurnOutcome::Break => break,
                        ResolvedPostTurnOutcome::Return(handle) => {
                            self.unregister_live_session(&session_id, live_session_lease);
                            return Ok(handle);
                        }
                    }
                    continue;
                }
                PlannedTurn::Worker { .. } => {}
            }

            if tool_calls_used >= profile.budget.max_tool_calls {
                last_state = self
                    .persist_event(
                        &session_id,
                        &mut events,
                        ExecutionEvent::BudgetExhausted {
                            remaining: 0,
                            recovery_class: Some(RecoveryClass::BudgetExhausted),
                        },
                    )
                    .await?;
                final_output = "budget exhausted before next turn".to_string();
                break;
            }

            let worker_prompt = match &turn {
                PlannedTurn::Worker { prompt, .. } => prompt.clone(),
                PlannedTurn::Coordinator(_)
                | PlannedTurn::PreparedCoordinator { .. }
                | PlannedTurn::Critic { .. } => unreachable!(),
            };
            let (
                worker_source_request,
                resumed_planner_prompt,
                resumed_active_event_count,
                suppress_active_queue_follow_up,
            ) = match &turn {
                PlannedTurn::Worker {
                    source_request,
                    resumed_planner_prompt,
                    resumed_active_event_count,
                    suppress_active_queue_follow_up,
                    ..
                } => (
                    source_request.clone(),
                    resumed_planner_prompt.as_deref(),
                    *resumed_active_event_count,
                    *suppress_active_queue_follow_up,
                ),
                PlannedTurn::Coordinator(_)
                | PlannedTurn::PreparedCoordinator { .. }
                | PlannedTurn::Critic { .. } => unreachable!(),
            };
            let current_task_step = match &turn {
                PlannedTurn::Worker { task_step, .. } => task_step.clone(),
                PlannedTurn::Coordinator(_)
                | PlannedTurn::PreparedCoordinator { .. }
                | PlannedTurn::Critic { .. } => unreachable!(),
            };
            let current_task_step_id = current_task_step.as_ref().map(|step| step.id.clone());
            let planning_trace_id = match &turn {
                PlannedTurn::Worker {
                    planning_trace_id, ..
                } => planning_trace_id.clone(),
                PlannedTurn::Coordinator(_)
                | PlannedTurn::PreparedCoordinator { .. }
                | PlannedTurn::Critic { .. } => unreachable!(),
            };
            if let Some(step) = &current_task_step {
                self.persist_event(
                    &session_id,
                    &mut events,
                    ExecutionEvent::TaskStepStarted {
                        trace_id: planning_trace_id.clone(),
                        task_step_id: step.id.clone(),
                        instruction: step.instruction.clone(),
                    },
                )
                .await?;
            }
            if let Some(planner_prompt) = resumed_planner_prompt {
                self.persist_event(
                    &session_id,
                    &mut events,
                    ExecutionEvent::PlannerPromptPrepared {
                        turn_index,
                        summary_present: true,
                        active_event_count: resumed_active_event_count.unwrap_or(0) as u32,
                        preview: planner_prompt
                            .lines()
                            .next()
                            .unwrap_or_default()
                            .to_string(),
                    },
                )
                .await?;
            }
            if suppress_active_queue_follow_up
                && let Some(planner_prompt) = resumed_planner_prompt
                && let parsed_memory_packet =
                    Self::parsed_memory_packet_from_planner_prompt(planner_prompt)
                && Self::request_prefers_resumed_status_check(
                    &worker_prompt,
                    parsed_memory_packet
                        .as_ref()
                        .map_or(0, |packet| packet.status_answer_count),
                )
                && let Some(status_reply) = Self::resumed_status_reply_from_memory(
                    active_queue.as_ref(),
                    planner_prompt,
                    parsed_memory_packet.as_ref(),
                )
            {
                last_state = self
                    .persist_event(
                        &session_id,
                        &mut events,
                        ExecutionEvent::StatusAnswerRecorded {
                            trace_id: planning_trace_id.clone(),
                            task_step_id: current_task_step_id.clone(),
                            source: StatusAnswerSource::Memory,
                            content: status_reply.clone(),
                        },
                    )
                    .await?;
                final_output = status_reply;
                let post_turn_decision = self
                    .record_turn_completed(
                        &session_id,
                        Some(live_session_lease),
                        &mut events,
                        PostTurnHookContext {
                            session_id: session_id.clone(),
                            actor: AgentRole::Worker,
                            turn_index,
                            outcome: "memory_status".to_string(),
                            continue_to_next: false,
                            tool: None,
                        },
                    )
                    .await?;
                turns_completed += 1;
                let _ = self
                    .try_compaction_checkpoint(
                        &session_id,
                        &mut events,
                        turns_completed,
                        &final_output,
                        "runtime turn compaction checkpoint",
                        &mut last_compacted_turns_completed,
                        &mut last_compaction_seq,
                    )
                    .await;
                match self
                    .resolve_recorded_post_turn_outcome(
                        &session_id,
                        Some(live_session_lease),
                        post_turn_decision,
                        &mut last_state,
                        &mut final_output,
                        SessionBookkeeping {
                            turns_completed,
                            last_compaction_seq,
                        },
                    )
                    .await
                {
                    ResolvedPostTurnOutcome::Continue => {}
                    ResolvedPostTurnOutcome::Break => break,
                    ResolvedPostTurnOutcome::Return(handle) => {
                        self.unregister_live_session(&session_id, live_session_lease);
                        return Ok(handle);
                    }
                }
                continue;
            }
            let parsed_tool_call = self.parse_tool_call(&worker_prompt, worker_id.clone());
            let resolved_brains = if parsed_tool_call.is_none() {
                Some(self.resolve_brains_for_profile(&profile)?)
            } else {
                None
            };
            let worker_execution = self.resolve_worker_execution(
                &profile,
                &worker_prompt,
                worker_id.clone(),
                resumed_planner_prompt,
                resumed_active_event_count,
                resolved_brains.as_ref(),
            )?;
            if matches!(
                worker_execution,
                WorkerExecution::Model
                    | WorkerExecution::Knowledge { .. }
                    | WorkerExecution::Action { .. }
            ) {
                let delegation_request = current_task_step.as_ref().and_then(|task_step| {
                    if Self::should_delegate_step(&profile, task_step, spawned_children) {
                        Some(Self::worker_delegation_request(task_step, &profile))
                    } else {
                        None
                    }
                });
                if let Some(request) = &delegation_request {
                    let child_worker_id = AgentId::new();
                    self.persist_event(
                        &session_id,
                        &mut events,
                        ExecutionEvent::AgentSpawned {
                            agent_id: child_worker_id,
                            role: AgentRole::Worker,
                            depth: 1,
                            spawned_by: Some(worker_id.clone()),
                        },
                    )
                    .await?;
                    self.persist_event(
                        &session_id,
                        &mut events,
                        ExecutionEvent::DelegationRequested {
                            trace_id: planning_trace_id.clone(),
                            task_step_id: request.parent_step_id.clone(),
                            request: request.clone(),
                        },
                    )
                    .await?;
                    spawned_children += 1;
                }
                let completion = self.execute_brain_call(
                    &worker_execution,
                    &profile,
                    resolved_brains
                        .as_ref()
                        .expect("brains should be resolved when no tool call is present"),
                    &worker_prompt,
                    resumed_planner_prompt,
                    resumed_active_event_count,
                );
                let completion_result =
                    timeout(Duration::from_secs(profile.timeout_secs), completion).await;
                let mut should_continue = false;
                let mut delegation_follow_up: Option<CoordinatorTurn> = None;
                let failed = match completion_result {
                    Ok(Ok(content)) => {
                        let display_output = content.display_output.clone();
                        last_state = self
                            .persist_event(
                                &session_id,
                                &mut events,
                                ExecutionEvent::MessageMerged {
                                    trace_id: planning_trace_id.clone(),
                                    task_step_id: current_task_step_id.clone(),
                                    content: display_output.clone(),
                                },
                            )
                            .await?;
                        if let Some(task_step_id) = &current_task_step_id {
                            self.persist_event(
                                &session_id,
                                &mut events,
                                ExecutionEvent::TaskStepCompleted {
                                    trace_id: planning_trace_id.clone(),
                                    task_step_id: task_step_id.clone(),
                                    summary: display_output
                                        .lines()
                                        .next()
                                        .unwrap_or_default()
                                        .to_string(),
                                },
                            )
                            .await?;
                        }
                        Self::mark_active_queue_step_status(
                            &mut active_queue,
                            current_task_step_id.as_ref(),
                            TaskStepStatus::Completed,
                        );
                        if let Some(task_step_id) = &current_task_step_id
                            && let Some(request) = &delegation_request
                        {
                            let result = Self::worker_delegation_result(
                                DelegationStatus::Completed,
                                format!("delegated step completed: {}", request.goal),
                                Some(display_output.clone()),
                                &request.result_contract,
                                content.delegation_payload.clone(),
                                content.merge_directive.clone(),
                            );
                            self.persist_event(
                                &session_id,
                                &mut events,
                                ExecutionEvent::DelegationCompleted {
                                    trace_id: planning_trace_id.clone(),
                                    task_step_id: task_step_id.clone(),
                                    result: result.clone(),
                                },
                            )
                            .await?;
                            delegation_follow_up = Some(CoordinatorTurn {
                                prompt: worker_prompt.clone(),
                                observation: CoordinatorObservation::DelegationCompleted {
                                    observation: Self::delegation_observation(
                                        &worker_source_request,
                                        request,
                                        &result,
                                    ),
                                },
                            });
                        }
                        final_output = display_output;
                        let result_kind = match &worker_execution {
                            WorkerExecution::Knowledge { .. } => "knowledge",
                            WorkerExecution::Action { .. } => "action",
                            WorkerExecution::Model => "model",
                            WorkerExecution::Tool(_) | WorkerExecution::PlaceholderTool(_) => {
                                unreachable!()
                            }
                        };
                        if matches!(worker_execution, WorkerExecution::Model)
                            && Self::is_external_result_follow_up(&worker_prompt)
                        {
                            let follow_up_directive = content
                                .model_follow_up_directive
                                .clone()
                                .or_else(|| Self::parse_model_follow_up_directive(&final_output));
                            if let Some(directive) = follow_up_directive {
                                turn_queue.push_back(PlannedTurn::Coordinator(CoordinatorTurn {
                                    prompt: worker_prompt.clone(),
                                    observation: CoordinatorObservation::ModelFollowUp {
                                        originating_prompt: worker_source_request.clone(),
                                        directive,
                                        content: final_output.clone(),
                                    },
                                }));
                                should_continue = true;
                            } else if !suppress_active_queue_follow_up
                                && let Some(next_turn) =
                                    Self::queue_follow_up_turn(&mut active_queue)
                            {
                                turn_queue.push_back(next_turn);
                                should_continue = true;
                            }
                        } else if let Some(next_coord_turn) = delegation_follow_up.take() {
                            if let Some(prepared_turn) = self
                                .preplan_coordinator_turn(
                                    next_coord_turn,
                                    &profile,
                                    spawned_children,
                                    turns_completed,
                                    tool_calls_used,
                                    &mut planner_rounds_used,
                                    critic_reviews_used,
                                )
                                .await
                            {
                                turn_queue.push_back(prepared_turn);
                                should_continue = true;
                            } else if !suppress_active_queue_follow_up
                                && let Some(next_turn) =
                                    Self::queue_follow_up_turn(&mut active_queue)
                            {
                                turn_queue.push_back(next_turn);
                                should_continue = true;
                            }
                        } else if !suppress_active_queue_follow_up
                            && let Some(next_turn) = Self::queue_follow_up_turn(&mut active_queue)
                        {
                            turn_queue.push_back(next_turn);
                            should_continue = true;
                        } else if !matches!(worker_execution, WorkerExecution::Model) {
                            let next_coord_turn = CoordinatorTurn {
                                prompt: worker_prompt.clone(),
                                observation: CoordinatorObservation::BrainSuccess {
                                    originating_prompt: worker_source_request.clone(),
                                    result_kind,
                                    content: final_output.clone(),
                                },
                            };
                            if let Some(prepared_turn) = self
                                .preplan_coordinator_turn(
                                    next_coord_turn,
                                    &profile,
                                    spawned_children,
                                    turns_completed,
                                    tool_calls_used,
                                    &mut planner_rounds_used,
                                    critic_reviews_used,
                                )
                                .await
                            {
                                turn_queue.push_back(prepared_turn);
                                should_continue = true;
                            }
                        }
                        if !should_continue
                            && matches!(
                                profile.sub_agent_policy.critic_review_mode,
                                CriticReviewMode::Always
                            )
                        {
                            turn_queue.push_back(PlannedTurn::Coordinator(CoordinatorTurn {
                                prompt: worker_prompt.clone(),
                                observation: CoordinatorObservation::ReviewRequest {
                                    observation: Self::review_observation(
                                        &worker_source_request,
                                        &format!("review successful {result_kind} turn"),
                                    ),
                                },
                            }));
                            should_continue = true;
                        }
                        false
                    }
                    Ok(Err(error)) => {
                        Self::mark_active_queue_step_status(
                            &mut active_queue,
                            current_task_step_id.as_ref(),
                            TaskStepStatus::Failed,
                        );
                        if let Some(task_step_id) = &current_task_step_id
                            && let Some(request) = &delegation_request
                        {
                            let failure_output = format!("brain execution failed: {error}");
                            let result = Self::worker_delegation_result(
                                DelegationStatus::Failed,
                                format!("delegated step failed: {error}"),
                                Some(failure_output.clone()),
                                &request.result_contract,
                                None,
                                None,
                            );
                            self.persist_event(
                                &session_id,
                                &mut events,
                                ExecutionEvent::DelegationCompleted {
                                    trace_id: planning_trace_id.clone(),
                                    task_step_id: task_step_id.clone(),
                                    result: result.clone(),
                                },
                            )
                            .await?;
                            delegation_follow_up = Some(CoordinatorTurn {
                                prompt: worker_prompt.clone(),
                                observation: CoordinatorObservation::DelegationCompleted {
                                    observation: Self::delegation_observation(
                                        &worker_source_request,
                                        request,
                                        &result,
                                    ),
                                },
                            });
                        }
                        final_output = format!("brain execution failed: {error}");
                        true
                    }
                    Err(_) => {
                        Self::mark_active_queue_step_status(
                            &mut active_queue,
                            current_task_step_id.as_ref(),
                            TaskStepStatus::Failed,
                        );
                        if let Some(task_step_id) = &current_task_step_id
                            && let Some(request) = &delegation_request
                        {
                            let result = Self::worker_delegation_result(
                                DelegationStatus::Failed,
                                "delegated step timed out".to_string(),
                                None,
                                &request.result_contract,
                                None,
                                None,
                            );
                            self.persist_event(
                                &session_id,
                                &mut events,
                                ExecutionEvent::DelegationCompleted {
                                    trace_id: planning_trace_id.clone(),
                                    task_step_id: task_step_id.clone(),
                                    result: result.clone(),
                                },
                            )
                            .await?;
                            delegation_follow_up = Some(CoordinatorTurn {
                                prompt: worker_prompt.clone(),
                                observation: CoordinatorObservation::DelegationCompleted {
                                    observation: Self::delegation_observation(
                                        &worker_source_request,
                                        request,
                                        &result,
                                    ),
                                },
                            });
                        }
                        final_output = "brain execution timed out".to_string();
                        if let Some(next_coord_turn) = delegation_follow_up.take() {
                            if let Some(prepared_turn) = self
                                .preplan_coordinator_turn(
                                    next_coord_turn,
                                    &profile,
                                    spawned_children,
                                    turns_completed,
                                    tool_calls_used,
                                    &mut planner_rounds_used,
                                    critic_reviews_used,
                                )
                                .await
                            {
                                turn_queue.push_back(prepared_turn);
                                should_continue = true;
                            }
                        } else if matches!(
                            profile.sub_agent_policy.critic_review_mode,
                            CriticReviewMode::Never
                        ) {
                            let next_coord_turn = CoordinatorTurn {
                                prompt: worker_prompt.clone(),
                                observation: CoordinatorObservation::Timeout {
                                    observation: Self::timeout_observation(
                                        &worker_source_request,
                                        "brain",
                                        RecoveryClass::Timeout,
                                        &final_output,
                                    ),
                                },
                            };
                            if let Some(prepared_turn) = self
                                .preplan_coordinator_turn(
                                    next_coord_turn,
                                    &profile,
                                    spawned_children,
                                    turns_completed,
                                    tool_calls_used,
                                    &mut planner_rounds_used,
                                    critic_reviews_used,
                                )
                                .await
                            {
                                turn_queue.push_back(prepared_turn);
                                should_continue = true;
                            }
                        }
                        true
                    }
                };
                if failed
                    && !should_continue
                    && let Some(next_coord_turn) = delegation_follow_up.take()
                    && let Some(prepared_turn) = self
                        .preplan_coordinator_turn(
                            next_coord_turn,
                            &profile,
                            spawned_children,
                            turns_completed,
                            tool_calls_used,
                            &mut planner_rounds_used,
                            critic_reviews_used,
                        )
                        .await
                {
                    turn_queue.push_back(prepared_turn);
                    should_continue = true;
                }
                if failed
                    && !should_continue
                    && matches!(
                        profile.sub_agent_policy.critic_review_mode,
                        CriticReviewMode::OnFailure | CriticReviewMode::Always
                    )
                    && Self::can_spawn_child(&profile, 0)
                    && Self::can_spawn_more_children(&profile, spawned_children)
                {
                    let next_coord_turn = CoordinatorTurn {
                        prompt: worker_prompt.clone(),
                        observation: CoordinatorObservation::ToolFailure {
                            observation: Self::tool_failure_observation(
                                &worker_source_request,
                                "brain",
                                RecoveryClass::ModelFailure,
                                None,
                                None,
                                &final_output,
                            ),
                        },
                    };
                    if let Some(prepared_turn) = self
                        .preplan_coordinator_turn(
                            next_coord_turn,
                            &profile,
                            spawned_children,
                            turns_completed,
                            tool_calls_used,
                            &mut planner_rounds_used,
                            critic_reviews_used,
                        )
                        .await
                    {
                        turn_queue.push_back(prepared_turn);
                        should_continue = true;
                    }
                }
                let post_turn_decision = self
                    .record_turn_completed(
                        &session_id,
                        Some(live_session_lease),
                        &mut events,
                        PostTurnHookContext {
                            session_id: session_id.clone(),
                            actor: AgentRole::Worker,
                            turn_index,
                            outcome: if failed {
                                "brain_failed".to_string()
                            } else {
                                "brain_completed".to_string()
                            },
                            continue_to_next: should_continue,
                            tool: None,
                        },
                    )
                    .await?;
                turns_completed += 1;
                let _ = self
                    .try_compaction_checkpoint(
                        &session_id,
                        &mut events,
                        turns_completed,
                        &final_output,
                        "runtime turn compaction checkpoint",
                        &mut last_compacted_turns_completed,
                        &mut last_compaction_seq,
                    )
                    .await;
                match self
                    .resolve_recorded_post_turn_outcome(
                        &session_id,
                        Some(live_session_lease),
                        post_turn_decision,
                        &mut last_state,
                        &mut final_output,
                        SessionBookkeeping {
                            turns_completed,
                            last_compaction_seq,
                        },
                    )
                    .await
                {
                    ResolvedPostTurnOutcome::Continue => {}
                    ResolvedPostTurnOutcome::Break => break,
                    ResolvedPostTurnOutcome::Return(handle) => {
                        self.unregister_live_session(&session_id, live_session_lease);
                        return Ok(handle);
                    }
                }
                if failed && !should_continue {
                    last_state = ExecutionState::Failed;
                    break;
                }
                continue;
            }
            let tool_call = match worker_execution {
                WorkerExecution::Tool(tool_call) | WorkerExecution::PlaceholderTool(tool_call) => {
                    tool_call
                }
                WorkerExecution::Model
                | WorkerExecution::Knowledge { .. }
                | WorkerExecution::Action { .. } => unreachable!(),
            };
            last_state = self
                .persist_event(
                    &session_id,
                    &mut events,
                    ExecutionEvent::ToolCallRequested {
                        trace_id: planning_trace_id.clone(),
                        task_step_id: current_task_step_id.clone(),
                        call: tool_call.clone(),
                    },
                )
                .await?;

            match self.permission_gate.evaluate(&tool_call, &profile).await {
                ApprovalDecision::Allow => {
                    self.persist_event(
                        &session_id,
                        &mut events,
                        ExecutionEvent::ToolCallApproved {
                            trace_id: planning_trace_id.clone(),
                            task_step_id: current_task_step_id.clone(),
                            call_id: tool_call.id.clone(),
                        },
                    )
                    .await?;
                }
                ApprovalDecision::Deny { reason } => {
                    Self::mark_active_queue_step_status(
                        &mut active_queue,
                        current_task_step_id.as_ref(),
                        TaskStepStatus::Failed,
                    );
                    let deny_observation = Self::permission_denied_observation(
                        &worker_source_request,
                        &tool_call.tool_name,
                        &reason,
                    );
                    last_state = self
                        .persist_event(
                            &session_id,
                            &mut events,
                            ExecutionEvent::ToolCallDenied {
                                trace_id: planning_trace_id.clone(),
                                task_step_id: current_task_step_id.clone(),
                                call_id: tool_call.id.clone(),
                                reason: reason.clone(),
                            },
                        )
                        .await?;
                    final_output = format!("tool denied: {reason}");
                    let prepared_turn = self
                        .preplan_coordinator_turn(
                            CoordinatorTurn {
                                prompt: worker_prompt.clone(),
                                observation: CoordinatorObservation::PermissionDenied {
                                    observation: deny_observation.clone(),
                                },
                            },
                            &profile,
                            spawned_children,
                            turns_completed,
                            tool_calls_used,
                            &mut planner_rounds_used,
                            critic_reviews_used,
                        )
                        .await;
                    let continue_to_next = prepared_turn.is_some();
                    let post_turn_decision = self
                        .record_turn_completed(
                            &session_id,
                            Some(live_session_lease),
                            &mut events,
                            PostTurnHookContext {
                                session_id: session_id.clone(),
                                actor: AgentRole::Worker,
                                turn_index,
                                outcome: "denied".to_string(),
                                continue_to_next,
                                tool: Some(Self::post_turn_tool_identity(&tool_call)),
                            },
                        )
                        .await?;
                    turns_completed += 1;
                    let _ = self
                        .try_compaction_checkpoint(
                            &session_id,
                            &mut events,
                            turns_completed,
                            &final_output,
                            "runtime turn compaction checkpoint",
                            &mut last_compacted_turns_completed,
                            &mut last_compaction_seq,
                        )
                        .await;
                    match self
                        .resolve_recorded_post_turn_outcome(
                            &session_id,
                            Some(live_session_lease),
                            post_turn_decision,
                            &mut last_state,
                            &mut final_output,
                            SessionBookkeeping {
                                turns_completed,
                                last_compaction_seq,
                            },
                        )
                        .await
                    {
                        ResolvedPostTurnOutcome::Continue => {}
                        ResolvedPostTurnOutcome::Break => break,
                        ResolvedPostTurnOutcome::Return(handle) => {
                            self.unregister_live_session(&session_id, live_session_lease);
                            return Ok(handle);
                        }
                    }
                    if let Some(prepared_turn) = prepared_turn {
                        turn_queue.push_back(prepared_turn);
                        continue;
                    }
                    break;
                }
                ApprovalDecision::Pending { reason } => {
                    let snapshot_seq = events.len() as u64 + 1;
                    let pending_approval = PendingToolApproval {
                        request_id: Some(PendingToolApprovalId::new()),
                        trace_id: planning_trace_id.clone(),
                        task_step_id: current_task_step_id.clone(),
                        turn_index: Some(turn_index),
                        worker_prompt: Some(worker_prompt.clone()),
                        worker_source_request: Some(worker_source_request.clone()),
                        call: tool_call.clone(),
                    };
                    self.session_store
                        .snapshot(&SessionSnapshot {
                            session_id: session_id.clone(),
                            task_id: task_id.clone(),
                            seq: snapshot_seq,
                            turns_completed,
                            last_compaction_seq,
                            state: ExecutionState::WaitingForApproval,
                            final_output: Some(format!("waiting for approval: {reason}")),
                            pending_approval: Some(pending_approval),
                            events_written: snapshot_seq,
                        })
                        .await?;
                    let snapshotted = ExecutionEvent::SessionSnapshotted { seq: snapshot_seq };
                    self.session_store.append(&session_id, &snapshotted).await?;
                    events.push(snapshotted);
                    self.unregister_live_session(&session_id, live_session_lease);
                    return Ok(SessionHandle {
                        session_id,
                        task_id,
                        final_output: format!("waiting for approval: {reason}"),
                        state: last_state,
                    });
                }
            }

            self.persist_event(
                &session_id,
                &mut events,
                ExecutionEvent::ToolCallStarted {
                    trace_id: planning_trace_id.clone(),
                    task_step_id: current_task_step_id.clone(),
                    call_id: tool_call.id.clone(),
                    tool_name: tool_call.tool_name.clone(),
                },
            )
            .await?;

            let (tool_cancellation_handle, tool_cancellation) =
                self.register_running_tool_cancellation(&session_id);
            let tool_context =
                ToolContext::new(self.working_dir.clone()).with_cancellation(tool_cancellation);
            let streaming_tool = self.tool_supports_streaming(&tool_call.tool_name);
            let tool_executor = Arc::clone(&self.tool_executor);
            let execution_result = if streaming_tool {
                let mut output_stream = RuntimeToolOutputStream {
                    runtime: self,
                    session_id: &session_id,
                    events: &mut events,
                    trace_id: planning_trace_id.clone(),
                    task_step_id: current_task_step_id.clone(),
                    call_id: tool_call.id.clone(),
                };
                timeout(
                    Duration::from_secs(profile.timeout_secs),
                    tool_executor.execute_streaming(&tool_call, &tool_context, &mut output_stream),
                )
                .await
            } else {
                timeout(
                    Duration::from_secs(profile.timeout_secs),
                    tool_executor.execute(&tool_call, &tool_context),
                )
                .await
            };
            self.clear_running_tool_cancellation(&session_id);
            if tool_cancellation_handle.is_cancelled() {
                self.unregister_live_session(&session_id, live_session_lease);
                return Ok(self.cancelled_handle(session_id.clone(), task_id.clone()));
            }
            tool_calls_used += 1;

            let mut should_continue = false;
            let mut failed_error_kind: Option<ToolErrorKind> = None;
            let failed = match execution_result {
                Ok(Ok(tool_result)) if tool_result.success => {
                    if !streaming_tool
                        && let Some(stdout) = tool_result
                            .output
                            .get("stdout")
                            .and_then(|value| value.as_str())
                        && !stdout.trim().is_empty()
                    {
                        self.persist_event(
                            &session_id,
                            &mut events,
                            ExecutionEvent::ToolCallStdoutChunk {
                                trace_id: planning_trace_id.clone(),
                                task_step_id: current_task_step_id.clone(),
                                call_id: tool_call.id.clone(),
                                chunk: stdout.to_string(),
                            },
                        )
                        .await?;
                    }

                    self.persist_event(
                        &session_id,
                        &mut events,
                        ExecutionEvent::ToolCallCompleted {
                            trace_id: planning_trace_id.clone(),
                            task_step_id: current_task_step_id.clone(),
                            call_id: tool_call.id.clone(),
                            result: tool_result.clone(),
                        },
                    )
                    .await?;
                    let merged = merge_result(&worker_prompt, &tool_result);
                    last_state = self
                        .persist_event(
                            &session_id,
                            &mut events,
                            ExecutionEvent::MessageMerged {
                                trace_id: planning_trace_id.clone(),
                                task_step_id: current_task_step_id.clone(),
                                content: merged.clone(),
                            },
                        )
                        .await?;
                    if let Some(task_step_id) = &current_task_step_id {
                        self.persist_event(
                            &session_id,
                            &mut events,
                            ExecutionEvent::TaskStepCompleted {
                                trace_id: planning_trace_id.clone(),
                                task_step_id: task_step_id.clone(),
                                summary: merged.lines().next().unwrap_or_default().to_string(),
                            },
                        )
                        .await?;
                    }
                    Self::mark_active_queue_step_status(
                        &mut active_queue,
                        current_task_step_id.as_ref(),
                        TaskStepStatus::Completed,
                    );
                    final_output = merged;
                    if !suppress_active_queue_follow_up
                        && let Some(next_turn) = Self::queue_follow_up_turn(&mut active_queue)
                    {
                        turn_queue.push_back(next_turn);
                        should_continue = true;
                    } else if matches!(
                        profile.sub_agent_policy.critic_review_mode,
                        CriticReviewMode::Always
                    ) {
                        turn_queue.push_back(PlannedTurn::Coordinator(CoordinatorTurn {
                            prompt: worker_prompt.clone(),
                            observation: CoordinatorObservation::ReviewRequest {
                                observation: Self::review_observation(
                                    &worker_source_request,
                                    "review successful worker turn",
                                ),
                            },
                        }));
                        should_continue = true;
                    } else if tool_result.success {
                        let next_coord_turn = CoordinatorTurn {
                            prompt: worker_prompt.clone(),
                            observation: CoordinatorObservation::ToolSuccess {
                                originating_prompt: worker_source_request.clone(),
                                tool_name: tool_call.tool_name.clone(),
                                result: tool_result.clone(),
                            },
                        };
                        if let Some(prepared_turn) = self
                            .preplan_coordinator_turn(
                                next_coord_turn,
                                &profile,
                                spawned_children,
                                turns_completed,
                                tool_calls_used,
                                &mut planner_rounds_used,
                                critic_reviews_used,
                            )
                            .await
                        {
                            turn_queue.push_back(prepared_turn);
                            should_continue = true;
                        }
                    }
                    false
                }
                Ok(Ok(tool_result))
                    if tool_result
                        .error
                        .as_ref()
                        .is_some_and(|error| error.kind == ToolErrorKind::Cancelled) =>
                {
                    self.unregister_live_session(&session_id, live_session_lease);
                    return Ok(self.cancelled_handle(session_id.clone(), task_id.clone()));
                }
                Ok(Ok(tool_result)) => {
                    let error = tool_result.error.unwrap_or(ToolError {
                        kind: ToolErrorKind::ExecutionFailed,
                        message: "tool failed without explicit error".to_string(),
                    });
                    failed_error_kind = Some(error.kind.clone());
                    last_state = self
                        .persist_event(
                            &session_id,
                            &mut events,
                            ExecutionEvent::ToolCallFailed {
                                trace_id: planning_trace_id.clone(),
                                task_step_id: current_task_step_id.clone(),
                                call_id: tool_call.id.clone(),
                                error: error.clone(),
                            },
                        )
                        .await?;
                    if let Some(task_step_id) = &current_task_step_id {
                        self.persist_event(
                            &session_id,
                            &mut events,
                            ExecutionEvent::TaskStepFailed {
                                trace_id: planning_trace_id.clone(),
                                task_step_id: task_step_id.clone(),
                                reason: error.message.clone(),
                            },
                        )
                        .await?;
                    }
                    Self::mark_active_queue_step_status(
                        &mut active_queue,
                        current_task_step_id.as_ref(),
                        TaskStepStatus::Failed,
                    );
                    final_output = format!("tool execution failed: {}", error.message);
                    true
                }
                Ok(Err(error)) => {
                    let error = ToolError {
                        kind: ToolErrorKind::ExecutionFailed,
                        message: error.to_string(),
                    };
                    failed_error_kind = Some(error.kind.clone());
                    last_state = self
                        .persist_event(
                            &session_id,
                            &mut events,
                            ExecutionEvent::ToolCallFailed {
                                trace_id: planning_trace_id.clone(),
                                task_step_id: current_task_step_id.clone(),
                                call_id: tool_call.id.clone(),
                                error: error.clone(),
                            },
                        )
                        .await?;
                    if let Some(task_step_id) = &current_task_step_id {
                        self.persist_event(
                            &session_id,
                            &mut events,
                            ExecutionEvent::TaskStepFailed {
                                trace_id: planning_trace_id.clone(),
                                task_step_id: task_step_id.clone(),
                                reason: error.message.clone(),
                            },
                        )
                        .await?;
                    }
                    Self::mark_active_queue_step_status(
                        &mut active_queue,
                        current_task_step_id.as_ref(),
                        TaskStepStatus::Failed,
                    );
                    final_output = format!("tool execution failed: {}", error.message);
                    true
                }
                Err(_) => {
                    failed_error_kind = Some(ToolErrorKind::Timeout);
                    Self::mark_active_queue_step_status(
                        &mut active_queue,
                        current_task_step_id.as_ref(),
                        TaskStepStatus::Failed,
                    );
                    last_state = self
                        .persist_event(&session_id, &mut events, ExecutionEvent::SessionTimedOut)
                        .await?;
                    final_output = "task timed out".to_string();
                    if matches!(
                        profile.sub_agent_policy.critic_review_mode,
                        CriticReviewMode::Never
                    ) {
                        let next_coord_turn = CoordinatorTurn {
                            prompt: worker_prompt.clone(),
                            observation: CoordinatorObservation::Timeout {
                                observation: Self::timeout_observation(
                                    &worker_source_request,
                                    "tool",
                                    RecoveryClass::Timeout,
                                    &final_output,
                                ),
                            },
                        };
                        if let Some(prepared_turn) = self
                            .preplan_coordinator_turn(
                                next_coord_turn,
                                &profile,
                                spawned_children,
                                turns_completed,
                                tool_calls_used,
                                &mut planner_rounds_used,
                                critic_reviews_used,
                            )
                            .await
                        {
                            turn_queue.push_back(prepared_turn);
                            should_continue = true;
                        }
                    }
                    true
                }
            };

            if failed {
                let next_coord_turn = CoordinatorTurn {
                    prompt: worker_prompt.clone(),
                    observation: CoordinatorObservation::ToolFailure {
                        observation: Self::tool_failure_observation(
                            &worker_source_request,
                            "tool",
                            failed_error_kind
                                .as_ref()
                                .filter(|kind| matches!(kind, ToolErrorKind::Timeout))
                                .map_or(RecoveryClass::ToolExecution, |_| RecoveryClass::Timeout),
                            Some(&tool_call.tool_name),
                            failed_error_kind.as_ref(),
                            &final_output,
                        ),
                    },
                };
                if let Some(prepared_turn) = self
                    .preplan_coordinator_turn(
                        next_coord_turn.clone(),
                        &profile,
                        spawned_children,
                        turns_completed,
                        tool_calls_used,
                        &mut planner_rounds_used,
                        critic_reviews_used,
                    )
                    .await
                {
                    turn_queue.push_back(prepared_turn);
                    should_continue = true;
                } else if Self::planner_exhausted_recovery_class_for_observation(
                    &next_coord_turn.observation,
                    None,
                    &Self::control_plane_budget_snapshot(
                        &profile,
                        planner_rounds_used,
                        critic_reviews_used,
                    ),
                )
                .is_some()
                {
                    turn_queue.push_back(PlannedTurn::Coordinator(next_coord_turn));
                    should_continue = true;
                }
            }

            let post_turn_decision = self
                .record_turn_completed(
                    &session_id,
                    Some(live_session_lease),
                    &mut events,
                    PostTurnHookContext {
                        session_id: session_id.clone(),
                        actor: AgentRole::Worker,
                        turn_index,
                        outcome: if failed {
                            "failed".to_string()
                        } else {
                            "completed".to_string()
                        },
                        continue_to_next: should_continue,
                        tool: Some(Self::post_turn_tool_identity(&tool_call)),
                    },
                )
                .await?;
            turns_completed += 1;
            let _ = self
                .try_compaction_checkpoint(
                    &session_id,
                    &mut events,
                    turns_completed,
                    &final_output,
                    "runtime turn compaction checkpoint",
                    &mut last_compacted_turns_completed,
                    &mut last_compaction_seq,
                )
                .await;

            match self
                .resolve_recorded_post_turn_outcome(
                    &session_id,
                    Some(live_session_lease),
                    post_turn_decision,
                    &mut last_state,
                    &mut final_output,
                    SessionBookkeeping {
                        turns_completed,
                        last_compaction_seq,
                    },
                )
                .await
            {
                ResolvedPostTurnOutcome::Continue => {}
                ResolvedPostTurnOutcome::Break => break,
                ResolvedPostTurnOutcome::Return(handle) => {
                    self.unregister_live_session(&session_id, live_session_lease);
                    return Ok(handle);
                }
            }
            if failed && !should_continue {
                break;
            }
        }

        if let Some(handle) = self.live_session_cancelled_handle(&session_id, live_session_lease) {
            self.unregister_live_session(&session_id, live_session_lease);
            return Ok(handle);
        }
        let terminal_state = Self::terminal_state(last_state.clone());
        self.mark_live_session_terminalizing(&session_id, live_session_lease);
        self.finalize_session(
            &session_id,
            &task_id,
            &mut events,
            terminal_state.clone(),
            final_output.clone(),
            turns_completed,
            &mut last_compacted_turns_completed,
            &mut last_compaction_seq,
        )
        .await?;
        self.unregister_live_session(&session_id, live_session_lease);
        Ok(SessionHandle {
            session_id,
            task_id,
            final_output,
            state: terminal_state,
        })
    }

    async fn try_compaction_checkpoint(
        &self,
        session_id: &SessionId,
        events: &mut Vec<ExecutionEvent>,
        turns_completed: u32,
        final_output: &str,
        reason: &str,
        last_compacted_turns_completed: &mut Option<u32>,
        last_compaction_seq: &mut Option<u64>,
    ) -> Result<()> {
        if last_compacted_turns_completed.is_some_and(|last| last == turns_completed) {
            return Ok(());
        }

        let Some(plan) = self
            .compaction_hook
            .compact(events, turns_completed, final_output)
            .await?
        else {
            return Ok(());
        };

        let request_seq = events.len() as u64 + 1;
        let requested = ExecutionEvent::CompactionRequested {
            upto_seq: request_seq - 1,
            reason: reason.to_string(),
        };
        self.session_store.append(session_id, &requested).await?;
        events.push(requested);

        let compaction = SessionCompaction {
            session_id: session_id.clone(),
            seq: request_seq,
            source_event_count: events.len() as u64,
            active_events_from_seq: plan.active_events_from_seq,
            turns_compacted: turns_completed,
            summary: plan.summary.clone(),
            memory_packet: Some(plan.memory_packet.clone()),
        };
        let _artifact_v2 = CompactionArtifactV2 {
            memory_packet: plan.memory_packet,
            active_events_from_seq: plan.active_events_from_seq,
            source_event_count: events.len() as u64,
        };
        self.session_store.write_compaction(&compaction).await?;

        let completed = ExecutionEvent::CompactionCompleted {
            upto_seq: compaction.source_event_count,
            summary: plan.summary,
        };
        self.session_store.append(session_id, &completed).await?;
        events.push(completed);
        *last_compacted_turns_completed = Some(turns_completed);
        *last_compaction_seq = Some(compaction.seq);
        Ok(())
    }

    async fn finalize_session(
        &self,
        session_id: &SessionId,
        task_id: &TaskId,
        events: &mut Vec<ExecutionEvent>,
        state: ExecutionState,
        final_output: String,
        turns_completed: u32,
        last_compacted_turns_completed: &mut Option<u32>,
        last_compaction_seq: &mut Option<u64>,
    ) -> Result<()> {
        let session_completed = ExecutionEvent::SessionCompleted {
            final_output: final_output.clone(),
        };
        self.session_store
            .append(session_id, &session_completed)
            .await?;
        events.push(session_completed);

        self.try_compaction_checkpoint(
            session_id,
            events,
            turns_completed,
            &final_output,
            "finalize session compaction checkpoint",
            last_compacted_turns_completed,
            last_compaction_seq,
        )
        .await?;

        let snapshot_seq = events.len() as u64 + 1;
        self.session_store
            .snapshot(&SessionSnapshot {
                session_id: session_id.clone(),
                task_id: task_id.clone(),
                seq: snapshot_seq,
                turns_completed,
                last_compaction_seq: *last_compaction_seq,
                state,
                final_output: Some(final_output),
                pending_approval: None,
                events_written: snapshot_seq,
            })
            .await?;
        let snapshotted = ExecutionEvent::SessionSnapshotted { seq: snapshot_seq };
        self.session_store.append(session_id, &snapshotted).await?;
        events.push(snapshotted);
        Ok(())
    }

    pub async fn resume_session(&self, session_id: &SessionId) -> Result<SessionRecord> {
        self.session_store.resume(session_id).await
    }

    pub async fn resume_context(&self, session_id: &SessionId) -> Result<ResumedContext> {
        let record = self.session_store.resume(session_id).await?;
        Ok(record.resumed_context())
    }

    pub async fn inspect_pending_tool_approval(
        &self,
        session_id: &SessionId,
    ) -> Result<PendingToolApprovalInspection> {
        Ok(self
            .observe_pending_tool_approval(session_id)
            .await?
            .inspection)
    }

    pub async fn inspect_pending_tool_approval_handle(
        &self,
        handle: &PendingToolApprovalHandle,
    ) -> Result<PendingToolApprovalResolutionInspection> {
        match self
            .inspect_pending_tool_approval(&handle.session_id)
            .await?
        {
            PendingToolApprovalInspection::Waiting(current_handle) => {
                match Self::match_pending_tool_approval_handle(&current_handle, handle) {
                    PendingToolApprovalHandleAdmission::Matched { task_id, .. } => {
                        if task_id.is_some() {
                            Ok(PendingToolApprovalResolutionInspection::Resolvable { task_id })
                        } else {
                            Ok(PendingToolApprovalResolutionInspection::MissingSnapshot)
                        }
                    }
                    PendingToolApprovalHandleAdmission::Stale {
                        current_request_id,
                        current_call_id,
                    } => Ok(PendingToolApprovalResolutionInspection::StaleHandle {
                        current_request_id,
                        current_call_id,
                    }),
                }
            }
            PendingToolApprovalInspection::NotWaiting => {
                Ok(PendingToolApprovalResolutionInspection::NotWaiting)
            }
            PendingToolApprovalInspection::Cancelled { task_id } => {
                Ok(PendingToolApprovalResolutionInspection::Cancelled { task_id })
            }
        }
    }

    pub async fn inspect_session_control_boundary(
        &self,
        session_id: &SessionId,
    ) -> Result<SessionControlBoundaryInspection> {
        Ok(self.observe_session_control(session_id).await?.boundary)
    }

    pub async fn inspect_control_request(
        &self,
        session_id: &SessionId,
    ) -> Result<Option<ControlRequestRecord>> {
        let observation = self.observe_session_control(session_id).await?;
        Ok(Self::control_request_from_session_observation(
            session_id,
            &observation.record,
            &observation.boundary,
        ))
    }

    pub async fn inspect_control_request_matrix(
        &self,
        session_id: &SessionId,
    ) -> Result<ControlRequestInspectionMatrix> {
        let observation = self.observe_session_control(session_id).await?;
        wait_for_matrix_observation_test_hook(session_id).await;
        Ok(ControlRequestInspectionMatrix {
            request: Self::control_request_from_session_observation(
                session_id,
                &observation.record,
                &observation.boundary,
            ),
            boundary: Self::control_request_boundary_matrix_from_claim_aware_reconnect_admission(
                observation.claim_aware_boundary,
            ),
        })
    }

    pub async fn inspect_attached_reconnect_handle_matrix(
        &self,
        handle: &AttachedReconnectHandle,
    ) -> Result<AttachedReconnectHandleInspectionMatrix> {
        let observation = self
            .observe_session_control(&handle.live.session_id)
            .await?;
        wait_for_matrix_observation_test_hook(&handle.live.session_id).await;
        Ok(AttachedReconnectHandleInspectionMatrix {
            request: Self::control_request_from_session_observation(
                &handle.live.session_id,
                &observation.record,
                &observation.boundary,
            ),
            boundary: Self::attached_reconnect_handle_inspection_from_observation(
                handle,
                &observation,
            ),
        })
    }

    pub async fn inspect_attached_reconnect_action_availability(
        &self,
        handle: &AttachedReconnectHandle,
    ) -> Result<AttachedReconnectActionAvailabilityInspection> {
        let observation = self
            .observe_session_control(&handle.live.session_id)
            .await?;
        wait_for_matrix_observation_test_hook(&handle.live.session_id).await;
        let request = Self::control_request_from_session_observation(
            &handle.live.session_id,
            &observation.record,
            &observation.boundary,
        );
        let boundary =
            Self::attached_reconnect_handle_inspection_from_observation(handle, &observation);
        Ok(AttachedReconnectActionAvailabilityInspection {
            request,
            interrupt: Self::attached_reconnect_action_availability_from_boundary(&boundary),
            deferred_cancel: Self::attached_reconnect_action_availability_from_boundary(&boundary),
            release: Self::attached_reconnect_action_availability_from_boundary(&boundary),
            boundary,
        })
    }

    pub async fn inspect_pending_tool_approval_handle_matrix(
        &self,
        handle: &PendingToolApprovalHandle,
    ) -> Result<PendingControlRequestHandleInspectionMatrix> {
        let observation = self
            .observe_pending_tool_approval(&handle.session_id)
            .await?;
        wait_for_matrix_observation_test_hook(&handle.session_id).await;
        match observation.inspection {
            PendingToolApprovalInspection::Waiting(current_handle) => {
                let current_request = observation.request.unwrap_or_else(|| {
                    Self::control_request_record_from_pending_handle(&current_handle)
                });
                match Self::match_pending_tool_approval_handle(&current_handle, handle) {
                    PendingToolApprovalHandleAdmission::Matched {
                        task_id: Some(_), ..
                    } => Ok(PendingControlRequestHandleInspectionMatrix::Current {
                        request: current_request,
                        current_handle,
                    }),
                    PendingToolApprovalHandleAdmission::Matched { task_id: None, .. } => Ok(
                        PendingControlRequestHandleInspectionMatrix::MissingSnapshot {
                            request: current_request,
                            current_handle,
                        },
                    ),
                    PendingToolApprovalHandleAdmission::Stale { .. } => {
                        Ok(PendingControlRequestHandleInspectionMatrix::StaleHandle {
                            current_request,
                            current_handle,
                        })
                    }
                }
            }
            PendingToolApprovalInspection::NotWaiting => {
                Ok(PendingControlRequestHandleInspectionMatrix::NotWaiting {
                    request: observation.request,
                })
            }
            PendingToolApprovalInspection::Cancelled { task_id } => {
                Ok(PendingControlRequestHandleInspectionMatrix::Cancelled {
                    request: observation.request,
                    task_id,
                })
            }
        }
    }

    pub async fn inspect_attach_reconnect_admission(
        &self,
        session_id: &SessionId,
    ) -> Result<AttachReconnectAdmissionInspection> {
        Ok(Self::attach_reconnect_admission_from_boundary(
            self.inspect_session_control_boundary(session_id).await?,
        ))
    }

    pub async fn inspect_claim_aware_reconnect_admission(
        &self,
        session_id: &SessionId,
    ) -> Result<ClaimAwareReconnectAdmissionInspection> {
        Ok(self.claim_aware_reconnect_admission_from_boundary(
            self.inspect_session_control_boundary(session_id).await?,
        ))
    }

    pub async fn inspect_attached_reconnect_handle(
        &self,
        attached_handle: &AttachedReconnectHandle,
    ) -> Result<AttachedReconnectHandleInspection> {
        let observation = self
            .observe_session_control(&attached_handle.live.session_id)
            .await?;
        Ok(Self::attached_reconnect_handle_inspection_from_observation(
            attached_handle,
            &observation,
        ))
    }

    pub async fn attempt_interrupt_attached_reconnect_session(
        &self,
        attached_handle: &AttachedReconnectHandle,
        reason: String,
    ) -> Result<AttachedReconnectInterruptAttemptResult> {
        Ok(
            match self
                .attempt_attached_reconnect_action(
                    attached_handle,
                    AttachedReconnectAction::Interrupt { reason },
                )
                .await?
            {
                AttachedReconnectActionAttemptResult::Interrupted(cancelled) => {
                    AttachedReconnectInterruptAttemptResult::Interrupted(cancelled)
                }
                AttachedReconnectActionAttemptResult::Blocked(blocked) => {
                    AttachedReconnectInterruptAttemptResult::Blocked(blocked)
                }
                other => unreachable!(
                    "interrupt attached reconnect action returned incompatible result: {:?}",
                    other
                ),
            },
        )
    }

    pub async fn attempt_cancel_attached_reconnect_after_current_turn(
        &self,
        attached_handle: &AttachedReconnectHandle,
        reason: String,
    ) -> Result<AttachedReconnectDeferredCancelAttemptResult> {
        Ok(
            match self
                .attempt_attached_reconnect_action(
                    attached_handle,
                    AttachedReconnectAction::DeferredCancel { reason },
                )
                .await?
            {
                AttachedReconnectActionAttemptResult::Queued => {
                    AttachedReconnectDeferredCancelAttemptResult::Queued
                }
                AttachedReconnectActionAttemptResult::Blocked(blocked) => {
                    AttachedReconnectDeferredCancelAttemptResult::Blocked(blocked)
                }
                other => unreachable!(
                    "deferred cancel attached reconnect action returned incompatible result: {:?}",
                    other
                ),
            },
        )
    }

    pub async fn attempt_release_attached_reconnect_handle(
        &self,
        attached_handle: &AttachedReconnectHandle,
    ) -> Result<AttachedReconnectReleaseAttemptResult> {
        Ok(
            match self
                .attempt_attached_reconnect_action(
                    attached_handle,
                    AttachedReconnectAction::Release,
                )
                .await?
            {
                AttachedReconnectActionAttemptResult::Released => {
                    AttachedReconnectReleaseAttemptResult::Released
                }
                AttachedReconnectActionAttemptResult::Blocked(blocked) => {
                    AttachedReconnectReleaseAttemptResult::Blocked(blocked)
                }
                other => unreachable!(
                    "release attached reconnect action returned incompatible result: {:?}",
                    other
                ),
            },
        )
    }

    pub async fn attempt_attached_reconnect_action(
        &self,
        attached_handle: &AttachedReconnectHandle,
        action: AttachedReconnectAction,
    ) -> Result<AttachedReconnectActionAttemptResult> {
        let inspection = self
            .inspect_attached_reconnect_handle(attached_handle)
            .await?;
        Ok(match inspection {
            AttachedReconnectHandleInspection::CurrentOwner(current_handle) => match action {
                AttachedReconnectAction::Interrupt { reason } => {
                    AttachedReconnectActionAttemptResult::Interrupted(
                        self.interrupt_attached_reconnect_session(&current_handle, reason)
                            .await?,
                    )
                }
                AttachedReconnectAction::DeferredCancel { reason } => {
                    self.cancel_attached_reconnect_after_current_turn(&current_handle, reason)?;
                    AttachedReconnectActionAttemptResult::Queued
                }
                AttachedReconnectAction::Release => {
                    #[cfg(test)]
                    run_attached_reconnect_release_attempt_test_hook(self, &current_handle);
                    let released = self.release_attach_reconnect_claim(&current_handle.claim);
                    if released {
                        AttachedReconnectActionAttemptResult::Released
                    } else {
                        AttachedReconnectActionAttemptResult::Blocked(
                            self.inspect_attached_reconnect_handle(&current_handle)
                                .await?,
                        )
                    }
                }
            },
            blocked => AttachedReconnectActionAttemptResult::Blocked(blocked),
        })
    }

    pub async fn attach_reconnect_session(
        &self,
        session_id: &SessionId,
    ) -> Result<AttachReconnectAttemptResult> {
        let admission = self.inspect_attach_reconnect_admission(session_id).await?;
        Ok(match admission {
            AttachReconnectAdmissionInspection::Attachable(handle) => {
                match self.claim_reconnect_ownership(&handle) {
                    ReconnectOwnershipClaimResult::Claimed(claim) => {
                        AttachReconnectAttemptResult::Attached(AttachedReconnectHandle {
                            live: handle,
                            claim,
                        })
                    }
                    ReconnectOwnershipClaimResult::Conflict(conflict) => {
                        AttachReconnectAttemptResult::OwnershipConflict(conflict)
                    }
                    ReconnectOwnershipClaimResult::RequiresReinspection => self
                        .inspect_attach_reconnect_admission(session_id)
                        .await
                        .map(Self::blocked_attach_reconnect_attempt_from_admission)?,
                }
            }
            AttachReconnectAdmissionInspection::BlockedByWaitingForApproval(handle) => {
                AttachReconnectAttemptResult::BlockedByWaitingForApproval(handle)
            }
            AttachReconnectAdmissionInspection::Cancelled(boundary) => {
                AttachReconnectAttemptResult::Cancelled(boundary)
            }
            AttachReconnectAdmissionInspection::BlockedByTerminalizing(handle) => {
                AttachReconnectAttemptResult::BlockedByTerminalizing(handle)
            }
            AttachReconnectAdmissionInspection::Completed(boundary) => {
                AttachReconnectAttemptResult::Completed(boundary)
            }
            AttachReconnectAdmissionInspection::Failed(boundary) => {
                AttachReconnectAttemptResult::Failed(boundary)
            }
            AttachReconnectAdmissionInspection::TimedOut(boundary) => {
                AttachReconnectAttemptResult::TimedOut(boundary)
            }
            AttachReconnectAdmissionInspection::Missing => AttachReconnectAttemptResult::Missing,
        })
    }

    #[instrument(skip(self, profile))]
    pub async fn approve_pending_tool_approval_handle(
        &self,
        handle: &PendingToolApprovalHandle,
        profile: AgentProfile,
    ) -> Result<SessionHandle> {
        let current_call_id = self
            .resolve_pending_tool_approval_handle_call_id(handle)
            .await?;
        self.approve_pending_tool_call(handle.session_id.clone(), current_call_id, profile)
            .await
    }

    #[instrument(skip(self, handle, profile))]
    pub async fn deny_pending_tool_approval_handle(
        &self,
        handle: &PendingToolApprovalHandle,
        reason: String,
        profile: AgentProfile,
    ) -> Result<SessionHandle> {
        let current_call_id = self
            .resolve_pending_tool_approval_handle_call_id(handle)
            .await?;
        self.deny_pending_tool_call(handle.session_id.clone(), current_call_id, reason, profile)
            .await
    }

    async fn resolve_pending_tool_approval_handle_call_id(
        &self,
        handle: &PendingToolApprovalHandle,
    ) -> Result<ToolCallId> {
        let current_handle = match self
            .inspect_pending_tool_approval(&handle.session_id)
            .await?
        {
            PendingToolApprovalInspection::Waiting(current_handle) => current_handle,
            PendingToolApprovalInspection::NotWaiting => {
                bail!("session has no pending tool approval");
            }
            PendingToolApprovalInspection::Cancelled { .. } => {
                bail!("session is cancelled");
            }
        };
        match Self::match_pending_tool_approval_handle(&current_handle, handle) {
            PendingToolApprovalHandleAdmission::Matched {
                current_call_id,
                task_id: Some(_),
                ..
            } => Ok(current_call_id),
            PendingToolApprovalHandleAdmission::Matched { task_id: None, .. } => {
                bail!("pending approval session is missing snapshot");
            }
            PendingToolApprovalHandleAdmission::Stale {
                current_request_id,
                current_call_id,
            } => {
                if let Some(current_request_id) = current_request_id {
                    bail!(
                        "pending tool approval handle mismatch: expected current request id `{}`",
                        current_request_id.0
                    );
                }
                bail!(
                    "pending tool approval handle mismatch: expected current call id `{}`",
                    current_call_id.0
                );
            }
        }
    }

    fn match_pending_tool_approval_handle(
        current_handle: &PendingToolApprovalHandle,
        inspected_handle: &PendingToolApprovalHandle,
    ) -> PendingToolApprovalHandleAdmission {
        let matches = match (
            current_handle.pending_approval.request_id.as_ref(),
            inspected_handle.pending_approval.request_id.as_ref(),
        ) {
            (Some(current_request_id), Some(inspected_request_id)) => {
                current_request_id == inspected_request_id
            }
            _ => {
                current_handle.pending_approval.call.id == inspected_handle.pending_approval.call.id
            }
        };
        if matches {
            PendingToolApprovalHandleAdmission::Matched {
                current_request_id: current_handle.pending_approval.request_id.clone(),
                current_call_id: current_handle.pending_approval.call.id.clone(),
                task_id: current_handle.task_id.clone(),
            }
        } else {
            PendingToolApprovalHandleAdmission::Stale {
                current_request_id: current_handle.pending_approval.request_id.clone(),
                current_call_id: current_handle.pending_approval.call.id.clone(),
            }
        }
    }

    fn attach_reconnect_admission_from_boundary(
        boundary: SessionControlBoundaryInspection,
    ) -> AttachReconnectAdmissionInspection {
        match boundary {
            SessionControlBoundaryInspection::Attached(handle) => {
                AttachReconnectAdmissionInspection::Attachable(handle)
            }
            SessionControlBoundaryInspection::WaitingForApproval(handle) => {
                AttachReconnectAdmissionInspection::BlockedByWaitingForApproval(handle)
            }
            SessionControlBoundaryInspection::Cancelled(boundary) => {
                AttachReconnectAdmissionInspection::Cancelled(boundary)
            }
            SessionControlBoundaryInspection::Terminalizing(handle) => {
                AttachReconnectAdmissionInspection::BlockedByTerminalizing(handle)
            }
            SessionControlBoundaryInspection::Completed(boundary) => {
                AttachReconnectAdmissionInspection::Completed(boundary)
            }
            SessionControlBoundaryInspection::Failed(boundary) => {
                AttachReconnectAdmissionInspection::Failed(boundary)
            }
            SessionControlBoundaryInspection::TimedOut(boundary) => {
                AttachReconnectAdmissionInspection::TimedOut(boundary)
            }
            SessionControlBoundaryInspection::Missing => {
                AttachReconnectAdmissionInspection::Missing
            }
        }
    }

    fn claim_aware_reconnect_admission_from_boundary(
        &self,
        boundary: SessionControlBoundaryInspection,
    ) -> ClaimAwareReconnectAdmissionInspection {
        match boundary {
            SessionControlBoundaryInspection::Attached(handle) => {
                self.current_reconnect_ownership_conflict(&handle).map_or(
                    ClaimAwareReconnectAdmissionInspection::Attachable(handle),
                    ClaimAwareReconnectAdmissionInspection::OwnershipConflict,
                )
            }
            SessionControlBoundaryInspection::WaitingForApproval(handle) => {
                ClaimAwareReconnectAdmissionInspection::BlockedByWaitingForApproval(handle)
            }
            SessionControlBoundaryInspection::Cancelled(boundary) => {
                ClaimAwareReconnectAdmissionInspection::Cancelled(boundary)
            }
            SessionControlBoundaryInspection::Terminalizing(handle) => {
                ClaimAwareReconnectAdmissionInspection::BlockedByTerminalizing(handle)
            }
            SessionControlBoundaryInspection::Completed(boundary) => {
                ClaimAwareReconnectAdmissionInspection::Completed(boundary)
            }
            SessionControlBoundaryInspection::Failed(boundary) => {
                ClaimAwareReconnectAdmissionInspection::Failed(boundary)
            }
            SessionControlBoundaryInspection::TimedOut(boundary) => {
                ClaimAwareReconnectAdmissionInspection::TimedOut(boundary)
            }
            SessionControlBoundaryInspection::Missing => {
                ClaimAwareReconnectAdmissionInspection::Missing
            }
        }
    }

    fn attached_reconnect_handle_inspection_from_observation(
        attached_handle: &AttachedReconnectHandle,
        observation: &SessionControlObservation,
    ) -> AttachedReconnectHandleInspection {
        match &observation.boundary {
            SessionControlBoundaryInspection::Attached(current_live) => {
                if current_live.generation != attached_handle.live.generation
                    || current_live.task_id != attached_handle.live.task_id
                {
                    AttachedReconnectHandleInspection::StaleLiveGeneration(current_live.clone())
                } else {
                    match observation.reconnect_ownership.as_ref() {
                        Some(current_claim)
                            if current_claim.generation == attached_handle.claim.generation
                                && current_claim.task_id == attached_handle.live.task_id
                                && current_claim.claim_id == attached_handle.claim.claim_id =>
                        {
                            AttachedReconnectHandleInspection::CurrentOwner(attached_handle.clone())
                        }
                        Some(current_claim)
                            if current_claim.generation == current_live.generation
                                && current_claim.task_id == current_live.task_id =>
                        {
                            AttachedReconnectHandleInspection::Reclaimed(
                                ReconnectOwnershipConflict {
                                    session_id: current_live.session_id.clone(),
                                    task_id: current_live.task_id.clone(),
                                    generation: current_live.generation,
                                },
                            )
                        }
                        _ => AttachedReconnectHandleInspection::Released(current_live.clone()),
                    }
                }
            }
            SessionControlBoundaryInspection::WaitingForApproval(handle) => {
                AttachedReconnectHandleInspection::WaitingForApproval(handle.clone())
            }
            SessionControlBoundaryInspection::Cancelled(boundary) => {
                AttachedReconnectHandleInspection::Cancelled(boundary.clone())
            }
            SessionControlBoundaryInspection::Terminalizing(handle) => {
                AttachedReconnectHandleInspection::Terminalizing(handle.clone())
            }
            SessionControlBoundaryInspection::Completed(boundary) => {
                AttachedReconnectHandleInspection::Completed(boundary.clone())
            }
            SessionControlBoundaryInspection::Failed(boundary) => {
                AttachedReconnectHandleInspection::Failed(boundary.clone())
            }
            SessionControlBoundaryInspection::TimedOut(boundary) => {
                AttachedReconnectHandleInspection::TimedOut(boundary.clone())
            }
            SessionControlBoundaryInspection::Missing => AttachedReconnectHandleInspection::Missing,
        }
    }

    async fn observe_session_control(
        &self,
        session_id: &SessionId,
    ) -> Result<SessionControlObservation> {
        let mut live_cancelled_task_id = None;
        let mut live_cancelled_generation = None;
        let live_boundary = match self.inspect_live_session_attach(session_id) {
            LiveSessionAttachResult::Attached(handle) => {
                Some(SessionControlBoundaryInspection::Attached(handle))
            }
            LiveSessionAttachResult::Cancelled {
                task_id,
                generation,
            } => {
                live_cancelled_task_id = Some(task_id);
                live_cancelled_generation = Some(generation);
                None
            }
            LiveSessionAttachResult::Terminalizing {
                task_id,
                generation,
            } => Some(SessionControlBoundaryInspection::Terminalizing(
                LiveSessionHandle {
                    session_id: session_id.clone(),
                    task_id,
                    generation,
                },
            )),
            LiveSessionAttachResult::NotLive => None,
        };

        let record = self.session_store.resume(session_id).await?;
        let boundary = if let Some(boundary) = live_boundary {
            boundary
        } else if let Some(snapshot) = record.latest_snapshot.as_ref() {
            if snapshot.state == ExecutionState::Cancelled {
                SessionControlBoundaryInspection::Cancelled(CancelledSessionBoundary {
                    session_id: session_id.clone(),
                    task_id: snapshot.task_id.clone(),
                    live_generation: live_cancelled_generation,
                    final_output: snapshot.final_output.clone(),
                })
            } else if let Some(generation) = live_cancelled_generation {
                let task_id = live_cancelled_task_id
                    .or_else(|| {
                        record
                            .latest_snapshot
                            .as_ref()
                            .map(|snapshot| snapshot.task_id.clone())
                    })
                    .ok_or_else(|| anyhow!("cancelled live session is missing task id"))?;
                SessionControlBoundaryInspection::Cancelled(CancelledSessionBoundary {
                    session_id: session_id.clone(),
                    task_id,
                    live_generation: Some(generation),
                    final_output: Some("session cancelled".to_string()),
                })
            } else if let Some(pending_approval) = record.resumed_context().pending_tool_approval {
                SessionControlBoundaryInspection::WaitingForApproval(PendingToolApprovalHandle {
                    session_id: session_id.clone(),
                    task_id: record
                        .latest_snapshot
                        .as_ref()
                        .map(|snapshot| snapshot.task_id.clone()),
                    pending_approval,
                })
            } else {
                let boundary = PersistedTerminalSessionBoundary {
                    session_id: session_id.clone(),
                    task_id: snapshot.task_id.clone(),
                    final_output: snapshot.final_output.clone(),
                };
                match snapshot.state {
                    ExecutionState::Completed => {
                        SessionControlBoundaryInspection::Completed(boundary)
                    }
                    ExecutionState::Failed => SessionControlBoundaryInspection::Failed(boundary),
                    ExecutionState::TimedOut => {
                        SessionControlBoundaryInspection::TimedOut(boundary)
                    }
                    ExecutionState::Idle
                    | ExecutionState::Running
                    | ExecutionState::WaitingForApproval
                    | ExecutionState::RunningTool
                    | ExecutionState::Cancelled => SessionControlBoundaryInspection::Missing,
                }
            }
        } else if let Some(generation) = live_cancelled_generation {
            let task_id = live_cancelled_task_id
                .ok_or_else(|| anyhow!("cancelled live session is missing task id"))?;
            SessionControlBoundaryInspection::Cancelled(CancelledSessionBoundary {
                session_id: session_id.clone(),
                task_id,
                live_generation: Some(generation),
                final_output: Some("session cancelled".to_string()),
            })
        } else if let Some(pending_approval) = record.resumed_context().pending_tool_approval {
            SessionControlBoundaryInspection::WaitingForApproval(PendingToolApprovalHandle {
                session_id: session_id.clone(),
                task_id: record
                    .latest_snapshot
                    .as_ref()
                    .map(|snapshot| snapshot.task_id.clone()),
                pending_approval,
            })
        } else {
            SessionControlBoundaryInspection::Missing
        };
        let reconnect_ownership = self.current_reconnect_ownership_state(session_id);
        let claim_aware_boundary =
            self.claim_aware_reconnect_admission_from_boundary(boundary.clone());
        Ok(SessionControlObservation {
            record,
            boundary,
            claim_aware_boundary,
            reconnect_ownership,
        })
    }

    async fn observe_pending_tool_approval(
        &self,
        session_id: &SessionId,
    ) -> Result<PendingToolApprovalObservation> {
        let record = self.session_store.resume(session_id).await?;
        let inspection = if let Some(snapshot) = record.latest_snapshot.as_ref()
            && snapshot.state == ExecutionState::Cancelled
        {
            PendingToolApprovalInspection::Cancelled {
                task_id: snapshot.task_id.clone(),
            }
        } else if let Some(pending_approval) = record.resumed_context().pending_tool_approval {
            PendingToolApprovalInspection::Waiting(PendingToolApprovalHandle {
                session_id: session_id.clone(),
                task_id: record
                    .latest_snapshot
                    .as_ref()
                    .map(|snapshot| snapshot.task_id.clone()),
                pending_approval,
            })
        } else {
            PendingToolApprovalInspection::NotWaiting
        };
        let request = match &inspection {
            PendingToolApprovalInspection::Waiting(handle) => {
                Some(Self::control_request_record_from_pending_handle(handle))
            }
            PendingToolApprovalInspection::NotWaiting
            | PendingToolApprovalInspection::Cancelled { .. } => record.inspect_control_request(),
        };
        Ok(PendingToolApprovalObservation {
            request,
            inspection,
        })
    }

    fn control_request_from_session_observation(
        session_id: &SessionId,
        record: &SessionRecord,
        boundary: &SessionControlBoundaryInspection,
    ) -> Option<ControlRequestRecord> {
        match boundary {
            SessionControlBoundaryInspection::WaitingForApproval(handle) => {
                Some(Self::control_request_record_from_pending_handle(handle))
            }
            SessionControlBoundaryInspection::Cancelled(boundary) => {
                if let Some(control_request) = record.inspect_control_request().filter(|request| {
                    request.kind == ControlRequestKind::ToolApproval
                        && matches!(
                            request.summary,
                            Some(ControlRequestResolutionSummary::Cancelled { .. })
                        )
                }) {
                    return Some(control_request);
                }

                let request_id = record
                    .latest_snapshot
                    .as_ref()
                    .map(|snapshot| {
                        ControlRequestId::fallback_session_cancel(
                            &snapshot.session_id,
                            snapshot.seq,
                        )
                    })
                    .unwrap_or_else(|| ControlRequestId::fallback_session_cancel(session_id, 0));
                let reason = record
                    .inspect_control_request()
                    .and_then(|request| match request.summary {
                        Some(xagents_core::ControlRequestResolutionSummary::Cancelled {
                            reason,
                        }) => reason,
                        Some(xagents_core::ControlRequestResolutionSummary::Approved)
                        | Some(xagents_core::ControlRequestResolutionSummary::Denied { .. }) => {
                            None
                        }
                        None => None,
                    })
                    .or_else(|| {
                        boundary.final_output.as_deref().and_then(|output| {
                            output
                                .strip_prefix("session cancelled: ")
                                .map(str::to_string)
                        })
                    });
                Some(ControlRequestRecord::cancelled_session(
                    request_id,
                    boundary.session_id.clone(),
                    boundary.task_id.clone(),
                    boundary.live_generation,
                    reason,
                ))
            }
            SessionControlBoundaryInspection::Attached(_)
            | SessionControlBoundaryInspection::Terminalizing(_)
            | SessionControlBoundaryInspection::Completed(_)
            | SessionControlBoundaryInspection::Failed(_)
            | SessionControlBoundaryInspection::TimedOut(_)
            | SessionControlBoundaryInspection::Missing => record.inspect_control_request(),
        }
    }

    fn control_request_record_from_pending_handle(
        handle: &PendingToolApprovalHandle,
    ) -> ControlRequestRecord {
        ControlRequestRecord::pending_tool_approval(
            handle.session_id.clone(),
            handle.task_id.clone(),
            &handle.pending_approval,
        )
    }

    fn control_request_boundary_matrix_from_claim_aware_reconnect_admission(
        inspection: ClaimAwareReconnectAdmissionInspection,
    ) -> ControlRequestBoundaryMatrix {
        match inspection {
            ClaimAwareReconnectAdmissionInspection::Attachable(handle) => {
                ControlRequestBoundaryMatrix::Attachable(handle)
            }
            ClaimAwareReconnectAdmissionInspection::OwnershipConflict(conflict) => {
                ControlRequestBoundaryMatrix::OwnershipConflict(conflict)
            }
            ClaimAwareReconnectAdmissionInspection::BlockedByWaitingForApproval(handle) => {
                ControlRequestBoundaryMatrix::WaitingForApproval(handle)
            }
            ClaimAwareReconnectAdmissionInspection::BlockedByTerminalizing(handle) => {
                ControlRequestBoundaryMatrix::Terminalizing(handle)
            }
            ClaimAwareReconnectAdmissionInspection::Cancelled(boundary) => {
                ControlRequestBoundaryMatrix::Cancelled(boundary)
            }
            ClaimAwareReconnectAdmissionInspection::Completed(boundary) => {
                ControlRequestBoundaryMatrix::Completed(boundary)
            }
            ClaimAwareReconnectAdmissionInspection::Failed(boundary) => {
                ControlRequestBoundaryMatrix::Failed(boundary)
            }
            ClaimAwareReconnectAdmissionInspection::TimedOut(boundary) => {
                ControlRequestBoundaryMatrix::TimedOut(boundary)
            }
            ClaimAwareReconnectAdmissionInspection::Missing => {
                ControlRequestBoundaryMatrix::Missing
            }
        }
    }

    fn attached_reconnect_action_availability_from_boundary(
        boundary: &AttachedReconnectHandleInspection,
    ) -> AttachedReconnectActionAvailability {
        match boundary {
            AttachedReconnectHandleInspection::CurrentOwner(_) => {
                AttachedReconnectActionAvailability::Available
            }
            blocked => AttachedReconnectActionAvailability::Blocked(blocked.clone()),
        }
    }

    fn blocked_attach_reconnect_attempt_from_admission(
        inspection: AttachReconnectAdmissionInspection,
    ) -> AttachReconnectAttemptResult {
        match inspection {
            AttachReconnectAdmissionInspection::Attachable(_) => {
                panic!("attachable admission must be converted through attach_reconnect_session");
            }
            AttachReconnectAdmissionInspection::BlockedByWaitingForApproval(handle) => {
                AttachReconnectAttemptResult::BlockedByWaitingForApproval(handle)
            }
            AttachReconnectAdmissionInspection::BlockedByTerminalizing(handle) => {
                AttachReconnectAttemptResult::BlockedByTerminalizing(handle)
            }
            AttachReconnectAdmissionInspection::Cancelled(boundary) => {
                AttachReconnectAttemptResult::Cancelled(boundary)
            }
            AttachReconnectAdmissionInspection::Completed(boundary) => {
                AttachReconnectAttemptResult::Completed(boundary)
            }
            AttachReconnectAdmissionInspection::Failed(boundary) => {
                AttachReconnectAttemptResult::Failed(boundary)
            }
            AttachReconnectAdmissionInspection::TimedOut(boundary) => {
                AttachReconnectAttemptResult::TimedOut(boundary)
            }
            AttachReconnectAdmissionInspection::Missing => AttachReconnectAttemptResult::Missing,
        }
    }

    #[must_use]
    pub fn inspect_live_session(&self, session_id: &SessionId) -> LiveSessionAttachResult {
        self.inspect_live_session_attach(session_id)
    }

    #[must_use]
    pub fn attach_live_session(&self, session_id: &SessionId) -> Option<LiveSessionHandle> {
        match self.inspect_live_session(session_id) {
            LiveSessionAttachResult::Attached(handle) => Some(handle),
            LiveSessionAttachResult::NotLive
            | LiveSessionAttachResult::Cancelled { .. }
            | LiveSessionAttachResult::Terminalizing { .. } => None,
        }
    }

    fn cancelled_handle(&self, session_id: SessionId, task_id: TaskId) -> SessionHandle {
        SessionHandle {
            session_id,
            task_id,
            final_output: "session cancelled".to_string(),
            state: ExecutionState::Cancelled,
        }
    }

    #[instrument(skip(self))]
    pub async fn cancel_session(
        &self,
        session_id: SessionId,
        reason: String,
    ) -> Result<SessionHandle> {
        self.run_session_cancel_resolution(session_id, reason, None, None)
            .await
    }

    #[instrument(skip(self, live_handle))]
    pub async fn interrupt_live_session(
        &self,
        live_handle: &LiveSessionHandle,
        reason: String,
    ) -> Result<SessionHandle> {
        self.run_session_cancel_resolution(
            live_handle.session_id.clone(),
            reason,
            Some(live_handle.generation),
            None,
        )
        .await
    }

    #[instrument(skip(self, live_handle))]
    pub fn cancel_after_current_turn(
        &self,
        live_handle: &LiveSessionHandle,
        reason: String,
    ) -> Result<()> {
        self.enqueue_deferred_live_session_command(
            live_handle,
            RuntimeCommand::cancel_session(live_handle.session_id.clone(), reason),
        )
    }

    #[instrument(skip(self, attached_handle))]
    pub fn cancel_attached_reconnect_after_current_turn(
        &self,
        attached_handle: &AttachedReconnectHandle,
        reason: String,
    ) -> Result<()> {
        self.validate_reconnect_claim_action(attached_handle, "queue deferred cancel")?;
        self.enqueue_deferred_live_session_command(
            &attached_handle.live,
            RuntimeCommand::cancel_session(attached_handle.live.session_id.clone(), reason),
        )
    }

    #[instrument(skip(self, attached_handle))]
    pub async fn interrupt_attached_reconnect_session(
        &self,
        attached_handle: &AttachedReconnectHandle,
        reason: String,
    ) -> Result<SessionHandle> {
        self.validate_reconnect_claim_action(attached_handle, "interrupt")?;
        self.run_session_cancel_resolution(
            attached_handle.live.session_id.clone(),
            reason,
            Some(attached_handle.live.generation),
            None,
        )
        .await
    }

    async fn prepare_session_cancel_resolution(
        &self,
        session_id: SessionId,
        expected_generation: Option<u64>,
        session_bookkeeping: Option<SessionBookkeeping>,
    ) -> Result<PreparedSessionCancelResolution> {
        let running_cancellation = self.running_tool_cancellation(&session_id);
        let record = self.session_store.resume(&session_id).await?;
        let snapshot = record.latest_snapshot.as_ref();
        let live_session = self.prepare_live_session_cancel(
            &session_id,
            expected_generation,
            running_cancellation.is_some(),
            snapshot.map(|snapshot| snapshot.state.clone()),
        )?;
        let task_id = snapshot
            .map(|snapshot| snapshot.task_id.clone())
            .or_else(|| live_session.as_ref().map(|live| live.task_id.clone()))
            .ok_or_else(|| anyhow!("cannot cancel session without snapshot"))?;
        if let Some(snapshot) =
            snapshot.filter(|snapshot| snapshot.state == ExecutionState::Cancelled)
        {
            return Ok(PreparedSessionCancelResolution::AlreadyCancelled(
                SessionHandle {
                    session_id,
                    task_id,
                    final_output: snapshot
                        .final_output
                        .clone()
                        .unwrap_or_else(|| "session cancelled".to_string()),
                    state: ExecutionState::Cancelled,
                },
            ));
        }
        let persisted_turns_completed = snapshot.map_or(0, |snapshot| snapshot.turns_completed);
        let persisted_last_compaction_seq =
            snapshot.and_then(|snapshot| snapshot.last_compaction_seq);
        Ok(PreparedSessionCancelResolution::Pending(
            PendingSessionCancelResolution {
                session_id,
                task_id,
                events: record.events,
                turns_completed: session_bookkeeping.map_or(persisted_turns_completed, |current| {
                    current.turns_completed.max(persisted_turns_completed)
                }),
                last_compaction_seq: session_bookkeeping.map_or(
                    persisted_last_compaction_seq,
                    |current| {
                        current
                            .last_compaction_seq
                            .max(persisted_last_compaction_seq)
                    },
                ),
                running_cancellation,
            },
        ))
    }

    async fn finish_session_cancel_resolution(
        &self,
        mut prepared: PendingSessionCancelResolution,
        reason: String,
    ) -> Result<SessionHandle> {
        if let Some(running_cancellation) = prepared.running_cancellation.take() {
            running_cancellation.cancel();
        }
        self.persist_event(
            &prepared.session_id,
            &mut prepared.events,
            ExecutionEvent::SessionCancelled {
                reason: reason.clone(),
            },
        )
        .await?;
        let final_output = format!("session cancelled: {reason}");
        let snapshot_seq = prepared.events.len() as u64 + 1;
        self.session_store
            .snapshot(&SessionSnapshot {
                session_id: prepared.session_id.clone(),
                task_id: prepared.task_id.clone(),
                seq: snapshot_seq,
                turns_completed: prepared.turns_completed,
                last_compaction_seq: prepared.last_compaction_seq,
                state: ExecutionState::Cancelled,
                final_output: Some(final_output.clone()),
                pending_approval: None,
                events_written: snapshot_seq,
            })
            .await?;
        let snapshotted = ExecutionEvent::SessionSnapshotted { seq: snapshot_seq };
        self.session_store
            .append(&prepared.session_id, &snapshotted)
            .await?;
        Ok(SessionHandle {
            session_id: prepared.session_id,
            task_id: prepared.task_id,
            final_output,
            state: ExecutionState::Cancelled,
        })
    }

    async fn run_session_cancel_resolution(
        &self,
        session_id: SessionId,
        reason: String,
        expected_generation: Option<u64>,
        session_bookkeeping: Option<SessionBookkeeping>,
    ) -> Result<SessionHandle> {
        let _cancel_resolution_lock = self.lock_session_cancel_resolution(&session_id).await;
        match self
            .prepare_session_cancel_resolution(session_id, expected_generation, session_bookkeeping)
            .await?
        {
            PreparedSessionCancelResolution::AlreadyCancelled(handle) => Ok(handle),
            PreparedSessionCancelResolution::Pending(prepared) => {
                wait_for_session_cancel_resolution_test_hook(&prepared.session_id).await;
                self.finish_session_cancel_resolution(prepared, reason)
                    .await
            }
        }
    }

    fn pending_tool_approval(record: &SessionRecord) -> Result<PendingToolApproval> {
        if record
            .latest_snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.state == ExecutionState::Cancelled)
        {
            bail!("session is cancelled");
        }
        record
            .resumed_context()
            .pending_tool_approval
            .ok_or_else(|| anyhow!("session has no pending tool approval"))
    }

    async fn prepare_pending_tool_approval_resolution(
        &self,
        session_id: SessionId,
        selector: PendingToolApprovalResolutionSelector,
    ) -> Result<PreparedPendingToolApprovalResolution> {
        let record = self.session_store.resume(&session_id).await?;
        let pending = Self::pending_tool_approval(&record)?;
        match selector {
            PendingToolApprovalResolutionSelector::CallId(call_id) => {
                if pending.call.id != call_id {
                    bail!(
                        "pending tool approval call id mismatch: expected `{}`, got `{}`",
                        pending.call.id.0,
                        call_id.0
                    );
                }
            }
            PendingToolApprovalResolutionSelector::RequestId(request_id) => {
                let Some(current_request_id) = pending.request_id.as_ref() else {
                    bail!(
                        "pending tool approval request id is unavailable for legacy pending approval; use call id `{}` instead",
                        pending.call.id.0
                    );
                };
                if current_request_id != &request_id {
                    bail!(
                        "pending tool approval request id mismatch: expected `{}`, got `{}` for call id `{}`",
                        current_request_id.0,
                        request_id.0,
                        pending.call.id.0
                    );
                }
            }
        }

        let snapshot = record
            .latest_snapshot
            .as_ref()
            .ok_or_else(|| anyhow!("pending approval session is missing snapshot"))?;
        let task_id = snapshot.task_id.clone();
        let turns_completed = snapshot.turns_completed;
        let last_compacted_turns_completed = record
            .latest_compaction
            .as_ref()
            .map(|compaction| compaction.turns_compacted);
        let last_compaction_seq = snapshot.last_compaction_seq;

        Ok(PreparedPendingToolApprovalResolution {
            session_id,
            task_id,
            pending,
            events: record.events,
            turns_completed,
            last_compacted_turns_completed,
            last_compaction_seq,
        })
    }

    async fn finish_pending_tool_approval_resolution(
        &self,
        mut prepared: PreparedPendingToolApprovalResolution,
        final_state: ExecutionState,
        final_output: String,
        outcome: &'static str,
    ) -> Result<SessionHandle> {
        let turn_index = prepared.turn_index();
        let post_turn_outcome = self
            .record_turn_completed(
                &prepared.session_id,
                None,
                &mut prepared.events,
                PostTurnHookContext {
                    session_id: prepared.session_id.clone(),
                    actor: AgentRole::Worker,
                    turn_index,
                    outcome: outcome.to_string(),
                    continue_to_next: false,
                    tool: Some(Self::post_turn_tool_identity(&prepared.pending.call)),
                },
            )
            .await?;
        let mut final_state = final_state;
        let mut final_output = final_output;
        prepared.turns_completed += 1;
        match self
            .resolve_recorded_post_turn_outcome(
                &prepared.session_id,
                None,
                post_turn_outcome,
                &mut final_state,
                &mut final_output,
                SessionBookkeeping {
                    turns_completed: prepared.turns_completed,
                    last_compaction_seq: prepared.last_compaction_seq,
                },
            )
            .await
        {
            ResolvedPostTurnOutcome::Return(handle) => return Ok(handle),
            ResolvedPostTurnOutcome::Continue | ResolvedPostTurnOutcome::Break => {}
        }
        self.finalize_session(
            &prepared.session_id,
            &prepared.task_id,
            &mut prepared.events,
            final_state.clone(),
            final_output.clone(),
            prepared.turns_completed,
            &mut prepared.last_compacted_turns_completed,
            &mut prepared.last_compaction_seq,
        )
        .await?;
        Ok(SessionHandle {
            session_id: prepared.session_id,
            task_id: prepared.task_id,
            final_output,
            state: final_state,
        })
    }

    async fn run_pending_tool_approval_resolution(
        &self,
        session_id: SessionId,
        selector: PendingToolApprovalResolutionSelector,
        action: PendingToolApprovalResolutionAction,
        profile: AgentProfile,
    ) -> Result<SessionHandle> {
        self.validate_execution_profile(&profile)?;
        let mut prepared = self
            .prepare_pending_tool_approval_resolution(session_id, selector)
            .await?;
        match action {
            PendingToolApprovalResolutionAction::Approve => {
                if !profile
                    .tool_allowlist
                    .contains(&prepared.pending.call.tool_name)
                {
                    return Err(anyhow!(
                        "tool `{}` is not enabled in tool_allowlist",
                        prepared.pending.call.tool_name
                    ));
                }
                let worker_prompt = prepared.worker_prompt();
                let task_step_id = prepared.pending.task_step_id.clone();
                let trace_id = prepared.pending.trace_id.clone();
                let call = prepared.pending.call.clone();

                self.persist_event(
                    &prepared.session_id,
                    &mut prepared.events,
                    ExecutionEvent::ToolCallApproved {
                        trace_id: trace_id.clone(),
                        task_step_id: task_step_id.clone(),
                        call_id: call.id.clone(),
                    },
                )
                .await?;
                self.persist_event(
                    &prepared.session_id,
                    &mut prepared.events,
                    ExecutionEvent::ToolCallStarted {
                        trace_id: trace_id.clone(),
                        task_step_id: task_step_id.clone(),
                        call_id: call.id.clone(),
                        tool_name: call.tool_name.clone(),
                    },
                )
                .await?;

                let (tool_cancellation_handle, tool_cancellation) =
                    self.register_running_tool_cancellation(&prepared.session_id);
                let tool_context =
                    ToolContext::new(self.working_dir.clone()).with_cancellation(tool_cancellation);
                let streaming_tool = self.tool_supports_streaming(&call.tool_name);
                let tool_executor = Arc::clone(&self.tool_executor);
                let execution_result = if streaming_tool {
                    let mut output_stream = RuntimeToolOutputStream {
                        runtime: self,
                        session_id: &prepared.session_id,
                        events: &mut prepared.events,
                        trace_id: trace_id.clone(),
                        task_step_id: task_step_id.clone(),
                        call_id: call.id.clone(),
                    };
                    timeout(
                        Duration::from_secs(profile.timeout_secs),
                        tool_executor.execute_streaming(&call, &tool_context, &mut output_stream),
                    )
                    .await
                } else {
                    timeout(
                        Duration::from_secs(profile.timeout_secs),
                        tool_executor.execute(&call, &tool_context),
                    )
                    .await
                };
                self.clear_running_tool_cancellation(&prepared.session_id);
                if tool_cancellation_handle.is_cancelled() {
                    return Ok(self
                        .cancelled_handle(prepared.session_id.clone(), prepared.task_id.clone()));
                }

                let (final_output, final_state, outcome) = match execution_result {
                    Ok(Ok(tool_result)) if tool_result.success => {
                        if !streaming_tool
                            && let Some(stdout) = tool_result
                                .output
                                .get("stdout")
                                .and_then(|value| value.as_str())
                            && !stdout.trim().is_empty()
                        {
                            self.persist_event(
                                &prepared.session_id,
                                &mut prepared.events,
                                ExecutionEvent::ToolCallStdoutChunk {
                                    trace_id: trace_id.clone(),
                                    task_step_id: task_step_id.clone(),
                                    call_id: call.id.clone(),
                                    chunk: stdout.to_string(),
                                },
                            )
                            .await?;
                        }
                        self.persist_event(
                            &prepared.session_id,
                            &mut prepared.events,
                            ExecutionEvent::ToolCallCompleted {
                                trace_id: trace_id.clone(),
                                task_step_id: task_step_id.clone(),
                                call_id: call.id.clone(),
                                result: tool_result.clone(),
                            },
                        )
                        .await?;
                        let merged = merge_result(&worker_prompt, &tool_result);
                        self.persist_event(
                            &prepared.session_id,
                            &mut prepared.events,
                            ExecutionEvent::MessageMerged {
                                trace_id: trace_id.clone(),
                                task_step_id: task_step_id.clone(),
                                content: merged.clone(),
                            },
                        )
                        .await?;
                        if let Some(task_step_id) = &task_step_id {
                            self.persist_event(
                                &prepared.session_id,
                                &mut prepared.events,
                                ExecutionEvent::TaskStepCompleted {
                                    trace_id: trace_id.clone(),
                                    task_step_id: task_step_id.clone(),
                                    summary: merged.lines().next().unwrap_or_default().to_string(),
                                },
                            )
                            .await?;
                        }
                        (merged, ExecutionState::Completed, "completed")
                    }
                    Ok(Ok(tool_result))
                        if tool_result
                            .error
                            .as_ref()
                            .is_some_and(|error| error.kind == ToolErrorKind::Cancelled) =>
                    {
                        return Ok(self.cancelled_handle(
                            prepared.session_id.clone(),
                            prepared.task_id.clone(),
                        ));
                    }
                    Ok(Ok(tool_result)) => {
                        let error = tool_result.error.unwrap_or(ToolError {
                            kind: ToolErrorKind::ExecutionFailed,
                            message: "tool failed without explicit error".to_string(),
                        });
                        self.persist_tool_approval_failure(
                            &prepared.session_id,
                            &mut prepared.events,
                            trace_id.clone(),
                            task_step_id.clone(),
                            &call,
                            &error,
                        )
                        .await?;
                        (
                            format!("tool execution failed: {}", error.message),
                            ExecutionState::Failed,
                            "failed",
                        )
                    }
                    Ok(Err(error)) => {
                        let error = ToolError {
                            kind: ToolErrorKind::ExecutionFailed,
                            message: error.to_string(),
                        };
                        self.persist_tool_approval_failure(
                            &prepared.session_id,
                            &mut prepared.events,
                            trace_id.clone(),
                            task_step_id.clone(),
                            &call,
                            &error,
                        )
                        .await?;
                        (
                            format!("tool execution failed: {}", error.message),
                            ExecutionState::Failed,
                            "failed",
                        )
                    }
                    Err(_) => {
                        self.persist_event(
                            &prepared.session_id,
                            &mut prepared.events,
                            ExecutionEvent::SessionTimedOut,
                        )
                        .await?;
                        (
                            "task timed out".to_string(),
                            ExecutionState::TimedOut,
                            "timed_out",
                        )
                    }
                };

                self.finish_pending_tool_approval_resolution(
                    prepared,
                    final_state,
                    final_output,
                    outcome,
                )
                .await
            }
            PendingToolApprovalResolutionAction::Deny { reason } => {
                let turn_index = prepared.turn_index();
                let worker_prompt = prepared.worker_prompt();
                let worker_source_request = prepared.worker_source_request();

                self.persist_event(
                    &prepared.session_id,
                    &mut prepared.events,
                    ExecutionEvent::ToolCallDenied {
                        trace_id: prepared.pending.trace_id.clone(),
                        task_step_id: prepared.pending.task_step_id.clone(),
                        call_id: prepared.pending.call.id.clone(),
                        reason: reason.clone(),
                    },
                )
                .await?;

                let deny_observation = Self::permission_denied_observation(
                    &worker_source_request,
                    &prepared.pending.call.tool_name,
                    &reason,
                );
                let mut planner_rounds_used = Self::count_prior_planner_rounds(&prepared.events);
                let critic_reviews_used = Self::count_prior_critic_reviews(&prepared.events);
                let decision = self
                    .preplan_coordinator_turn(
                        CoordinatorTurn {
                            prompt: worker_prompt,
                            observation: CoordinatorObservation::PermissionDenied {
                                observation: deny_observation,
                            },
                        },
                        &profile,
                        0,
                        prepared.turns_completed,
                        0,
                        &mut planner_rounds_used,
                        critic_reviews_used,
                    )
                    .await;
                if let Some(PlannedTurn::PreparedCoordinator {
                    coordinator,
                    decision,
                }) = decision
                {
                    self.persist_event(
                        &prepared.session_id,
                        &mut prepared.events,
                        ExecutionEvent::CoordinatorObservationRecorded {
                            trace_id: decision.planning_trace_id.clone(),
                            task_step_id: None,
                            turn_index,
                            preplanned: decision.preplanned,
                            non_consuming_resumed: decision.non_consuming_resumed,
                            observation: Self::planner_observation_from_coordinator(
                                &coordinator.observation,
                            ),
                            control_plane_budget: decision.control_plane_budget.clone(),
                        },
                    )
                    .await?;
                    let mut turn_queue = VecDeque::new();
                    let mut active_queue = None;
                    let mut spawned_children = 0;
                    self.persist_coordinator_decision(
                        &prepared.session_id,
                        &mut prepared.events,
                        &mut turn_queue,
                        &mut active_queue,
                        &mut spawned_children,
                        turn_index,
                        &coordinator.prompt,
                        *decision,
                        AgentId::new(),
                        true,
                    )
                    .await?;
                }
                let final_output = format!("tool denied: {reason}");
                self.finish_pending_tool_approval_resolution(
                    prepared,
                    ExecutionState::Failed,
                    final_output,
                    "denied",
                )
                .await
            }
        }
    }

    #[instrument(skip(self, profile))]
    pub async fn approve_pending_tool_call(
        &self,
        session_id: SessionId,
        call_id: ToolCallId,
        profile: AgentProfile,
    ) -> Result<SessionHandle> {
        self.run_pending_tool_approval_resolution(
            session_id,
            PendingToolApprovalResolutionSelector::CallId(call_id),
            PendingToolApprovalResolutionAction::Approve,
            profile,
        )
        .await
    }

    #[instrument(skip(self, profile))]
    pub async fn approve_pending_tool_call_request_id(
        &self,
        session_id: SessionId,
        request_id: PendingToolApprovalId,
        profile: AgentProfile,
    ) -> Result<SessionHandle> {
        self.run_pending_tool_approval_resolution(
            session_id,
            PendingToolApprovalResolutionSelector::RequestId(request_id),
            PendingToolApprovalResolutionAction::Approve,
            profile,
        )
        .await
    }

    async fn persist_tool_approval_failure(
        &self,
        session_id: &SessionId,
        events: &mut Vec<ExecutionEvent>,
        trace_id: Option<PlanningTraceId>,
        task_step_id: Option<TaskStepId>,
        call: &ToolCall,
        error: &ToolError,
    ) -> Result<()> {
        self.persist_event(
            session_id,
            events,
            ExecutionEvent::ToolCallFailed {
                trace_id: trace_id.clone(),
                task_step_id: task_step_id.clone(),
                call_id: call.id.clone(),
                error: error.clone(),
            },
        )
        .await?;
        if let Some(task_step_id) = task_step_id {
            self.persist_event(
                session_id,
                events,
                ExecutionEvent::TaskStepFailed {
                    trace_id,
                    task_step_id,
                    reason: error.message.clone(),
                },
            )
            .await?;
        }
        Ok(())
    }

    #[instrument(skip(self, profile))]
    pub async fn deny_pending_tool_call(
        &self,
        session_id: SessionId,
        call_id: ToolCallId,
        reason: String,
        profile: AgentProfile,
    ) -> Result<SessionHandle> {
        self.run_pending_tool_approval_resolution(
            session_id,
            PendingToolApprovalResolutionSelector::CallId(call_id),
            PendingToolApprovalResolutionAction::Deny { reason },
            profile,
        )
        .await
    }

    #[instrument(skip(self, profile))]
    pub async fn deny_pending_tool_call_request_id(
        &self,
        session_id: SessionId,
        request_id: PendingToolApprovalId,
        reason: String,
        profile: AgentProfile,
    ) -> Result<SessionHandle> {
        self.run_pending_tool_approval_resolution(
            session_id,
            PendingToolApprovalResolutionSelector::RequestId(request_id),
            PendingToolApprovalResolutionAction::Deny { reason },
            profile,
        )
        .await
    }
}

impl Drop for SessionCancelResolutionGuard {
    fn drop(&mut self) {
        self.guard.take();
        if Arc::strong_count(&self.lock) != 2 {
            return;
        }
        let mut registry = self
            .registry
            .lock()
            .expect("session cancel resolution lock registry");
        if registry
            .get(&self.session_id)
            .is_some_and(|current| Arc::ptr_eq(current, &self.lock))
        {
            registry.remove(&self.session_id);
        }
    }
}

#[cfg(not(test))]
async fn wait_for_matrix_observation_test_hook(_session_id: &SessionId) {}

#[cfg(not(test))]
async fn wait_for_session_cancel_resolution_test_hook(_session_id: &SessionId) {}

#[cfg(not(test))]
async fn wait_for_live_session_command_boundary_test_hook(_session_id: &SessionId) {}

#[cfg(not(test))]
fn run_deferred_live_session_command_admission_test_hook(
    _runtime: &AgentRuntime,
    _live_handle: &LiveSessionHandle,
    _live_sessions: &mut HashMap<SessionId, LiveSessionState>,
) {
}

#[cfg(test)]
#[derive(Clone)]
struct MatrixObservationTestHook {
    session_id: SessionId,
    observed: Arc<tokio::sync::Notify>,
    release: Arc<tokio::sync::Notify>,
}

#[cfg(test)]
static MATRIX_OBSERVATION_TEST_HOOK: Mutex<Option<MatrixObservationTestHook>> = Mutex::new(None);

#[cfg(test)]
async fn wait_for_matrix_observation_test_hook(session_id: &SessionId) {
    let hook = {
        let mut guard = MATRIX_OBSERVATION_TEST_HOOK
            .lock()
            .expect("matrix observation test hook");
        if guard
            .as_ref()
            .is_some_and(|hook| hook.session_id == *session_id)
        {
            guard.take()
        } else {
            None
        }
    };
    if let Some(hook) = hook {
        hook.observed.notify_waiters();
        hook.release.notified().await;
    }
}

#[cfg(test)]
#[derive(Clone)]
struct SessionCancelResolutionTestHook {
    observed: Arc<tokio::sync::Notify>,
    release: Arc<tokio::sync::Notify>,
    armed: Arc<std::sync::atomic::AtomicBool>,
}

#[cfg(test)]
static SESSION_CANCEL_RESOLUTION_TEST_HOOKS: LazyLock<
    Mutex<HashMap<SessionId, SessionCancelResolutionTestHook>>,
> = LazyLock::new(|| Mutex::new(HashMap::new()));

#[cfg(test)]
#[derive(Clone)]
struct LiveSessionCommandBoundaryTestHook {
    observed: Arc<tokio::sync::Notify>,
    release: Arc<tokio::sync::Notify>,
    armed: Arc<std::sync::atomic::AtomicBool>,
}

#[cfg(test)]
static LIVE_SESSION_COMMAND_BOUNDARY_TEST_HOOKS: LazyLock<
    Mutex<HashMap<SessionId, LiveSessionCommandBoundaryTestHook>>,
> = LazyLock::new(|| Mutex::new(HashMap::new()));

#[cfg(test)]
async fn wait_for_session_cancel_resolution_test_hook(session_id: &SessionId) {
    let hook = {
        SESSION_CANCEL_RESOLUTION_TEST_HOOKS
            .lock()
            .expect("session cancel resolution test hook")
            .get(session_id)
            .cloned()
    };
    if let Some(hook) = hook
        && hook.armed.swap(false, Ordering::SeqCst)
    {
        hook.observed.notify_waiters();
        hook.release.notified().await;
    }
}

#[cfg(test)]
async fn wait_for_live_session_command_boundary_test_hook(session_id: &SessionId) {
    let hook = {
        LIVE_SESSION_COMMAND_BOUNDARY_TEST_HOOKS
            .lock()
            .expect("live session command boundary test hook")
            .get(session_id)
            .cloned()
    };
    if let Some(hook) = hook
        && hook.armed.swap(false, Ordering::SeqCst)
    {
        hook.observed.notify_waiters();
        hook.release.notified().await;
    }
}

#[cfg(test)]
#[derive(Clone)]
enum DeferredLiveSessionCommandAdmissionTestAction {
    UnregisterCurrent,
}

#[cfg(test)]
#[derive(Clone)]
struct DeferredLiveSessionCommandAdmissionTestHook {
    action: DeferredLiveSessionCommandAdmissionTestAction,
}

#[cfg(test)]
static DEFERRED_LIVE_SESSION_COMMAND_ADMISSION_TEST_HOOKS: LazyLock<
    Mutex<HashMap<SessionId, DeferredLiveSessionCommandAdmissionTestHook>>,
> = LazyLock::new(|| Mutex::new(HashMap::new()));

#[cfg(test)]
fn run_deferred_live_session_command_admission_test_hook(
    runtime: &AgentRuntime,
    live_handle: &LiveSessionHandle,
    live_sessions: &mut HashMap<SessionId, LiveSessionState>,
) {
    let hook = DEFERRED_LIVE_SESSION_COMMAND_ADMISSION_TEST_HOOKS
        .lock()
        .expect("deferred live session command admission test hook")
        .remove(&live_handle.session_id);
    let Some(hook) = hook else {
        return;
    };
    match hook.action {
        DeferredLiveSessionCommandAdmissionTestAction::UnregisterCurrent => {
            let lease = LiveSessionLease {
                generation: live_handle.generation,
            };
            if live_sessions
                .get(&live_handle.session_id)
                .is_some_and(|live| live.generation == lease.generation)
            {
                live_sessions.remove(&live_handle.session_id);
                runtime.clear_reconnect_ownership_for_generation(
                    &live_handle.session_id,
                    lease.generation,
                );
                runtime.clear_live_session_command_queue(&live_handle.session_id, lease);
            }
        }
    }
}

#[cfg(test)]
#[derive(Clone)]
enum AttachedReconnectReleaseAttemptTestAction {
    ReclaimSameGeneration,
}

#[cfg(test)]
#[derive(Clone)]
struct AttachedReconnectReleaseAttemptTestHook {
    action: AttachedReconnectReleaseAttemptTestAction,
}

#[cfg(test)]
static ATTACHED_RECONNECT_RELEASE_ATTEMPT_TEST_HOOKS: LazyLock<
    Mutex<HashMap<SessionId, AttachedReconnectReleaseAttemptTestHook>>,
> = LazyLock::new(|| Mutex::new(HashMap::new()));

#[cfg(test)]
fn run_attached_reconnect_release_attempt_test_hook(
    runtime: &AgentRuntime,
    attached_handle: &AttachedReconnectHandle,
) {
    let hook = ATTACHED_RECONNECT_RELEASE_ATTEMPT_TEST_HOOKS
        .lock()
        .expect("attached reconnect release attempt test hook")
        .remove(&attached_handle.live.session_id);
    let Some(hook) = hook else {
        return;
    };

    match hook.action {
        AttachedReconnectReleaseAttemptTestAction::ReclaimSameGeneration => {
            let mut reconnect_ownership = runtime
                .reconnect_ownership
                .lock()
                .expect("reconnect ownership registry");
            reconnect_ownership.insert(
                attached_handle.live.session_id.clone(),
                ReconnectOwnershipState {
                    generation: attached_handle.live.generation,
                    task_id: attached_handle.live.task_id.clone(),
                    claim_id: attached_handle.claim.claim_id + 1,
                },
            );
        }
    }
}

fn merge_result(input: &str, tool_result: &xagents_core::ToolResult) -> String {
    let stdout = tool_result
        .output
        .get("stdout")
        .and_then(|value| value.as_str())
        .or_else(|| {
            tool_result
                .output
                .get("content")
                .and_then(|value| value.as_str())
        })
        .unwrap_or_default()
        .trim()
        .to_string();
    if stdout.is_empty() {
        format!("completed task for input: {input}")
    } else {
        stdout
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Result;
    use async_trait::async_trait;
    use std::sync::Mutex;
    use tempfile::tempdir;
    use tokio::fs;
    use xagents_brains::{
        ActionProvider, BrainRegistry, KnowledgeProvider, ModelProvider, NullBrainProvider,
    };
    use xagents_core::{
        ControlRequestKind, ControlRequestRecord, ControlRequestResolutionSummary,
        ControlRequestState, ExecutionState, PlanControlKindHistoryEntry, PlanControlMetadata,
        ResumedAppendState, ToolPermissionLevel, ToolSpec,
    };
    use xagents_session::FileSessionStore;
    use xagents_tools::{BasicToolExecutor, ToolOutputStream};

    struct FixedPlannerRouter {
        instruction: String,
    }

    struct MultiStepPlannerRouter;
    struct MixedQueuePlannerRouter;
    struct ResumeQueueGuardRouter;
    struct DelegatingModelStepRouter;

    #[derive(Default)]
    struct ReplanningTestRouter {
        requests: Mutex<Vec<String>>,
    }

    struct FollowUpDirectiveModelProvider;
    struct AppendFollowUpDirectiveModelProvider;
    struct TypedPlannerArtifactModelProvider;
    struct TypedCriticReviewModelProvider;
    struct SlowCriticModelProvider;
    struct SlowPlannerRouter;
    struct PostTurnToolStopRouter;
    struct DirectiveActionProvider;
    struct DirectiveKnowledgeProvider;
    struct StreamingChunksToolExecutor;
    struct FailingStreamingChunksToolExecutor;
    struct BufferedToolExecutor;
    struct FailingPostTurnHook;
    struct DispatchingCancelSessionPostTurnHook {
        contexts: Mutex<Vec<PostTurnHookContext>>,
        reason: String,
    }
    struct RecordingPostTurnHook {
        contexts: Mutex<Vec<PostTurnHookContext>>,
        stop_after_worker_tool_turn: bool,
    }

    #[async_trait]
    impl PostTurnHook for FailingPostTurnHook {
        async fn after_turn(&self, context: &PostTurnHookContext) -> Result<PostTurnHookDecision> {
            if context.actor == AgentRole::Worker && context.tool.is_some() {
                Err(anyhow!("test post-turn hook failure"))
            } else {
                Ok(PostTurnHookDecision::Continue)
            }
        }
    }

    impl RecordingPostTurnHook {
        fn new(stop_after_worker_tool_turn: bool) -> Self {
            Self {
                contexts: Mutex::new(Vec::new()),
                stop_after_worker_tool_turn,
            }
        }

        fn snapshot(&self) -> Vec<PostTurnHookContext> {
            self.contexts.lock().expect("hook contexts").clone()
        }
    }

    #[async_trait]
    impl PostTurnHook for DispatchingCancelSessionPostTurnHook {
        async fn after_turn(&self, context: &PostTurnHookContext) -> Result<PostTurnHookDecision> {
            self.contexts
                .lock()
                .expect("hook contexts")
                .push(context.clone());
            if context.actor == AgentRole::Worker
                && context.continue_to_next
                && context.tool.is_some()
            {
                Ok(PostTurnHookDecision::DispatchCommand(
                    RuntimeCommand::cancel_session(context.session_id.clone(), self.reason.clone()),
                ))
            } else {
                Ok(PostTurnHookDecision::Continue)
            }
        }
    }

    impl DispatchingCancelSessionPostTurnHook {
        fn new(reason: impl Into<String>) -> Self {
            Self {
                contexts: Mutex::new(Vec::new()),
                reason: reason.into(),
            }
        }

        fn snapshot(&self) -> Vec<PostTurnHookContext> {
            self.contexts.lock().expect("hook contexts").clone()
        }
    }

    #[async_trait]
    impl PostTurnHook for RecordingPostTurnHook {
        async fn after_turn(&self, context: &PostTurnHookContext) -> Result<PostTurnHookDecision> {
            self.contexts
                .lock()
                .expect("hook contexts")
                .push(context.clone());
            if self.stop_after_worker_tool_turn
                && context.actor == AgentRole::Worker
                && context.continue_to_next
                && context.tool.is_some()
            {
                Ok(PostTurnHookDecision::StopAfterTurn)
            } else {
                Ok(PostTurnHookDecision::Continue)
            }
        }
    }

    fn install_matrix_observation_hook(
        session_id: &SessionId,
    ) -> (Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>) {
        let observed = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        *MATRIX_OBSERVATION_TEST_HOOK
            .lock()
            .expect("matrix observation test hook") = Some(MatrixObservationTestHook {
            session_id: session_id.clone(),
            observed: Arc::clone(&observed),
            release: Arc::clone(&release),
        });
        (observed, release)
    }

    fn install_attached_reconnect_release_attempt_test_hook(
        session_id: SessionId,
        action: AttachedReconnectReleaseAttemptTestAction,
    ) {
        ATTACHED_RECONNECT_RELEASE_ATTEMPT_TEST_HOOKS
            .lock()
            .expect("attached reconnect release attempt test hook")
            .insert(
                session_id,
                AttachedReconnectReleaseAttemptTestHook { action },
            );
    }

    fn shell_auto_approved_profile() -> AgentProfile {
        let mut profile = AgentProfile::coding_default();
        if !profile.tool_allowlist.contains(&"shell".to_string()) {
            profile.tool_allowlist.push("shell".to_string());
        }
        if !profile
            .permission_policy
            .allowlist
            .contains(&"shell".to_string())
        {
            profile
                .permission_policy
                .allowlist
                .push("shell".to_string());
        }
        profile.permission_policy.auto_allow = true;
        profile
    }

    fn shell_only_auto_approved_profile() -> AgentProfile {
        let mut profile = AgentProfile::coding_default();
        profile.tool_allowlist = vec!["shell".to_string()];
        profile.permission_policy.allowlist = vec!["shell".to_string()];
        profile.permission_policy.auto_allow = true;
        profile
    }

    fn test_tool_call(tool_name: &str) -> ToolCall {
        ToolCall {
            id: ToolCallId::new(),
            tool_name: tool_name.to_string(),
            arguments: serde_json::json!({}),
            requested_by: AgentId::new(),
        }
    }

    fn shell_tool_spec(streaming: bool) -> ToolSpec {
        ToolSpec {
            name: "shell".to_string(),
            input_schema: json!({ "type": "object" }),
            output_schema: json!({ "type": "object" }),
            permission: ToolPermissionLevel::Execute,
            auto_allowed: false,
            streaming,
            error_kinds: vec![ToolErrorKind::ExecutionFailed],
        }
    }

    #[async_trait]
    impl ToolExecutor for StreamingChunksToolExecutor {
        async fn execute(&self, _call: &ToolCall, _context: &ToolContext) -> Result<ToolResult> {
            panic!("streaming tools should use execute_streaming");
        }

        async fn execute_streaming(
            &self,
            _call: &ToolCall,
            _context: &ToolContext,
            output: &mut dyn ToolOutputStream,
        ) -> Result<ToolResult> {
            output.stdout_chunk("first chunk\n").await?;
            output.stdout_chunk("second chunk\n").await?;
            Ok(ToolResult {
                success: true,
                output: json!({
                    "stdout": "first chunk\nsecond chunk\n",
                    "stderr": "",
                    "status": 0,
                }),
                error: None,
            })
        }

        fn specs(&self) -> Vec<ToolSpec> {
            vec![shell_tool_spec(true)]
        }
    }

    #[async_trait]
    impl ToolExecutor for FailingStreamingChunksToolExecutor {
        async fn execute(&self, _call: &ToolCall, _context: &ToolContext) -> Result<ToolResult> {
            panic!("streaming tools should use execute_streaming");
        }

        async fn execute_streaming(
            &self,
            _call: &ToolCall,
            _context: &ToolContext,
            output: &mut dyn ToolOutputStream,
        ) -> Result<ToolResult> {
            output.stdout_chunk("chunk before failure\n").await?;
            Ok(ToolResult {
                success: false,
                output: json!({
                    "stdout": "chunk before failure\n",
                    "stderr": "failed after chunk\n",
                    "status": 1,
                }),
                error: Some(ToolError {
                    kind: ToolErrorKind::ExecutionFailed,
                    message: "streaming failure after stdout".to_string(),
                }),
            })
        }

        fn specs(&self) -> Vec<ToolSpec> {
            vec![shell_tool_spec(true)]
        }
    }

    #[async_trait]
    impl ToolExecutor for BufferedToolExecutor {
        async fn execute(&self, _call: &ToolCall, _context: &ToolContext) -> Result<ToolResult> {
            Ok(ToolResult {
                success: true,
                output: json!({
                    "stdout": "buffered stdout\n",
                    "stderr": "",
                    "status": 0,
                }),
                error: None,
            })
        }

        fn specs(&self) -> Vec<ToolSpec> {
            vec![shell_tool_spec(false)]
        }
    }

    #[tokio::test]
    async fn history_window_compaction_preview_truncates_utf8_safely() {
        let hook = HistoryWindowCompactionHook::new(1, 1);
        let events = vec![
            ExecutionEvent::SessionStarted {
                session_id: SessionId::new(),
                task_id: TaskId::new(),
                input: "first".to_string(),
            },
            ExecutionEvent::SessionStarted {
                session_id: SessionId::new(),
                task_id: TaskId::new(),
                input: "second".to_string(),
            },
        ];
        let final_output = format!("{}\nsecond line", "界".repeat(81));

        let plan = hook
            .compact(&events, 1, &final_output)
            .await
            .expect("compact")
            .expect("compaction plan");

        assert!(plan.summary.contains(&format!("{}...", "界".repeat(80))));
    }

    #[tokio::test]
    async fn static_permission_gate_requires_tool_allowlist_membership() {
        let gate = StaticPermissionGate;
        let mut profile = shell_auto_approved_profile();
        profile.tool_allowlist.retain(|tool| tool != "shell");

        let decision = gate.evaluate(&test_tool_call("shell"), &profile).await;

        assert_eq!(
            decision,
            ApprovalDecision::Deny {
                reason: "tool shell is not auto-approved".to_string()
            }
        );
    }

    #[tokio::test]
    async fn static_permission_gate_requires_permission_allowlist_membership() {
        let gate = StaticPermissionGate;
        let mut profile = shell_auto_approved_profile();
        profile
            .permission_policy
            .allowlist
            .retain(|tool| tool != "shell");

        let decision = gate.evaluate(&test_tool_call("shell"), &profile).await;

        assert_eq!(
            decision,
            ApprovalDecision::Deny {
                reason: "tool shell is not auto-approved".to_string()
            }
        );
    }

    #[tokio::test]
    async fn static_permission_gate_requires_global_auto_allow() {
        let gate = StaticPermissionGate;
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let decision = gate.evaluate(&test_tool_call("shell"), &profile).await;

        assert_eq!(
            decision,
            ApprovalDecision::Pending {
                reason: "tool shell requires approval".to_string()
            }
        );
    }

    #[tokio::test]
    async fn static_permission_gate_allows_only_when_all_policy_layers_match() {
        let gate = StaticPermissionGate;
        let profile = shell_auto_approved_profile();

        let decision = gate.evaluate(&test_tool_call("shell"), &profile).await;

        assert_eq!(decision, ApprovalDecision::Allow);
    }

    fn test_artifact(
        path: PlannedExecutionPath,
        instruction: Option<String>,
        reason: &str,
    ) -> PlanningArtifact {
        AgentRuntime::planning_artifact(
            instruction.clone().unwrap_or_else(|| "test".to_string()),
            path,
            instruction,
            reason,
            1.0,
            json!({ "source": "test" }),
            "test route",
        )
    }

    #[async_trait]
    impl ModelProvider for FollowUpDirectiveModelProvider {
        async fn complete(
            &self,
            messages: &[Message],
            _profile: &AgentProfile,
        ) -> Result<ModelResponse> {
            let request = messages
                .iter()
                .rev()
                .find(|message| matches!(message.role, MessageRole::User))
                .map(|message| message.content.as_str())
                .unwrap_or_default();
            if AgentRuntime::is_external_result_follow_up(request) {
                Ok(ModelResponse {
                    content: "model follow-up".to_string(),
                    follow_up_directive: Some(ModelFollowUpDirective {
                        action: QueueUpdateAction::Replace,
                        steps: vec![TaskStep {
                            id: TaskStepId::new(),
                            kind: TaskStepKind::Tool,
                            instruction: "shell:printf 'model follow-up\\n'".to_string(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        }],
                        summary: Some("observed tool output".to_string()),
                    }),
                    kind: ModelResponseKind::Completion,
                })
            } else {
                Ok(ModelResponse::new("plain model answer"))
            }
        }
    }

    #[async_trait]
    impl ModelProvider for AppendFollowUpDirectiveModelProvider {
        async fn complete(
            &self,
            messages: &[Message],
            _profile: &AgentProfile,
        ) -> Result<ModelResponse> {
            let request = messages
                .iter()
                .rev()
                .find(|message| matches!(message.role, MessageRole::User))
                .map(|message| message.content.as_str())
                .unwrap_or_default();
            if AgentRuntime::is_external_result_follow_up(request) {
                Ok(ModelResponse {
                    content: "appended follow-up".to_string(),
                    follow_up_directive: Some(ModelFollowUpDirective {
                        action: QueueUpdateAction::Append,
                        steps: vec![TaskStep {
                            id: TaskStepId::new(),
                            kind: TaskStepKind::Tool,
                            instruction: "shell:printf 'appended follow-up\\n'".to_string(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        }],
                        summary: Some("append after observation".to_string()),
                    }),
                    kind: ModelResponseKind::Completion,
                })
            } else {
                Ok(ModelResponse::new("plain model answer"))
            }
        }
    }

    #[async_trait]
    impl ModelProvider for TypedPlannerArtifactModelProvider {
        async fn complete(
            &self,
            _messages: &[Message],
            _profile: &AgentProfile,
        ) -> Result<ModelResponse> {
            Ok(ModelResponse::new("plain model completion"))
        }

        async fn plan(
            &self,
            _request: &str,
            _planner_prompt: Option<&str>,
            _profile: &AgentProfile,
        ) -> Result<Option<PlanningArtifact>> {
            Ok(Some(test_artifact(
                PlannedExecutionPath::Tool,
                Some("shell:printf 'typed planner artifact\\n'".to_string()),
                "typed planner artifact route",
            )))
        }
    }

    #[async_trait]
    impl ModelProvider for TypedCriticReviewModelProvider {
        async fn complete(
            &self,
            _messages: &[Message],
            _profile: &AgentProfile,
        ) -> Result<ModelResponse> {
            Ok(ModelResponse::new("plain model completion"))
        }

        async fn critique(&self, _prompt: &str, _profile: &AgentProfile) -> Result<Option<String>> {
            Ok(Some("typed critic review".to_string()))
        }
    }

    #[async_trait]
    impl ModelProvider for SlowCriticModelProvider {
        async fn complete(
            &self,
            _messages: &[Message],
            _profile: &AgentProfile,
        ) -> Result<ModelResponse> {
            Ok(ModelResponse::new("plain model completion"))
        }

        async fn critique(&self, _prompt: &str, _profile: &AgentProfile) -> Result<Option<String>> {
            tokio::time::sleep(Duration::from_secs(2)).await;
            Ok(Some("slow critic review".to_string()))
        }
    }

    #[async_trait]
    impl ActionProvider for DirectiveActionProvider {
        async fn invoke(
            &self,
            action: &str,
            payload: Value,
            _profile: &AgentProfile,
        ) -> Result<ActionResponse> {
            Ok(ActionResponse {
                content: json!({
                    "action": action,
                    "payload": payload,
                    "status": "placeholder",
                }),
                merge_directive: Some(DelegationMergeDirective {
                    action: QueueUpdateAction::Replace,
                    steps: vec![TaskStep {
                        id: TaskStepId::new(),
                        kind: TaskStepKind::Tool,
                        instruction: "shell:printf 'action directive merged\\n'".to_string(),
                        status: TaskStepStatus::Planned,
                        delegatable: false,
                    }],
                    summary: Some("apply action merge directive".to_string()),
                }),
            })
        }
    }

    #[async_trait]
    impl KnowledgeProvider for DirectiveKnowledgeProvider {
        async fn retrieve(
            &self,
            query: &str,
            _profile: &AgentProfile,
        ) -> Result<KnowledgeResponse> {
            Ok(KnowledgeResponse {
                content: json!({
                    "query": query,
                    "status": "placeholder",
                }),
                merge_directive: Some(DelegationMergeDirective {
                    action: QueueUpdateAction::Append,
                    steps: vec![TaskStep {
                        id: TaskStepId::new(),
                        kind: TaskStepKind::Tool,
                        instruction: "shell:printf 'knowledge directive merged\\n'".to_string(),
                        status: TaskStepStatus::Planned,
                        delegatable: false,
                    }],
                    summary: Some("apply knowledge merge directive".to_string()),
                }),
            })
        }
    }

    #[async_trait]
    impl PlannerRouter for FixedPlannerRouter {
        async fn route_request(
            &self,
            _request: &str,
            _planner_prompt: Option<&str>,
            _profile: &AgentProfile,
            _brains: Option<&BrainProviders>,
        ) -> Option<PlanningArtifact> {
            Some(test_artifact(
                PlannedExecutionPath::Tool,
                Some(self.instruction.clone()),
                "test override planner route",
            ))
        }
    }

    #[async_trait]
    impl PlannerRouter for MultiStepPlannerRouter {
        async fn route_request(
            &self,
            request: &str,
            _planner_prompt: Option<&str>,
            _profile: &AgentProfile,
            _brains: Option<&BrainProviders>,
        ) -> Option<PlanningArtifact> {
            if AgentRuntime::is_external_result_follow_up(request) {
                return None;
            }
            let first = TaskStep {
                id: TaskStepId::new(),
                kind: TaskStepKind::Tool,
                instruction: "shell:printf 'first queue step\\n'".to_string(),
                status: TaskStepStatus::Planned,
                delegatable: false,
            };
            let second = TaskStep {
                id: TaskStepId::new(),
                kind: TaskStepKind::Tool,
                instruction: "shell:printf 'second queue step\\n'".to_string(),
                status: TaskStepStatus::Planned,
                delegatable: false,
            };
            Some(PlanningArtifact {
                goal: "execute two queued steps".to_string(),
                queue: TaskQueue {
                    steps: vec![first.clone(), second.clone()],
                },
                queue_update_action: Some(QueueUpdateAction::Replace),
                decision: AgentRuntime::plan_decision(
                    PlannedExecutionPath::Tool,
                    Some(first.instruction.clone()),
                    "test multi-step queue route",
                    1.0,
                    json!({ "source": "multi-step-test" }),
                ),
                done_condition: "queue exhausted".to_string(),
                replan_reason: "initial queue".to_string(),
            })
        }
    }

    #[async_trait]
    impl PlannerRouter for MixedQueuePlannerRouter {
        async fn route_request(
            &self,
            request: &str,
            _planner_prompt: Option<&str>,
            _profile: &AgentProfile,
            _brains: Option<&BrainProviders>,
        ) -> Option<PlanningArtifact> {
            if AgentRuntime::is_external_result_follow_up(request) {
                return None;
            }
            let first = TaskStep {
                id: TaskStepId::new(),
                kind: TaskStepKind::Tool,
                instruction: "shell:printf 'before model\\n'".to_string(),
                status: TaskStepStatus::Planned,
                delegatable: false,
            };
            let second = TaskStep {
                id: TaskStepId::new(),
                kind: TaskStepKind::Model,
                instruction: "summarize the intermediate result".to_string(),
                status: TaskStepStatus::Planned,
                delegatable: false,
            };
            let third = TaskStep {
                id: TaskStepId::new(),
                kind: TaskStepKind::Tool,
                instruction: "shell:printf 'after model\\n'".to_string(),
                status: TaskStepStatus::Planned,
                delegatable: false,
            };
            Some(PlanningArtifact {
                goal: "run tool then model then tool".to_string(),
                queue: TaskQueue {
                    steps: vec![first.clone(), second.clone(), third.clone()],
                },
                queue_update_action: Some(QueueUpdateAction::Replace),
                decision: AgentRuntime::plan_decision(
                    PlannedExecutionPath::Tool,
                    Some(first.instruction.clone()),
                    "test mixed queue route",
                    1.0,
                    json!({ "source": "mixed-queue-test" }),
                ),
                done_condition: "queue exhausted".to_string(),
                replan_reason: "initial mixed queue".to_string(),
            })
        }
    }

    #[async_trait]
    impl PlannerRouter for ReplanningTestRouter {
        async fn route_request(
            &self,
            request: &str,
            _planner_prompt: Option<&str>,
            _profile: &AgentProfile,
            _brains: Option<&BrainProviders>,
        ) -> Option<PlanningArtifact> {
            self.requests
                .lock()
                .expect("lock requests")
                .push(request.to_string());

            let packet = serde_json::from_str::<PlannerContextPacket>(request).ok();
            let observation = packet.as_ref().map(|packet| &packet.observation);

            if AgentRuntime::replan_original_request(request).as_deref()
                == Some("shell:printf 'initial tool\\n'")
            {
                Some(test_artifact(
                    PlannedExecutionPath::Tool,
                    Some("shell:printf 'follow-up tool\\n'".to_string()),
                    "test tool replanning route",
                ))
            } else if packet
                .as_ref()
                .is_some_and(|packet| packet.request == "delegate this model step")
            {
                let step = TaskStep {
                    id: TaskStepId::new(),
                    kind: TaskStepKind::Delegation,
                    instruction: "summarize delegated work".to_string(),
                    status: TaskStepStatus::Planned,
                    delegatable: false,
                };
                Some(PlanningArtifact {
                    goal: "delegate a model step".to_string(),
                    queue: TaskQueue {
                        steps: vec![step.clone()],
                    },
                    queue_update_action: Some(QueueUpdateAction::Replace),
                    decision: AgentRuntime::plan_decision(
                        PlannedExecutionPath::Model,
                        Some(step.instruction.clone()),
                        "delegate model step with replanning",
                        1.0,
                        json!({ "source": "delegation-replanning-test" }),
                    ),
                    done_condition: "queue exhausted".to_string(),
                    replan_reason: "initial delegating queue".to_string(),
                })
            } else if matches!(
                observation,
                Some(PlannerObservation::ExternalResult(ExternalObservationRequest { kind, .. }))
                    if kind == "knowledge"
            ) {
                Some(test_artifact(
                    PlannedExecutionPath::Tool,
                    Some("shell:printf 'knowledge follow-up\\n'".to_string()),
                    "test brain replanning route",
                ))
            } else if matches!(
                observation,
                Some(PlannerObservation::ToolFailure(obs)) if {
                    obs.failure_kind == "tool"
                        && obs.originating_request == "shell:false"
                        && obs.error_message.contains("tool execution failed")
                }
            ) {
                Some(test_artifact(
                    PlannedExecutionPath::Tool,
                    Some("shell:printf 'tool failure recovery\\n'".to_string()),
                    "test failure replanning route",
                ))
            } else if matches!(
                observation,
                Some(PlannerObservation::ToolFailure(obs)) if {
                    obs.failure_kind == "tool"
                        && obs.tool_name.as_deref() == Some("shell")
                        && obs.error_kind == Some(ToolErrorKind::Validation)
                        && obs.originating_request == "shell:"
                }
            ) {
                Some(test_artifact(
                    PlannedExecutionPath::Tool,
                    Some("shell:printf 'validation recovery\\n'".to_string()),
                    "test validation failure replanning route",
                ))
            } else if matches!(
                observation,
                Some(PlannerObservation::ReviewRequest(obs)) if {
                    obs.originating_request == "shell:printf 'review me\\n'"
                        && obs.review_reason.contains("review successful worker turn")
                }
            ) {
                Some(test_artifact(
                    PlannedExecutionPath::Tool,
                    Some("shell:printf 'review follow-up\\n'".to_string()),
                    "test review replanning route",
                ))
            } else if matches!(
                observation,
                Some(PlannerObservation::PermissionDenied(obs)) if {
                    obs.originating_request == "shell:printf 'deny recovery\\n'"
                        && obs.tool_name == "shell"
                        && obs.denial_reason.contains("not auto-approved")
                }
            ) {
                Some(test_artifact(
                    PlannedExecutionPath::Tool,
                    Some("fs:list:.".to_string()),
                    "test permission denial replanning route",
                ))
            } else if matches!(
                observation,
                Some(PlannerObservation::Timeout(obs)) if {
                    obs.timeout_kind == "tool"
                        && obs.recovery_class == Some(RecoveryClass::Timeout)
                        && obs.originating_request == "shell:sleep 2"
                        && obs.detail == "task timed out"
                }
            ) {
                Some(test_artifact(
                    PlannedExecutionPath::Tool,
                    Some("shell:printf 'timeout recovery\\n'".to_string()),
                    "test timeout replanning route",
                ))
            } else if matches!(
                observation,
                Some(PlannerObservation::CriticReview(obs)) if {
                    obs.originating_request == "shell:exit 1"
                        && obs.critique.contains("critic review")
                }
            ) {
                Some(test_artifact(
                    PlannedExecutionPath::Tool,
                    Some("shell:printf 'critic recovery\\n'".to_string()),
                    "test critic review replanning route",
                ))
            } else if matches!(
                observation,
                Some(PlannerObservation::DelegationCompleted(observation))
                    if observation.status == DelegationStatus::Completed
                        && (observation.originating_request == "delegate this model step"
                            || observation.originating_request == "summarize delegated work")
            ) {
                Some(test_artifact(
                    PlannedExecutionPath::Tool,
                    Some("shell:printf 'delegation follow-up\\n'".to_string()),
                    "test delegation replanning route",
                ))
            } else {
                None
            }
        }
    }

    #[async_trait]
    impl PlannerRouter for SlowPlannerRouter {
        async fn route_request(
            &self,
            _request: &str,
            _planner_prompt: Option<&str>,
            _profile: &AgentProfile,
            _brains: Option<&BrainProviders>,
        ) -> Option<PlanningArtifact> {
            tokio::time::sleep(Duration::from_secs(2)).await;
            Some(test_artifact(
                PlannedExecutionPath::Tool,
                Some("shell:printf 'slow planner route\\n'".to_string()),
                "slow planner route",
            ))
        }
    }

    #[async_trait]
    impl PlannerRouter for PostTurnToolStopRouter {
        async fn route_request(
            &self,
            request: &str,
            _planner_prompt: Option<&str>,
            _profile: &AgentProfile,
            _brains: Option<&BrainProviders>,
        ) -> Option<PlanningArtifact> {
            let packet = serde_json::from_str::<PlannerContextPacket>(request).ok();
            let observation = packet.as_ref().map(|packet| &packet.observation);

            if AgentRuntime::replan_original_request(request)
                .is_some_and(|original| original.starts_with("shell:printf 'initial tool\\n'"))
                && matches!(
                    observation,
                    Some(PlannerObservation::ExternalResult(ExternalObservationRequest {
                        kind,
                        tool_name: Some(tool_name),
                        result_summary,
                        ..
                    })) if kind == "tool"
                        && tool_name == "shell"
                        && result_summary.contains("initial tool")
                )
            {
                Some(test_artifact(
                    PlannedExecutionPath::Tool,
                    Some("shell:printf 'follow-up tool\\n'".to_string()),
                    "post-turn tool stop route",
                ))
            } else {
                None
            }
        }
    }

    #[async_trait]
    impl PlannerRouter for ResumeQueueGuardRouter {
        async fn route_request(
            &self,
            request: &str,
            _planner_prompt: Option<&str>,
            _profile: &AgentProfile,
            _brains: Option<&BrainProviders>,
        ) -> Option<PlanningArtifact> {
            let resumed = serde_json::from_str::<PlannerContextPacket>(request)
                .ok()
                .is_some_and(|packet| {
                    matches!(packet.observation, PlannerObservation::ResumedInput { .. })
                });
            if resumed {
                return Some(test_artifact(
                    PlannedExecutionPath::Tool,
                    Some("shell:printf 'wrong resumed planner route\\n'".to_string()),
                    "guard resumed planner route",
                ));
            }
            Some(PlanningArtifact {
                goal: "execute two queued steps".to_string(),
                queue: TaskQueue {
                    steps: vec![
                        TaskStep {
                            id: TaskStepId::new(),
                            kind: TaskStepKind::Tool,
                            instruction: "shell:printf 'first queue step\\n'".to_string(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        },
                        TaskStep {
                            id: TaskStepId::new(),
                            kind: TaskStepKind::Tool,
                            instruction: "shell:printf 'second queue step\\n'".to_string(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        },
                    ],
                },
                queue_update_action: Some(QueueUpdateAction::Replace),
                decision: AgentRuntime::plan_decision(
                    PlannedExecutionPath::Tool,
                    Some("shell:printf 'first queue step\\n'".to_string()),
                    "guard initial queue route",
                    1.0,
                    json!({ "source": "resume-queue-guard" }),
                ),
                done_condition: "queue exhausted".to_string(),
                replan_reason: "initial queue".to_string(),
            })
        }
    }

    #[async_trait]
    impl PlannerRouter for DelegatingModelStepRouter {
        async fn route_request(
            &self,
            request: &str,
            _planner_prompt: Option<&str>,
            _profile: &AgentProfile,
            _brains: Option<&BrainProviders>,
        ) -> Option<PlanningArtifact> {
            if AgentRuntime::is_external_result_follow_up(request) {
                return None;
            }
            let step = TaskStep {
                id: TaskStepId::new(),
                kind: TaskStepKind::Delegation,
                instruction: "summarize delegated work".to_string(),
                status: TaskStepStatus::Planned,
                delegatable: false,
            };
            Some(PlanningArtifact {
                goal: "delegate a model step".to_string(),
                queue: TaskQueue {
                    steps: vec![step.clone()],
                },
                queue_update_action: Some(QueueUpdateAction::Replace),
                decision: AgentRuntime::plan_decision(
                    PlannedExecutionPath::Model,
                    Some(step.instruction.clone()),
                    "delegate model step",
                    1.0,
                    json!({ "source": "delegating-model-step" }),
                ),
                done_condition: "queue exhausted".to_string(),
                replan_reason: "initial delegating queue".to_string(),
            })
        }
    }

    fn runtime_for(dir: &tempfile::TempDir) -> AgentRuntime {
        AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_compaction_hook(Arc::new(HistoryWindowCompactionHook::new(4, 6)))
    }

    async fn assert_session_cancel_control_request(
        runtime: &AgentRuntime,
        session_id: &SessionId,
        expected_task_id: &TaskId,
        expected_reason: &str,
    ) -> ControlRequestRecord {
        let control_request = runtime
            .inspect_control_request(session_id)
            .await
            .expect("inspect control request")
            .expect("session cancel control request");

        assert_eq!(control_request.kind, ControlRequestKind::SessionCancel);
        assert_eq!(control_request.state, ControlRequestState::Resolved);
        assert_eq!(control_request.target.session_id, *session_id);
        assert_eq!(
            control_request.target.task_id,
            Some(expected_task_id.clone())
        );
        assert_eq!(
            control_request.summary,
            Some(ControlRequestResolutionSummary::Cancelled {
                reason: Some(expected_reason.to_string()),
            })
        );

        control_request
    }

    fn install_session_cancel_resolution_test_hook(
        session_id: SessionId,
    ) -> (Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>) {
        let observed = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        SESSION_CANCEL_RESOLUTION_TEST_HOOKS
            .lock()
            .expect("session cancel resolution test hook")
            .insert(
                session_id.clone(),
                SessionCancelResolutionTestHook {
                    observed: observed.clone(),
                    release: release.clone(),
                    armed: Arc::new(std::sync::atomic::AtomicBool::new(true)),
                },
            );
        (observed, release)
    }

    fn clear_session_cancel_resolution_test_hook(session_id: &SessionId) {
        SESSION_CANCEL_RESOLUTION_TEST_HOOKS
            .lock()
            .expect("session cancel resolution test hook")
            .remove(session_id);
    }

    fn install_live_session_command_boundary_test_hook(
        session_id: SessionId,
    ) -> (Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>) {
        let observed = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        LIVE_SESSION_COMMAND_BOUNDARY_TEST_HOOKS
            .lock()
            .expect("live session command boundary test hook")
            .insert(
                session_id,
                LiveSessionCommandBoundaryTestHook {
                    observed: observed.clone(),
                    release: release.clone(),
                    armed: Arc::new(std::sync::atomic::AtomicBool::new(true)),
                },
            );
        (observed, release)
    }

    fn clear_live_session_command_boundary_test_hook(session_id: &SessionId) {
        LIVE_SESSION_COMMAND_BOUNDARY_TEST_HOOKS
            .lock()
            .expect("live session command boundary test hook")
            .remove(session_id);
    }

    fn install_deferred_live_session_command_admission_test_hook(
        session_id: SessionId,
        action: DeferredLiveSessionCommandAdmissionTestAction,
    ) {
        DEFERRED_LIVE_SESSION_COMMAND_ADMISSION_TEST_HOOKS
            .lock()
            .expect("deferred live session command admission test hook")
            .insert(
                session_id,
                DeferredLiveSessionCommandAdmissionTestHook { action },
            );
    }

    fn cancelled_reason(final_output: &str) -> &str {
        final_output
            .strip_prefix("session cancelled: ")
            .expect("cancelled output reason")
    }

    async fn assert_single_cancel_resolution(
        runtime: &AgentRuntime,
        session_id: &SessionId,
        expected_task_id: &TaskId,
        expected_reason: &str,
    ) {
        let resumed = runtime
            .resume_session(session_id)
            .await
            .expect("resume cancelled session");
        assert_eq!(
            resumed
                .events
                .iter()
                .filter(|event| matches!(event, ExecutionEvent::SessionCancelled { .. }))
                .count(),
            1
        );
        assert_eq!(
            resumed
                .events
                .iter()
                .filter(|event| matches!(event, ExecutionEvent::SessionCompleted { .. }))
                .count(),
            0
        );
        assert_eq!(
            resumed
                .events
                .iter()
                .filter(|event| matches!(event, ExecutionEvent::SessionSnapshotted { .. }))
                .count(),
            1
        );
        assert_eq!(
            resumed
                .latest_snapshot
                .as_ref()
                .map(|snapshot| &snapshot.state),
            Some(&ExecutionState::Cancelled)
        );
        assert_eq!(
            resumed
                .latest_snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.final_output.clone()),
            Some(format!("session cancelled: {expected_reason}"))
        );

        assert_session_cancel_control_request(
            runtime,
            session_id,
            expected_task_id,
            expected_reason,
        )
        .await;
    }

    async fn remove_request_id_from_latest_snapshot(
        dir: &tempfile::TempDir,
        session_id: &SessionId,
        snapshot_seq: u64,
    ) {
        let snapshot_path = dir
            .path()
            .join("state")
            .join("snapshots")
            .join(session_id.0.clone())
            .join(format!("{snapshot_seq:020}.json"));
        let snapshot_json = fs::read_to_string(&snapshot_path)
            .await
            .expect("read snapshot json");
        let mut snapshot_value: Value =
            serde_json::from_str(&snapshot_json).expect("parse snapshot json");
        snapshot_value
            .get_mut("pending_approval")
            .and_then(Value::as_object_mut)
            .expect("pending approval object")
            .remove("request_id");
        fs::write(
            &snapshot_path,
            serde_json::to_string_pretty(&snapshot_value).expect("serialize legacy snapshot json"),
        )
        .await
        .expect("rewrite legacy snapshot json");
    }

    #[tokio::test]
    async fn full_shell_flow_persists_session() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let handle = runtime
            .start_task(
                "shell:printf 'hello runtime\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        assert_eq!(handle.state, ExecutionState::Completed);
        assert_eq!(handle.final_output.trim(), "hello runtime");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.len() >= 4);
        assert_eq!(resumed.active_events.len(), resumed.events.len());
        assert!(resumed.latest_snapshot.is_some());
        assert_eq!(
            resumed.latest_snapshot.expect("snapshot").turns_completed,
            2
        );
        assert!(resumed.latest_compaction.is_none());
    }

    #[tokio::test]
    async fn start_task_with_session_id_preserves_explicit_session_identity() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId("explicit-session".to_string());

        let handle = runtime
            .start_task_with_session_id(
                session_id.clone(),
                "shell:printf 'explicit session\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        assert_eq!(handle.session_id, session_id);
        assert_eq!(handle.state, ExecutionState::Completed);

        let resumed = runtime.resume_session(&session_id).await.expect("resume");
        assert_eq!(resumed.session_id, session_id);
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::SessionStarted { session_id: started_session_id, .. }
                if *started_session_id == session_id
        )));
    }

    #[tokio::test]
    async fn start_task_with_session_id_rejects_existing_persisted_session() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId("explicit-session".to_string());

        runtime
            .start_task_with_session_id(
                session_id.clone(),
                "shell:printf 'first run\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("first start");

        let error = runtime
            .start_task_with_session_id(
                session_id.clone(),
                "shell:printf 'second run\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect_err("reusing persisted explicit session id should fail");

        assert!(
            error
                .to_string()
                .contains("cannot start session `explicit-session` because it already exists")
        );
    }

    #[tokio::test]
    async fn start_task_with_session_id_rejects_live_session_collision() {
        let dir = tempdir().expect("tempdir");
        let runtime = Arc::new(runtime_for(&dir));
        let session_id = SessionId("explicit-live-session".to_string());
        let runtime_for_run = Arc::clone(&runtime);
        let running_session_id = session_id.clone();

        let running = tokio::spawn(async move {
            runtime_for_run
                .start_task_with_session_id(
                    running_session_id,
                    "shell:printf 'started\\n'; sleep 1".to_string(),
                    shell_auto_approved_profile(),
                )
                .await
        });

        let mut observed_started = false;
        for _ in 0..20 {
            let resumed = runtime
                .resume_session(&session_id)
                .await
                .expect("resume while first run is live");
            observed_started = resumed.events.iter().any(|event| {
                matches!(
                    event,
                    ExecutionEvent::ToolCallStdoutChunk { chunk, .. } if chunk == "started\n"
                )
            });
            if observed_started {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(
            observed_started,
            "first explicit session should become live"
        );

        let error = runtime
            .start_task_with_session_id(
                session_id.clone(),
                "shell:printf 'second run\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect_err("live explicit session collision should fail");

        assert!(
            error
                .to_string()
                .contains("cannot start session `explicit-live-session` while it is already live")
        );

        let finished = running.await.expect("join").expect("first run result");
        assert_eq!(finished.session_id, session_id);
    }

    #[tokio::test]
    async fn live_handle_interrupts_first_turn_before_snapshot_exists() {
        let dir = tempdir().expect("tempdir");
        let marker = dir.path().join("live-handle-cancel-marker");
        let runtime = Arc::new(runtime_for(&dir));
        let session_id = SessionId("live-handle-session".to_string());

        let started = runtime
            .start_task_live_with_session_id(
                session_id.clone(),
                "shell:printf 'started\\n'; sleep 1; printf done > live-handle-cancel-marker"
                    .to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start live task");
        assert_eq!(started.live.session_id, session_id);

        let mut observed_started = false;
        for _ in 0..20 {
            let resumed = runtime
                .resume_session(&session_id)
                .await
                .expect("resume while live handle is running");
            observed_started = resumed.events.iter().any(|event| {
                matches!(
                    event,
                    ExecutionEvent::ToolCallStdoutChunk { chunk, .. } if chunk == "started\n"
                )
            });
            if observed_started {
                assert!(
                    resumed.latest_snapshot.is_none(),
                    "live handle cancel regression must run before a snapshot exists"
                );
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(observed_started, "live handle run should become observable");

        let cancelled = runtime
            .interrupt_live_session(&started.live, "user interrupt".to_string())
            .await
            .expect("interrupt live handle");
        assert_eq!(cancelled.state, ExecutionState::Cancelled);
        assert!(
            cancelled
                .final_output
                .contains("session cancelled: user interrupt")
        );

        let finished = started.completion.await.expect("join").expect("run result");
        assert_eq!(finished.state, ExecutionState::Cancelled);
        assert_eq!(finished.final_output, "session cancelled");

        tokio::time::sleep(Duration::from_millis(1200)).await;
        assert!(
            !marker.exists(),
            "interrupted live-handle shell command should not keep running"
        );
    }

    #[tokio::test]
    async fn cancel_session_and_interrupt_live_session_project_same_cancel_control_request() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let cancelled_session_id = SessionId::new();
        let cancelled_task_id = TaskId::new();
        runtime.register_live_session(&cancelled_session_id, &cancelled_task_id);
        let cancelled_by_session = runtime
            .cancel_session(cancelled_session_id.clone(), "session cancel".to_string())
            .await
            .expect("cancel live session by session id");
        assert_eq!(cancelled_by_session.state, ExecutionState::Cancelled);
        assert_session_cancel_control_request(
            &runtime,
            &cancelled_session_id,
            &cancelled_by_session.task_id,
            "session cancel",
        )
        .await;

        let interrupted_session_id = SessionId::new();
        let interrupted_task_id = TaskId::new();
        let interrupted_lease =
            runtime.register_live_session(&interrupted_session_id, &interrupted_task_id);
        let interrupted_live = LiveSessionHandle {
            session_id: interrupted_session_id.clone(),
            task_id: interrupted_task_id,
            generation: interrupted_lease.generation,
        };
        let interrupted = runtime
            .interrupt_live_session(&interrupted_live, "live interrupt".to_string())
            .await
            .expect("interrupt live session");
        assert_eq!(interrupted.state, ExecutionState::Cancelled);
        assert_session_cancel_control_request(
            &runtime,
            &interrupted_session_id,
            &interrupted.task_id,
            "live interrupt",
        )
        .await;
    }

    #[tokio::test]
    async fn stale_live_handle_cannot_interrupt_new_generation_with_same_session_id() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId("stale-live-handle".to_string());
        let first_task_id = TaskId::new();
        let second_task_id = TaskId::new();
        let first_lease = runtime.register_live_session(&session_id, &first_task_id);
        let stale_handle = LiveSessionHandle {
            session_id: session_id.clone(),
            task_id: first_task_id,
            generation: first_lease.generation,
        };

        let second_lease = runtime.register_live_session(&session_id, &second_task_id);
        let current_handle = LiveSessionHandle {
            session_id: session_id.clone(),
            task_id: second_task_id.clone(),
            generation: second_lease.generation,
        };

        let error = runtime
            .interrupt_live_session(&stale_handle, "user interrupt".to_string())
            .await
            .expect_err("stale live handle should not interrupt newer generation");
        assert!(
            error
                .to_string()
                .contains("cannot interrupt stale live session handle")
        );

        let cancelled = runtime
            .interrupt_live_session(&current_handle, "user interrupt".to_string())
            .await
            .expect("current live handle can interrupt");
        assert_eq!(cancelled.state, ExecutionState::Cancelled);
        assert_eq!(cancelled.task_id, second_task_id);
    }

    #[tokio::test]
    async fn stale_live_interrupt_leaves_control_request_observation_unchanged() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId("stale-live-control-request".to_string());
        let first_task_id = TaskId::new();
        let second_task_id = TaskId::new();
        let first_lease = runtime.register_live_session(&session_id, &first_task_id);
        let stale_handle = LiveSessionHandle {
            session_id: session_id.clone(),
            task_id: first_task_id,
            generation: first_lease.generation,
        };

        let second_lease = runtime.register_live_session(&session_id, &second_task_id);
        let current_handle = LiveSessionHandle {
            session_id: session_id.clone(),
            task_id: second_task_id.clone(),
            generation: second_lease.generation,
        };

        runtime
            .interrupt_live_session(&current_handle, "current interrupt".to_string())
            .await
            .expect("cancel current live generation");
        let before = assert_session_cancel_control_request(
            &runtime,
            &session_id,
            &second_task_id,
            "current interrupt",
        )
        .await;

        let error = runtime
            .interrupt_live_session(&stale_handle, "stale interrupt".to_string())
            .await
            .expect_err("stale live handle should not mutate control request");
        assert!(
            error
                .to_string()
                .contains("cannot interrupt stale live session handle")
        );

        let after = runtime
            .inspect_control_request(&session_id)
            .await
            .expect("inspect control request after stale interrupt")
            .expect("session cancel control request after stale interrupt");
        assert_eq!(after, before);
    }

    #[test]
    fn inspect_live_session_returns_attached_for_current_live_generation() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        let attach = runtime.inspect_live_session(&session_id);

        assert_eq!(
            attach,
            LiveSessionAttachResult::Attached(LiveSessionHandle {
                session_id,
                task_id,
                generation: lease.generation,
            })
        );
    }

    #[test]
    fn inspect_live_session_returns_not_live_for_missing_session() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();

        assert!(
            matches!(
                runtime.inspect_live_session(&session_id),
                LiveSessionAttachResult::NotLive
            ),
            "missing live entry must report NotLive"
        );
    }

    #[test]
    fn inspect_live_session_returns_cancelled_with_current_task_id_and_generation() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        runtime
            .cancel_live_session(&session_id)
            .expect("cancelled live session");

        assert_eq!(
            runtime.inspect_live_session(&session_id),
            LiveSessionAttachResult::Cancelled {
                task_id,
                generation: lease.generation,
            }
        );
    }

    #[tokio::test]
    async fn attached_live_handle_can_interrupt_current_generation() {
        let dir = tempdir().expect("tempdir");
        let runtime = Arc::new(runtime_for(&dir));

        let started = runtime
            .start_task_live(
                "shell:sleep 1".to_string(),
                shell_only_auto_approved_profile(),
            )
            .await
            .expect("start live task");
        let attached = runtime
            .attach_live_session(&started.live.session_id)
            .expect("attach current generation");

        assert_eq!(attached.generation, started.live.generation);
        assert_eq!(attached.task_id, started.live.task_id);

        let cancelled = runtime
            .interrupt_live_session(&attached, "attached interrupt".to_string())
            .await
            .expect("interrupt attached live handle");
        assert_eq!(cancelled.state, ExecutionState::Cancelled);

        let finished = started.completion.await.expect("join").expect("run result");
        assert_eq!(finished.state, ExecutionState::Cancelled);
    }

    #[test]
    fn inspect_live_session_returns_terminalizing_with_current_task_id_and_generation() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        runtime.mark_live_session_terminalizing(&session_id, lease);

        assert_eq!(
            runtime.inspect_live_session(&session_id),
            LiveSessionAttachResult::Terminalizing {
                task_id,
                generation: lease.generation,
            }
        );
    }

    #[test]
    fn inspect_live_session_prefers_cancelled_over_terminalizing_when_both_flags_are_set() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        runtime.mark_live_session_terminalizing(&session_id, lease);
        runtime
            .cancel_live_session(&session_id)
            .expect("cancelled live session");

        assert_eq!(
            runtime.inspect_live_session(&session_id),
            LiveSessionAttachResult::Cancelled {
                task_id,
                generation: lease.generation,
            }
        );
    }

    #[tokio::test]
    async fn previous_attached_live_handle_becomes_stale_after_newer_generation() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let first_task_id = TaskId::new();
        let second_task_id = TaskId::new();

        runtime.register_live_session(&session_id, &first_task_id);
        let first_attached = runtime
            .attach_live_session(&session_id)
            .expect("attach first generation");

        let second_lease = runtime.register_live_session(&session_id, &second_task_id);
        let second_attached = runtime
            .attach_live_session(&session_id)
            .expect("attach second generation");

        let error = runtime
            .interrupt_live_session(&first_attached, "stale interrupt".to_string())
            .await
            .expect_err("stale attached handle should not interrupt newer generation");
        assert!(
            error
                .to_string()
                .contains("cannot interrupt stale live session handle")
        );

        assert_eq!(second_attached.task_id, second_task_id);
        assert_eq!(second_attached.generation, second_lease.generation);
        let cancelled = runtime
            .interrupt_live_session(&second_attached, "current interrupt".to_string())
            .await
            .expect("current attached handle interrupts current generation");
        assert_eq!(cancelled.state, ExecutionState::Cancelled);
        assert_eq!(cancelled.task_id, second_task_id);
    }

    #[test]
    fn attach_live_session_convenience_api_maps_attached_to_some_and_non_attachable_states_to_none()
    {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let missing_session_id = SessionId::new();
        assert!(
            runtime.attach_live_session(&missing_session_id).is_none(),
            "missing session should map to None"
        );

        let live_session_id = SessionId::new();
        let live_task_id = TaskId::new();
        let live_lease = runtime.register_live_session(&live_session_id, &live_task_id);
        let live_handle = runtime
            .attach_live_session(&live_session_id)
            .expect("attached handle");
        assert_eq!(
            live_handle,
            LiveSessionHandle {
                session_id: live_session_id.clone(),
                task_id: live_task_id,
                generation: live_lease.generation,
            }
        );

        let cancelled_session_id = SessionId::new();
        let cancelled_task_id = TaskId::new();
        runtime.register_live_session(&cancelled_session_id, &cancelled_task_id);
        runtime
            .cancel_live_session(&cancelled_session_id)
            .expect("cancelled live session");
        assert!(
            runtime.attach_live_session(&cancelled_session_id).is_none(),
            "cancelled live entry must map to None"
        );

        let terminalizing_session_id = SessionId::new();
        let terminalizing_task_id = TaskId::new();
        let terminalizing_lease =
            runtime.register_live_session(&terminalizing_session_id, &terminalizing_task_id);
        runtime.mark_live_session_terminalizing(&terminalizing_session_id, terminalizing_lease);
        assert!(
            runtime
                .attach_live_session(&terminalizing_session_id)
                .is_none(),
            "terminalizing live entry must map to None"
        );
    }

    #[tokio::test]
    async fn streaming_tool_stdout_chunks_are_persisted_before_completion() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(StreamingChunksToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        );

        let handle = runtime
            .start_task(
                "shell:ignored by streaming test executor".to_string(),
                shell_only_auto_approved_profile(),
            )
            .await
            .expect("start task");

        assert_eq!(handle.final_output, "first chunk\nsecond chunk");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        let tool_events: Vec<_> = resumed
            .events
            .iter()
            .filter_map(|event| match event {
                ExecutionEvent::ToolCallStdoutChunk { chunk, .. } => Some(format!("chunk:{chunk}")),
                ExecutionEvent::ToolCallCompleted { .. } => Some("completed".to_string()),
                _ => None,
            })
            .collect();

        assert_eq!(
            tool_events,
            vec!["chunk:first chunk\n", "chunk:second chunk\n", "completed"]
        );
    }

    #[tokio::test]
    async fn non_streaming_tool_keeps_buffered_execute_stdout_event() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BufferedToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        );

        let handle = runtime
            .start_task(
                "shell:ignored by buffered test executor".to_string(),
                shell_only_auto_approved_profile(),
            )
            .await
            .expect("start task");

        assert_eq!(handle.final_output, "buffered stdout");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        let tool_events: Vec<_> = resumed
            .events
            .iter()
            .filter_map(|event| match event {
                ExecutionEvent::ToolCallStdoutChunk { chunk, .. } => Some(format!("chunk:{chunk}")),
                ExecutionEvent::ToolCallCompleted { .. } => Some("completed".to_string()),
                _ => None,
            })
            .collect();

        assert_eq!(tool_events, vec!["chunk:buffered stdout\n", "completed"]);
    }

    #[tokio::test]
    async fn failed_streaming_tool_preserves_stdout_chunks_before_failure() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(FailingStreamingChunksToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        );

        let handle = runtime
            .start_task(
                "shell:ignored by failing streaming test executor".to_string(),
                shell_only_auto_approved_profile(),
            )
            .await
            .expect("start task");

        assert!(
            handle
                .final_output
                .contains("streaming failure after stdout")
        );

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        let tool_events: Vec<_> = resumed
            .events
            .iter()
            .filter_map(|event| match event {
                ExecutionEvent::ToolCallStdoutChunk { chunk, .. } => Some(format!("chunk:{chunk}")),
                ExecutionEvent::ToolCallFailed { error, .. } => {
                    Some(format!("failed:{}", error.message))
                }
                _ => None,
            })
            .collect();

        assert_eq!(
            tool_events,
            vec![
                "chunk:chunk before failure\n",
                "failed:streaming failure after stdout"
            ]
        );
    }

    #[tokio::test]
    async fn permission_denial_fails_the_task() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.tool_allowlist = vec!["filesystem".to_string()];
        profile.permission_policy.allowlist = vec!["filesystem".to_string()];

        let handle = runtime
            .start_task("shell:printf 'deny\\n'".to_string(), profile)
            .await
            .expect("start task");

        assert_eq!(handle.state, ExecutionState::Failed);
        assert!(handle.final_output.contains("tool denied"));
    }

    #[tokio::test]
    async fn tool_call_without_auto_allow_persists_waiting_for_approval() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let handle = runtime
            .start_task("shell:printf 'pending approval\\n'".to_string(), profile)
            .await
            .expect("start task");

        assert_eq!(handle.state, ExecutionState::WaitingForApproval);
        assert!(handle.final_output.contains("waiting for approval"));

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        let snapshot = resumed.latest_snapshot.as_ref().expect("snapshot");
        assert_eq!(snapshot.state, ExecutionState::WaitingForApproval);
        assert!(snapshot.pending_approval.is_some());
        assert!(resumed.resumed_context().pending_tool_approval.is_some());
        assert!(
            snapshot
                .pending_approval
                .as_ref()
                .and_then(|pending| pending.request_id.as_ref())
                .is_some()
        );
        assert_eq!(
            snapshot
                .pending_approval
                .as_ref()
                .and_then(|pending| pending.request_id.clone()),
            resumed
                .resumed_context()
                .pending_tool_approval
                .as_ref()
                .and_then(|pending| pending.request_id.clone())
        );
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallRequested { call, .. } if call.tool_name == "shell"
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallApproved { .. }
                | ExecutionEvent::ToolCallStarted { .. }
                | ExecutionEvent::TurnCompleted {
                    actor: AgentRole::Worker,
                    ..
                }
                | ExecutionEvent::SessionCompleted { .. }
        )));
    }

    #[tokio::test]
    async fn inspect_pending_tool_approval_returns_waiting_with_current_pending_approval() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let handle = runtime
            .start_task("shell:printf 'pending approval\\n'".to_string(), profile)
            .await
            .expect("start task");

        let inspection = runtime
            .inspect_pending_tool_approval(&handle.session_id)
            .await
            .expect("inspect pending approval");
        match inspection {
            PendingToolApprovalInspection::Waiting(pending_handle) => {
                let expected_call_id = runtime
                    .resume_context(&pending_handle.session_id)
                    .await
                    .expect("resume context")
                    .pending_tool_approval
                    .expect("pending approval")
                    .call
                    .id;
                assert_eq!(pending_handle.session_id, handle.session_id);
                assert_eq!(pending_handle.task_id, Some(handle.task_id));
                assert!(pending_handle.pending_approval.request_id.is_some());
                assert_eq!(pending_handle.pending_approval.call.id, expected_call_id);
                assert_eq!(pending_handle.pending_approval.call.tool_name, "shell");
                assert_eq!(
                    pending_handle
                        .pending_approval
                        .call
                        .arguments
                        .get("command")
                        .and_then(Value::as_str),
                    Some("printf 'pending approval\\n'")
                );
            }
            other => panic!("expected Waiting inspection, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn inspect_pending_tool_approval_returns_not_waiting_for_missing_or_non_waiting_session()
    {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let missing_session_id = SessionId::new();
        assert!(matches!(
            runtime
                .inspect_pending_tool_approval(&missing_session_id)
                .await
                .expect("inspect missing session"),
            PendingToolApprovalInspection::NotWaiting
        ));

        let completed = runtime
            .start_task(
                "shell:printf 'completed\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start completed task");
        assert!(matches!(
            runtime
                .inspect_pending_tool_approval(&completed.session_id)
                .await
                .expect("inspect completed session"),
            PendingToolApprovalInspection::NotWaiting
        ));
    }

    #[tokio::test]
    async fn freshly_inspected_pending_approval_handle_reports_resolvable() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task("shell:printf 'resolvable pending\\n'".to_string(), profile)
            .await
            .expect("start task");
        let inspection = runtime
            .inspect_pending_tool_approval(&pending.session_id)
            .await
            .expect("inspect pending approval");
        let pending_handle = match inspection {
            PendingToolApprovalInspection::Waiting(handle) => handle,
            other => panic!("expected Waiting inspection, got {other:?}"),
        };
        assert!(pending_handle.pending_approval.request_id.is_some());

        assert_eq!(
            runtime
                .inspect_pending_tool_approval_handle(&pending_handle)
                .await
                .expect("inspect pending approval handle"),
            PendingToolApprovalResolutionInspection::Resolvable {
                task_id: pending_handle.task_id.clone(),
            }
        );
    }

    #[tokio::test]
    async fn inspect_pending_tool_approval_recovers_event_only_pending_boundary_without_task_id() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "shell".to_string(),
            arguments: serde_json::json!({ "command": "printf event-only" }),
            requested_by: AgentId::new(),
        };

        runtime
            .session_store
            .append(
                &session_id,
                &ExecutionEvent::ToolCallRequested {
                    trace_id: None,
                    task_step_id: None,
                    call: call.clone(),
                },
            )
            .await
            .expect("append request");

        let inspection = runtime
            .inspect_pending_tool_approval(&session_id)
            .await
            .expect("inspect event-only pending approval");
        match inspection {
            PendingToolApprovalInspection::Waiting(pending_handle) => {
                assert_eq!(pending_handle.session_id, session_id);
                assert_eq!(pending_handle.task_id, None);
                assert_eq!(pending_handle.pending_approval.request_id, None);
                assert_eq!(pending_handle.pending_approval.call, call);
                assert_eq!(
                    runtime
                        .inspect_pending_tool_approval_handle(&pending_handle)
                        .await
                        .expect("inspect event-only handle"),
                    PendingToolApprovalResolutionInspection::MissingSnapshot
                );
            }
            other => panic!("expected Waiting inspection, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn legacy_snapshot_backed_pending_approval_without_request_id_still_resolves_through_call_id_fallback()
     {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task(
                "shell:printf 'legacy pending\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start task");
        let snapshot_seq = runtime
            .resume_session(&pending.session_id)
            .await
            .expect("resume pending session")
            .latest_snapshot
            .as_ref()
            .expect("snapshot")
            .seq;
        remove_request_id_from_latest_snapshot(&dir, &pending.session_id, snapshot_seq).await;

        let inspection = runtime
            .inspect_pending_tool_approval(&pending.session_id)
            .await
            .expect("inspect legacy snapshot-backed pending approval");
        let pending_handle = match inspection {
            PendingToolApprovalInspection::Waiting(handle) => handle,
            other => panic!("expected Waiting inspection, got {other:?}"),
        };
        assert_eq!(pending_handle.pending_approval.request_id, None);
        assert_eq!(
            runtime
                .inspect_pending_tool_approval_handle(&pending_handle)
                .await
                .expect("inspect legacy handle"),
            PendingToolApprovalResolutionInspection::Resolvable {
                task_id: pending_handle.task_id.clone(),
            }
        );

        let approved = runtime
            .approve_pending_tool_approval_handle(&pending_handle, profile)
            .await
            .expect("approve legacy handle through call-id fallback");
        assert_eq!(approved.state, ExecutionState::Completed);
    }

    #[tokio::test]
    async fn legacy_snapshot_backed_pending_approval_without_request_id_is_rejected_by_request_id_api_but_call_id_path_still_works()
     {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task(
                "shell:printf 'legacy request id raw\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start task");
        let resumed = runtime
            .resume_session(&pending.session_id)
            .await
            .expect("resume pending session");
        let snapshot_seq = resumed.latest_snapshot.as_ref().expect("snapshot").seq;
        let pending_call_id = resumed
            .resumed_context()
            .pending_tool_approval
            .expect("pending approval")
            .call
            .id;
        remove_request_id_from_latest_snapshot(&dir, &pending.session_id, snapshot_seq).await;

        let request_id_error = runtime
            .approve_pending_tool_call_request_id(
                pending.session_id.clone(),
                PendingToolApprovalId::new(),
                profile.clone(),
            )
            .await
            .expect_err("legacy pending approval should reject request-id api");
        assert!(
            request_id_error
                .to_string()
                .contains("request id is unavailable for legacy pending approval")
        );

        let approved = runtime
            .approve_pending_tool_call(pending.session_id, pending_call_id, profile)
            .await
            .expect("legacy pending approval should still allow call-id path");
        assert_eq!(approved.state, ExecutionState::Completed);
    }

    #[tokio::test]
    async fn legacy_snapshot_backed_pending_approval_without_request_id_rejects_request_id_denial_but_keeps_call_id_denial_path()
     {
        let dir = tempdir().expect("tempdir");
        let runtime =
            runtime_for(&dir).with_planner_router(Arc::new(ReplanningTestRouter::default()));
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task(
                "shell:printf 'legacy request id deny\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start task");
        let resumed = runtime
            .resume_session(&pending.session_id)
            .await
            .expect("resume pending session");
        let snapshot_seq = resumed.latest_snapshot.as_ref().expect("snapshot").seq;
        let pending_call_id = resumed
            .resumed_context()
            .pending_tool_approval
            .expect("pending approval")
            .call
            .id;
        remove_request_id_from_latest_snapshot(&dir, &pending.session_id, snapshot_seq).await;

        let request_id_error = runtime
            .deny_pending_tool_call_request_id(
                pending.session_id.clone(),
                PendingToolApprovalId::new(),
                "tool shell is not auto-approved".to_string(),
                profile.clone(),
            )
            .await
            .expect_err("legacy pending approval should reject request-id denial");
        assert!(
            request_id_error
                .to_string()
                .contains("request id is unavailable for legacy pending approval")
        );

        let denied = runtime
            .deny_pending_tool_call(
                pending.session_id.clone(),
                pending_call_id.clone(),
                "tool shell is not auto-approved".to_string(),
                profile,
            )
            .await
            .expect("legacy pending approval should still allow call-id denial");
        assert_eq!(denied.state, ExecutionState::Failed);

        let resumed = runtime
            .resume_session(&pending.session_id)
            .await
            .expect("resume denied session");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallDenied { call_id, .. } if *call_id == pending_call_id
        )));
    }

    #[tokio::test]
    async fn session_resume_preserves_pending_approval_request_id_from_waiting_snapshot() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task("shell:printf 'request id snapshot\\n'".to_string(), profile)
            .await
            .expect("start task");

        let resumed = runtime
            .resume_session(&pending.session_id)
            .await
            .expect("resume pending session");
        let snapshot_pending = resumed
            .latest_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.pending_approval.clone())
            .expect("snapshot pending approval");
        let resumed_pending = resumed
            .resumed_context()
            .pending_tool_approval
            .expect("resumed pending approval");

        assert!(snapshot_pending.request_id.is_some());
        assert_eq!(resumed_pending.request_id, snapshot_pending.request_id);
    }

    #[tokio::test]
    async fn approval_resume_executes_pending_tool_call() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending_handle = runtime
            .start_task(
                "shell:printf 'approved pending\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start task");
        let pending_call_id = runtime
            .resume_context(&pending_handle.session_id)
            .await
            .expect("resume context")
            .pending_tool_approval
            .expect("pending approval");
        assert!(pending_call_id.request_id.is_some());
        let pending_call_id = pending_call_id.call.id;

        let approved = runtime
            .approve_pending_tool_call(
                pending_handle.session_id.clone(),
                pending_call_id.clone(),
                profile,
            )
            .await
            .expect("approve pending tool");

        assert_eq!(approved.state, ExecutionState::Completed);
        assert_eq!(approved.final_output.trim(), "approved pending");
        let resumed = runtime
            .resume_session(&approved.session_id)
            .await
            .expect("resume");
        assert!(resumed.resumed_context().pending_tool_approval.is_none());
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallApproved { call_id, .. } if *call_id == pending_call_id
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallStarted { call_id, .. } if *call_id == pending_call_id
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallCompleted { call_id, result, .. }
                if *call_id == pending_call_id && result.success
        )));
        assert_eq!(
            resumed
                .events
                .iter()
                .filter(|event| matches!(
                    event,
                    ExecutionEvent::ToolCallRequested { call, .. } if call.id == pending_call_id
                ))
                .count(),
            1
        );
    }

    #[tokio::test]
    async fn request_id_raw_approval_executes_pending_tool_call() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending_handle = runtime
            .start_task(
                "shell:printf 'approved by request id\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start task");
        let pending = runtime
            .resume_context(&pending_handle.session_id)
            .await
            .expect("resume context")
            .pending_tool_approval
            .expect("pending approval");
        let pending_request_id = pending.request_id.expect("request id");
        let pending_call_id = pending.call.id;

        let approved = runtime
            .approve_pending_tool_call_request_id(
                pending_handle.session_id.clone(),
                pending_request_id,
                profile,
            )
            .await
            .expect("approve pending tool by request id");

        assert_eq!(approved.state, ExecutionState::Completed);
        assert_eq!(approved.final_output.trim(), "approved by request id");
        let resumed = runtime
            .resume_session(&approved.session_id)
            .await
            .expect("resume");
        assert!(resumed.resumed_context().pending_tool_approval.is_none());
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallApproved { call_id, .. } if *call_id == pending_call_id
        )));
    }

    #[tokio::test]
    async fn request_id_raw_denial_replans_from_pending_boundary() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            runtime_for(&dir).with_planner_router(Arc::new(ReplanningTestRouter::default()));
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending_handle = runtime
            .start_task(
                "shell:printf 'deny recovery\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start task");
        let pending = runtime
            .resume_context(&pending_handle.session_id)
            .await
            .expect("resume context")
            .pending_tool_approval
            .expect("pending approval");
        let pending_request_id = pending.request_id.expect("request id");
        let pending_call_id = pending.call.id;

        let denied = runtime
            .deny_pending_tool_call_request_id(
                pending_handle.session_id.clone(),
                pending_request_id,
                "tool shell is not auto-approved".to_string(),
                profile,
            )
            .await
            .expect("deny pending tool by request id");

        assert_eq!(denied.state, ExecutionState::Failed);
        let resumed = runtime
            .resume_session(&denied.session_id)
            .await
            .expect("resume");
        assert!(resumed.resumed_context().pending_tool_approval.is_none());
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorObservationRecorded {
                observation: PlannerObservation::PermissionDenied(PermissionDeniedObservation {
                    tool_name,
                    denial_reason,
                    ..
                }),
                ..
            } if tool_name == "shell" && denial_reason.contains("not auto-approved")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, reason, .. }
                if instruction == "fs:list:."
                    && reason.contains("replan after permission denial")
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallStarted { call_id, .. } if *call_id == pending_call_id
        )));
    }

    #[tokio::test]
    async fn approved_pending_approval_handle_reports_not_waiting_after_resolution() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task(
                "shell:printf 'approve then inspect\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start task");
        let inspection = runtime
            .inspect_pending_tool_approval(&pending.session_id)
            .await
            .expect("inspect pending approval");
        let pending_handle = match inspection {
            PendingToolApprovalInspection::Waiting(handle) => handle,
            other => panic!("expected Waiting inspection, got {other:?}"),
        };

        runtime
            .approve_pending_tool_approval_handle(&pending_handle, profile)
            .await
            .expect("approve pending tool");

        assert_eq!(
            runtime
                .inspect_pending_tool_approval_handle(&pending_handle)
                .await
                .expect("inspect resolved handle"),
            PendingToolApprovalResolutionInspection::NotWaiting
        );
    }

    #[tokio::test]
    async fn inspected_pending_approval_handle_can_be_approved_through_thin_resolution_path() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending_handle = runtime
            .start_task(
                "shell:printf 'approved from handle\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start task");
        let inspection = runtime
            .inspect_pending_tool_approval(&pending_handle.session_id)
            .await
            .expect("inspect pending approval");
        let approval_handle = match inspection {
            PendingToolApprovalInspection::Waiting(handle) => handle,
            other => panic!("expected Waiting inspection, got {other:?}"),
        };

        let approved = runtime
            .approve_pending_tool_approval_handle(&approval_handle, profile)
            .await
            .expect("approve pending tool from handle");

        assert_eq!(approved.state, ExecutionState::Completed);
        assert_eq!(Some(approved.task_id), approval_handle.task_id);
        assert_eq!(approved.final_output.trim(), "approved from handle");
    }

    #[tokio::test]
    async fn cancel_session_interrupts_in_flight_approved_tool_call() {
        let dir = tempdir().expect("tempdir");
        let marker = dir.path().join("live-cancel-marker");
        let runtime = Arc::new(runtime_for(&dir));
        let mut pending_profile = shell_auto_approved_profile();
        pending_profile.permission_policy.auto_allow = false;

        let pending_handle = runtime
            .start_task(
                "shell:printf 'started\\n'; sleep 1; printf done > live-cancel-marker".to_string(),
                pending_profile.clone(),
            )
            .await
            .expect("start task");
        assert_eq!(pending_handle.state, ExecutionState::WaitingForApproval);
        let pending_call_id = runtime
            .resume_context(&pending_handle.session_id)
            .await
            .expect("resume context")
            .pending_tool_approval
            .expect("pending approval");
        assert!(pending_call_id.request_id.is_some());
        let pending_call_id = pending_call_id.call.id;

        let runtime_for_approval = Arc::clone(&runtime);
        let approved_session_id = pending_handle.session_id.clone();
        let approval_profile = pending_profile.clone();
        let approval = tokio::spawn(async move {
            runtime_for_approval
                .approve_pending_tool_call(approved_session_id, pending_call_id, approval_profile)
                .await
        });

        let mut saw_started_chunk = false;
        for _ in 0..20 {
            let resumed = runtime
                .resume_session(&pending_handle.session_id)
                .await
                .expect("resume while waiting for started chunk");
            saw_started_chunk = resumed.events.iter().any(|event| {
                matches!(
                    event,
                    ExecutionEvent::ToolCallStdoutChunk { chunk, .. } if chunk == "started\n"
                )
            });
            if saw_started_chunk {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(
            saw_started_chunk,
            "approved tool should emit its first stdout chunk before cancellation"
        );

        let cancelled = runtime
            .cancel_session(
                pending_handle.session_id.clone(),
                "user interrupt".to_string(),
            )
            .await
            .expect("cancel running tool");
        assert_eq!(cancelled.state, ExecutionState::Cancelled);

        let approved = approval.await.expect("join").expect("approval result");
        assert_eq!(approved.state, ExecutionState::Cancelled);

        tokio::time::sleep(Duration::from_millis(1200)).await;
        assert!(
            !marker.exists(),
            "cancelled in-flight shell command should not keep running"
        );

        let resumed = runtime
            .resume_session(&pending_handle.session_id)
            .await
            .expect("resume");
        assert_eq!(
            resumed.latest_snapshot.as_ref().expect("snapshot").state,
            ExecutionState::Cancelled
        );
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallStdoutChunk { chunk, .. } if chunk == "started\n"
        )));
        assert!(
            !resumed
                .events
                .iter()
                .any(|event| matches!(event, ExecutionEvent::ToolCallCompleted { .. }))
        );
    }

    #[test]
    fn stale_live_session_unregister_keeps_new_generation_registered() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let first_task_id = TaskId::new();
        let second_task_id = TaskId::new();

        let first_lease = runtime.register_live_session(&session_id, &first_task_id);
        let second_lease = runtime.register_live_session(&session_id, &second_task_id);

        runtime.unregister_live_session(&session_id, first_lease);

        let live = runtime
            .live_sessions
            .lock()
            .expect("live session registry")
            .get(&session_id)
            .cloned()
            .expect("newer generation should remain registered");
        assert_eq!(live.generation, second_lease.generation);
        assert_eq!(live.task_id, second_task_id);
    }

    #[test]
    fn stale_live_session_cancelled_handle_does_not_see_new_generation() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let first_task_id = TaskId::new();
        let second_task_id = TaskId::new();

        let first_lease = runtime.register_live_session(&session_id, &first_task_id);
        let second_lease = runtime.register_live_session(&session_id, &second_task_id);
        let live = runtime
            .cancel_live_session(&session_id)
            .expect("latest live session");

        assert_eq!(live.generation, second_lease.generation);
        assert!(
            runtime
                .live_session_cancelled_handle(&session_id, first_lease)
                .is_none(),
            "stale generation must not observe the newer cancelled handle"
        );
        let handle = runtime
            .live_session_cancelled_handle(&session_id, second_lease)
            .expect("current generation cancelled handle");
        assert_eq!(handle.task_id, second_task_id);
        assert_eq!(handle.state, ExecutionState::Cancelled);
    }

    #[tokio::test]
    async fn cancel_session_interrupts_first_turn_before_snapshot_exists() {
        let dir = tempdir().expect("tempdir");
        let marker = dir.path().join("first-turn-live-cancel-marker");
        let runtime = Arc::new(runtime_for(&dir));
        let session_id = SessionId::new();
        let running_session_id = session_id.clone();

        let runtime_for_run = Arc::clone(&runtime);
        let running = tokio::spawn(async move {
            runtime_for_run
                .start_task_with_session_id(
                    running_session_id,
                    "shell:printf 'started\\n'; sleep 1; printf done > first-turn-live-cancel-marker"
                        .to_string(),
                    shell_auto_approved_profile(),
                )
                .await
        });

        let mut observed_started = false;
        for _ in 0..20 {
            let resumed = runtime
                .resume_session(&session_id)
                .await
                .expect("resume while first turn is running");
            observed_started = resumed.events.iter().any(|event| {
                matches!(
                    event,
                    ExecutionEvent::ToolCallStdoutChunk { chunk, .. } if chunk == "started\n"
                )
            });
            if observed_started {
                assert!(
                    resumed.latest_snapshot.is_none(),
                    "first-turn live cancel regression must run before a snapshot exists"
                );
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(
            observed_started,
            "first-turn shell command should have started before cancellation"
        );

        let cancelled = runtime
            .cancel_session(session_id.clone(), "user interrupt".to_string())
            .await
            .expect("cancel first turn");
        assert_eq!(cancelled.state, ExecutionState::Cancelled);

        let finished = running.await.expect("join").expect("run result");
        assert_eq!(finished.state, ExecutionState::Cancelled);

        tokio::time::sleep(Duration::from_millis(1200)).await;
        assert!(
            !marker.exists(),
            "cancelled first-turn shell command should not keep running"
        );

        let resumed = runtime
            .resume_session(&session_id)
            .await
            .expect("resume after first-turn cancel");
        assert_eq!(
            resumed.latest_snapshot.as_ref().expect("snapshot").state,
            ExecutionState::Cancelled
        );
    }

    #[tokio::test]
    async fn cancel_session_interrupts_in_flight_continue_session_tool_call() {
        let dir = tempdir().expect("tempdir");
        let marker = dir.path().join("continue-live-cancel-marker");
        let runtime = Arc::new(runtime_for(&dir));

        let initial = runtime
            .start_task(
                "shell:printf 'baseline\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start baseline");
        assert_eq!(initial.state, ExecutionState::Completed);

        let runtime_for_continue = Arc::clone(&runtime);
        let continued_session_id = initial.session_id.clone();
        let continue_run = tokio::spawn(async move {
            runtime_for_continue
                .continue_session(
                    continued_session_id,
                    "shell:printf 'continued-started\\n'; sleep 1; printf done > continue-live-cancel-marker"
                        .to_string(),
                    shell_auto_approved_profile(),
                )
                .await
        });

        let mut observed_resumed_tool_start = false;
        for _ in 0..20 {
            let resumed = runtime
                .resume_session(&initial.session_id)
                .await
                .expect("resume while continue is running");
            observed_resumed_tool_start = resumed.events.iter().any(|event| {
                matches!(
                    event,
                    ExecutionEvent::ToolCallStdoutChunk { chunk, .. } if chunk == "continued-started\n"
                )
            });
            if observed_resumed_tool_start {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(
            observed_resumed_tool_start,
            "resumed continue-session tool should have started before cancellation"
        );

        let cancelled = runtime
            .cancel_session(initial.session_id.clone(), "user interrupt".to_string())
            .await
            .expect("cancel resumed tool");
        assert_eq!(cancelled.state, ExecutionState::Cancelled);

        let continued = continue_run.await.expect("join").expect("continue result");
        assert_eq!(continued.state, ExecutionState::Cancelled);

        tokio::time::sleep(Duration::from_millis(1200)).await;
        assert!(
            !marker.exists(),
            "cancelled continue-session shell command should not keep running"
        );

        let resumed = runtime
            .resume_session(&initial.session_id)
            .await
            .expect("resume after cancel");
        assert_eq!(
            resumed.latest_snapshot.as_ref().expect("snapshot").state,
            ExecutionState::Cancelled
        );
        assert!(
            resumed
                .events
                .iter()
                .any(|event| matches!(event, ExecutionEvent::SessionResumed { .. }))
        );
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallStdoutChunk { chunk, .. } if chunk == "continued-started\n"
        )));
        assert_eq!(
            resumed
                .events
                .iter()
                .filter(|event| matches!(event, ExecutionEvent::ToolCallCompleted { .. }))
                .count(),
            1
        );
        assert!(
            resumed
                .events
                .iter()
                .filter(|event| matches!(event, ExecutionEvent::ToolCallStarted { .. }))
                .count()
                >= 2
        );
    }

    #[tokio::test]
    async fn denial_resume_replans_from_pending_boundary() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            runtime_for(&dir).with_planner_router(Arc::new(ReplanningTestRouter::default()));
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending_handle = runtime
            .start_task(
                "shell:printf 'deny recovery\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start task");
        let pending_call_id = runtime
            .resume_context(&pending_handle.session_id)
            .await
            .expect("resume context")
            .pending_tool_approval
            .expect("pending approval")
            .call
            .id;
        let denied = runtime
            .deny_pending_tool_call(
                pending_handle.session_id.clone(),
                pending_call_id.clone(),
                "tool shell is not auto-approved".to_string(),
                profile,
            )
            .await
            .expect("deny pending tool");

        assert_eq!(denied.state, ExecutionState::Failed);
        let resumed = runtime
            .resume_session(&denied.session_id)
            .await
            .expect("resume");
        assert!(resumed.resumed_context().pending_tool_approval.is_none());
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorObservationRecorded {
                observation: PlannerObservation::PermissionDenied(PermissionDeniedObservation {
                    tool_name,
                    denial_reason,
                    ..
                }),
                ..
            } if tool_name == "shell" && denial_reason.contains("not auto-approved")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, reason, .. }
                if instruction == "fs:list:."
                    && reason.contains("replan after permission denial")
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallStarted { call_id, .. } if *call_id == pending_call_id
        )));
    }

    #[tokio::test]
    async fn inspected_pending_approval_handle_can_be_denied_through_thin_resolution_path() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            runtime_for(&dir).with_planner_router(Arc::new(ReplanningTestRouter::default()));
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task(
                "shell:printf 'deny from handle\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start task");
        let inspection = runtime
            .inspect_pending_tool_approval(&pending.session_id)
            .await
            .expect("inspect pending approval");
        let approval_handle = match inspection {
            PendingToolApprovalInspection::Waiting(handle) => handle,
            other => panic!("expected Waiting inspection, got {other:?}"),
        };
        assert!(approval_handle.pending_approval.request_id.is_some());

        let denied = runtime
            .deny_pending_tool_approval_handle(
                &approval_handle,
                "tool shell is not auto-approved".to_string(),
                profile,
            )
            .await
            .expect("deny pending tool from handle");

        assert_eq!(denied.state, ExecutionState::Failed);
        assert_eq!(Some(denied.task_id), approval_handle.task_id);
    }

    #[tokio::test]
    async fn denied_pending_approval_handle_reports_not_waiting_after_resolution() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            runtime_for(&dir).with_planner_router(Arc::new(ReplanningTestRouter::default()));
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task(
                "shell:printf 'deny then inspect\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start task");
        let inspection = runtime
            .inspect_pending_tool_approval(&pending.session_id)
            .await
            .expect("inspect pending approval");
        let pending_handle = match inspection {
            PendingToolApprovalInspection::Waiting(handle) => handle,
            other => panic!("expected Waiting inspection, got {other:?}"),
        };
        assert!(pending_handle.pending_approval.request_id.is_some());

        runtime
            .deny_pending_tool_approval_handle(
                &pending_handle,
                "tool shell is not auto-approved".to_string(),
                profile,
            )
            .await
            .expect("deny pending tool");

        assert_eq!(
            runtime
                .inspect_pending_tool_approval_handle(&pending_handle)
                .await
                .expect("inspect denied handle"),
            PendingToolApprovalResolutionInspection::NotWaiting
        );
    }

    #[tokio::test]
    async fn cannot_approve_resolved_pending_tool_call_twice() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending_handle = runtime
            .start_task(
                "shell:printf 'approve once\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start task");
        let pending_call_id = runtime
            .resume_context(&pending_handle.session_id)
            .await
            .expect("resume context")
            .pending_tool_approval
            .expect("pending approval")
            .call
            .id;
        runtime
            .approve_pending_tool_call(
                pending_handle.session_id.clone(),
                pending_call_id.clone(),
                profile.clone(),
            )
            .await
            .expect("first approval");

        let error = runtime
            .approve_pending_tool_call(pending_handle.session_id, pending_call_id, profile)
            .await
            .expect_err("second approval should fail");

        assert!(error.to_string().contains("no pending tool approval"));
    }

    #[tokio::test]
    async fn stale_pending_tool_call_approval_is_rejected() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending_handle = runtime
            .start_task(
                "shell:printf 'stale approval\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start task");
        let error = runtime
            .approve_pending_tool_call(pending_handle.session_id, ToolCallId::new(), profile)
            .await
            .expect_err("stale call id should fail");

        assert!(error.to_string().contains("call id mismatch"));
    }

    #[tokio::test]
    async fn stale_pending_tool_call_request_id_approval_is_rejected() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending_handle = runtime
            .start_task(
                "shell:printf 'stale request id raw\\n'".to_string(),
                profile,
            )
            .await
            .expect("start task");
        let error = runtime
            .approve_pending_tool_call_request_id(
                pending_handle.session_id,
                PendingToolApprovalId::new(),
                shell_auto_approved_profile(),
            )
            .await
            .expect_err("stale request id should fail");

        assert!(error.to_string().contains("request id mismatch"));
    }

    #[tokio::test]
    async fn cancelled_pending_tool_request_id_approval_is_rejected_explicitly() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task(
                "shell:printf 'approve after cancel by request id\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start pending task");
        let pending_request_id = runtime
            .resume_context(&pending.session_id)
            .await
            .expect("resume context")
            .pending_tool_approval
            .expect("pending approval")
            .request_id
            .expect("request id");
        runtime
            .cancel_session(pending.session_id.clone(), "user interrupt".to_string())
            .await
            .expect("cancel session");

        let error = runtime
            .approve_pending_tool_call_request_id(pending.session_id, pending_request_id, profile)
            .await
            .expect_err("cancelled session should reject request-id approval");

        assert!(error.to_string().contains("session is cancelled"));
    }

    #[tokio::test]
    async fn resolved_pending_tool_request_id_denial_is_rejected_as_not_waiting() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task(
                "shell:printf 'deny after resolve by request id\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start pending task");
        let pending_request_id = runtime
            .resume_context(&pending.session_id)
            .await
            .expect("resume context")
            .pending_tool_approval
            .expect("pending approval")
            .request_id
            .expect("request id");
        runtime
            .approve_pending_tool_call_request_id(
                pending.session_id.clone(),
                pending_request_id.clone(),
                profile.clone(),
            )
            .await
            .expect("approve pending tool");

        let error = runtime
            .deny_pending_tool_call_request_id(
                pending.session_id,
                pending_request_id,
                "too late".to_string(),
                profile,
            )
            .await
            .expect_err("resolved session should reject request-id denial");

        assert!(error.to_string().contains("no pending tool approval"));
    }

    #[tokio::test]
    async fn pending_tool_approval_handle_call_id_mutation_still_resolves_when_request_id_matches()
    {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task(
                "shell:printf 'stale handle approval\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start task");
        let inspection = runtime
            .inspect_pending_tool_approval(&pending.session_id)
            .await
            .expect("inspect pending approval");
        let mut approval_handle = match inspection {
            PendingToolApprovalInspection::Waiting(handle) => handle,
            other => panic!("expected Waiting inspection, got {other:?}"),
        };
        approval_handle.pending_approval.call.id = ToolCallId::new();

        let approved = runtime
            .approve_pending_tool_approval_handle(&approval_handle, profile)
            .await
            .expect("request-id-matched handle should still approve");
        assert_eq!(approved.state, ExecutionState::Completed);

        let resolution = runtime
            .inspect_pending_tool_approval_handle(&approval_handle)
            .await
            .expect("inspect stale handle");
        assert_eq!(
            resolution,
            PendingToolApprovalResolutionInspection::NotWaiting
        );
    }

    #[tokio::test]
    async fn stale_pending_tool_approval_handle_request_id_rejects_even_when_call_id_matches() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            runtime_for(&dir).with_planner_router(Arc::new(ReplanningTestRouter::default()));
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task(
                "shell:printf 'request id stale\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start task");
        let inspection = runtime
            .inspect_pending_tool_approval(&pending.session_id)
            .await
            .expect("inspect pending approval");
        let mut approval_handle = match inspection {
            PendingToolApprovalInspection::Waiting(handle) => handle,
            other => panic!("expected Waiting inspection, got {other:?}"),
        };
        approval_handle.pending_approval.request_id = Some(PendingToolApprovalId::new());

        let resolution = runtime
            .inspect_pending_tool_approval_handle(&approval_handle)
            .await
            .expect("inspect stale request-id handle");
        assert!(matches!(
            resolution,
            PendingToolApprovalResolutionInspection::StaleHandle { .. }
        ));

        let approve_error = runtime
            .approve_pending_tool_approval_handle(&approval_handle, profile.clone())
            .await
            .expect_err("stale request id should fail through approve handle path");
        assert!(
            approve_error
                .to_string()
                .contains("pending tool approval handle mismatch")
        );

        let deny_error = runtime
            .deny_pending_tool_approval_handle(
                &approval_handle,
                "tool shell is not auto-approved".to_string(),
                profile,
            )
            .await
            .expect_err("stale request id should fail through deny handle path");
        assert!(
            deny_error
                .to_string()
                .contains("pending tool approval handle mismatch")
        );
    }

    #[tokio::test]
    async fn cancel_session_clears_pending_tool_approval() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task(
                "shell:printf 'cancel pending\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start pending task");
        assert_eq!(pending.state, ExecutionState::WaitingForApproval);
        assert!(
            runtime
                .resume_context(&pending.session_id)
                .await
                .expect("resume context")
                .pending_tool_approval
                .is_some()
        );

        let cancelled = runtime
            .cancel_session(pending.session_id.clone(), "user interrupt".to_string())
            .await
            .expect("cancel session");

        assert_eq!(cancelled.state, ExecutionState::Cancelled);
        assert_eq!(cancelled.final_output, "session cancelled: user interrupt");
        let resumed = runtime
            .resume_session(&pending.session_id)
            .await
            .expect("resume cancelled session");
        let snapshot = resumed.latest_snapshot.as_ref().expect("snapshot");
        assert_eq!(snapshot.state, ExecutionState::Cancelled);
        assert_eq!(snapshot.pending_approval, None);
        assert_eq!(resumed.resumed_context().pending_tool_approval, None);
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::SessionCancelled { reason } if reason == "user interrupt"
        )));

        let error = runtime
            .approve_pending_tool_call(pending.session_id, ToolCallId::new(), profile)
            .await
            .expect_err("cancelled session has no pending approval");
        assert!(error.to_string().contains("session is cancelled"));
    }

    #[tokio::test]
    async fn inspect_pending_tool_approval_returns_cancelled_for_cancelled_session() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task(
                "shell:printf 'cancel pending\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start pending task");

        let cancelled = runtime
            .cancel_session(pending.session_id.clone(), "user interrupt".to_string())
            .await
            .expect("cancel session");

        assert_eq!(
            runtime
                .inspect_pending_tool_approval(&pending.session_id)
                .await
                .expect("inspect cancelled session"),
            PendingToolApprovalInspection::Cancelled {
                task_id: cancelled.task_id.clone(),
            }
        );

        let inspection = runtime
            .inspect_pending_tool_approval(&pending.session_id)
            .await
            .expect("inspect cancelled session");
        let pending_handle = PendingToolApprovalHandle {
            session_id: pending.session_id.clone(),
            task_id: Some(cancelled.task_id.clone()),
            pending_approval: PendingToolApproval {
                request_id: None,
                trace_id: None,
                task_step_id: None,
                turn_index: None,
                worker_prompt: None,
                worker_source_request: None,
                call: ToolCall {
                    id: ToolCallId::new(),
                    tool_name: "shell".to_string(),
                    arguments: serde_json::json!({ "command": "printf cancelled" }),
                    requested_by: AgentId::new(),
                },
            },
        };
        assert!(matches!(
            inspection,
            PendingToolApprovalInspection::Cancelled { .. }
        ));
        assert_eq!(
            runtime
                .inspect_pending_tool_approval_handle(&pending_handle)
                .await
                .expect("inspect cancelled handle"),
            PendingToolApprovalResolutionInspection::Cancelled {
                task_id: cancelled.task_id,
            }
        );
    }

    #[tokio::test]
    async fn inspect_pending_tool_approval_handle_matrix_reports_missing_snapshot() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let call = ToolCall {
            id: ToolCallId::new(),
            tool_name: "shell".to_string(),
            arguments: serde_json::json!({ "command": "printf event-only matrix" }),
            requested_by: AgentId::new(),
        };

        runtime
            .session_store
            .append(
                &session_id,
                &ExecutionEvent::ToolCallRequested {
                    trace_id: None,
                    task_step_id: None,
                    call: call.clone(),
                },
            )
            .await
            .expect("append request");

        let inspection = runtime
            .inspect_pending_tool_approval(&session_id)
            .await
            .expect("inspect pending approval");
        let PendingToolApprovalInspection::Waiting(pending_handle) = inspection else {
            panic!("expected waiting inspection");
        };

        let matrix = runtime
            .inspect_pending_tool_approval_handle_matrix(&pending_handle)
            .await
            .expect("inspect pending handle matrix");
        let PendingControlRequestHandleInspectionMatrix::MissingSnapshot {
            request,
            current_handle,
        } = matrix
        else {
            panic!("expected missing snapshot");
        };
        assert_eq!(current_handle, pending_handle);
        assert_eq!(
            request,
            ControlRequestRecord::pending_tool_approval(
                session_id,
                None,
                &pending_handle.pending_approval,
            )
        );
    }

    #[tokio::test]
    async fn inspect_pending_tool_approval_handle_matrix_reports_stale_handle_with_current_request()
    {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task("shell:printf 'matrix stale\\n'".to_string(), profile)
            .await
            .expect("start task");
        let inspection = runtime
            .inspect_pending_tool_approval(&pending.session_id)
            .await
            .expect("inspect pending approval");
        let PendingToolApprovalInspection::Waiting(mut stale_handle) = inspection else {
            panic!("expected waiting inspection");
        };
        stale_handle.pending_approval.request_id = Some(PendingToolApprovalId::new());

        let matrix = runtime
            .inspect_pending_tool_approval_handle_matrix(&stale_handle)
            .await
            .expect("inspect stale handle matrix");
        let PendingControlRequestHandleInspectionMatrix::StaleHandle {
            current_request,
            current_handle,
        } = matrix
        else {
            panic!("expected stale handle");
        };
        assert_eq!(current_request.kind, ControlRequestKind::ToolApproval);
        assert_eq!(current_request.state, ControlRequestState::Open);
        assert_eq!(current_request.target.session_id, pending.session_id);
        assert_ne!(
            current_handle.pending_approval.request_id,
            stale_handle.pending_approval.request_id
        );
    }

    #[tokio::test]
    async fn inspect_pending_tool_approval_handle_matrix_reports_resolved_not_waiting_request() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task(
                "shell:printf 'matrix resolved\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start task");
        let inspection = runtime
            .inspect_pending_tool_approval(&pending.session_id)
            .await
            .expect("inspect pending approval");
        let PendingToolApprovalInspection::Waiting(pending_handle) = inspection else {
            panic!("expected waiting inspection");
        };

        runtime
            .approve_pending_tool_approval_handle(&pending_handle, profile)
            .await
            .expect("approve pending tool");

        let matrix = runtime
            .inspect_pending_tool_approval_handle_matrix(&pending_handle)
            .await
            .expect("inspect resolved handle matrix");
        let PendingControlRequestHandleInspectionMatrix::NotWaiting { request } = matrix else {
            panic!("expected not waiting");
        };
        let request = request.expect("resolved control request");
        assert_eq!(request.kind, ControlRequestKind::ToolApproval);
        assert_eq!(request.state, ControlRequestState::Resolved);
        assert_eq!(
            request.summary,
            Some(ControlRequestResolutionSummary::Approved)
        );
    }

    #[tokio::test]
    async fn inspect_pending_tool_approval_handle_matrix_reports_cancelled_request() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task("shell:printf 'matrix cancelled\\n'".to_string(), profile)
            .await
            .expect("start task");
        let inspection = runtime
            .inspect_pending_tool_approval(&pending.session_id)
            .await
            .expect("inspect pending approval");
        let PendingToolApprovalInspection::Waiting(pending_handle) = inspection else {
            panic!("expected waiting inspection");
        };

        let cancelled = runtime
            .cancel_session(pending.session_id.clone(), "user interrupt".to_string())
            .await
            .expect("cancel session");

        let matrix = runtime
            .inspect_pending_tool_approval_handle_matrix(&pending_handle)
            .await
            .expect("inspect cancelled handle matrix");
        let PendingControlRequestHandleInspectionMatrix::Cancelled { request, task_id } = matrix
        else {
            panic!("expected cancelled handle state");
        };
        assert_eq!(task_id, cancelled.task_id);
        let request = request.expect("cancelled control request");
        assert_eq!(request.kind, ControlRequestKind::ToolApproval);
        assert_eq!(request.state, ControlRequestState::Resolved);
        assert_eq!(
            request.summary,
            Some(ControlRequestResolutionSummary::Cancelled {
                reason: Some("user interrupt".to_string()),
            })
        );
    }

    #[tokio::test]
    async fn inspect_pending_tool_approval_handle_matrix_keeps_current_snapshot_after_later_cancel()
    {
        let dir = tempdir().expect("tempdir");
        let runtime = Arc::new(runtime_for(&dir));
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task("shell:printf 'matrix handle hook\\n'".to_string(), profile)
            .await
            .expect("start task");
        let inspection = runtime
            .inspect_pending_tool_approval(&pending.session_id)
            .await
            .expect("inspect pending approval");
        let PendingToolApprovalInspection::Waiting(pending_handle) = inspection else {
            panic!("expected waiting inspection");
        };
        let (observed, release) = install_matrix_observation_hook(&pending.session_id);

        let runtime_for_matrix = Arc::clone(&runtime);
        let handle_for_matrix = pending_handle.clone();
        let matrix_task = tokio::spawn(async move {
            runtime_for_matrix
                .inspect_pending_tool_approval_handle_matrix(&handle_for_matrix)
                .await
        });

        observed.notified().await;
        runtime
            .cancel_session(pending.session_id.clone(), "user interrupt".to_string())
            .await
            .expect("cancel session after observation");
        release.notify_waiters();

        let matrix = matrix_task
            .await
            .expect("join matrix task")
            .expect("inspect pending handle matrix");
        let PendingControlRequestHandleInspectionMatrix::Current {
            request,
            current_handle,
        } = matrix
        else {
            panic!("expected current pending handle snapshot");
        };
        assert_eq!(request.kind, ControlRequestKind::ToolApproval);
        assert_eq!(request.state, ControlRequestState::Open);
        assert_eq!(current_handle, pending_handle);
    }

    #[tokio::test]
    async fn inspect_session_control_boundary_reports_missing_for_unknown_session() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();

        assert_eq!(
            runtime
                .inspect_session_control_boundary(&session_id)
                .await
                .expect("boundary inspection"),
            SessionControlBoundaryInspection::Missing
        );
    }

    #[tokio::test]
    async fn inspect_session_control_boundary_reports_attached_live_generation() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        assert_eq!(
            runtime
                .inspect_session_control_boundary(&session_id)
                .await
                .expect("boundary inspection"),
            SessionControlBoundaryInspection::Attached(LiveSessionHandle {
                session_id,
                task_id,
                generation: lease.generation,
            })
        );
    }

    #[tokio::test]
    async fn inspect_session_control_boundary_reports_live_cancelled_generation() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);
        runtime
            .cancel_live_session(&session_id)
            .expect("cancelled live session");

        assert_eq!(
            runtime
                .inspect_session_control_boundary(&session_id)
                .await
                .expect("boundary inspection"),
            SessionControlBoundaryInspection::Cancelled(CancelledSessionBoundary {
                session_id,
                task_id,
                live_generation: Some(lease.generation),
                final_output: Some("session cancelled".to_string()),
            })
        );
    }

    #[tokio::test]
    async fn inspect_session_control_boundary_reports_terminalizing_live_generation() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);
        runtime.mark_live_session_terminalizing(&session_id, lease);

        assert_eq!(
            runtime
                .inspect_session_control_boundary(&session_id)
                .await
                .expect("boundary inspection"),
            SessionControlBoundaryInspection::Terminalizing(LiveSessionHandle {
                session_id,
                task_id,
                generation: lease.generation,
            })
        );
    }

    #[tokio::test]
    async fn inspect_session_control_boundary_reports_waiting_pending_handle_with_request_id() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task("shell:printf 'pending boundary\\n'".to_string(), profile)
            .await
            .expect("start pending task");

        let inspection = runtime
            .inspect_session_control_boundary(&pending.session_id)
            .await
            .expect("inspect waiting boundary");
        let SessionControlBoundaryInspection::WaitingForApproval(handle) = inspection else {
            panic!("expected waiting boundary");
        };
        assert_eq!(handle.session_id, pending.session_id);
        assert_eq!(handle.task_id, Some(pending.task_id));
        assert!(handle.pending_approval.request_id.is_some());
    }

    #[tokio::test]
    async fn inspect_control_request_reports_pending_tool_approval() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task("shell:printf 'pending request\\n'".to_string(), profile)
            .await
            .expect("start pending task");

        let control_request = runtime
            .inspect_control_request(&pending.session_id)
            .await
            .expect("inspect control request")
            .expect("pending control request");

        assert_eq!(control_request.kind, ControlRequestKind::ToolApproval);
        assert_eq!(control_request.state, ControlRequestState::Open);
        assert_eq!(control_request.target.session_id, pending.session_id);
        assert_eq!(control_request.target.task_id, Some(pending.task_id));
        assert!(control_request.target.tool_call_id.is_some());
        assert!(control_request.summary.is_none());
    }

    #[tokio::test]
    async fn inspect_session_control_boundary_reports_persisted_cancelled_boundary() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task("shell:printf 'cancel boundary\\n'".to_string(), profile)
            .await
            .expect("start pending task");
        let cancelled = runtime
            .cancel_session(pending.session_id.clone(), "user interrupt".to_string())
            .await
            .expect("cancel session");

        assert_eq!(
            runtime
                .inspect_session_control_boundary(&pending.session_id)
                .await
                .expect("inspect cancelled boundary"),
            SessionControlBoundaryInspection::Cancelled(CancelledSessionBoundary {
                session_id: pending.session_id,
                task_id: cancelled.task_id,
                live_generation: None,
                final_output: Some("session cancelled: user interrupt".to_string()),
            })
        );
    }

    #[tokio::test]
    async fn inspect_control_request_projects_cancelled_session() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();

        runtime
            .session_store
            .append(
                &session_id,
                &ExecutionEvent::SessionStarted {
                    session_id: session_id.clone(),
                    task_id: task_id.clone(),
                    input: "cancel request".to_string(),
                },
            )
            .await
            .expect("append start");
        runtime
            .session_store
            .append(
                &session_id,
                &ExecutionEvent::SessionCancelled {
                    reason: "user interrupt".to_string(),
                },
            )
            .await
            .expect("append cancelled");
        runtime
            .session_store
            .snapshot(&SessionSnapshot {
                session_id: session_id.clone(),
                task_id: task_id.clone(),
                seq: 2,
                turns_completed: 0,
                last_compaction_seq: None,
                state: ExecutionState::Cancelled,
                final_output: Some("session cancelled: user interrupt".to_string()),
                pending_approval: None,
                events_written: 2,
            })
            .await
            .expect("snapshot cancelled session");

        let control_request = runtime
            .inspect_control_request(&session_id)
            .await
            .expect("inspect control request")
            .expect("cancel control request");

        assert_eq!(control_request.kind, ControlRequestKind::SessionCancel);
        assert_eq!(control_request.state, ControlRequestState::Resolved);
        assert_eq!(control_request.target.session_id, session_id);
        assert_eq!(control_request.target.task_id, Some(task_id));
        assert_eq!(control_request.target.live_generation, None);
        assert_eq!(
            control_request.summary,
            Some(ControlRequestResolutionSummary::Cancelled {
                reason: Some("user interrupt".to_string()),
            })
        );
    }

    #[tokio::test]
    async fn inspect_control_request_projects_resolved_approved_tool_approval() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task(
                "shell:printf 'approved request\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start pending task");
        let pending_call_id = runtime
            .resume_context(&pending.session_id)
            .await
            .expect("resume context")
            .pending_tool_approval
            .expect("pending approval")
            .call
            .id;

        runtime
            .approve_pending_tool_call(pending.session_id.clone(), pending_call_id.clone(), profile)
            .await
            .expect("approve pending tool");

        let control_request = runtime
            .inspect_control_request(&pending.session_id)
            .await
            .expect("inspect control request")
            .expect("approved control request");

        assert_eq!(control_request.kind, ControlRequestKind::ToolApproval);
        assert_eq!(control_request.state, ControlRequestState::Resolved);
        assert_eq!(control_request.target.session_id, pending.session_id);
        assert_eq!(control_request.target.task_id, Some(pending.task_id));
        assert_eq!(control_request.target.tool_call_id, Some(pending_call_id));
        assert_eq!(
            control_request.summary,
            Some(ControlRequestResolutionSummary::Approved)
        );
    }

    #[tokio::test]
    async fn inspect_control_request_projects_resolved_denied_tool_approval() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            runtime_for(&dir).with_planner_router(Arc::new(ReplanningTestRouter::default()));
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task(
                "shell:printf 'denied request\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start pending task");
        let pending_call_id = runtime
            .resume_context(&pending.session_id)
            .await
            .expect("resume context")
            .pending_tool_approval
            .expect("pending approval")
            .call
            .id;

        runtime
            .deny_pending_tool_call(
                pending.session_id.clone(),
                pending_call_id.clone(),
                "tool shell is not auto-approved".to_string(),
                profile,
            )
            .await
            .expect("deny pending tool");

        let control_request = runtime
            .inspect_control_request(&pending.session_id)
            .await
            .expect("inspect control request")
            .expect("denied control request");

        assert_eq!(control_request.kind, ControlRequestKind::ToolApproval);
        assert_eq!(control_request.state, ControlRequestState::Resolved);
        assert_eq!(control_request.target.session_id, pending.session_id);
        assert_eq!(control_request.target.task_id, Some(pending.task_id));
        assert_eq!(control_request.target.tool_call_id, Some(pending_call_id));
        assert_eq!(
            control_request.summary,
            Some(ControlRequestResolutionSummary::Denied {
                reason: "tool shell is not auto-approved".to_string(),
            })
        );
    }

    #[tokio::test]
    async fn inspect_control_request_naturally_projects_cancelled_pending_overlap() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task("shell:printf 'cancel overlap\\n'".to_string(), profile)
            .await
            .expect("start pending task");
        let pending_request_id = runtime
            .resume_context(&pending.session_id)
            .await
            .expect("resume context")
            .pending_tool_approval
            .expect("pending approval")
            .request_id;

        runtime
            .cancel_session(pending.session_id.clone(), "user interrupt".to_string())
            .await
            .expect("cancel session");

        let control_request = runtime
            .inspect_control_request(&pending.session_id)
            .await
            .expect("inspect control request")
            .expect("cancel overlap control request");

        assert_eq!(control_request.kind, ControlRequestKind::ToolApproval);
        assert_eq!(control_request.state, ControlRequestState::Resolved);
        let pending_request_id = pending_request_id.expect("request id");
        let pending_call_id = control_request
            .target
            .tool_call_id
            .clone()
            .expect("tool call id");
        assert!(
            control_request.request_id == pending_request_id.clone().into()
                || control_request.request_id
                    == ControlRequestId::fallback_pending_tool_approval(
                        &pending.session_id,
                        &pending_call_id
                    )
        );
        assert_eq!(control_request.target.session_id, pending.session_id);
        assert_eq!(control_request.target.task_id, Some(pending.task_id));
        assert_eq!(
            control_request.summary,
            Some(ControlRequestResolutionSummary::Cancelled {
                reason: Some("user interrupt".to_string()),
            })
        );
    }

    #[tokio::test]
    async fn inspect_control_request_matrix_projects_waiting_request_and_boundary() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task("shell:printf 'matrix waiting\\n'".to_string(), profile)
            .await
            .expect("start pending task");

        let matrix = runtime
            .inspect_control_request_matrix(&pending.session_id)
            .await
            .expect("inspect control request matrix");
        let request = matrix.request.expect("waiting control request");
        assert_eq!(request.kind, ControlRequestKind::ToolApproval);
        assert_eq!(request.state, ControlRequestState::Open);
        assert_eq!(request.target.session_id, pending.session_id);
        assert_eq!(request.target.task_id, Some(pending.task_id.clone()));

        let ControlRequestBoundaryMatrix::WaitingForApproval(handle) = matrix.boundary else {
            panic!("expected waiting boundary");
        };
        assert_eq!(handle.session_id, pending.session_id);
        assert_eq!(handle.task_id, Some(pending.task_id));
        assert!(handle.pending_approval.request_id.is_some());
    }

    #[tokio::test]
    async fn inspect_control_request_matrix_surfaces_same_process_ownership_conflict() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        let attached = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("attach/reconnect attempt");
        let AttachReconnectAttemptResult::Attached(attached) = attached else {
            panic!("expected reconnect claim");
        };
        assert_eq!(attached.live.generation, lease.generation);

        let matrix = runtime
            .inspect_control_request_matrix(&session_id)
            .await
            .expect("inspect control request matrix");
        assert_eq!(matrix.request, None);
        assert_eq!(
            matrix.boundary,
            ControlRequestBoundaryMatrix::OwnershipConflict(ReconnectOwnershipConflict {
                session_id,
                task_id,
                generation: lease.generation,
            })
        );
    }

    #[tokio::test]
    async fn inspect_control_request_matrix_keeps_waiting_snapshot_consistent_after_later_cancel() {
        let dir = tempdir().expect("tempdir");
        let runtime = Arc::new(runtime_for(&dir));
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task("shell:printf 'matrix wait hook\\n'".to_string(), profile)
            .await
            .expect("start pending task");
        let (observed, release) = install_matrix_observation_hook(&pending.session_id);

        let runtime_for_matrix = Arc::clone(&runtime);
        let session_id = pending.session_id.clone();
        let matrix_task = tokio::spawn(async move {
            runtime_for_matrix
                .inspect_control_request_matrix(&session_id)
                .await
        });

        observed.notified().await;
        runtime
            .cancel_session(pending.session_id.clone(), "user interrupt".to_string())
            .await
            .expect("cancel session after observation");
        release.notify_waiters();

        let matrix = matrix_task
            .await
            .expect("join matrix task")
            .expect("inspect control request matrix");
        let request = matrix.request.expect("waiting control request");
        assert_eq!(request.kind, ControlRequestKind::ToolApproval);
        assert_eq!(request.state, ControlRequestState::Open);
        assert!(matches!(
            matrix.boundary,
            ControlRequestBoundaryMatrix::WaitingForApproval(_)
        ));
    }

    #[tokio::test]
    async fn inspect_control_request_matrix_keeps_attachable_snapshot_before_later_claim() {
        let dir = tempdir().expect("tempdir");
        let runtime = Arc::new(runtime_for(&dir));
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);
        let (observed, release) = install_matrix_observation_hook(&session_id);

        let runtime_for_matrix = Arc::clone(&runtime);
        let matrix_session_id = session_id.clone();
        let matrix_task = tokio::spawn(async move {
            runtime_for_matrix
                .inspect_control_request_matrix(&matrix_session_id)
                .await
        });

        observed.notified().await;
        let attached = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("attach after observation");
        let AttachReconnectAttemptResult::Attached(attached) = attached else {
            panic!("expected reconnect claim");
        };
        assert_eq!(attached.live.generation, lease.generation);
        release.notify_waiters();

        let matrix = matrix_task
            .await
            .expect("join matrix task")
            .expect("inspect control request matrix");
        assert_eq!(matrix.request, None);
        assert_eq!(
            matrix.boundary,
            ControlRequestBoundaryMatrix::Attachable(LiveSessionHandle {
                session_id,
                task_id,
                generation: lease.generation,
            })
        );
    }

    #[tokio::test]
    async fn inspect_control_request_matrix_keeps_completed_no_request_boundary_visible() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();

        runtime
            .session_store
            .snapshot(&SessionSnapshot {
                session_id: session_id.clone(),
                task_id: task_id.clone(),
                seq: 1,
                turns_completed: 0,
                last_compaction_seq: None,
                state: ExecutionState::Completed,
                final_output: Some("matrix completed".to_string()),
                pending_approval: None,
                events_written: 1,
            })
            .await
            .expect("write completed snapshot");

        let matrix = runtime
            .inspect_control_request_matrix(&session_id)
            .await
            .expect("inspect control request matrix");
        assert_eq!(matrix.request, None);
        assert_eq!(
            matrix.boundary,
            ControlRequestBoundaryMatrix::Completed(PersistedTerminalSessionBoundary {
                session_id,
                task_id,
                final_output: Some("matrix completed".to_string()),
            })
        );
    }

    #[tokio::test]
    async fn inspect_attached_reconnect_handle_matrix_projects_current_owner_without_request() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        let attached = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("attach/reconnect attempt");
        let AttachReconnectAttemptResult::Attached(attached) = attached else {
            panic!("expected reconnect owner");
        };

        let matrix = runtime
            .inspect_attached_reconnect_handle_matrix(&attached)
            .await
            .expect("inspect attached reconnect handle matrix");
        assert_eq!(matrix.request, None);
        assert_eq!(
            matrix.boundary,
            AttachedReconnectHandleInspection::CurrentOwner(AttachedReconnectHandle {
                live: LiveSessionHandle {
                    session_id,
                    task_id,
                    generation: lease.generation,
                },
                claim: attached.claim.clone(),
            })
        );
    }

    #[tokio::test]
    async fn inspect_attached_reconnect_handle_matrix_projects_waiting_request_and_boundary() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task(
                "shell:printf 'attached matrix waiting\\n'".to_string(),
                profile,
            )
            .await
            .expect("start pending task");
        let attached = AttachedReconnectHandle {
            live: LiveSessionHandle {
                session_id: pending.session_id.clone(),
                task_id: pending.task_id.clone(),
                generation: 1,
            },
            claim: ReconnectOwnershipClaim {
                session_id: pending.session_id.clone(),
                generation: 1,
                claim_id: 1,
            },
        };

        let matrix = runtime
            .inspect_attached_reconnect_handle_matrix(&attached)
            .await
            .expect("inspect attached reconnect handle matrix");
        let request = matrix.request.expect("waiting control request");
        assert_eq!(request.kind, ControlRequestKind::ToolApproval);
        assert_eq!(request.state, ControlRequestState::Open);
        assert_eq!(request.target.session_id, pending.session_id);
        assert_eq!(request.target.task_id, Some(pending.task_id.clone()));

        let AttachedReconnectHandleInspection::WaitingForApproval(handle) = matrix.boundary else {
            panic!("expected waiting-for-approval attached boundary");
        };
        assert_eq!(handle.session_id, pending.session_id);
        assert_eq!(handle.task_id, Some(pending.task_id));
        assert!(handle.pending_approval.request_id.is_some());
    }

    #[tokio::test]
    async fn inspect_attached_reconnect_handle_matrix_projects_released_reclaimed_and_stale_states()
    {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let released_session_id = SessionId::new();
        let released_task_id = TaskId::new();
        let released_lease = runtime.register_live_session(&released_session_id, &released_task_id);
        let released = runtime
            .attach_reconnect_session(&released_session_id)
            .await
            .expect("attach released");
        let AttachReconnectAttemptResult::Attached(released_handle) = released else {
            panic!("expected released reconnect owner");
        };
        assert!(runtime.release_attach_reconnect_claim(&released_handle.claim));
        let released_matrix = runtime
            .inspect_attached_reconnect_handle_matrix(&released_handle)
            .await
            .expect("inspect released matrix");
        assert_eq!(released_matrix.request, None);
        assert_eq!(
            released_matrix.boundary,
            AttachedReconnectHandleInspection::Released(LiveSessionHandle {
                session_id: released_session_id,
                task_id: released_task_id,
                generation: released_lease.generation,
            })
        );

        let reclaimed_session_id = SessionId::new();
        let reclaimed_task_id = TaskId::new();
        let reclaimed_lease =
            runtime.register_live_session(&reclaimed_session_id, &reclaimed_task_id);
        let first = runtime
            .attach_reconnect_session(&reclaimed_session_id)
            .await
            .expect("first reclaimed attach");
        let AttachReconnectAttemptResult::Attached(first_reclaimed_handle) = first else {
            panic!("expected first reclaimed owner");
        };
        assert!(runtime.release_attach_reconnect_claim(&first_reclaimed_handle.claim));
        let second = runtime
            .attach_reconnect_session(&reclaimed_session_id)
            .await
            .expect("second reclaimed attach");
        let AttachReconnectAttemptResult::Attached(_) = second else {
            panic!("expected second reclaimed owner");
        };
        let reclaimed_matrix = runtime
            .inspect_attached_reconnect_handle_matrix(&first_reclaimed_handle)
            .await
            .expect("inspect reclaimed matrix");
        assert_eq!(reclaimed_matrix.request, None);
        assert_eq!(
            reclaimed_matrix.boundary,
            AttachedReconnectHandleInspection::Reclaimed(ReconnectOwnershipConflict {
                session_id: reclaimed_session_id,
                task_id: reclaimed_task_id,
                generation: reclaimed_lease.generation,
            })
        );

        let stale_session_id = SessionId::new();
        let stale_first_task_id = TaskId::new();
        let stale_second_task_id = TaskId::new();
        let stale_first_lease =
            runtime.register_live_session(&stale_session_id, &stale_first_task_id);
        let stale = runtime
            .attach_reconnect_session(&stale_session_id)
            .await
            .expect("attach stale");
        let AttachReconnectAttemptResult::Attached(stale_handle) = stale else {
            panic!("expected stale reconnect owner");
        };
        let stale_second_lease =
            runtime.register_live_session(&stale_session_id, &stale_second_task_id);
        let stale_matrix = runtime
            .inspect_attached_reconnect_handle_matrix(&stale_handle)
            .await
            .expect("inspect stale matrix");
        assert_eq!(stale_matrix.request, None);
        assert_eq!(
            stale_matrix.boundary,
            AttachedReconnectHandleInspection::StaleLiveGeneration(LiveSessionHandle {
                session_id: stale_session_id,
                task_id: stale_second_task_id,
                generation: stale_second_lease.generation,
            })
        );
        assert_eq!(stale_handle.live.generation, stale_first_lease.generation);
    }

    #[tokio::test]
    async fn inspect_attached_reconnect_handle_matrix_projects_cancelled_boundary_with_resolved_request()
     {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        let attached = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("attach/reconnect attempt");
        let AttachReconnectAttemptResult::Attached(attached) = attached else {
            panic!("expected reconnect owner");
        };

        runtime
            .cancel_session(session_id.clone(), "matrix attached cancel".to_string())
            .await
            .expect("cancel session");

        let matrix = runtime
            .inspect_attached_reconnect_handle_matrix(&attached)
            .await
            .expect("inspect attached reconnect handle matrix");
        let request = matrix.request.expect("cancel control request");
        assert_eq!(request.kind, ControlRequestKind::SessionCancel);
        assert_eq!(request.state, ControlRequestState::Resolved);
        assert_eq!(request.target.session_id, session_id);
        assert_eq!(request.target.task_id, Some(task_id.clone()));
        assert_eq!(
            request.summary,
            Some(ControlRequestResolutionSummary::Cancelled {
                reason: Some("matrix attached cancel".to_string()),
            })
        );
        assert_eq!(
            matrix.boundary,
            AttachedReconnectHandleInspection::Cancelled(CancelledSessionBoundary {
                session_id,
                task_id,
                live_generation: Some(lease.generation),
                final_output: Some("session cancelled: matrix attached cancel".to_string()),
            })
        );
    }

    #[tokio::test]
    async fn inspect_attached_reconnect_handle_matrix_keeps_current_owner_snapshot_before_later_release()
     {
        let dir = tempdir().expect("tempdir");
        let runtime = Arc::new(runtime_for(&dir));
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);
        let attached = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("attach/reconnect attempt");
        let AttachReconnectAttemptResult::Attached(attached) = attached else {
            panic!("expected reconnect owner");
        };
        let (observed, release) = install_matrix_observation_hook(&session_id);

        let runtime_for_matrix = Arc::clone(&runtime);
        let handle_for_matrix = attached.clone();
        let matrix_task = tokio::spawn(async move {
            runtime_for_matrix
                .inspect_attached_reconnect_handle_matrix(&handle_for_matrix)
                .await
        });

        observed.notified().await;
        assert!(runtime.release_attach_reconnect_claim(&attached.claim));
        release.notify_waiters();

        let matrix = matrix_task
            .await
            .expect("join matrix task")
            .expect("inspect attached reconnect handle matrix");
        assert_eq!(matrix.request, None);
        assert_eq!(
            matrix.boundary,
            AttachedReconnectHandleInspection::CurrentOwner(AttachedReconnectHandle {
                live: LiveSessionHandle {
                    session_id,
                    task_id,
                    generation: lease.generation,
                },
                claim: attached.claim.clone(),
            })
        );
    }

    #[tokio::test]
    async fn inspect_attached_reconnect_action_availability_projects_current_owner_without_request()
    {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        let attached = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("attach/reconnect attempt");
        let AttachReconnectAttemptResult::Attached(attached) = attached else {
            panic!("expected reconnect owner");
        };

        let inspection = runtime
            .inspect_attached_reconnect_action_availability(&attached)
            .await
            .expect("inspect attached reconnect action availability");
        assert_eq!(inspection.request, None);
        assert_eq!(
            inspection.boundary,
            AttachedReconnectHandleInspection::CurrentOwner(AttachedReconnectHandle {
                live: LiveSessionHandle {
                    session_id,
                    task_id,
                    generation: lease.generation,
                },
                claim: attached.claim.clone(),
            })
        );
        assert_eq!(
            inspection.interrupt,
            AttachedReconnectActionAvailability::Available
        );
        assert_eq!(
            inspection.deferred_cancel,
            AttachedReconnectActionAvailability::Available
        );
        assert_eq!(
            inspection.release,
            AttachedReconnectActionAvailability::Available
        );
    }

    #[tokio::test]
    async fn inspect_attached_reconnect_action_availability_projects_waiting_request_and_blocked_actions()
     {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task(
                "shell:printf 'attached availability waiting\\n'".to_string(),
                profile,
            )
            .await
            .expect("start pending task");
        let attached = AttachedReconnectHandle {
            live: LiveSessionHandle {
                session_id: pending.session_id.clone(),
                task_id: pending.task_id.clone(),
                generation: 1,
            },
            claim: ReconnectOwnershipClaim {
                session_id: pending.session_id.clone(),
                generation: 1,
                claim_id: 1,
            },
        };

        let inspection = runtime
            .inspect_attached_reconnect_action_availability(&attached)
            .await
            .expect("inspect attached reconnect action availability");
        let request = inspection.request.expect("waiting control request");
        assert_eq!(request.kind, ControlRequestKind::ToolApproval);
        assert_eq!(request.state, ControlRequestState::Open);
        assert_eq!(request.target.session_id, pending.session_id);
        assert_eq!(request.target.task_id, Some(pending.task_id.clone()));

        let AttachedReconnectHandleInspection::WaitingForApproval(handle) = inspection.boundary
        else {
            panic!("expected waiting-for-approval boundary");
        };
        assert_eq!(handle.session_id, pending.session_id);
        assert_eq!(handle.task_id, Some(pending.task_id.clone()));

        let waiting_blocked = AttachedReconnectActionAvailability::Blocked(
            AttachedReconnectHandleInspection::WaitingForApproval(handle),
        );
        assert_eq!(inspection.interrupt, waiting_blocked);
        assert_eq!(inspection.deferred_cancel, waiting_blocked);
        assert_eq!(inspection.release, waiting_blocked);
    }

    #[tokio::test]
    async fn inspect_attached_reconnect_action_availability_projects_released_reclaimed_and_stale_states()
     {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let released_session_id = SessionId::new();
        let released_task_id = TaskId::new();
        let released_lease = runtime.register_live_session(&released_session_id, &released_task_id);
        let released = runtime
            .attach_reconnect_session(&released_session_id)
            .await
            .expect("attach released");
        let AttachReconnectAttemptResult::Attached(released_handle) = released else {
            panic!("expected released reconnect owner");
        };
        assert!(runtime.release_attach_reconnect_claim(&released_handle.claim));
        let released_inspection = runtime
            .inspect_attached_reconnect_action_availability(&released_handle)
            .await
            .expect("inspect released action availability");
        let released_boundary = AttachedReconnectHandleInspection::Released(LiveSessionHandle {
            session_id: released_session_id,
            task_id: released_task_id,
            generation: released_lease.generation,
        });
        assert_eq!(released_inspection.request, None);
        assert_eq!(released_inspection.boundary, released_boundary.clone());
        assert_eq!(
            released_inspection.interrupt,
            AttachedReconnectActionAvailability::Blocked(released_boundary.clone())
        );
        assert_eq!(
            released_inspection.deferred_cancel,
            AttachedReconnectActionAvailability::Blocked(released_boundary.clone())
        );
        assert_eq!(
            released_inspection.release,
            AttachedReconnectActionAvailability::Blocked(released_boundary)
        );

        let reclaimed_session_id = SessionId::new();
        let reclaimed_task_id = TaskId::new();
        let reclaimed_lease =
            runtime.register_live_session(&reclaimed_session_id, &reclaimed_task_id);
        let first = runtime
            .attach_reconnect_session(&reclaimed_session_id)
            .await
            .expect("first reclaimed attach");
        let AttachReconnectAttemptResult::Attached(first_reclaimed_handle) = first else {
            panic!("expected first reclaimed owner");
        };
        assert!(runtime.release_attach_reconnect_claim(&first_reclaimed_handle.claim));
        let second = runtime
            .attach_reconnect_session(&reclaimed_session_id)
            .await
            .expect("second reclaimed attach");
        let AttachReconnectAttemptResult::Attached(_) = second else {
            panic!("expected second reclaimed owner");
        };
        let reclaimed_inspection = runtime
            .inspect_attached_reconnect_action_availability(&first_reclaimed_handle)
            .await
            .expect("inspect reclaimed action availability");
        let reclaimed_boundary =
            AttachedReconnectHandleInspection::Reclaimed(ReconnectOwnershipConflict {
                session_id: reclaimed_session_id,
                task_id: reclaimed_task_id,
                generation: reclaimed_lease.generation,
            });
        assert_eq!(reclaimed_inspection.request, None);
        assert_eq!(reclaimed_inspection.boundary, reclaimed_boundary.clone());
        assert_eq!(
            reclaimed_inspection.interrupt,
            AttachedReconnectActionAvailability::Blocked(reclaimed_boundary.clone())
        );
        assert_eq!(
            reclaimed_inspection.deferred_cancel,
            AttachedReconnectActionAvailability::Blocked(reclaimed_boundary.clone())
        );
        assert_eq!(
            reclaimed_inspection.release,
            AttachedReconnectActionAvailability::Blocked(reclaimed_boundary)
        );

        let stale_session_id = SessionId::new();
        let stale_first_task_id = TaskId::new();
        let stale_second_task_id = TaskId::new();
        let stale_first_lease =
            runtime.register_live_session(&stale_session_id, &stale_first_task_id);
        let stale = runtime
            .attach_reconnect_session(&stale_session_id)
            .await
            .expect("attach stale");
        let AttachReconnectAttemptResult::Attached(stale_handle) = stale else {
            panic!("expected stale reconnect owner");
        };
        let stale_second_lease =
            runtime.register_live_session(&stale_session_id, &stale_second_task_id);
        let stale_inspection = runtime
            .inspect_attached_reconnect_action_availability(&stale_handle)
            .await
            .expect("inspect stale action availability");
        let stale_boundary =
            AttachedReconnectHandleInspection::StaleLiveGeneration(LiveSessionHandle {
                session_id: stale_session_id,
                task_id: stale_second_task_id,
                generation: stale_second_lease.generation,
            });
        assert_eq!(stale_inspection.request, None);
        assert_eq!(stale_inspection.boundary, stale_boundary.clone());
        assert_eq!(
            stale_inspection.interrupt,
            AttachedReconnectActionAvailability::Blocked(stale_boundary.clone())
        );
        assert_eq!(
            stale_inspection.deferred_cancel,
            AttachedReconnectActionAvailability::Blocked(stale_boundary.clone())
        );
        assert_eq!(
            stale_inspection.release,
            AttachedReconnectActionAvailability::Blocked(stale_boundary)
        );
        assert_eq!(stale_handle.live.generation, stale_first_lease.generation);
    }

    #[tokio::test]
    async fn inspect_attached_reconnect_action_availability_projects_terminalizing_and_cancelled_states()
     {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let terminalizing_session_id = SessionId::new();
        let terminalizing_task_id = TaskId::new();
        let terminalizing_lease =
            runtime.register_live_session(&terminalizing_session_id, &terminalizing_task_id);
        let terminalizing = runtime
            .attach_reconnect_session(&terminalizing_session_id)
            .await
            .expect("attach terminalizing");
        let AttachReconnectAttemptResult::Attached(terminalizing_handle) = terminalizing else {
            panic!("expected terminalizing reconnect owner");
        };
        runtime.mark_live_session_terminalizing(&terminalizing_session_id, terminalizing_lease);
        let terminalizing_inspection = runtime
            .inspect_attached_reconnect_action_availability(&terminalizing_handle)
            .await
            .expect("inspect terminalizing action availability");
        let terminalizing_boundary =
            AttachedReconnectHandleInspection::Terminalizing(LiveSessionHandle {
                session_id: terminalizing_session_id,
                task_id: terminalizing_task_id,
                generation: terminalizing_lease.generation,
            });
        assert_eq!(terminalizing_inspection.request, None);
        assert_eq!(
            terminalizing_inspection.boundary,
            terminalizing_boundary.clone()
        );
        assert_eq!(
            terminalizing_inspection.interrupt,
            AttachedReconnectActionAvailability::Blocked(terminalizing_boundary.clone())
        );
        assert_eq!(
            terminalizing_inspection.deferred_cancel,
            AttachedReconnectActionAvailability::Blocked(terminalizing_boundary.clone())
        );
        assert_eq!(
            terminalizing_inspection.release,
            AttachedReconnectActionAvailability::Blocked(terminalizing_boundary)
        );

        let cancelled_session_id = SessionId::new();
        let cancelled_task_id = TaskId::new();
        let cancelled_lease =
            runtime.register_live_session(&cancelled_session_id, &cancelled_task_id);
        let cancelled = runtime
            .attach_reconnect_session(&cancelled_session_id)
            .await
            .expect("attach cancelled");
        let AttachReconnectAttemptResult::Attached(cancelled_handle) = cancelled else {
            panic!("expected cancelled reconnect owner");
        };
        runtime
            .cancel_session(
                cancelled_session_id.clone(),
                "availability cancelled".to_string(),
            )
            .await
            .expect("cancel session");
        let cancelled_inspection = runtime
            .inspect_attached_reconnect_action_availability(&cancelled_handle)
            .await
            .expect("inspect cancelled action availability");
        let cancelled_boundary =
            AttachedReconnectHandleInspection::Cancelled(CancelledSessionBoundary {
                session_id: cancelled_session_id,
                task_id: cancelled_task_id,
                live_generation: Some(cancelled_lease.generation),
                final_output: Some("session cancelled: availability cancelled".to_string()),
            });
        let request = cancelled_inspection
            .request
            .expect("cancel control request");
        assert_eq!(request.kind, ControlRequestKind::SessionCancel);
        assert_eq!(request.state, ControlRequestState::Resolved);
        assert_eq!(cancelled_inspection.boundary, cancelled_boundary.clone());
        assert_eq!(
            cancelled_inspection.interrupt,
            AttachedReconnectActionAvailability::Blocked(cancelled_boundary.clone())
        );
        assert_eq!(
            cancelled_inspection.deferred_cancel,
            AttachedReconnectActionAvailability::Blocked(cancelled_boundary.clone())
        );
        assert_eq!(
            cancelled_inspection.release,
            AttachedReconnectActionAvailability::Blocked(cancelled_boundary)
        );
    }

    #[tokio::test]
    async fn inspect_attached_reconnect_action_availability_keeps_current_owner_snapshot_before_later_release()
     {
        let dir = tempdir().expect("tempdir");
        let runtime = Arc::new(runtime_for(&dir));
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);
        let attached = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("attach/reconnect attempt");
        let AttachReconnectAttemptResult::Attached(attached) = attached else {
            panic!("expected reconnect owner");
        };
        let (observed, release) = install_matrix_observation_hook(&session_id);

        let runtime_for_inspection = Arc::clone(&runtime);
        let handle_for_inspection = attached.clone();
        let inspection_task = tokio::spawn(async move {
            runtime_for_inspection
                .inspect_attached_reconnect_action_availability(&handle_for_inspection)
                .await
        });

        observed.notified().await;
        assert!(runtime.release_attach_reconnect_claim(&attached.claim));
        release.notify_waiters();

        let inspection = inspection_task
            .await
            .expect("join action availability task")
            .expect("inspect attached reconnect action availability");
        assert_eq!(inspection.request, None);
        assert_eq!(
            inspection.boundary,
            AttachedReconnectHandleInspection::CurrentOwner(AttachedReconnectHandle {
                live: LiveSessionHandle {
                    session_id,
                    task_id,
                    generation: lease.generation,
                },
                claim: attached.claim.clone(),
            })
        );
        assert_eq!(
            inspection.interrupt,
            AttachedReconnectActionAvailability::Available
        );
        assert_eq!(
            inspection.deferred_cancel,
            AttachedReconnectActionAvailability::Available
        );
        assert_eq!(
            inspection.release,
            AttachedReconnectActionAvailability::Available
        );
    }

    #[tokio::test]
    async fn inspect_session_control_boundary_prefers_persisted_cancel_reason_over_live_cancelled_fallback()
     {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);
        runtime
            .cancel_live_session(&session_id)
            .expect("cancelled live session");
        runtime
            .session_store
            .snapshot(&SessionSnapshot {
                session_id: session_id.clone(),
                task_id: task_id.clone(),
                seq: 1,
                turns_completed: 0,
                last_compaction_seq: None,
                state: ExecutionState::Cancelled,
                final_output: Some("session cancelled: precise reason".to_string()),
                pending_approval: None,
                events_written: 1,
            })
            .await
            .expect("write cancelled snapshot");

        assert_eq!(
            runtime
                .inspect_session_control_boundary(&session_id)
                .await
                .expect("inspect cancelled boundary"),
            SessionControlBoundaryInspection::Cancelled(CancelledSessionBoundary {
                session_id,
                task_id,
                live_generation: Some(lease.generation),
                final_output: Some("session cancelled: precise reason".to_string()),
            })
        );
    }

    #[tokio::test]
    async fn inspect_session_control_boundary_reports_persisted_completed_boundary() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let completed = runtime
            .start_task(
                "shell:printf 'completed boundary\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("completed task");

        assert_eq!(
            runtime
                .inspect_session_control_boundary(&completed.session_id)
                .await
                .expect("inspect completed boundary"),
            SessionControlBoundaryInspection::Completed(PersistedTerminalSessionBoundary {
                session_id: completed.session_id,
                task_id: completed.task_id,
                final_output: Some("completed boundary".to_string()),
            })
        );
    }

    #[tokio::test]
    async fn inspect_session_control_boundary_reports_persisted_failed_boundary() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut denied_profile = shell_auto_approved_profile();
        denied_profile.tool_allowlist = vec!["filesystem".to_string()];
        denied_profile.permission_policy.allowlist = vec!["filesystem".to_string()];

        let failed = runtime
            .start_task(
                "shell:printf 'failed boundary\\n'".to_string(),
                denied_profile,
            )
            .await
            .expect("failed task");

        let inspection = runtime
            .inspect_session_control_boundary(&failed.session_id)
            .await
            .expect("inspect failed boundary");
        let SessionControlBoundaryInspection::Failed(boundary) = inspection else {
            panic!("expected failed boundary");
        };
        assert_eq!(boundary.session_id, failed.session_id);
        assert_eq!(boundary.task_id, failed.task_id);
        assert!(boundary.final_output.is_some());
    }

    #[tokio::test]
    async fn inspect_session_control_boundary_reports_persisted_timed_out_boundary() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.timeout_secs = 0;

        let timed_out = runtime
            .start_task("shell:sleep 1".to_string(), profile)
            .await
            .expect("timed out task");

        let inspection = runtime
            .inspect_session_control_boundary(&timed_out.session_id)
            .await
            .expect("inspect timed-out boundary");
        let SessionControlBoundaryInspection::TimedOut(boundary) = inspection else {
            panic!("expected timed-out boundary");
        };
        assert_eq!(boundary.session_id, timed_out.session_id);
        assert_eq!(boundary.task_id, timed_out.task_id);
        assert!(
            boundary
                .final_output
                .as_deref()
                .is_some_and(|output| output.starts_with("task timed out"))
        );
    }

    #[tokio::test]
    async fn inspect_attach_reconnect_admission_reports_missing_for_unknown_session() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();

        assert_eq!(
            runtime
                .inspect_attach_reconnect_admission(&session_id)
                .await
                .expect("attach/reconnect admission"),
            AttachReconnectAdmissionInspection::Missing
        );
    }

    #[tokio::test]
    async fn inspect_claim_aware_reconnect_admission_reports_missing_for_unknown_session() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();

        assert_eq!(
            runtime
                .inspect_claim_aware_reconnect_admission(&session_id)
                .await
                .expect("claim-aware reconnect admission"),
            ClaimAwareReconnectAdmissionInspection::Missing
        );
    }

    fn blocked_attempt_from_admission(
        inspection: AttachReconnectAdmissionInspection,
    ) -> AttachReconnectAttemptResult {
        match inspection {
            AttachReconnectAdmissionInspection::Attachable(_) => {
                panic!("attachable admission must be converted through attach_reconnect_session");
            }
            AttachReconnectAdmissionInspection::BlockedByWaitingForApproval(handle) => {
                AttachReconnectAttemptResult::BlockedByWaitingForApproval(handle)
            }
            AttachReconnectAdmissionInspection::BlockedByTerminalizing(handle) => {
                AttachReconnectAttemptResult::BlockedByTerminalizing(handle)
            }
            AttachReconnectAdmissionInspection::Cancelled(boundary) => {
                AttachReconnectAttemptResult::Cancelled(boundary)
            }
            AttachReconnectAdmissionInspection::Completed(boundary) => {
                AttachReconnectAttemptResult::Completed(boundary)
            }
            AttachReconnectAdmissionInspection::Failed(boundary) => {
                AttachReconnectAttemptResult::Failed(boundary)
            }
            AttachReconnectAdmissionInspection::TimedOut(boundary) => {
                AttachReconnectAttemptResult::TimedOut(boundary)
            }
            AttachReconnectAdmissionInspection::Missing => AttachReconnectAttemptResult::Missing,
        }
    }

    #[tokio::test]
    async fn inspect_attach_reconnect_admission_reports_attachable_live_generation() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        assert_eq!(
            runtime
                .inspect_attach_reconnect_admission(&session_id)
                .await
                .expect("attach/reconnect admission"),
            AttachReconnectAdmissionInspection::Attachable(LiveSessionHandle {
                session_id,
                task_id,
                generation: lease.generation,
            })
        );
    }

    #[tokio::test]
    async fn inspect_claim_aware_reconnect_admission_reports_attachable_without_claim() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        assert_eq!(
            runtime
                .inspect_claim_aware_reconnect_admission(&session_id)
                .await
                .expect("claim-aware reconnect admission"),
            ClaimAwareReconnectAdmissionInspection::Attachable(LiveSessionHandle {
                session_id,
                task_id,
                generation: lease.generation,
            })
        );
    }

    #[tokio::test]
    async fn attach_reconnect_session_attaches_current_live_generation() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        assert_eq!(
            runtime
                .attach_reconnect_session(&session_id)
                .await
                .expect("attach/reconnect attempt"),
            AttachReconnectAttemptResult::Attached(AttachedReconnectHandle {
                live: LiveSessionHandle {
                    session_id: session_id.clone(),
                    task_id: task_id.clone(),
                    generation: lease.generation,
                },
                claim: ReconnectOwnershipClaim {
                    session_id,
                    generation: lease.generation,
                    claim_id: 1,
                },
            })
        );
    }

    #[tokio::test]
    async fn current_reconnect_owner_can_interrupt_current_generation() {
        let dir = tempdir().expect("tempdir");
        let runtime = Arc::new(runtime_for(&dir));

        let started = runtime
            .start_task_live(
                "shell:sleep 1".to_string(),
                shell_only_auto_approved_profile(),
            )
            .await
            .expect("start live task");
        let attached = runtime
            .attach_reconnect_session(&started.live.session_id)
            .await
            .expect("attach/reconnect attempt");
        let AttachReconnectAttemptResult::Attached(attached) = attached else {
            panic!("expected reconnect owner");
        };

        let cancelled = runtime
            .interrupt_attached_reconnect_session(&attached, "reconnect interrupt".to_string())
            .await
            .expect("interrupt reconnect owner");
        assert_eq!(cancelled.state, ExecutionState::Cancelled);

        let finished = started.completion.await.expect("join").expect("run result");
        assert_eq!(finished.state, ExecutionState::Cancelled);
    }

    #[tokio::test]
    async fn reconnect_interrupt_projects_same_cancel_control_request() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        runtime.register_live_session(&session_id, &task_id);
        let attached = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("attach/reconnect attempt");
        let AttachReconnectAttemptResult::Attached(attached) = attached else {
            panic!("expected reconnect owner");
        };

        let cancelled = runtime
            .interrupt_attached_reconnect_session(&attached, "reconnect interrupt".to_string())
            .await
            .expect("interrupt reconnect owner");
        assert_eq!(cancelled.state, ExecutionState::Cancelled);
        assert_session_cancel_control_request(
            &runtime,
            &session_id,
            &cancelled.task_id,
            "reconnect interrupt",
        )
        .await;
    }

    #[tokio::test]
    async fn second_same_process_attach_reconnect_returns_explicit_ownership_conflict() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        let first = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("first attach");
        let AttachReconnectAttemptResult::Attached(first_handle) = first else {
            panic!("expected first attach to claim reconnect ownership");
        };
        assert_eq!(first_handle.live.generation, lease.generation);

        assert_eq!(
            runtime
                .attach_reconnect_session(&session_id)
                .await
                .expect("second attach"),
            AttachReconnectAttemptResult::OwnershipConflict(ReconnectOwnershipConflict {
                session_id,
                task_id,
                generation: lease.generation,
            })
        );
    }

    #[tokio::test]
    async fn inspect_claim_aware_reconnect_admission_reports_ownership_conflict_for_current_claim()
    {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        let attached = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("attach/reconnect attempt");
        let AttachReconnectAttemptResult::Attached(attached) = attached else {
            panic!("expected reconnect claim");
        };
        assert_eq!(attached.live.generation, lease.generation);

        assert_eq!(
            runtime
                .inspect_claim_aware_reconnect_admission(&session_id)
                .await
                .expect("claim-aware reconnect admission"),
            ClaimAwareReconnectAdmissionInspection::OwnershipConflict(ReconnectOwnershipConflict {
                session_id,
                task_id,
                generation: lease.generation,
            })
        );
    }

    #[tokio::test]
    async fn released_reconnect_claim_cannot_interrupt() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        runtime.register_live_session(&session_id, &task_id);

        let attached = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("attach/reconnect attempt");
        let AttachReconnectAttemptResult::Attached(attached) = attached else {
            panic!("expected reconnect owner");
        };
        assert!(runtime.release_attach_reconnect_claim(&attached.claim));

        let error = runtime
            .interrupt_attached_reconnect_session(
                &attached,
                "stale reconnect interrupt".to_string(),
            )
            .await
            .expect_err("released claim should not interrupt");
        assert!(
            error
                .to_string()
                .contains("cannot interrupt without current reconnect ownership")
        );
        assert_eq!(
            runtime.inspect_live_session(&session_id),
            LiveSessionAttachResult::Attached(LiveSessionHandle {
                session_id,
                task_id,
                generation: attached.live.generation,
            })
        );
    }

    #[tokio::test]
    async fn releasing_reconnect_claim_allows_later_attach() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        let first = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("first attach");
        let AttachReconnectAttemptResult::Attached(first_handle) = first else {
            panic!("expected reconnect claim");
        };

        assert!(
            runtime.release_attach_reconnect_claim(&first_handle.claim),
            "current reconnect claim should release"
        );

        let second = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("second attach");
        let AttachReconnectAttemptResult::Attached(second_handle) = second else {
            panic!("expected attach after release");
        };
        assert_eq!(second_handle.live.generation, lease.generation);
        assert_ne!(second_handle.claim.claim_id, first_handle.claim.claim_id);
    }

    #[tokio::test]
    async fn released_reconnect_claim_returns_claim_aware_inspection_to_attachable() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        let attached = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("attach/reconnect attempt");
        let AttachReconnectAttemptResult::Attached(attached) = attached else {
            panic!("expected reconnect claim");
        };

        assert!(runtime.release_attach_reconnect_claim(&attached.claim));
        assert_eq!(
            runtime
                .inspect_claim_aware_reconnect_admission(&session_id)
                .await
                .expect("claim-aware reconnect admission"),
            ClaimAwareReconnectAdmissionInspection::Attachable(LiveSessionHandle {
                session_id,
                task_id,
                generation: lease.generation,
            })
        );
    }

    #[tokio::test]
    async fn stale_reconnect_release_does_not_clear_newer_claim() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        runtime.register_live_session(&session_id, &task_id);

        let first = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("first attach");
        let AttachReconnectAttemptResult::Attached(first_handle) = first else {
            panic!("expected first reconnect claim");
        };
        assert!(runtime.release_attach_reconnect_claim(&first_handle.claim));

        let second = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("second attach");
        let AttachReconnectAttemptResult::Attached(second_handle) = second else {
            panic!("expected second reconnect claim");
        };

        assert!(
            !runtime.release_attach_reconnect_claim(&first_handle.claim),
            "stale claim release must not clear a newer claim"
        );
        assert_eq!(
            runtime
                .attach_reconnect_session(&session_id)
                .await
                .expect("third attach"),
            AttachReconnectAttemptResult::OwnershipConflict(ReconnectOwnershipConflict {
                session_id,
                task_id,
                generation: second_handle.live.generation,
            })
        );
    }

    #[tokio::test]
    async fn older_claim_id_on_same_generation_cannot_interrupt_newer_claimant() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        let first = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("first attach");
        let AttachReconnectAttemptResult::Attached(first_handle) = first else {
            panic!("expected first reconnect owner");
        };
        assert!(runtime.release_attach_reconnect_claim(&first_handle.claim));

        let second = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("second attach");
        let AttachReconnectAttemptResult::Attached(second_handle) = second else {
            panic!("expected second reconnect owner");
        };

        let error = runtime
            .interrupt_attached_reconnect_session(&first_handle, "older claim".to_string())
            .await
            .expect_err("older claim id should not interrupt");
        assert!(
            error
                .to_string()
                .contains("cannot interrupt without current reconnect ownership")
        );

        let cancelled = runtime
            .interrupt_attached_reconnect_session(&second_handle, "current claim".to_string())
            .await
            .expect("current reconnect owner interrupts");
        assert_eq!(cancelled.state, ExecutionState::Cancelled);
        assert_eq!(cancelled.task_id, task_id);
        assert_eq!(second_handle.live.generation, lease.generation);
    }

    #[tokio::test]
    async fn new_live_generation_is_not_blocked_by_old_reconnect_claimant() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let first_task_id = TaskId::new();
        let second_task_id = TaskId::new();
        let first_lease = runtime.register_live_session(&session_id, &first_task_id);

        let first = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("first attach");
        let AttachReconnectAttemptResult::Attached(first_handle) = first else {
            panic!("expected first reconnect claim");
        };
        assert_eq!(first_handle.live.generation, first_lease.generation);

        let second_lease = runtime.register_live_session(&session_id, &second_task_id);

        let second = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("second generation attach");
        let AttachReconnectAttemptResult::Attached(second_handle) = second else {
            panic!("expected new generation attach");
        };
        assert_eq!(second_handle.live.generation, second_lease.generation);
        assert_eq!(second_handle.live.task_id, second_task_id);

        assert!(
            !runtime.release_attach_reconnect_claim(&first_handle.claim),
            "older generation release must not clear newer claim"
        );
        assert_eq!(
            runtime
                .attach_reconnect_session(&session_id)
                .await
                .expect("conflict on current generation"),
            AttachReconnectAttemptResult::OwnershipConflict(ReconnectOwnershipConflict {
                session_id,
                task_id: second_task_id,
                generation: second_lease.generation,
            })
        );
    }

    #[tokio::test]
    async fn inspect_claim_aware_reconnect_admission_ignores_old_generation_stale_claim() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let first_task_id = TaskId::new();
        let second_task_id = TaskId::new();
        let first_lease = runtime.register_live_session(&session_id, &first_task_id);

        let first = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("first attach");
        let AttachReconnectAttemptResult::Attached(first_handle) = first else {
            panic!("expected first reconnect claim");
        };
        assert_eq!(first_handle.live.generation, first_lease.generation);

        let second_lease = runtime.register_live_session(&session_id, &second_task_id);

        assert_eq!(
            runtime
                .inspect_claim_aware_reconnect_admission(&session_id)
                .await
                .expect("claim-aware reconnect admission"),
            ClaimAwareReconnectAdmissionInspection::Attachable(LiveSessionHandle {
                session_id,
                task_id: second_task_id,
                generation: second_lease.generation,
            })
        );
    }

    #[tokio::test]
    async fn old_generation_claim_cannot_interrupt_newer_live_generation() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let first_task_id = TaskId::new();
        let second_task_id = TaskId::new();
        let first_lease = runtime.register_live_session(&session_id, &first_task_id);

        let first = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("first attach");
        let AttachReconnectAttemptResult::Attached(first_handle) = first else {
            panic!("expected first reconnect owner");
        };
        assert_eq!(first_handle.live.generation, first_lease.generation);

        let second_lease = runtime.register_live_session(&session_id, &second_task_id);
        let second = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("second attach");
        let AttachReconnectAttemptResult::Attached(second_handle) = second else {
            panic!("expected second reconnect owner");
        };

        let error = runtime
            .interrupt_attached_reconnect_session(&first_handle, "older generation".to_string())
            .await
            .expect_err("old generation claim should not interrupt");
        assert!(
            error
                .to_string()
                .contains("cannot interrupt with stale reconnect ownership claim")
        );

        let cancelled = runtime
            .interrupt_attached_reconnect_session(&second_handle, "current generation".to_string())
            .await
            .expect("current generation reconnect owner interrupts");
        assert_eq!(cancelled.state, ExecutionState::Cancelled);
        assert_eq!(cancelled.task_id, second_task_id);
        assert_eq!(second_handle.live.generation, second_lease.generation);
    }

    #[tokio::test]
    async fn stale_reconnect_interrupt_leaves_control_request_observation_unchanged() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let first_task_id = TaskId::new();
        let second_task_id = TaskId::new();
        let first_lease = runtime.register_live_session(&session_id, &first_task_id);

        let first = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("first attach");
        let AttachReconnectAttemptResult::Attached(first_handle) = first else {
            panic!("expected first reconnect owner");
        };
        assert_eq!(first_handle.live.generation, first_lease.generation);

        runtime.register_live_session(&session_id, &second_task_id);
        let second = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("second attach");
        let AttachReconnectAttemptResult::Attached(second_handle) = second else {
            panic!("expected second reconnect owner");
        };

        runtime
            .interrupt_attached_reconnect_session(&second_handle, "current generation".to_string())
            .await
            .expect("cancel current reconnect owner");
        let before = assert_session_cancel_control_request(
            &runtime,
            &session_id,
            &second_task_id,
            "current generation",
        )
        .await;

        let error = runtime
            .interrupt_attached_reconnect_session(&first_handle, "older generation".to_string())
            .await
            .expect_err("stale reconnect owner should not mutate control request");
        assert!(
            error
                .to_string()
                .contains("cannot interrupt with stale reconnect ownership claim")
        );

        let after = runtime
            .inspect_control_request(&session_id)
            .await
            .expect("inspect control request after stale reconnect interrupt")
            .expect("session cancel control request after stale reconnect interrupt");
        assert_eq!(after, before);
    }

    #[tokio::test]
    async fn inspect_attach_reconnect_admission_blocks_terminalizing_live_generation() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);
        runtime.mark_live_session_terminalizing(&session_id, lease);

        assert_eq!(
            runtime
                .inspect_attach_reconnect_admission(&session_id)
                .await
                .expect("attach/reconnect admission"),
            AttachReconnectAdmissionInspection::BlockedByTerminalizing(LiveSessionHandle {
                session_id,
                task_id,
                generation: lease.generation,
            })
        );
    }

    #[tokio::test]
    async fn attach_reconnect_session_blocks_terminalizing_live_generation() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);
        runtime.mark_live_session_terminalizing(&session_id, lease);

        assert_eq!(
            runtime
                .attach_reconnect_session(&session_id)
                .await
                .expect("attach/reconnect attempt"),
            AttachReconnectAttemptResult::BlockedByTerminalizing(LiveSessionHandle {
                session_id,
                task_id,
                generation: lease.generation,
            })
        );
    }

    #[tokio::test]
    async fn inspect_claim_aware_reconnect_admission_keeps_blocked_and_terminal_states_distinct() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let mut pending_profile = shell_auto_approved_profile();
        pending_profile.permission_policy.auto_allow = false;
        let pending = runtime
            .start_task(
                "shell:printf 'claim-aware pending reconnect boundary\\n'".to_string(),
                pending_profile,
            )
            .await
            .expect("start pending task");
        let pending_inspection = runtime
            .inspect_claim_aware_reconnect_admission(&pending.session_id)
            .await
            .expect("pending inspection");
        let ClaimAwareReconnectAdmissionInspection::BlockedByWaitingForApproval(pending_handle) =
            pending_inspection
        else {
            panic!("expected waiting-for-approval boundary");
        };
        assert_eq!(pending_handle.session_id, pending.session_id);
        assert_eq!(pending_handle.task_id, Some(pending.task_id));

        let terminalizing_session_id = SessionId::new();
        let terminalizing_task_id = TaskId::new();
        let terminalizing_lease =
            runtime.register_live_session(&terminalizing_session_id, &terminalizing_task_id);
        runtime.mark_live_session_terminalizing(&terminalizing_session_id, terminalizing_lease);
        assert_eq!(
            runtime
                .inspect_claim_aware_reconnect_admission(&terminalizing_session_id)
                .await
                .expect("terminalizing inspection"),
            ClaimAwareReconnectAdmissionInspection::BlockedByTerminalizing(LiveSessionHandle {
                session_id: terminalizing_session_id,
                task_id: terminalizing_task_id,
                generation: terminalizing_lease.generation,
            })
        );

        let mut cancelled_profile = shell_auto_approved_profile();
        cancelled_profile.permission_policy.auto_allow = false;
        let cancelled = runtime
            .start_task(
                "shell:printf 'claim-aware cancelled reconnect boundary\\n'".to_string(),
                cancelled_profile,
            )
            .await
            .expect("start cancelled task");
        runtime
            .cancel_session(cancelled.session_id.clone(), "user interrupt".to_string())
            .await
            .expect("cancel session");
        assert!(matches!(
            runtime
                .inspect_claim_aware_reconnect_admission(&cancelled.session_id)
                .await
                .expect("cancelled inspection"),
            ClaimAwareReconnectAdmissionInspection::Cancelled(_)
        ));

        let completed = runtime
            .start_task(
                "shell:printf 'claim-aware completed reconnect boundary\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("completed task");
        assert_eq!(
            runtime
                .inspect_claim_aware_reconnect_admission(&completed.session_id)
                .await
                .expect("completed inspection"),
            ClaimAwareReconnectAdmissionInspection::Completed(PersistedTerminalSessionBoundary {
                session_id: completed.session_id,
                task_id: completed.task_id,
                final_output: Some("claim-aware completed reconnect boundary".to_string()),
            })
        );

        let mut failed_profile = shell_auto_approved_profile();
        failed_profile.tool_allowlist = vec!["filesystem".to_string()];
        failed_profile.permission_policy.allowlist = vec!["filesystem".to_string()];
        let failed = runtime
            .start_task(
                "shell:printf 'claim-aware failed reconnect boundary\\n'".to_string(),
                failed_profile,
            )
            .await
            .expect("failed task");
        assert!(matches!(
            runtime
                .inspect_claim_aware_reconnect_admission(&failed.session_id)
                .await
                .expect("failed inspection"),
            ClaimAwareReconnectAdmissionInspection::Failed(_)
        ));

        let mut timed_out_profile = shell_auto_approved_profile();
        timed_out_profile.timeout_secs = 0;
        let timed_out = runtime
            .start_task("shell:sleep 1".to_string(), timed_out_profile)
            .await
            .expect("timed out task");
        assert!(matches!(
            runtime
                .inspect_claim_aware_reconnect_admission(&timed_out.session_id)
                .await
                .expect("timed-out inspection"),
            ClaimAwareReconnectAdmissionInspection::TimedOut(_)
        ));
    }

    #[tokio::test]
    async fn inspect_attach_reconnect_admission_blocks_waiting_for_approval_before_missing() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task(
                "shell:printf 'pending reconnect boundary\\n'".to_string(),
                profile,
            )
            .await
            .expect("start pending task");

        assert_eq!(
            runtime.inspect_live_session(&pending.session_id),
            LiveSessionAttachResult::NotLive
        );

        let inspection = runtime
            .inspect_attach_reconnect_admission(&pending.session_id)
            .await
            .expect("attach/reconnect admission");
        let AttachReconnectAdmissionInspection::BlockedByWaitingForApproval(handle) = inspection
        else {
            panic!("expected waiting-for-approval boundary");
        };
        assert_eq!(handle.session_id, pending.session_id);
        assert_eq!(handle.task_id, Some(pending.task_id));
        assert!(handle.pending_approval.request_id.is_some());
    }

    #[tokio::test]
    async fn attach_reconnect_session_blocks_waiting_for_approval_with_request_id_preserved() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task(
                "shell:printf 'pending reconnect attempt\\n'".to_string(),
                profile,
            )
            .await
            .expect("start pending task");

        let attempt = runtime
            .attach_reconnect_session(&pending.session_id)
            .await
            .expect("attach/reconnect attempt");
        let AttachReconnectAttemptResult::BlockedByWaitingForApproval(handle) = attempt else {
            panic!("expected waiting-for-approval block");
        };
        assert_eq!(handle.session_id, pending.session_id);
        assert_eq!(handle.task_id, Some(pending.task_id));
        assert!(handle.pending_approval.request_id.is_some());
    }

    #[tokio::test]
    async fn inspect_attach_reconnect_admission_reports_cancelled_boundary() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task(
                "shell:printf 'cancel reconnect boundary\\n'".to_string(),
                profile,
            )
            .await
            .expect("start pending task");
        let cancelled = runtime
            .cancel_session(pending.session_id.clone(), "user interrupt".to_string())
            .await
            .expect("cancel session");

        assert_eq!(
            runtime
                .inspect_attach_reconnect_admission(&pending.session_id)
                .await
                .expect("attach/reconnect admission"),
            AttachReconnectAdmissionInspection::Cancelled(CancelledSessionBoundary {
                session_id: pending.session_id,
                task_id: cancelled.task_id,
                live_generation: None,
                final_output: Some("session cancelled: user interrupt".to_string()),
            })
        );
    }

    #[tokio::test]
    async fn inspect_attach_reconnect_admission_reports_live_cancelled_generation() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);
        runtime
            .cancel_live_session(&session_id)
            .expect("cancelled live session");

        assert_eq!(
            runtime
                .inspect_attach_reconnect_admission(&session_id)
                .await
                .expect("attach/reconnect admission"),
            AttachReconnectAdmissionInspection::Cancelled(CancelledSessionBoundary {
                session_id,
                task_id,
                live_generation: Some(lease.generation),
                final_output: Some("session cancelled".to_string()),
            })
        );
    }

    #[tokio::test]
    async fn inspect_attach_reconnect_admission_prefers_persisted_cancel_reason_over_live_cancelled_fallback()
     {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);
        runtime
            .cancel_live_session(&session_id)
            .expect("cancelled live session");
        runtime
            .session_store
            .snapshot(&SessionSnapshot {
                session_id: session_id.clone(),
                task_id: task_id.clone(),
                seq: 1,
                turns_completed: 0,
                last_compaction_seq: None,
                state: ExecutionState::Cancelled,
                final_output: Some("session cancelled: precise reconnect reason".to_string()),
                pending_approval: None,
                events_written: 1,
            })
            .await
            .expect("write cancelled snapshot");

        assert_eq!(
            runtime
                .inspect_attach_reconnect_admission(&session_id)
                .await
                .expect("attach/reconnect admission"),
            AttachReconnectAdmissionInspection::Cancelled(CancelledSessionBoundary {
                session_id,
                task_id,
                live_generation: Some(lease.generation),
                final_output: Some("session cancelled: precise reconnect reason".to_string()),
            })
        );
    }

    #[tokio::test]
    async fn attach_reconnect_session_preserves_cancel_reason_and_live_generation_overlap() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);
        runtime
            .cancel_live_session(&session_id)
            .expect("cancelled live session");
        runtime
            .session_store
            .snapshot(&SessionSnapshot {
                session_id: session_id.clone(),
                task_id: task_id.clone(),
                seq: 1,
                turns_completed: 0,
                last_compaction_seq: None,
                state: ExecutionState::Cancelled,
                final_output: Some("session cancelled: precise attempt reason".to_string()),
                pending_approval: None,
                events_written: 1,
            })
            .await
            .expect("write cancelled snapshot");

        assert_eq!(
            runtime
                .attach_reconnect_session(&session_id)
                .await
                .expect("attach/reconnect attempt"),
            AttachReconnectAttemptResult::Cancelled(CancelledSessionBoundary {
                session_id,
                task_id,
                live_generation: Some(lease.generation),
                final_output: Some("session cancelled: precise attempt reason".to_string()),
            })
        );
    }

    #[tokio::test]
    async fn attach_reconnect_session_reports_live_cancelled_generation() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);
        runtime
            .cancel_live_session(&session_id)
            .expect("cancelled live session");

        assert_eq!(
            runtime
                .attach_reconnect_session(&session_id)
                .await
                .expect("attach/reconnect attempt"),
            AttachReconnectAttemptResult::Cancelled(CancelledSessionBoundary {
                session_id,
                task_id,
                live_generation: Some(lease.generation),
                final_output: Some("session cancelled".to_string()),
            })
        );
    }

    #[tokio::test]
    async fn stale_attachable_handle_rechecks_current_boundary_before_claiming() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let first_task_id = TaskId::new();
        let first_lease = runtime.register_live_session(&session_id, &first_task_id);
        let stale_handle = LiveSessionHandle {
            session_id: session_id.clone(),
            task_id: first_task_id,
            generation: first_lease.generation,
        };

        let second_task_id = TaskId::new();
        let second_lease = runtime.register_live_session(&session_id, &second_task_id);

        assert!(matches!(
            runtime.claim_reconnect_ownership(&stale_handle),
            ReconnectOwnershipClaimResult::RequiresReinspection
        ));

        let attempt = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("attach/reconnect attempt");
        let AttachReconnectAttemptResult::Attached(attached) = attempt else {
            panic!("expected rechecked attach to use current live generation");
        };
        assert_eq!(attached.live.generation, second_lease.generation);
        assert_eq!(attached.live.task_id, second_task_id);
    }

    #[tokio::test]
    async fn blocked_attach_reconnect_boundaries_beat_ownership_conflict() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let terminalizing_session_id = SessionId::new();
        let terminalizing_task_id = TaskId::new();
        let terminalizing_lease =
            runtime.register_live_session(&terminalizing_session_id, &terminalizing_task_id);
        let terminalizing_claim = runtime
            .attach_reconnect_session(&terminalizing_session_id)
            .await
            .expect("terminalizing claim");
        assert!(matches!(
            terminalizing_claim,
            AttachReconnectAttemptResult::Attached(_)
        ));
        runtime.mark_live_session_terminalizing(&terminalizing_session_id, terminalizing_lease);
        assert_eq!(
            runtime
                .attach_reconnect_session(&terminalizing_session_id)
                .await
                .expect("terminalizing attempt"),
            AttachReconnectAttemptResult::BlockedByTerminalizing(LiveSessionHandle {
                session_id: terminalizing_session_id,
                task_id: terminalizing_task_id,
                generation: terminalizing_lease.generation,
            })
        );

        let mut pending_profile = shell_auto_approved_profile();
        pending_profile.permission_policy.auto_allow = false;
        let pending = runtime
            .start_task(
                "shell:printf 'pending reconnect ownership\\n'".to_string(),
                pending_profile,
            )
            .await
            .expect("pending task");
        runtime
            .reconnect_ownership
            .lock()
            .expect("reconnect ownership registry")
            .insert(
                pending.session_id.clone(),
                ReconnectOwnershipState {
                    generation: 999,
                    task_id: pending.task_id.clone(),
                    claim_id: 77,
                },
            );
        assert!(matches!(
            runtime
                .attach_reconnect_session(&pending.session_id)
                .await
                .expect("pending attempt"),
            AttachReconnectAttemptResult::BlockedByWaitingForApproval(_)
        ));

        let mut cancelled_profile = shell_auto_approved_profile();
        cancelled_profile.permission_policy.auto_allow = false;
        let cancelled = runtime
            .start_task(
                "shell:printf 'cancelled reconnect ownership\\n'".to_string(),
                cancelled_profile,
            )
            .await
            .expect("cancelled task");
        runtime
            .cancel_session(cancelled.session_id.clone(), "user interrupt".to_string())
            .await
            .expect("cancel session");
        runtime
            .reconnect_ownership
            .lock()
            .expect("reconnect ownership registry")
            .insert(
                cancelled.session_id.clone(),
                ReconnectOwnershipState {
                    generation: 1000,
                    task_id: cancelled.task_id.clone(),
                    claim_id: 88,
                },
            );
        assert!(matches!(
            runtime
                .attach_reconnect_session(&cancelled.session_id)
                .await
                .expect("cancelled attempt"),
            AttachReconnectAttemptResult::Cancelled(_)
        ));

        let completed = runtime
            .start_task(
                "shell:printf 'completed reconnect ownership\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("completed task");
        runtime
            .reconnect_ownership
            .lock()
            .expect("reconnect ownership registry")
            .insert(
                completed.session_id.clone(),
                ReconnectOwnershipState {
                    generation: 1001,
                    task_id: completed.task_id.clone(),
                    claim_id: 99,
                },
            );
        assert!(matches!(
            runtime
                .attach_reconnect_session(&completed.session_id)
                .await
                .expect("completed attempt"),
            AttachReconnectAttemptResult::Completed(_)
        ));
    }

    #[tokio::test]
    async fn ownership_conflict_loser_cannot_interrupt() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        let winner = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("first attach");
        let AttachReconnectAttemptResult::Attached(winner_handle) = winner else {
            panic!("expected winning reconnect owner");
        };

        assert_eq!(
            runtime
                .attach_reconnect_session(&session_id)
                .await
                .expect("second attach"),
            AttachReconnectAttemptResult::OwnershipConflict(ReconnectOwnershipConflict {
                session_id: session_id.clone(),
                task_id: task_id.clone(),
                generation: lease.generation,
            })
        );

        let loser_handle = AttachedReconnectHandle {
            live: winner_handle.live.clone(),
            claim: ReconnectOwnershipClaim {
                session_id: session_id.clone(),
                generation: lease.generation,
                claim_id: winner_handle.claim.claim_id + 1,
            },
        };
        let error = runtime
            .interrupt_attached_reconnect_session(&loser_handle, "loser interrupt".to_string())
            .await
            .expect_err("ownership-conflict loser should not interrupt");
        assert!(
            error
                .to_string()
                .contains("cannot interrupt without current reconnect ownership")
        );

        let cancelled = runtime
            .interrupt_attached_reconnect_session(&winner_handle, "winner interrupt".to_string())
            .await
            .expect("winner interrupts");
        assert_eq!(cancelled.state, ExecutionState::Cancelled);
    }

    #[tokio::test]
    async fn reconnect_owner_interrupt_preserves_terminalizing_guard() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        let attached = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("attach/reconnect attempt");
        let AttachReconnectAttemptResult::Attached(attached) = attached else {
            panic!("expected reconnect owner");
        };
        runtime.mark_live_session_terminalizing(&session_id, lease);

        let error = runtime
            .interrupt_attached_reconnect_session(&attached, "terminalizing interrupt".to_string())
            .await
            .expect_err("terminalizing live session should keep existing guard");
        assert!(
            error
                .to_string()
                .contains("cannot cancel session while terminalizing")
        );
        assert_eq!(
            runtime.inspect_live_session(&session_id),
            LiveSessionAttachResult::Terminalizing {
                task_id,
                generation: lease.generation,
            }
        );
    }

    #[tokio::test]
    async fn inspect_attached_reconnect_handle_reports_current_owner() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        let attached = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("attach/reconnect attempt");
        let AttachReconnectAttemptResult::Attached(attached) = attached else {
            panic!("expected reconnect owner");
        };

        assert_eq!(
            runtime
                .inspect_attached_reconnect_handle(&attached)
                .await
                .expect("inspect attached reconnect handle"),
            AttachedReconnectHandleInspection::CurrentOwner(AttachedReconnectHandle {
                live: LiveSessionHandle {
                    session_id,
                    task_id,
                    generation: lease.generation,
                },
                claim: attached.claim.clone(),
            })
        );
    }

    #[tokio::test]
    async fn inspect_attached_reconnect_handle_reports_released_claim() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        let attached = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("attach/reconnect attempt");
        let AttachReconnectAttemptResult::Attached(attached) = attached else {
            panic!("expected reconnect owner");
        };
        assert!(runtime.release_attach_reconnect_claim(&attached.claim));

        assert_eq!(
            runtime
                .inspect_attached_reconnect_handle(&attached)
                .await
                .expect("inspect attached reconnect handle"),
            AttachedReconnectHandleInspection::Released(LiveSessionHandle {
                session_id,
                task_id,
                generation: lease.generation,
            })
        );
    }

    #[tokio::test]
    async fn inspect_attached_reconnect_handle_reports_reclaimed_same_generation_claim() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        let first = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("first attach");
        let AttachReconnectAttemptResult::Attached(first_handle) = first else {
            panic!("expected first reconnect owner");
        };
        assert!(runtime.release_attach_reconnect_claim(&first_handle.claim));

        let second = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("second attach");
        let AttachReconnectAttemptResult::Attached(second_handle) = second else {
            panic!("expected second reconnect owner");
        };

        assert_eq!(
            runtime
                .inspect_attached_reconnect_handle(&first_handle)
                .await
                .expect("inspect stale attached reconnect handle"),
            AttachedReconnectHandleInspection::Reclaimed(ReconnectOwnershipConflict {
                session_id,
                task_id,
                generation: lease.generation,
            })
        );
        assert_eq!(
            runtime
                .inspect_attached_reconnect_handle(&second_handle)
                .await
                .expect("inspect current attached reconnect handle"),
            AttachedReconnectHandleInspection::CurrentOwner(second_handle)
        );
    }

    #[tokio::test]
    async fn inspect_attached_reconnect_handle_reports_stale_live_generation() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let first_task_id = TaskId::new();
        let second_task_id = TaskId::new();
        let first_lease = runtime.register_live_session(&session_id, &first_task_id);

        let first = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("first attach");
        let AttachReconnectAttemptResult::Attached(first_handle) = first else {
            panic!("expected first reconnect owner");
        };

        let second_lease = runtime.register_live_session(&session_id, &second_task_id);

        assert_eq!(
            runtime
                .inspect_attached_reconnect_handle(&first_handle)
                .await
                .expect("inspect stale live generation"),
            AttachedReconnectHandleInspection::StaleLiveGeneration(LiveSessionHandle {
                session_id,
                task_id: second_task_id,
                generation: second_lease.generation,
            })
        );
        assert_eq!(first_handle.live.generation, first_lease.generation);
    }

    #[tokio::test]
    async fn inspect_attached_reconnect_handle_reports_terminalizing_boundary() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        let attached = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("attach/reconnect attempt");
        let AttachReconnectAttemptResult::Attached(attached) = attached else {
            panic!("expected reconnect owner");
        };
        runtime.mark_live_session_terminalizing(&session_id, lease);

        assert_eq!(
            runtime
                .inspect_attached_reconnect_handle(&attached)
                .await
                .expect("inspect terminalizing attached reconnect handle"),
            AttachedReconnectHandleInspection::Terminalizing(LiveSessionHandle {
                session_id,
                task_id,
                generation: lease.generation,
            })
        );
    }

    #[tokio::test]
    async fn inspect_attached_reconnect_handle_reports_cancelled_boundary() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        let attached = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("attach/reconnect attempt");
        let AttachReconnectAttemptResult::Attached(attached) = attached else {
            panic!("expected reconnect owner");
        };

        let cancelled = runtime
            .cancel_session(session_id.clone(), "attached handle cancelled".to_string())
            .await
            .expect("cancel session");
        assert_eq!(cancelled.state, ExecutionState::Cancelled);

        assert_eq!(
            runtime
                .inspect_attached_reconnect_handle(&attached)
                .await
                .expect("inspect cancelled attached reconnect handle"),
            AttachedReconnectHandleInspection::Cancelled(CancelledSessionBoundary {
                session_id,
                task_id,
                live_generation: Some(lease.generation),
                final_output: Some("session cancelled: attached handle cancelled".to_string()),
            })
        );
    }

    #[tokio::test]
    async fn attached_reconnect_interrupt_attempt_matches_existing_success_path() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let attempted_session_id = SessionId::new();
        let attempted_task_id = TaskId::new();
        runtime.register_live_session(&attempted_session_id, &attempted_task_id);
        let attempted = runtime
            .attach_reconnect_session(&attempted_session_id)
            .await
            .expect("attempt attach");
        let AttachReconnectAttemptResult::Attached(attempted_handle) = attempted else {
            panic!("expected attempt reconnect owner");
        };

        let direct_session_id = SessionId::new();
        let direct_task_id = TaskId::new();
        runtime.register_live_session(&direct_session_id, &direct_task_id);
        let direct = runtime
            .attach_reconnect_session(&direct_session_id)
            .await
            .expect("direct attach");
        let AttachReconnectAttemptResult::Attached(direct_handle) = direct else {
            panic!("expected direct reconnect owner");
        };

        let attempted = runtime
            .attempt_interrupt_attached_reconnect_session(
                &attempted_handle,
                "attempt interrupt".to_string(),
            )
            .await
            .expect("attempt interrupt");
        let AttachedReconnectInterruptAttemptResult::Interrupted(attempted_cancelled) = attempted
        else {
            panic!("expected current owner interrupt attempt to succeed");
        };

        let direct_cancelled = runtime
            .interrupt_attached_reconnect_session(&direct_handle, "direct interrupt".to_string())
            .await
            .expect("direct interrupt");

        assert_eq!(attempted_cancelled.state, ExecutionState::Cancelled);
        assert_eq!(direct_cancelled.state, ExecutionState::Cancelled);
        assert_eq!(
            attempted_cancelled.final_output,
            "session cancelled: attempt interrupt"
        );
        assert_eq!(
            direct_cancelled.final_output,
            "session cancelled: direct interrupt"
        );

        let attempted_request = assert_session_cancel_control_request(
            &runtime,
            &attempted_session_id,
            &attempted_task_id,
            "attempt interrupt",
        )
        .await;
        let direct_request = assert_session_cancel_control_request(
            &runtime,
            &direct_session_id,
            &direct_task_id,
            "direct interrupt",
        )
        .await;
        assert_eq!(attempted_request.kind, direct_request.kind);
        assert_eq!(attempted_request.state, direct_request.state);
    }

    #[tokio::test]
    async fn attached_reconnect_deferred_cancel_attempt_matches_existing_success_path() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            Arc::new(runtime_for(&dir).with_planner_router(Arc::new(PostTurnToolStopRouter)));

        let attempted_session_id = SessionId("attempted-attached-deferred-cancel".to_string());
        let attempted_started = runtime
            .start_task_live_with_session_id(
                attempted_session_id.clone(),
                "shell:printf 'initial tool\\n'; sleep 1".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start attempted live task");
        let attempted_attach = runtime
            .attach_reconnect_session(&attempted_session_id)
            .await
            .expect("attach attempted reconnect");
        let AttachReconnectAttemptResult::Attached(attempted_handle) = attempted_attach else {
            panic!("expected attempted reconnect owner");
        };

        let direct_session_id = SessionId("direct-attached-deferred-cancel".to_string());
        let direct_started = runtime
            .start_task_live_with_session_id(
                direct_session_id.clone(),
                "shell:printf 'initial tool\\n'; sleep 1".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start direct live task");
        let direct_attach = runtime
            .attach_reconnect_session(&direct_session_id)
            .await
            .expect("attach direct reconnect");
        let AttachReconnectAttemptResult::Attached(direct_handle) = direct_attach else {
            panic!("expected direct reconnect owner");
        };

        for started_session_id in [&attempted_session_id, &direct_session_id] {
            let mut observed_started = false;
            for _ in 0..50 {
                let resumed = runtime
                    .resume_session(started_session_id)
                    .await
                    .expect("resume live session");
                observed_started = resumed.events.iter().any(|event| {
                    matches!(
                        event,
                        ExecutionEvent::ToolCallStdoutChunk { chunk, .. } if chunk == "initial tool\n"
                    )
                });
                if observed_started {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            assert!(observed_started, "live session should become observable");
        }

        let attempted = runtime
            .attempt_cancel_attached_reconnect_after_current_turn(
                &attempted_handle,
                "attempt deferred cancel".to_string(),
            )
            .await
            .expect("attempt deferred cancel");
        assert_eq!(
            attempted,
            AttachedReconnectDeferredCancelAttemptResult::Queued
        );

        runtime
            .cancel_attached_reconnect_after_current_turn(
                &direct_handle,
                "direct deferred cancel".to_string(),
            )
            .expect("direct deferred cancel");

        let attempted_finished = attempted_started
            .completion
            .await
            .expect("attempt join")
            .expect("attempt run result");
        let direct_finished = direct_started
            .completion
            .await
            .expect("direct join")
            .expect("direct run result");

        assert_eq!(attempted_finished.state, ExecutionState::Cancelled);
        assert_eq!(direct_finished.state, ExecutionState::Cancelled);
        assert_eq!(
            attempted_finished.final_output,
            "session cancelled: attempt deferred cancel"
        );
        assert_eq!(
            direct_finished.final_output,
            "session cancelled: direct deferred cancel"
        );

        let attempted_request = assert_session_cancel_control_request(
            &runtime,
            &attempted_session_id,
            &attempted_finished.task_id,
            "attempt deferred cancel",
        )
        .await;
        let direct_request = assert_session_cancel_control_request(
            &runtime,
            &direct_session_id,
            &direct_finished.task_id,
            "direct deferred cancel",
        )
        .await;
        assert_eq!(attempted_request.kind, direct_request.kind);
        assert_eq!(attempted_request.state, direct_request.state);
    }

    #[tokio::test]
    async fn attached_reconnect_interrupt_attempt_returns_typed_blocked_states() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let released_session_id = SessionId::new();
        let released_task_id = TaskId::new();
        let released_lease = runtime.register_live_session(&released_session_id, &released_task_id);
        let released = runtime
            .attach_reconnect_session(&released_session_id)
            .await
            .expect("attach released");
        let AttachReconnectAttemptResult::Attached(released_handle) = released else {
            panic!("expected released reconnect owner");
        };
        assert!(runtime.release_attach_reconnect_claim(&released_handle.claim));
        let released_attempt = runtime
            .attempt_interrupt_attached_reconnect_session(
                &released_handle,
                "released interrupt".to_string(),
            )
            .await
            .expect("attempt released interrupt");
        let AttachedReconnectInterruptAttemptResult::Blocked(released_attempt) = released_attempt
        else {
            panic!("expected released interrupt attempt to be blocked");
        };
        assert_eq!(
            released_attempt,
            AttachedReconnectHandleInspection::Released(LiveSessionHandle {
                session_id: released_session_id,
                task_id: released_task_id,
                generation: released_lease.generation,
            })
        );

        let reclaimed_session_id = SessionId::new();
        let reclaimed_task_id = TaskId::new();
        let reclaimed_lease =
            runtime.register_live_session(&reclaimed_session_id, &reclaimed_task_id);
        let first = runtime
            .attach_reconnect_session(&reclaimed_session_id)
            .await
            .expect("first reclaimed attach");
        let AttachReconnectAttemptResult::Attached(first_reclaimed_handle) = first else {
            panic!("expected first reclaimed owner");
        };
        assert!(runtime.release_attach_reconnect_claim(&first_reclaimed_handle.claim));
        let second = runtime
            .attach_reconnect_session(&reclaimed_session_id)
            .await
            .expect("second reclaimed attach");
        let AttachReconnectAttemptResult::Attached(second_reclaimed_handle) = second else {
            panic!("expected second reclaimed owner");
        };
        let reclaimed_attempt = runtime
            .attempt_interrupt_attached_reconnect_session(
                &first_reclaimed_handle,
                "reclaimed interrupt".to_string(),
            )
            .await
            .expect("attempt reclaimed interrupt");
        let AttachedReconnectInterruptAttemptResult::Blocked(reclaimed_attempt) = reclaimed_attempt
        else {
            panic!("expected reclaimed interrupt attempt to be blocked");
        };
        assert_eq!(
            reclaimed_attempt,
            AttachedReconnectHandleInspection::Reclaimed(ReconnectOwnershipConflict {
                session_id: reclaimed_session_id,
                task_id: reclaimed_task_id,
                generation: reclaimed_lease.generation,
            })
        );
        let current_interrupt = runtime
            .attempt_interrupt_attached_reconnect_session(
                &second_reclaimed_handle,
                "current interrupt".to_string(),
            )
            .await
            .expect("attempt current interrupt");
        let AttachedReconnectInterruptAttemptResult::Interrupted(current_interrupt) =
            current_interrupt
        else {
            panic!("expected current reconnect owner interrupt attempt to succeed");
        };
        assert_eq!(current_interrupt.state, ExecutionState::Cancelled);
        assert_eq!(
            current_interrupt.final_output,
            "session cancelled: current interrupt"
        );

        let stale_session_id = SessionId::new();
        let stale_first_task_id = TaskId::new();
        let stale_second_task_id = TaskId::new();
        let stale_first_lease =
            runtime.register_live_session(&stale_session_id, &stale_first_task_id);
        let stale = runtime
            .attach_reconnect_session(&stale_session_id)
            .await
            .expect("attach stale");
        let AttachReconnectAttemptResult::Attached(stale_handle) = stale else {
            panic!("expected stale reconnect owner");
        };
        let stale_second_lease =
            runtime.register_live_session(&stale_session_id, &stale_second_task_id);
        let stale_attempt = runtime
            .attempt_interrupt_attached_reconnect_session(
                &stale_handle,
                "stale interrupt".to_string(),
            )
            .await
            .expect("attempt stale interrupt");
        let AttachedReconnectInterruptAttemptResult::Blocked(stale_attempt) = stale_attempt else {
            panic!("expected stale interrupt attempt to be blocked");
        };
        assert_eq!(
            stale_attempt,
            AttachedReconnectHandleInspection::StaleLiveGeneration(LiveSessionHandle {
                session_id: stale_session_id,
                task_id: stale_second_task_id,
                generation: stale_second_lease.generation,
            })
        );
        assert_eq!(stale_handle.live.generation, stale_first_lease.generation);

        let terminalizing_session_id = SessionId::new();
        let terminalizing_task_id = TaskId::new();
        let terminalizing_lease =
            runtime.register_live_session(&terminalizing_session_id, &terminalizing_task_id);
        let terminalizing = runtime
            .attach_reconnect_session(&terminalizing_session_id)
            .await
            .expect("attach terminalizing");
        let AttachReconnectAttemptResult::Attached(terminalizing_handle) = terminalizing else {
            panic!("expected terminalizing reconnect owner");
        };
        runtime.mark_live_session_terminalizing(&terminalizing_session_id, terminalizing_lease);
        let terminalizing_attempt = runtime
            .attempt_interrupt_attached_reconnect_session(
                &terminalizing_handle,
                "terminalizing interrupt".to_string(),
            )
            .await
            .expect("attempt terminalizing interrupt");
        let AttachedReconnectInterruptAttemptResult::Blocked(terminalizing_attempt) =
            terminalizing_attempt
        else {
            panic!("expected terminalizing interrupt attempt to be blocked");
        };
        assert_eq!(
            terminalizing_attempt,
            AttachedReconnectHandleInspection::Terminalizing(LiveSessionHandle {
                session_id: terminalizing_session_id,
                task_id: terminalizing_task_id,
                generation: terminalizing_lease.generation,
            })
        );

        let cancelled_session_id = SessionId::new();
        let cancelled_task_id = TaskId::new();
        let cancelled_lease =
            runtime.register_live_session(&cancelled_session_id, &cancelled_task_id);
        let cancelled = runtime
            .attach_reconnect_session(&cancelled_session_id)
            .await
            .expect("attach cancelled");
        let AttachReconnectAttemptResult::Attached(cancelled_handle) = cancelled else {
            panic!("expected cancelled reconnect owner");
        };
        runtime
            .cancel_session(
                cancelled_session_id.clone(),
                "attempt cancelled interrupt".to_string(),
            )
            .await
            .expect("cancel session");
        let cancelled_attempt = runtime
            .attempt_interrupt_attached_reconnect_session(
                &cancelled_handle,
                "cancelled interrupt".to_string(),
            )
            .await
            .expect("attempt cancelled interrupt");
        let AttachedReconnectInterruptAttemptResult::Blocked(cancelled_attempt) = cancelled_attempt
        else {
            panic!("expected cancelled interrupt attempt to be blocked");
        };
        assert_eq!(
            cancelled_attempt,
            AttachedReconnectHandleInspection::Cancelled(CancelledSessionBoundary {
                session_id: cancelled_session_id,
                task_id: cancelled_task_id,
                live_generation: Some(cancelled_lease.generation),
                final_output: Some("session cancelled: attempt cancelled interrupt".to_string()),
            })
        );
    }

    #[tokio::test]
    async fn attached_reconnect_deferred_cancel_attempt_returns_typed_blocked_states() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let released_session_id = SessionId::new();
        let released_task_id = TaskId::new();
        let released_lease = runtime.register_live_session(&released_session_id, &released_task_id);
        let released = runtime
            .attach_reconnect_session(&released_session_id)
            .await
            .expect("attach released");
        let AttachReconnectAttemptResult::Attached(released_handle) = released else {
            panic!("expected released reconnect owner");
        };
        assert!(runtime.release_attach_reconnect_claim(&released_handle.claim));
        assert_eq!(
            runtime
                .attempt_cancel_attached_reconnect_after_current_turn(
                    &released_handle,
                    "released deferred cancel".to_string(),
                )
                .await
                .expect("attempt released deferred cancel"),
            AttachedReconnectDeferredCancelAttemptResult::Blocked(
                AttachedReconnectHandleInspection::Released(LiveSessionHandle {
                    session_id: released_session_id,
                    task_id: released_task_id,
                    generation: released_lease.generation,
                }),
            )
        );

        let reclaimed_session_id = SessionId::new();
        let reclaimed_task_id = TaskId::new();
        let reclaimed_lease =
            runtime.register_live_session(&reclaimed_session_id, &reclaimed_task_id);
        let first = runtime
            .attach_reconnect_session(&reclaimed_session_id)
            .await
            .expect("first reclaimed attach");
        let AttachReconnectAttemptResult::Attached(first_reclaimed_handle) = first else {
            panic!("expected first reclaimed owner");
        };
        assert!(runtime.release_attach_reconnect_claim(&first_reclaimed_handle.claim));
        let second = runtime
            .attach_reconnect_session(&reclaimed_session_id)
            .await
            .expect("second reclaimed attach");
        let AttachReconnectAttemptResult::Attached(second_reclaimed_handle) = second else {
            panic!("expected second reclaimed owner");
        };
        assert_eq!(
            runtime
                .attempt_cancel_attached_reconnect_after_current_turn(
                    &first_reclaimed_handle,
                    "reclaimed deferred cancel".to_string(),
                )
                .await
                .expect("attempt reclaimed deferred cancel"),
            AttachedReconnectDeferredCancelAttemptResult::Blocked(
                AttachedReconnectHandleInspection::Reclaimed(ReconnectOwnershipConflict {
                    session_id: reclaimed_session_id,
                    task_id: reclaimed_task_id,
                    generation: reclaimed_lease.generation,
                }),
            )
        );
        assert_eq!(
            runtime
                .attempt_cancel_attached_reconnect_after_current_turn(
                    &second_reclaimed_handle,
                    "current deferred cancel".to_string(),
                )
                .await
                .expect("attempt current deferred cancel"),
            AttachedReconnectDeferredCancelAttemptResult::Queued
        );

        let stale_session_id = SessionId::new();
        let stale_first_task_id = TaskId::new();
        let stale_second_task_id = TaskId::new();
        let stale_first_lease =
            runtime.register_live_session(&stale_session_id, &stale_first_task_id);
        let stale = runtime
            .attach_reconnect_session(&stale_session_id)
            .await
            .expect("attach stale");
        let AttachReconnectAttemptResult::Attached(stale_handle) = stale else {
            panic!("expected stale reconnect owner");
        };
        let stale_second_lease =
            runtime.register_live_session(&stale_session_id, &stale_second_task_id);
        assert_eq!(
            runtime
                .attempt_cancel_attached_reconnect_after_current_turn(
                    &stale_handle,
                    "stale deferred cancel".to_string(),
                )
                .await
                .expect("attempt stale deferred cancel"),
            AttachedReconnectDeferredCancelAttemptResult::Blocked(
                AttachedReconnectHandleInspection::StaleLiveGeneration(LiveSessionHandle {
                    session_id: stale_session_id,
                    task_id: stale_second_task_id,
                    generation: stale_second_lease.generation,
                }),
            )
        );
        assert_eq!(stale_handle.live.generation, stale_first_lease.generation);

        let terminalizing_session_id = SessionId::new();
        let terminalizing_task_id = TaskId::new();
        let terminalizing_lease =
            runtime.register_live_session(&terminalizing_session_id, &terminalizing_task_id);
        let terminalizing = runtime
            .attach_reconnect_session(&terminalizing_session_id)
            .await
            .expect("attach terminalizing");
        let AttachReconnectAttemptResult::Attached(terminalizing_handle) = terminalizing else {
            panic!("expected terminalizing reconnect owner");
        };
        runtime.mark_live_session_terminalizing(&terminalizing_session_id, terminalizing_lease);
        assert_eq!(
            runtime
                .attempt_cancel_attached_reconnect_after_current_turn(
                    &terminalizing_handle,
                    "terminalizing deferred cancel".to_string(),
                )
                .await
                .expect("attempt terminalizing deferred cancel"),
            AttachedReconnectDeferredCancelAttemptResult::Blocked(
                AttachedReconnectHandleInspection::Terminalizing(LiveSessionHandle {
                    session_id: terminalizing_session_id,
                    task_id: terminalizing_task_id,
                    generation: terminalizing_lease.generation,
                }),
            )
        );

        let cancelled_session_id = SessionId::new();
        let cancelled_task_id = TaskId::new();
        let cancelled_lease =
            runtime.register_live_session(&cancelled_session_id, &cancelled_task_id);
        let cancelled = runtime
            .attach_reconnect_session(&cancelled_session_id)
            .await
            .expect("attach cancelled");
        let AttachReconnectAttemptResult::Attached(cancelled_handle) = cancelled else {
            panic!("expected cancelled reconnect owner");
        };
        runtime
            .cancel_session(
                cancelled_session_id.clone(),
                "attempt cancelled deferred cancel".to_string(),
            )
            .await
            .expect("cancel session");
        assert_eq!(
            runtime
                .attempt_cancel_attached_reconnect_after_current_turn(
                    &cancelled_handle,
                    "cancelled deferred cancel".to_string(),
                )
                .await
                .expect("attempt cancelled deferred cancel"),
            AttachedReconnectDeferredCancelAttemptResult::Blocked(
                AttachedReconnectHandleInspection::Cancelled(CancelledSessionBoundary {
                    session_id: cancelled_session_id,
                    task_id: cancelled_task_id,
                    live_generation: Some(cancelled_lease.generation),
                    final_output: Some(
                        "session cancelled: attempt cancelled deferred cancel".to_string()
                    ),
                }),
            )
        );
    }

    #[tokio::test]
    async fn attached_reconnect_release_attempt_matches_raw_release_success_path() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let attempt_session_id = SessionId::new();
        let attempt_task_id = TaskId::new();
        let attempt_lease = runtime.register_live_session(&attempt_session_id, &attempt_task_id);
        let attempted = runtime
            .attach_reconnect_session(&attempt_session_id)
            .await
            .expect("attempt attach");
        let AttachReconnectAttemptResult::Attached(attempt_handle) = attempted else {
            panic!("expected attempt reconnect owner");
        };

        let raw_session_id = SessionId::new();
        let raw_task_id = TaskId::new();
        let raw_lease = runtime.register_live_session(&raw_session_id, &raw_task_id);
        let raw = runtime
            .attach_reconnect_session(&raw_session_id)
            .await
            .expect("raw attach");
        let AttachReconnectAttemptResult::Attached(raw_handle) = raw else {
            panic!("expected raw reconnect owner");
        };

        assert_eq!(
            runtime
                .attempt_release_attached_reconnect_handle(&attempt_handle)
                .await
                .expect("attempt release"),
            AttachedReconnectReleaseAttemptResult::Released
        );
        assert_eq!(
            runtime
                .inspect_attached_reconnect_handle(&attempt_handle)
                .await
                .expect("inspect released attempt handle"),
            AttachedReconnectHandleInspection::Released(LiveSessionHandle {
                session_id: attempt_session_id.clone(),
                task_id: attempt_task_id,
                generation: attempt_lease.generation,
            })
        );

        assert!(
            runtime.release_attach_reconnect_claim(&raw_handle.claim),
            "raw release should still succeed"
        );
        assert_eq!(
            runtime
                .inspect_attached_reconnect_handle(&raw_handle)
                .await
                .expect("inspect raw released handle"),
            AttachedReconnectHandleInspection::Released(LiveSessionHandle {
                session_id: raw_session_id,
                task_id: raw_task_id,
                generation: raw_lease.generation,
            })
        );
    }

    #[tokio::test]
    async fn attached_reconnect_release_attempt_returns_typed_blocked_states() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let released_session_id = SessionId::new();
        let released_task_id = TaskId::new();
        let released_lease = runtime.register_live_session(&released_session_id, &released_task_id);
        let released = runtime
            .attach_reconnect_session(&released_session_id)
            .await
            .expect("attach released");
        let AttachReconnectAttemptResult::Attached(released_handle) = released else {
            panic!("expected released reconnect owner");
        };
        assert!(runtime.release_attach_reconnect_claim(&released_handle.claim));
        assert_eq!(
            runtime
                .attempt_release_attached_reconnect_handle(&released_handle)
                .await
                .expect("attempt released release"),
            AttachedReconnectReleaseAttemptResult::Blocked(
                AttachedReconnectHandleInspection::Released(LiveSessionHandle {
                    session_id: released_session_id,
                    task_id: released_task_id,
                    generation: released_lease.generation,
                }),
            )
        );

        let reclaimed_session_id = SessionId::new();
        let reclaimed_task_id = TaskId::new();
        let reclaimed_lease =
            runtime.register_live_session(&reclaimed_session_id, &reclaimed_task_id);
        let first = runtime
            .attach_reconnect_session(&reclaimed_session_id)
            .await
            .expect("first reclaimed attach");
        let AttachReconnectAttemptResult::Attached(first_reclaimed_handle) = first else {
            panic!("expected first reclaimed owner");
        };
        assert!(runtime.release_attach_reconnect_claim(&first_reclaimed_handle.claim));
        let second = runtime
            .attach_reconnect_session(&reclaimed_session_id)
            .await
            .expect("second reclaimed attach");
        let AttachReconnectAttemptResult::Attached(_) = second else {
            panic!("expected second reclaimed owner");
        };
        assert_eq!(
            runtime
                .attempt_release_attached_reconnect_handle(&first_reclaimed_handle)
                .await
                .expect("attempt reclaimed release"),
            AttachedReconnectReleaseAttemptResult::Blocked(
                AttachedReconnectHandleInspection::Reclaimed(ReconnectOwnershipConflict {
                    session_id: reclaimed_session_id,
                    task_id: reclaimed_task_id,
                    generation: reclaimed_lease.generation,
                }),
            )
        );

        let stale_session_id = SessionId::new();
        let stale_first_task_id = TaskId::new();
        let stale_second_task_id = TaskId::new();
        let stale_first_lease =
            runtime.register_live_session(&stale_session_id, &stale_first_task_id);
        let stale = runtime
            .attach_reconnect_session(&stale_session_id)
            .await
            .expect("attach stale");
        let AttachReconnectAttemptResult::Attached(stale_handle) = stale else {
            panic!("expected stale reconnect owner");
        };
        let stale_second_lease =
            runtime.register_live_session(&stale_session_id, &stale_second_task_id);
        assert_eq!(
            runtime
                .attempt_release_attached_reconnect_handle(&stale_handle)
                .await
                .expect("attempt stale release"),
            AttachedReconnectReleaseAttemptResult::Blocked(
                AttachedReconnectHandleInspection::StaleLiveGeneration(LiveSessionHandle {
                    session_id: stale_session_id,
                    task_id: stale_second_task_id,
                    generation: stale_second_lease.generation,
                }),
            )
        );
        assert_eq!(stale_handle.live.generation, stale_first_lease.generation);

        let terminalizing_session_id = SessionId::new();
        let terminalizing_task_id = TaskId::new();
        let terminalizing_lease =
            runtime.register_live_session(&terminalizing_session_id, &terminalizing_task_id);
        let terminalizing = runtime
            .attach_reconnect_session(&terminalizing_session_id)
            .await
            .expect("attach terminalizing");
        let AttachReconnectAttemptResult::Attached(terminalizing_handle) = terminalizing else {
            panic!("expected terminalizing reconnect owner");
        };
        runtime.mark_live_session_terminalizing(&terminalizing_session_id, terminalizing_lease);
        assert_eq!(
            runtime
                .attempt_release_attached_reconnect_handle(&terminalizing_handle)
                .await
                .expect("attempt terminalizing release"),
            AttachedReconnectReleaseAttemptResult::Blocked(
                AttachedReconnectHandleInspection::Terminalizing(LiveSessionHandle {
                    session_id: terminalizing_session_id,
                    task_id: terminalizing_task_id,
                    generation: terminalizing_lease.generation,
                }),
            )
        );

        let cancelled_session_id = SessionId::new();
        let cancelled_task_id = TaskId::new();
        let cancelled_lease =
            runtime.register_live_session(&cancelled_session_id, &cancelled_task_id);
        let cancelled = runtime
            .attach_reconnect_session(&cancelled_session_id)
            .await
            .expect("attach cancelled");
        let AttachReconnectAttemptResult::Attached(cancelled_handle) = cancelled else {
            panic!("expected cancelled reconnect owner");
        };
        runtime
            .cancel_session(
                cancelled_session_id.clone(),
                "attempt cancelled release".to_string(),
            )
            .await
            .expect("cancel session");
        assert_eq!(
            runtime
                .attempt_release_attached_reconnect_handle(&cancelled_handle)
                .await
                .expect("attempt cancelled release"),
            AttachedReconnectReleaseAttemptResult::Blocked(
                AttachedReconnectHandleInspection::Cancelled(CancelledSessionBoundary {
                    session_id: cancelled_session_id,
                    task_id: cancelled_task_id,
                    live_generation: Some(cancelled_lease.generation),
                    final_output: Some("session cancelled: attempt cancelled release".to_string()),
                }),
            )
        );
    }

    #[tokio::test]
    async fn attached_reconnect_release_attempt_reinspects_when_release_race_loses_current_claim() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        let attached = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("attach reconnect");
        let AttachReconnectAttemptResult::Attached(attached) = attached else {
            panic!("expected reconnect owner");
        };

        install_attached_reconnect_release_attempt_test_hook(
            session_id.clone(),
            AttachedReconnectReleaseAttemptTestAction::ReclaimSameGeneration,
        );

        assert_eq!(
            runtime
                .attempt_release_attached_reconnect_handle(&attached)
                .await
                .expect("attempt raced release"),
            AttachedReconnectReleaseAttemptResult::Blocked(
                AttachedReconnectHandleInspection::Reclaimed(ReconnectOwnershipConflict {
                    session_id,
                    task_id,
                    generation: lease.generation,
                }),
            )
        );
    }

    #[tokio::test]
    async fn attached_reconnect_action_attempt_matches_existing_success_paths() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            Arc::new(runtime_for(&dir).with_planner_router(Arc::new(PostTurnToolStopRouter)));

        let interrupt_action_session_id = SessionId::new();
        let interrupt_action_task_id = TaskId::new();
        runtime.register_live_session(&interrupt_action_session_id, &interrupt_action_task_id);
        let interrupt_action = runtime
            .attach_reconnect_session(&interrupt_action_session_id)
            .await
            .expect("attach interrupt action owner");
        let AttachReconnectAttemptResult::Attached(interrupt_action_handle) = interrupt_action
        else {
            panic!("expected interrupt action owner");
        };

        let interrupt_wrapper_session_id = SessionId::new();
        let interrupt_wrapper_task_id = TaskId::new();
        runtime.register_live_session(&interrupt_wrapper_session_id, &interrupt_wrapper_task_id);
        let interrupt_wrapper = runtime
            .attach_reconnect_session(&interrupt_wrapper_session_id)
            .await
            .expect("attach interrupt wrapper owner");
        let AttachReconnectAttemptResult::Attached(interrupt_wrapper_handle) = interrupt_wrapper
        else {
            panic!("expected interrupt wrapper owner");
        };

        let interrupt_action_result = runtime
            .attempt_attached_reconnect_action(
                &interrupt_action_handle,
                AttachedReconnectAction::Interrupt {
                    reason: "unified interrupt".to_string(),
                },
            )
            .await
            .expect("attempt unified interrupt");
        let AttachedReconnectActionAttemptResult::Interrupted(interrupt_action_cancelled) =
            interrupt_action_result
        else {
            panic!("expected unified interrupt success");
        };
        let interrupt_wrapper_result = runtime
            .attempt_interrupt_attached_reconnect_session(
                &interrupt_wrapper_handle,
                "wrapped interrupt".to_string(),
            )
            .await
            .expect("attempt wrapped interrupt");
        let AttachedReconnectInterruptAttemptResult::Interrupted(interrupt_wrapper_cancelled) =
            interrupt_wrapper_result
        else {
            panic!("expected wrapped interrupt success");
        };
        assert_eq!(interrupt_action_cancelled.state, ExecutionState::Cancelled);
        assert_eq!(interrupt_wrapper_cancelled.state, ExecutionState::Cancelled);
        assert_eq!(
            interrupt_action_cancelled.final_output,
            "session cancelled: unified interrupt"
        );
        assert_eq!(
            interrupt_wrapper_cancelled.final_output,
            "session cancelled: wrapped interrupt"
        );

        let deferred_action_session_id = SessionId("unified-attached-deferred-action".to_string());
        let deferred_action_started = runtime
            .start_task_live_with_session_id(
                deferred_action_session_id.clone(),
                "shell:printf 'action initial\\n'; sleep 1".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start deferred action task");
        let deferred_action = runtime
            .attach_reconnect_session(&deferred_action_session_id)
            .await
            .expect("attach deferred action owner");
        let AttachReconnectAttemptResult::Attached(deferred_action_handle) = deferred_action else {
            panic!("expected deferred action owner");
        };

        let deferred_wrapper_session_id = SessionId("wrapped-attached-deferred-action".to_string());
        let deferred_wrapper_started = runtime
            .start_task_live_with_session_id(
                deferred_wrapper_session_id.clone(),
                "shell:printf 'wrapper initial\\n'; sleep 1".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start deferred wrapper task");
        let deferred_wrapper = runtime
            .attach_reconnect_session(&deferred_wrapper_session_id)
            .await
            .expect("attach deferred wrapper owner");
        let AttachReconnectAttemptResult::Attached(deferred_wrapper_handle) = deferred_wrapper
        else {
            panic!("expected deferred wrapper owner");
        };

        for started_session_id in [&deferred_action_session_id, &deferred_wrapper_session_id] {
            let mut observed_started = false;
            for _ in 0..50 {
                let resumed = runtime
                    .resume_session(started_session_id)
                    .await
                    .expect("resume live session");
                observed_started = resumed.events.iter().any(|event| {
                    matches!(
                        event,
                        ExecutionEvent::ToolCallStdoutChunk { chunk, .. }
                            if chunk.ends_with("initial\n")
                    )
                });
                if observed_started {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            assert!(observed_started, "live session should become observable");
        }

        let deferred_action_attempt = runtime
            .attempt_attached_reconnect_action(
                &deferred_action_handle,
                AttachedReconnectAction::DeferredCancel {
                    reason: "unified deferred cancel".to_string(),
                },
            )
            .await
            .expect("attempt unified deferred cancel");
        let AttachedReconnectActionAttemptResult::Queued = deferred_action_attempt else {
            panic!("expected unified deferred cancel queue result");
        };
        assert_eq!(
            runtime
                .attempt_cancel_attached_reconnect_after_current_turn(
                    &deferred_wrapper_handle,
                    "wrapped deferred cancel".to_string(),
                )
                .await
                .expect("attempt wrapped deferred cancel"),
            AttachedReconnectDeferredCancelAttemptResult::Queued
        );

        let deferred_action_finished = deferred_action_started
            .completion
            .await
            .expect("join deferred action")
            .expect("deferred action result");
        let deferred_wrapper_finished = deferred_wrapper_started
            .completion
            .await
            .expect("join deferred wrapper")
            .expect("deferred wrapper result");
        assert_eq!(deferred_action_finished.state, ExecutionState::Cancelled);
        assert_eq!(deferred_wrapper_finished.state, ExecutionState::Cancelled);
        assert_eq!(
            deferred_action_finished.final_output,
            "session cancelled: unified deferred cancel"
        );
        assert_eq!(
            deferred_wrapper_finished.final_output,
            "session cancelled: wrapped deferred cancel"
        );

        let release_action_session_id = SessionId::new();
        let release_action_task_id = TaskId::new();
        let release_action_lease =
            runtime.register_live_session(&release_action_session_id, &release_action_task_id);
        let release_action = runtime
            .attach_reconnect_session(&release_action_session_id)
            .await
            .expect("attach release action owner");
        let AttachReconnectAttemptResult::Attached(release_action_handle) = release_action else {
            panic!("expected release action owner");
        };

        let release_wrapper_session_id = SessionId::new();
        let release_wrapper_task_id = TaskId::new();
        let release_wrapper_lease =
            runtime.register_live_session(&release_wrapper_session_id, &release_wrapper_task_id);
        let release_wrapper = runtime
            .attach_reconnect_session(&release_wrapper_session_id)
            .await
            .expect("attach release wrapper owner");
        let AttachReconnectAttemptResult::Attached(release_wrapper_handle) = release_wrapper else {
            panic!("expected release wrapper owner");
        };

        let release_action_attempt = runtime
            .attempt_attached_reconnect_action(
                &release_action_handle,
                AttachedReconnectAction::Release,
            )
            .await
            .expect("attempt unified release");
        let AttachedReconnectActionAttemptResult::Released = release_action_attempt else {
            panic!("expected unified release result");
        };
        assert_eq!(
            runtime
                .attempt_release_attached_reconnect_handle(&release_wrapper_handle)
                .await
                .expect("attempt wrapped release"),
            AttachedReconnectReleaseAttemptResult::Released
        );
        assert_eq!(
            runtime
                .inspect_attached_reconnect_handle(&release_action_handle)
                .await
                .expect("inspect unified release handle"),
            AttachedReconnectHandleInspection::Released(LiveSessionHandle {
                session_id: release_action_session_id,
                task_id: release_action_task_id,
                generation: release_action_lease.generation,
            })
        );
        assert_eq!(
            runtime
                .inspect_attached_reconnect_handle(&release_wrapper_handle)
                .await
                .expect("inspect wrapped release handle"),
            AttachedReconnectHandleInspection::Released(LiveSessionHandle {
                session_id: release_wrapper_session_id,
                task_id: release_wrapper_task_id,
                generation: release_wrapper_lease.generation,
            })
        );
    }

    #[tokio::test]
    async fn attached_reconnect_action_attempt_matches_existing_blocked_results() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let released_session_id = SessionId::new();
        let released_task_id = TaskId::new();
        let released_lease = runtime.register_live_session(&released_session_id, &released_task_id);
        let released = runtime
            .attach_reconnect_session(&released_session_id)
            .await
            .expect("attach released");
        let AttachReconnectAttemptResult::Attached(released_handle) = released else {
            panic!("expected released reconnect owner");
        };
        assert!(runtime.release_attach_reconnect_claim(&released_handle.claim));
        let released_blocked = AttachedReconnectHandleInspection::Released(LiveSessionHandle {
            session_id: released_session_id,
            task_id: released_task_id,
            generation: released_lease.generation,
        });
        let unified_interrupt = runtime
            .attempt_attached_reconnect_action(
                &released_handle,
                AttachedReconnectAction::Interrupt {
                    reason: "released unified interrupt".to_string(),
                },
            )
            .await
            .expect("attempt unified released interrupt");
        let AttachedReconnectActionAttemptResult::Blocked(unified_interrupt) = unified_interrupt
        else {
            panic!("expected unified interrupt blocked result");
        };
        assert_eq!(unified_interrupt, released_blocked);

        let wrapped_interrupt = runtime
            .attempt_interrupt_attached_reconnect_session(
                &released_handle,
                "released wrapped interrupt".to_string(),
            )
            .await
            .expect("attempt wrapped released interrupt");
        let AttachedReconnectInterruptAttemptResult::Blocked(wrapped_interrupt) = wrapped_interrupt
        else {
            panic!("expected wrapped interrupt blocked result");
        };
        assert_eq!(wrapped_interrupt, released_blocked);

        let unified_deferred = runtime
            .attempt_attached_reconnect_action(
                &released_handle,
                AttachedReconnectAction::DeferredCancel {
                    reason: "released unified deferred".to_string(),
                },
            )
            .await
            .expect("attempt unified released deferred");
        let AttachedReconnectActionAttemptResult::Blocked(unified_deferred) = unified_deferred
        else {
            panic!("expected unified deferred blocked result");
        };
        assert_eq!(unified_deferred, released_blocked);

        let wrapped_deferred = runtime
            .attempt_cancel_attached_reconnect_after_current_turn(
                &released_handle,
                "released wrapped deferred".to_string(),
            )
            .await
            .expect("attempt wrapped released deferred");
        let AttachedReconnectDeferredCancelAttemptResult::Blocked(wrapped_deferred) =
            wrapped_deferred
        else {
            panic!("expected wrapped deferred blocked result");
        };
        assert_eq!(wrapped_deferred, released_blocked);

        let unified_release = runtime
            .attempt_attached_reconnect_action(&released_handle, AttachedReconnectAction::Release)
            .await
            .expect("attempt unified released release");
        let AttachedReconnectActionAttemptResult::Blocked(unified_release) = unified_release else {
            panic!("expected unified release blocked result");
        };
        assert_eq!(unified_release, released_blocked);

        let wrapped_release = runtime
            .attempt_release_attached_reconnect_handle(&released_handle)
            .await
            .expect("attempt wrapped released release");
        let AttachedReconnectReleaseAttemptResult::Blocked(wrapped_release) = wrapped_release
        else {
            panic!("expected wrapped release blocked result");
        };
        assert_eq!(wrapped_release, released_blocked);
    }

    #[tokio::test]
    async fn inspect_attach_reconnect_admission_keeps_completed_failed_and_timed_out_distinct() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let completed = runtime
            .start_task(
                "shell:printf 'completed reconnect boundary\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("completed task");

        assert_eq!(
            runtime
                .inspect_attach_reconnect_admission(&completed.session_id)
                .await
                .expect("completed admission"),
            AttachReconnectAdmissionInspection::Completed(PersistedTerminalSessionBoundary {
                session_id: completed.session_id,
                task_id: completed.task_id,
                final_output: Some("completed reconnect boundary".to_string()),
            })
        );

        let mut denied_profile = shell_auto_approved_profile();
        denied_profile.tool_allowlist = vec!["filesystem".to_string()];
        denied_profile.permission_policy.allowlist = vec!["filesystem".to_string()];
        let failed = runtime
            .start_task(
                "shell:printf 'failed reconnect boundary\\n'".to_string(),
                denied_profile,
            )
            .await
            .expect("failed task");

        let failed_inspection = runtime
            .inspect_attach_reconnect_admission(&failed.session_id)
            .await
            .expect("failed admission");
        let AttachReconnectAdmissionInspection::Failed(failed_boundary) = failed_inspection else {
            panic!("expected failed boundary");
        };
        assert_eq!(failed_boundary.session_id, failed.session_id);
        assert_eq!(failed_boundary.task_id, failed.task_id);
        assert!(failed_boundary.final_output.is_some());

        let mut timed_out_profile = shell_auto_approved_profile();
        timed_out_profile.timeout_secs = 0;
        let timed_out = runtime
            .start_task("shell:sleep 1".to_string(), timed_out_profile)
            .await
            .expect("timed out task");

        let timed_out_inspection = runtime
            .inspect_attach_reconnect_admission(&timed_out.session_id)
            .await
            .expect("timed-out admission");
        let AttachReconnectAdmissionInspection::TimedOut(timed_out_boundary) = timed_out_inspection
        else {
            panic!("expected timed-out boundary");
        };
        assert_eq!(timed_out_boundary.session_id, timed_out.session_id);
        assert_eq!(timed_out_boundary.task_id, timed_out.task_id);
        assert!(
            timed_out_boundary
                .final_output
                .as_deref()
                .is_some_and(|output| output.starts_with("task timed out"))
        );
    }

    #[tokio::test]
    async fn attach_reconnect_session_keeps_completed_failed_and_timed_out_distinct() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let completed = runtime
            .start_task(
                "shell:printf 'completed reconnect attempt\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("completed task");

        assert_eq!(
            runtime
                .attach_reconnect_session(&completed.session_id)
                .await
                .expect("completed attempt"),
            AttachReconnectAttemptResult::Completed(PersistedTerminalSessionBoundary {
                session_id: completed.session_id,
                task_id: completed.task_id,
                final_output: Some("completed reconnect attempt".to_string()),
            })
        );

        let mut denied_profile = shell_auto_approved_profile();
        denied_profile.tool_allowlist = vec!["filesystem".to_string()];
        denied_profile.permission_policy.allowlist = vec!["filesystem".to_string()];
        let failed = runtime
            .start_task(
                "shell:printf 'failed reconnect attempt\\n'".to_string(),
                denied_profile,
            )
            .await
            .expect("failed task");

        let failed_attempt = runtime
            .attach_reconnect_session(&failed.session_id)
            .await
            .expect("failed attempt");
        let AttachReconnectAttemptResult::Failed(failed_boundary) = failed_attempt else {
            panic!("expected failed boundary");
        };
        assert_eq!(failed_boundary.session_id, failed.session_id);
        assert_eq!(failed_boundary.task_id, failed.task_id);
        assert!(failed_boundary.final_output.is_some());

        let mut timed_out_profile = shell_auto_approved_profile();
        timed_out_profile.timeout_secs = 0;
        let timed_out = runtime
            .start_task("shell:sleep 1".to_string(), timed_out_profile)
            .await
            .expect("timed out task");

        let timed_out_attempt = runtime
            .attach_reconnect_session(&timed_out.session_id)
            .await
            .expect("timed-out attempt");
        let AttachReconnectAttemptResult::TimedOut(timed_out_boundary) = timed_out_attempt else {
            panic!("expected timed-out boundary");
        };
        assert_eq!(timed_out_boundary.session_id, timed_out.session_id);
        assert_eq!(timed_out_boundary.task_id, timed_out.task_id);
        assert!(
            timed_out_boundary
                .final_output
                .as_deref()
                .is_some_and(|output| output.starts_with("task timed out"))
        );
    }

    #[tokio::test]
    async fn attach_reconnect_session_reports_missing_for_unknown_session() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();

        assert_eq!(
            runtime
                .attach_reconnect_session(&session_id)
                .await
                .expect("attach/reconnect attempt"),
            AttachReconnectAttemptResult::Missing
        );
    }

    #[tokio::test]
    async fn attach_reconnect_session_matches_attach_reconnect_admission_for_each_outcome_class() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let missing = SessionId::new();
        let missing_attempt = runtime
            .attach_reconnect_session(&missing)
            .await
            .expect("missing attempt");
        let missing_admission = runtime
            .inspect_attach_reconnect_admission(&missing)
            .await
            .expect("missing admission");
        assert_eq!(
            missing_attempt,
            blocked_attempt_from_admission(missing_admission)
        );

        let attachable_session_id = SessionId::new();
        let attachable_task_id = TaskId::new();
        runtime.register_live_session(&attachable_session_id, &attachable_task_id);
        let attachable_attempt = runtime
            .attach_reconnect_session(&attachable_session_id)
            .await
            .expect("attachable attempt");
        let attachable_admission = runtime
            .inspect_attach_reconnect_admission(&attachable_session_id)
            .await
            .expect("attachable admission");
        let AttachReconnectAttemptResult::Attached(attached) = attachable_attempt else {
            panic!("expected attachable attempt to claim reconnect ownership");
        };
        let AttachReconnectAdmissionInspection::Attachable(handle) = attachable_admission else {
            panic!("expected attachable admission");
        };
        assert_eq!(attached.live, handle);
        assert_eq!(attached.claim.session_id, attachable_session_id);
        assert_eq!(attached.claim.generation, handle.generation);

        let terminalizing_session_id = SessionId::new();
        let terminalizing_task_id = TaskId::new();
        let terminalizing_lease =
            runtime.register_live_session(&terminalizing_session_id, &terminalizing_task_id);
        runtime.mark_live_session_terminalizing(&terminalizing_session_id, terminalizing_lease);
        let terminalizing_attempt = runtime
            .attach_reconnect_session(&terminalizing_session_id)
            .await
            .expect("terminalizing attempt");
        let terminalizing_admission = runtime
            .inspect_attach_reconnect_admission(&terminalizing_session_id)
            .await
            .expect("terminalizing admission");
        assert_eq!(
            terminalizing_attempt,
            blocked_attempt_from_admission(terminalizing_admission)
        );

        let mut pending_profile = shell_auto_approved_profile();
        pending_profile.permission_policy.auto_allow = false;
        let pending = runtime
            .start_task(
                "shell:printf 'pending parity\\n'".to_string(),
                pending_profile,
            )
            .await
            .expect("pending task");
        let pending_attempt = runtime
            .attach_reconnect_session(&pending.session_id)
            .await
            .expect("pending attempt");
        let pending_admission = runtime
            .inspect_attach_reconnect_admission(&pending.session_id)
            .await
            .expect("pending admission");
        assert_eq!(
            pending_attempt,
            blocked_attempt_from_admission(pending_admission)
        );

        let mut cancelled_profile = shell_auto_approved_profile();
        cancelled_profile.permission_policy.auto_allow = false;
        let cancelled_pending = runtime
            .start_task(
                "shell:printf 'cancel parity\\n'".to_string(),
                cancelled_profile,
            )
            .await
            .expect("cancelled pending task");
        runtime
            .cancel_session(
                cancelled_pending.session_id.clone(),
                "user interrupt".to_string(),
            )
            .await
            .expect("cancel session");
        let cancelled_attempt = runtime
            .attach_reconnect_session(&cancelled_pending.session_id)
            .await
            .expect("cancelled attempt");
        let cancelled_admission = runtime
            .inspect_attach_reconnect_admission(&cancelled_pending.session_id)
            .await
            .expect("cancelled admission");
        assert_eq!(
            cancelled_attempt,
            blocked_attempt_from_admission(cancelled_admission)
        );

        let completed = runtime
            .start_task(
                "shell:printf 'completed parity\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("completed task");
        let completed_attempt = runtime
            .attach_reconnect_session(&completed.session_id)
            .await
            .expect("completed attempt");
        let completed_admission = runtime
            .inspect_attach_reconnect_admission(&completed.session_id)
            .await
            .expect("completed admission");
        assert_eq!(
            completed_attempt,
            blocked_attempt_from_admission(completed_admission)
        );

        let mut failed_profile = shell_auto_approved_profile();
        failed_profile.tool_allowlist = vec!["filesystem".to_string()];
        failed_profile.permission_policy.allowlist = vec!["filesystem".to_string()];
        let failed = runtime
            .start_task(
                "shell:printf 'failed parity\\n'".to_string(),
                failed_profile,
            )
            .await
            .expect("failed task");
        let failed_attempt = runtime
            .attach_reconnect_session(&failed.session_id)
            .await
            .expect("failed attempt");
        let failed_admission = runtime
            .inspect_attach_reconnect_admission(&failed.session_id)
            .await
            .expect("failed admission");
        assert_eq!(
            failed_attempt,
            blocked_attempt_from_admission(failed_admission)
        );

        let mut timed_out_profile = shell_auto_approved_profile();
        timed_out_profile.timeout_secs = 0;
        let timed_out = runtime
            .start_task("shell:sleep 1".to_string(), timed_out_profile)
            .await
            .expect("timed out task");
        let timed_out_attempt = runtime
            .attach_reconnect_session(&timed_out.session_id)
            .await
            .expect("timed-out attempt");
        let timed_out_admission = runtime
            .inspect_attach_reconnect_admission(&timed_out.session_id)
            .await
            .expect("timed-out admission");
        assert_eq!(
            timed_out_attempt,
            blocked_attempt_from_admission(timed_out_admission)
        );
    }

    #[tokio::test]
    async fn claim_aware_reconnect_admission_matches_attach_reconnect_session_for_attachable_and_conflict()
     {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let attachable_session_id = SessionId::new();
        let attachable_task_id = TaskId::new();
        let attachable_lease =
            runtime.register_live_session(&attachable_session_id, &attachable_task_id);
        assert_eq!(
            runtime
                .inspect_claim_aware_reconnect_admission(&attachable_session_id)
                .await
                .expect("attachable claim-aware inspection"),
            ClaimAwareReconnectAdmissionInspection::Attachable(LiveSessionHandle {
                session_id: attachable_session_id.clone(),
                task_id: attachable_task_id.clone(),
                generation: attachable_lease.generation,
            })
        );
        let attachable_attempt = runtime
            .attach_reconnect_session(&attachable_session_id)
            .await
            .expect("attachable attempt");
        let AttachReconnectAttemptResult::Attached(attached) = attachable_attempt else {
            panic!("expected attachable attempt to attach");
        };
        assert_eq!(attached.live.session_id, attachable_session_id);
        assert_eq!(attached.live.task_id, attachable_task_id);
        assert_eq!(attached.live.generation, attachable_lease.generation);

        let conflict_session_id = SessionId::new();
        let conflict_task_id = TaskId::new();
        let conflict_lease = runtime.register_live_session(&conflict_session_id, &conflict_task_id);
        let claimed = runtime
            .attach_reconnect_session(&conflict_session_id)
            .await
            .expect("first conflict attach");
        let AttachReconnectAttemptResult::Attached(_) = claimed else {
            panic!("expected first attach to claim reconnect ownership");
        };
        assert_eq!(
            runtime
                .inspect_claim_aware_reconnect_admission(&conflict_session_id)
                .await
                .expect("conflict claim-aware inspection"),
            ClaimAwareReconnectAdmissionInspection::OwnershipConflict(ReconnectOwnershipConflict {
                session_id: conflict_session_id.clone(),
                task_id: conflict_task_id.clone(),
                generation: conflict_lease.generation,
            })
        );
        assert_eq!(
            runtime
                .attach_reconnect_session(&conflict_session_id)
                .await
                .expect("second conflict attach"),
            AttachReconnectAttemptResult::OwnershipConflict(ReconnectOwnershipConflict {
                session_id: conflict_session_id,
                task_id: conflict_task_id,
                generation: conflict_lease.generation,
            })
        );
    }

    #[tokio::test]
    async fn waiting_for_approval_is_not_live_but_is_visible_in_pending_approval_inspection() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let handle = runtime
            .start_task("shell:printf 'pending approval\\n'".to_string(), profile)
            .await
            .expect("start task");

        assert_eq!(
            runtime.inspect_live_session(&handle.session_id),
            LiveSessionAttachResult::NotLive
        );
        assert!(matches!(
            runtime
                .inspect_pending_tool_approval(&handle.session_id)
                .await
                .expect("inspect pending approval"),
            PendingToolApprovalInspection::Waiting(_)
        ));
    }

    #[tokio::test]
    async fn cancelled_pending_tool_denial_is_rejected_explicitly() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task(
                "shell:printf 'deny after cancel\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start pending task");
        runtime
            .cancel_session(pending.session_id.clone(), "user interrupt".to_string())
            .await
            .expect("cancel session");

        let error = runtime
            .deny_pending_tool_call(
                pending.session_id,
                ToolCallId::new(),
                "too late".to_string(),
                profile,
            )
            .await
            .expect_err("cancelled session should reject denial");

        assert!(error.to_string().contains("session is cancelled"));
    }

    #[tokio::test]
    async fn continue_session_rejects_cancelled_session() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let pending = runtime
            .start_task("shell:printf 'before cancel\\n'".to_string(), profile)
            .await
            .expect("start task");
        runtime
            .cancel_session(pending.session_id.clone(), "user interrupt".to_string())
            .await
            .expect("cancel session");

        let error = runtime
            .continue_session(
                pending.session_id,
                "shell:printf 'after cancel\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect_err("cancelled session should not continue");

        assert!(
            error
                .to_string()
                .contains("cannot continue cancelled session")
        );
    }

    #[test]
    fn runtime_command_registry_exposes_builtin_cancel_command() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let metadata = runtime
            .command_registry()
            .metadata(RuntimeCommandId::CancelSession)
            .expect("cancel command metadata");

        assert_eq!(runtime.command_registry().built_ins().len(), 1);
        assert_eq!(metadata.id, RuntimeCommandId::CancelSession);
        assert_eq!(metadata.name, "cancel");
        assert!(metadata.immediate);
        assert!(metadata.user_invocable);
    }

    #[tokio::test]
    async fn dispatch_command_executes_builtin_cancel_session() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let handle = runtime
            .start_task(
                "shell:printf 'before dispatch cancel\\n'".to_string(),
                profile,
            )
            .await
            .expect("start task");
        let result = runtime
            .dispatch_command(RuntimeCommand::cancel_session(
                handle.session_id.clone(),
                "dispatch interrupt".to_string(),
            ))
            .await
            .expect("dispatch cancel command");

        assert_eq!(result.metadata.id, RuntimeCommandId::CancelSession);
        match result.output {
            RuntimeCommandOutput::CancelSession(output) => {
                assert_eq!(output.session_id, handle.session_id);
                assert_eq!(output.state, ExecutionState::Cancelled);
                assert!(output.final_output.contains("dispatch interrupt"));
            }
        }
    }

    #[tokio::test]
    async fn cancel_session_is_idempotent() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.auto_allow = false;

        let handle = runtime
            .start_task("shell:printf 'before cancel\\n'".to_string(), profile)
            .await
            .expect("start task");
        let first = runtime
            .cancel_session(handle.session_id.clone(), "first interrupt".to_string())
            .await
            .expect("first cancel");
        let after_first = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume after first cancel");
        let event_count_after_first = after_first.events.len();

        let second = runtime
            .cancel_session(handle.session_id.clone(), "second interrupt".to_string())
            .await
            .expect("second cancel");
        let after_second = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume after second cancel");

        assert_eq!(second.state, ExecutionState::Cancelled);
        assert_eq!(second.final_output, first.final_output);
        assert_eq!(after_second.events.len(), event_count_after_first);
        assert_eq!(
            after_second
                .events
                .iter()
                .filter(|event| matches!(event, ExecutionEvent::SessionCancelled { .. }))
                .count(),
            1
        );
    }

    #[tokio::test]
    async fn second_cancel_via_session_id_reuses_existing_cancelled_result() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let live_lease = runtime.register_live_session(&session_id, &task_id);
        let live_handle = LiveSessionHandle {
            session_id: session_id.clone(),
            task_id,
            generation: live_lease.generation,
        };
        let first = runtime
            .interrupt_live_session(&live_handle, "first interrupt".to_string())
            .await
            .expect("first cancel");
        let after_first = runtime
            .resume_session(&session_id)
            .await
            .expect("resume after first cancel");
        let event_count_after_first = after_first.events.len();

        let second = runtime
            .cancel_session(session_id.clone(), "second interrupt".to_string())
            .await
            .expect("second cancel through session id");
        let after_second = runtime
            .resume_session(&session_id)
            .await
            .expect("resume after second cancel");

        assert_eq!(second.state, ExecutionState::Cancelled);
        assert_eq!(second.final_output, first.final_output);
        assert_eq!(after_second.events.len(), event_count_after_first);
        assert_eq!(
            after_second
                .events
                .iter()
                .filter(|event| matches!(event, ExecutionEvent::SessionCancelled { .. }))
                .count(),
            1
        );
        assert_session_cancel_control_request(
            &runtime,
            &session_id,
            &first.task_id,
            "first interrupt",
        )
        .await;
    }

    #[tokio::test]
    async fn concurrent_cancel_session_callers_share_one_cancel_resolution() {
        let dir = tempdir().expect("tempdir");
        let runtime = Arc::new(runtime_for(&dir));
        let session_id = SessionId("concurrent-cancel-callers".to_string());
        let task_id = TaskId::new();
        let _live_lease = runtime.register_live_session(&session_id, &task_id);

        let (observed, release) = install_session_cancel_resolution_test_hook(session_id.clone());
        let start = Arc::new(tokio::sync::Barrier::new(3));

        let first_runtime = Arc::clone(&runtime);
        let first_session_id = session_id.clone();
        let first_start = Arc::clone(&start);
        let first = tokio::spawn(async move {
            first_start.wait().await;
            first_runtime
                .cancel_session(first_session_id, "first concurrent cancel".to_string())
                .await
        });

        let second_runtime = Arc::clone(&runtime);
        let second_session_id = session_id.clone();
        let second_start = Arc::clone(&start);
        let second = tokio::spawn(async move {
            second_start.wait().await;
            second_runtime
                .cancel_session(second_session_id, "second concurrent cancel".to_string())
                .await
        });

        start.wait().await;
        observed.notified().await;
        tokio::task::yield_now().await;
        release.notify_waiters();

        let first = first.await.expect("first join").expect("first cancel");
        let second = second.await.expect("second join").expect("second cancel");
        clear_session_cancel_resolution_test_hook(&session_id);

        assert_eq!(first.state, ExecutionState::Cancelled);
        assert_eq!(second.state, ExecutionState::Cancelled);
        assert_eq!(second.final_output, first.final_output);
        assert_eq!(second.task_id, first.task_id);

        assert_eq!(first.task_id, task_id);
        let winner_reason = cancelled_reason(&first.final_output).to_string();
        assert!(
            winner_reason == "first concurrent cancel"
                || winner_reason == "second concurrent cancel"
        );
        assert_single_cancel_resolution(&runtime, &session_id, &task_id, &winner_reason).await;
    }

    #[tokio::test]
    async fn cancel_session_and_interrupt_live_session_share_one_cancel_resolution() {
        let dir = tempdir().expect("tempdir");
        let runtime = Arc::new(runtime_for(&dir));
        let session_id = SessionId("cancel-interrupt-race".to_string());
        let task_id = TaskId::new();
        let live_lease = runtime.register_live_session(&session_id, &task_id);
        let live_handle = LiveSessionHandle {
            session_id: session_id.clone(),
            task_id: task_id.clone(),
            generation: live_lease.generation,
        };

        let (observed, release) = install_session_cancel_resolution_test_hook(session_id.clone());
        let start = Arc::new(tokio::sync::Barrier::new(3));

        let cancel_runtime = Arc::clone(&runtime);
        let cancel_session_id = session_id.clone();
        let cancel_start = Arc::clone(&start);
        let cancel = tokio::spawn(async move {
            cancel_start.wait().await;
            cancel_runtime
                .cancel_session(cancel_session_id, "session-id cancel".to_string())
                .await
        });

        let interrupt_runtime = Arc::clone(&runtime);
        let interrupt_live_handle = live_handle.clone();
        let interrupt_start = Arc::clone(&start);
        let interrupt = tokio::spawn(async move {
            interrupt_start.wait().await;
            interrupt_runtime
                .interrupt_live_session(&interrupt_live_handle, "live-handle interrupt".to_string())
                .await
        });

        start.wait().await;
        observed.notified().await;
        tokio::task::yield_now().await;
        release.notify_waiters();

        let cancel = cancel
            .await
            .expect("cancel join")
            .expect("session-id cancel");
        let interrupt = interrupt
            .await
            .expect("interrupt join")
            .expect("live-handle interrupt");
        clear_session_cancel_resolution_test_hook(&session_id);

        assert_eq!(cancel.state, ExecutionState::Cancelled);
        assert_eq!(interrupt.state, ExecutionState::Cancelled);
        assert_eq!(interrupt.final_output, cancel.final_output);
        assert_eq!(interrupt.task_id, cancel.task_id);

        assert_eq!(cancel.task_id, task_id);
        let winner_reason = cancelled_reason(&cancel.final_output).to_string();
        assert!(winner_reason == "session-id cancel" || winner_reason == "live-handle interrupt");
        assert_single_cancel_resolution(&runtime, &session_id, &task_id, &winner_reason).await;
    }

    #[tokio::test]
    async fn session_cancel_resolution_lock_registry_cleans_up_after_success_and_error_paths() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let success_session_id = SessionId("cancel-lock-cleanup-success".to_string());
        let success_task_id = TaskId::new();
        runtime.register_live_session(&success_session_id, &success_task_id);
        runtime
            .cancel_session(success_session_id.clone(), "success cleanup".to_string())
            .await
            .expect("successful cancel");
        assert_eq!(runtime.session_cancel_resolution_lock_count(), 0);

        for suffix in ["missing-a", "missing-b", "missing-c"] {
            let missing_session_id = SessionId(format!("cancel-lock-cleanup-{suffix}"));
            let error = runtime
                .cancel_session(missing_session_id, "missing cleanup".to_string())
                .await
                .expect_err("missing session should fail");
            assert!(
                error
                    .to_string()
                    .contains("cannot cancel session without snapshot")
            );
        }

        assert_eq!(runtime.session_cancel_resolution_lock_count(), 0);
    }

    #[tokio::test]
    async fn session_cancel_resolution_test_hooks_are_isolated_per_session() {
        let first_session_id = SessionId("cancel-hook-session-a".to_string());
        let second_session_id = SessionId("cancel-hook-session-b".to_string());
        let (first_observed, first_release) =
            install_session_cancel_resolution_test_hook(first_session_id.clone());
        let (second_observed, second_release) =
            install_session_cancel_resolution_test_hook(second_session_id.clone());

        let first_wait = tokio::spawn({
            let session_id = first_session_id.clone();
            async move { wait_for_session_cancel_resolution_test_hook(&session_id).await }
        });

        tokio::time::timeout(Duration::from_secs(1), first_observed.notified())
            .await
            .expect("first hook should fire");
        assert!(
            tokio::time::timeout(Duration::from_millis(50), second_observed.notified())
                .await
                .is_err(),
            "session-specific hook should not be overwritten by another session"
        );

        first_release.notify_waiters();
        first_wait.await.expect("first wait join");

        let second_wait = tokio::spawn({
            let session_id = second_session_id.clone();
            async move { wait_for_session_cancel_resolution_test_hook(&session_id).await }
        });

        second_observed.notified().await;
        second_release.notify_waiters();

        second_wait.await.expect("second wait join");
        clear_session_cancel_resolution_test_hook(&first_session_id);
        clear_session_cancel_resolution_test_hook(&second_session_id);
    }

    #[tokio::test]
    async fn cancel_session_rejects_terminal_sessions() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let completed = runtime
            .start_task(
                "shell:printf 'already done\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        let mut denied_profile = shell_auto_approved_profile();
        denied_profile.tool_allowlist = vec!["filesystem".to_string()];
        denied_profile.permission_policy.allowlist = vec!["filesystem".to_string()];
        let failed = runtime
            .start_task("shell:printf 'deny\\n'".to_string(), denied_profile)
            .await
            .expect("failed task");

        let mut timed_out_profile = shell_auto_approved_profile();
        timed_out_profile.timeout_secs = 0;
        let timed_out = runtime
            .start_task("shell:sleep 1".to_string(), timed_out_profile)
            .await
            .expect("timed out task");

        for (state, session_id) in [
            (ExecutionState::Completed, completed.session_id),
            (ExecutionState::Failed, failed.session_id),
            (ExecutionState::TimedOut, timed_out.session_id),
        ] {
            let error = runtime
                .cancel_session(session_id, "too late".to_string())
                .await
                .expect_err(&format!("{state:?} session should not be cancelled"));

            assert!(
                error.to_string().contains("cannot cancel terminal session"),
                "{state:?} cancel error should mention terminal session"
            );
        }
    }

    #[tokio::test]
    async fn runtime_rejects_permission_allowlist_tool_not_enabled_before_start() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.tool_allowlist.retain(|tool| tool != "shell");

        let error = runtime
            .start_task("shell:printf 'blocked\\n'".to_string(), profile)
            .await
            .expect_err("runtime should reject invalid profile before execution");

        assert!(error.to_string().contains(
            "permission allowlist contains tool `shell` that is not enabled in tool_allowlist"
        ));
    }

    #[tokio::test]
    async fn runtime_rejects_permission_allowlist_tool_not_enabled_before_continue() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let handle = runtime
            .start_task(
                "shell:printf 'initial\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");
        let mut profile = shell_auto_approved_profile();
        profile.tool_allowlist.retain(|tool| tool != "shell");

        let error = runtime
            .continue_session(
                handle.session_id,
                "shell:printf 'blocked\\n'".to_string(),
                profile,
            )
            .await
            .expect_err("runtime should reject invalid profile before resume");

        assert!(error.to_string().contains(
            "permission allowlist contains tool `shell` that is not enabled in tool_allowlist"
        ));
    }

    #[tokio::test]
    async fn runtime_rejects_unknown_tool_allowlist_before_start() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = AgentProfile::coding_default();
        profile.tool_allowlist.push("unknown-tool".to_string());

        let error = runtime
            .start_task("search:needle:.".to_string(), profile)
            .await
            .expect_err("runtime should reject unknown tools before execution");

        assert!(
            error
                .to_string()
                .contains("tool allowlist contains unknown tool `unknown-tool`")
        );
    }

    #[tokio::test]
    async fn runtime_rejects_unknown_tool_allowlist_before_continue() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let initial = runtime
            .start_task(
                "search:needle:.".to_string(),
                AgentProfile::coding_default(),
            )
            .await
            .expect("start task");
        let mut profile = AgentProfile::coding_default();
        profile.tool_allowlist.push("unknown-tool".to_string());

        let error = runtime
            .continue_session(initial.session_id, "what next".to_string(), profile)
            .await
            .expect_err("runtime should reject unknown tools before resume");

        assert!(
            error
                .to_string()
                .contains("tool allowlist contains unknown tool `unknown-tool`")
        );
    }

    #[test]
    fn parse_search_tool_call_preserves_missing_or_empty_path() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        for input in ["search:needle", "search:needle:"] {
            let call = runtime
                .parse_tool_call(input, AgentId::new())
                .expect("parse search call");

            assert_eq!(call.tool_name, "search");
            assert_eq!(call.arguments["pattern"], "needle");
            assert_eq!(call.arguments["path"], "");
        }
    }

    #[test]
    fn parse_filesystem_tool_call_preserves_empty_path() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        for input in ["fs:read:", "fs:list:"] {
            let call = runtime
                .parse_tool_call(input, AgentId::new())
                .expect("parse filesystem call");

            assert_eq!(call.tool_name, "filesystem");
            assert_eq!(call.arguments["path"], "");
        }
    }

    #[test]
    fn parse_shell_tool_call_preserves_empty_command() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let call = runtime
            .parse_tool_call("shell:", AgentId::new())
            .expect("parse shell call");

        assert_eq!(call.tool_name, "shell");
        assert_eq!(call.arguments["command"], "");
    }

    #[tokio::test]
    async fn budget_exhaustion_is_reported() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.budget.max_tool_calls = 0;

        let handle = runtime
            .start_task("shell:printf 'deny\\n'".to_string(), profile)
            .await
            .expect("start task");

        assert_eq!(handle.state, ExecutionState::Failed);
        assert!(handle.final_output.contains("budget exhausted"));
        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::BudgetExhausted {
                recovery_class: Some(RecoveryClass::BudgetExhausted),
                ..
            }
        )));
    }

    #[tokio::test]
    async fn spawn_depth_limit_is_enforced() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.budget.max_spawn_depth = 0;

        let handle = runtime
            .start_task("shell:printf 'depth\\n'".to_string(), profile)
            .await
            .expect("start task");

        assert_eq!(handle.state, ExecutionState::Failed);
        assert!(handle.final_output.contains("spawn denied"));
    }

    #[tokio::test]
    async fn worker_spawn_policy_can_disable_child_agents() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.sub_agent_policy.worker_spawn_strategy = WorkerSpawnStrategy::Never;

        let handle = runtime
            .start_task("shell:printf 'blocked\\n'".to_string(), profile)
            .await
            .expect("start task");

        assert_eq!(handle.state, ExecutionState::Failed);
        assert!(handle.final_output.contains("worker spawning disabled"));
    }

    #[tokio::test]
    async fn critic_can_review_failed_execution() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let handle = runtime
            .start_task("shell:false".to_string(), shell_auto_approved_profile())
            .await
            .expect("start task");

        assert!(
            handle
                .final_output
                .contains("critic review placeholder for coding-default")
        );
    }

    #[tokio::test]
    async fn critic_review_can_trigger_replanning_follow_up() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            runtime_for(&dir).with_planner_router(Arc::new(ReplanningTestRouter::default()));

        let handle = runtime
            .start_task("shell:exit 1".to_string(), shell_auto_approved_profile())
            .await
            .expect("start task");

        assert_eq!(handle.final_output.trim(), "critic recovery");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, reason, .. }
                if instruction == "shell:printf 'critic recovery\\n'"
                    && reason.contains("replan after critic review")
        )));
    }

    #[tokio::test]
    async fn timeout_is_reported() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.timeout_secs = 0;

        let handle = runtime
            .start_task("shell:sleep 1".to_string(), profile)
            .await
            .expect("start task");

        assert_eq!(handle.state, ExecutionState::TimedOut);
        assert!(handle.final_output.starts_with("task timed out"));
    }

    #[tokio::test]
    async fn timed_out_shell_process_does_not_keep_running() {
        let dir = tempdir().expect("tempdir");
        let marker = dir.path().join("timeout-marker");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.timeout_secs = 1;

        let handle = runtime
            .start_task(
                "shell:printf started > timeout-marker; sleep 2; printf finished >> timeout-marker"
                    .to_string(),
                profile,
            )
            .await
            .expect("start task");

        assert_eq!(handle.state, ExecutionState::TimedOut);
        tokio::time::sleep(Duration::from_millis(2500)).await;
        let marker_content = tokio::fs::read_to_string(&marker).await.unwrap_or_default();
        assert!(
            !marker_content.contains("finished"),
            "timed-out runtime shell command should not continue after the task future is dropped"
        );
    }

    #[tokio::test]
    async fn search_turn_can_schedule_follow_up_read() {
        let dir = tempdir().expect("tempdir");
        let content_dir = dir.path().join("content");
        tokio::fs::create_dir_all(&content_dir)
            .await
            .expect("create content dir");
        let file = content_dir.join("sample.txt");
        tokio::fs::write(&file, "needle value")
            .await
            .expect("write");
        let runtime = runtime_for(&dir);

        let handle = runtime
            .start_task(
                "search:needle:content".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        assert_eq!(handle.state, ExecutionState::Completed);
        assert_eq!(handle.final_output.trim(), "needle value");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { next_actor, .. } if *next_actor == AgentRole::Worker
        )));
        let snapshot = resumed.latest_snapshot.expect("snapshot");
        assert_eq!(
            snapshot.last_compaction_seq,
            resumed.latest_compaction.as_ref().map(|c| c.seq)
        );
        assert!(snapshot.turns_completed >= 4);
        assert!(resumed.active_events.len() < resumed.events.len());
        assert_eq!(
            resumed.active_events.len() as u64,
            resumed.events.len() as u64 + 1
                - resumed
                    .latest_compaction
                    .as_ref()
                    .expect("compaction")
                    .active_events_from_seq
        );
        let latest_compaction = resumed.latest_compaction.as_ref().expect("compaction");
        assert!(latest_compaction.summary.contains("compacted"));

        let context = runtime
            .resume_context(&handle.session_id)
            .await
            .expect("resume context");
        assert_eq!(
            context.active_window_start_seq,
            latest_compaction.active_events_from_seq
        );
        assert_eq!(context.active_events.len(), resumed.active_events.len());
        assert_eq!(context.turns_completed, snapshot.turns_completed);
        assert!(
            context
                .summary
                .as_deref()
                .expect("summary")
                .contains("pre-compaction events active")
        );
    }

    #[tokio::test]
    async fn runtime_turn_checkpoint_prevents_duplicate_finalize_checkpoint() {
        let dir = tempdir().expect("tempdir");
        let content_dir = dir.path().join("content");
        tokio::fs::create_dir_all(&content_dir)
            .await
            .expect("create content dir");
        let file = content_dir.join("sample.txt");
        tokio::fs::write(&file, "needle value")
            .await
            .expect("write");
        let runtime = runtime_for(&dir);

        let handle = runtime
            .start_task(
                "search:needle:content".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");

        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CompactionRequested { reason, .. }
                if reason == "runtime turn compaction checkpoint"
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CompactionRequested { reason, .. }
                if reason == "finalize session compaction checkpoint"
        )));
        assert_eq!(
            resumed
                .latest_snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.last_compaction_seq),
            resumed
                .latest_compaction
                .as_ref()
                .map(|compaction| compaction.seq)
        );
    }

    #[tokio::test]
    async fn continue_session_reuses_context_and_turn_counter() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let first = runtime
            .start_task(
                "shell:printf 'first run\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start first task");
        let second = runtime
            .continue_session(
                first.session_id.clone(),
                "shell:printf 'second run\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("continue task");

        assert_eq!(second.session_id, first.session_id);
        assert_eq!(second.final_output.trim(), "second run");

        let resumed = runtime
            .resume_session(&first.session_id)
            .await
            .expect("resume");
        assert!(
            resumed
                .events
                .iter()
                .any(|event| matches!(event, ExecutionEvent::SessionResumed { .. }))
        );
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ContextWindowRestored {
                summary_present,
                turns_completed,
                ..
            } if !summary_present && *turns_completed == 2
        )));
        let snapshot = resumed.latest_snapshot.expect("snapshot");
        assert!(snapshot.turns_completed >= 4);
    }

    #[tokio::test]
    async fn resume_session_is_read_only_while_continue_reenters_runtime_loop() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let first = runtime
            .start_task(
                "shell:printf 'first run\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start first task");

        let resumed_once = runtime
            .resume_session(&first.session_id)
            .await
            .expect("first resume");
        let initial_event_count = resumed_once.events.len();

        let resumed_twice = runtime
            .resume_session(&first.session_id)
            .await
            .expect("second resume");
        assert_eq!(resumed_twice.events.len(), initial_event_count);

        let second = runtime
            .continue_session(
                first.session_id.clone(),
                "shell:printf 'continued\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("continue task");

        assert_eq!(second.final_output.trim(), "continued");

        let resumed_after_continue = runtime
            .resume_session(&first.session_id)
            .await
            .expect("resume after continue");
        assert!(resumed_after_continue.events.len() > initial_event_count);
        assert!(
            resumed_after_continue
                .events
                .iter()
                .any(|event| matches!(event, ExecutionEvent::SessionResumed { .. }))
        );
        assert!(
            resumed_after_continue
                .events
                .iter()
                .any(|event| matches!(event, ExecutionEvent::ContextWindowRestored { .. }))
        );
    }

    #[tokio::test]
    async fn continue_session_after_timeout_reenters_runtime_loop_without_reviving_timed_out_turn()
    {
        let dir = tempdir().expect("tempdir");
        let marker = dir.path().join("timeout-continue-marker");
        let runtime = runtime_for(&dir);
        let mut timeout_profile = shell_auto_approved_profile();
        timeout_profile.timeout_secs = 1;

        let first = runtime
            .start_task(
                "shell:printf started > timeout-continue-marker; sleep 2; printf old_finished >> timeout-continue-marker"
                    .to_string(),
                timeout_profile,
            )
            .await
            .expect("start timed out task");
        assert_eq!(first.state, ExecutionState::TimedOut);

        let continued = runtime
            .continue_session(
                first.session_id.clone(),
                "shell:printf 'fresh turn\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("continue after timeout");
        assert_eq!(continued.session_id, first.session_id);
        assert_eq!(continued.state, ExecutionState::Completed);
        assert_eq!(continued.final_output.trim(), "fresh turn");

        tokio::time::sleep(Duration::from_millis(2500)).await;
        let marker_content = tokio::fs::read_to_string(&marker).await.unwrap_or_default();
        assert!(
            !marker_content.contains("old_finished"),
            "continue after timeout must not revive the old timed-out shell command"
        );

        let resumed = runtime
            .resume_session(&first.session_id)
            .await
            .expect("resume after continue");
        assert!(
            resumed
                .events
                .iter()
                .any(|event| matches!(event, ExecutionEvent::SessionTimedOut))
        );
        assert!(
            resumed
                .events
                .iter()
                .any(|event| matches!(event, ExecutionEvent::SessionResumed { .. }))
        );
        let snapshot = resumed.latest_snapshot.expect("snapshot");
        assert_eq!(snapshot.state, ExecutionState::Completed);
        assert!(snapshot.turns_completed >= 4);
    }

    #[tokio::test]
    async fn continue_session_can_resume_unfinished_queue_directly() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_compaction_hook(Arc::new(HistoryWindowCompactionHook::new(1, 1)))
        .with_planner_router(Arc::new(ResumeQueueGuardRouter));

        let mut initial_profile = shell_auto_approved_profile();
        initial_profile.budget.max_steps = 2;
        let first = runtime
            .start_task("run a guarded queue".to_string(), initial_profile)
            .await
            .expect("start first task");
        assert!(first.final_output.contains("step budget exhausted"));

        let second = runtime
            .continue_session(
                first.session_id.clone(),
                "continue".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("continue task");

        assert_eq!(second.final_output.trim(), "second queue step");

        let resumed = runtime
            .resume_session(&first.session_id)
            .await
            .expect("resume");
        let initial_trace_id = resumed.events.iter().find_map(|event| match event {
            ExecutionEvent::TaskQueueRecorded { trace_id, .. } => trace_id.clone(),
            _ => None,
        });
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TaskQueueRecorded { queue_update_action, trace_id, .. }
                if *queue_update_action == QueueUpdateAction::Resume
                    && initial_trace_id.is_some()
                    && *trace_id == initial_trace_id
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { trace_id, instruction, reason, preplanned, .. }
                if instruction == "shell:printf 'second queue step\\n'"
                    && initial_trace_id.is_some()
                    && *trace_id == initial_trace_id
                    && !preplanned
                    && reason.contains("resume unfinished queue directly from session memory")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorObservationRecorded { preplanned, .. } if !preplanned
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, .. }
                if instruction == "shell:printf 'wrong resumed planner route\\n'"
        )));
    }

    #[tokio::test]
    async fn resumed_new_request_still_uses_planner_instead_of_restoring_queue() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_compaction_hook(Arc::new(HistoryWindowCompactionHook::new(1, 1)))
        .with_planner_router(Arc::new(ResumeQueueGuardRouter));

        let mut initial_profile = shell_auto_approved_profile();
        initial_profile.budget.max_steps = 2;
        let first = runtime
            .start_task("run a guarded queue".to_string(), initial_profile)
            .await
            .expect("start first task");
        assert!(first.final_output.contains("step budget exhausted"));

        let second = runtime
            .continue_session(
                first.session_id.clone(),
                "summarize the queue contents".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("continue task");

        let resumed = runtime
            .resume_session(&first.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, reason, .. }
                if instruction == "shell:printf 'wrong resumed planner route\\n'"
                    && reason.contains("route resumed request via planner")
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { reason, .. }
                if reason.contains("resume unfinished queue directly from session memory")
        )));
        assert!(!second.final_output.trim().is_empty());
    }

    #[tokio::test]
    async fn continue_session_marks_resumed_preplanned_queue_as_preplanned() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir).with_planner_router(Arc::new(ModelBackedPlannerRouter));
        let mut initial_profile = shell_auto_approved_profile();
        initial_profile.permission_policy.allowlist = vec!["filesystem".to_string()];
        initial_profile.permission_policy.auto_allow = true;
        initial_profile.control_plane_policy.max_planner_rounds = 1;
        initial_profile.budget.max_steps = 4;

        let first = runtime
            .start_task(
                "shell:printf 'deny recovery\\n'".to_string(),
                initial_profile,
            )
            .await
            .expect("start first task");
        assert!(first.final_output.contains("step budget exhausted"));

        let second = runtime
            .continue_session(
                first.session_id.clone(),
                "continue".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("continue task");

        assert!(!second.final_output.trim().is_empty());

        let resumed = runtime
            .resume_session(&first.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TaskQueueRecorded { queue_update_action, .. }
                if *queue_update_action == QueueUpdateAction::Resume
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorObservationRecorded {
                preplanned,
                non_consuming_resumed,
                ..
            } if *preplanned && *non_consuming_resumed
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::PlannerDecisionRecorded {
                preplanned,
                request,
                non_consuming_resumed,
                ..
            }
                if *preplanned
                    && request == "continue"
                    && *non_consuming_resumed
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned {
                instruction,
                reason,
                preplanned,
                non_consuming_resumed,
                ..
            }
                if *preplanned
                    && *non_consuming_resumed
                    && instruction.contains("finish the control-path recovery for request `shell:printf 'deny recovery\\n'`")
                    && reason.contains("resume unfinished queue directly from session memory")
        )));
    }

    #[tokio::test]
    async fn low_budget_preplanned_wrap_up_request_resumes_queue_directly() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir).with_planner_router(Arc::new(ModelBackedPlannerRouter));
        let mut initial_profile = shell_auto_approved_profile();
        initial_profile.permission_policy.allowlist = vec!["filesystem".to_string()];
        initial_profile.permission_policy.auto_allow = true;
        initial_profile.control_plane_policy.max_planner_rounds = 1;
        initial_profile.budget.max_steps = 4;

        let first = runtime
            .start_task(
                "shell:printf 'deny recovery\\n'".to_string(),
                initial_profile,
            )
            .await
            .expect("start first task");
        assert!(first.final_output.contains("step budget exhausted"));

        let mut continue_profile = shell_auto_approved_profile();
        continue_profile.control_plane_policy.max_planner_rounds = 1;
        let second = runtime
            .continue_session(
                first.session_id.clone(),
                "finish it".to_string(),
                continue_profile,
            )
            .await
            .expect("continue task");

        assert!(!second.final_output.trim().is_empty());

        let resumed = runtime
            .resume_session(&first.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TaskQueueRecorded { queue_update_action, .. }
                if *queue_update_action == QueueUpdateAction::Resume
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::PlannerDecisionRecorded {
                preplanned,
                request,
                consumed_planner_round,
                non_consuming_resumed,
                ..
            }
                if *preplanned
                    && request == "finish it"
                    && !consumed_planner_round
                    && *non_consuming_resumed
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned {
                reason,
                preplanned,
                non_consuming_resumed,
                ..
            }
                if *preplanned
                    && *non_consuming_resumed
                    && reason.contains("low_budget_preplanned_wrap_up=true")
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, reason, .. }
                if instruction == "shell:printf 'wrong resumed planner route\\n'"
                    && reason.contains("route resumed request via planner")
        )));
    }

    #[tokio::test]
    async fn non_preplanned_wrap_up_request_still_uses_planner_route() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_compaction_hook(Arc::new(HistoryWindowCompactionHook::new(1, 1)))
        .with_planner_router(Arc::new(ResumeQueueGuardRouter));

        let mut initial_profile = shell_auto_approved_profile();
        initial_profile.budget.max_steps = 2;
        initial_profile.control_plane_policy.max_planner_rounds = 1;
        let first = runtime
            .start_task("run a guarded queue".to_string(), initial_profile)
            .await
            .expect("start first task");
        assert!(first.final_output.contains("step budget exhausted"));

        let second = runtime
            .continue_session(
                first.session_id.clone(),
                "finish it".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("continue task");

        let resumed = runtime
            .resume_session(&first.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, reason, .. }
                if instruction == "shell:printf 'wrong resumed planner route\\n'"
                    && reason.contains("route resumed request via planner")
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { reason, .. }
                if reason.contains("low_budget_preplanned_wrap_up=true")
        )));
        assert!(!second.final_output.trim().is_empty());
    }

    #[tokio::test]
    async fn repeated_stop_wrap_up_request_uses_planner_instead_of_direct_resume() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_planner_router(Arc::new(ModelBackedPlannerRouter));

        let profile = shell_auto_approved_profile();
        let turn = CoordinatorTurn {
            prompt: "finish it".to_string(),
            observation: CoordinatorObservation::ResumedInput {
                memory_present: true,
                memory_packet: Some(SessionMemoryPacket {
                    session_goal: Some("resume guarded queue".to_string()),
                    completed_steps: vec![],
                    open_steps: vec!["shell:printf 'step two\\n'".to_string()],
                    important_outputs: vec![],
                    tool_findings: vec![],
                    critic_findings: vec![],
                    pending_questions: vec![],
                    last_user_intent: Some("run a guarded queue".to_string()),
                    active_queue: Some(TaskQueue {
                        steps: vec![TaskStep {
                            id: TaskStepId::new(),
                            kind: TaskStepKind::Tool,
                            instruction: "shell:printf 'step two\\n'".to_string(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        }],
                    }),
                    active_queue_goal: Some("resume guarded queue".to_string()),
                    active_queue_done_condition: Some("queue exhausted".to_string()),
                    last_queue_update_action: Some(QueueUpdateAction::Append),
                    active_queue_resume_provenance: Some(
                        ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    ),
                    active_queue_resume_confirmation_source: Some(
                        ResumeConfirmationSource::LowBudget,
                    ),
                    active_queue_trace_id: None,
                    active_queue_preplanned: Some(true),
                    status_answer_count: 2,
                    resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                        provenance: ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                        count: 2,
                    }],
                    resume_confirmation_source_history: vec![
                        ResumeConfirmationSourceHistoryEntry {
                            source: ResumeConfirmationSource::LowBudget,
                            count: 2,
                        },
                    ],
                    plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                        count: 2,
                    }],
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::LowBudget,
                        control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    }),
                    dominant_resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    resumed_append_state: ResumedAppendState::Multiple,
                    delegation_history: vec![],
                }),
                active_event_count: 4,
                prior_turns_completed: 2,
                status_answer_count: 2,
                resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                    provenance: ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    count: 2,
                }],
                resume_confirmation_source_history: vec![ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::LowBudget,
                    count: 2,
                }],
                plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    count: 2,
                }],
                dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                    source: ResumeConfirmationSource::LowBudget,
                    control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                }),
                dominant_resume_stop_reason: Some(
                    ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                ),
                resumed_append_state: ResumedAppendState::Multiple,
                planner_prompt: "resume context".to_string(),
            },
        };
        let mut planner_rounds_used = 0;
        let decision = runtime
            .plan_next_turn(&turn, &profile, 0, 1, 0, &mut planner_rounds_used, 0)
            .await
            .expect("decision");

        assert!(decision.consumed_planner_round);
        assert!(!decision.non_consuming_resumed);
        assert!(decision.planner_artifact.is_some());
        assert_ne!(
            decision.queue_update_action,
            Some(QueueUpdateAction::Resume)
        );
    }

    #[tokio::test]
    async fn history_based_stop_wrap_up_request_uses_planner_and_clean_stop_artifact() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_planner_router(Arc::new(ModelBackedPlannerRouter));

        let profile = shell_auto_approved_profile();
        let turn = CoordinatorTurn {
            prompt: "finish it".to_string(),
            observation: CoordinatorObservation::ResumedInput {
                memory_present: true,
                memory_packet: Some(SessionMemoryPacket {
                    session_goal: Some("resume guarded queue".to_string()),
                    completed_steps: vec![],
                    open_steps: vec!["shell:printf 'step two\\n'".to_string()],
                    important_outputs: vec![],
                    tool_findings: vec![],
                    critic_findings: vec![],
                    pending_questions: vec![],
                    last_user_intent: Some("run a guarded queue".to_string()),
                    active_queue: Some(TaskQueue {
                        steps: vec![TaskStep {
                            id: TaskStepId::new(),
                            kind: TaskStepKind::Tool,
                            instruction: "shell:printf 'step two\\n'".to_string(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        }],
                    }),
                    active_queue_goal: Some("resume guarded queue".to_string()),
                    active_queue_done_condition: Some("queue exhausted".to_string()),
                    last_queue_update_action: Some(QueueUpdateAction::Resume),
                    active_queue_resume_provenance: Some(
                        ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                    ),
                    active_queue_resume_confirmation_source: Some(
                        ResumeConfirmationSource::HistoryBased,
                    ),
                    active_queue_trace_id: None,
                    active_queue_preplanned: Some(true),
                    status_answer_count: 2,
                    resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                        provenance: ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                        count: 2,
                    }],
                    resume_confirmation_source_history: vec![
                        ResumeConfirmationSourceHistoryEntry {
                            source: ResumeConfirmationSource::HistoryBased,
                            count: 2,
                        },
                    ],
                    plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                        count: 2,
                    }],
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::HistoryBased,
                        control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    }),
                    dominant_resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                    resumed_append_state: ResumedAppendState::Single,
                    delegation_history: vec![],
                }),
                active_event_count: 4,
                prior_turns_completed: 2,
                status_answer_count: 2,
                resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                    provenance: ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                    count: 2,
                }],
                resume_confirmation_source_history: vec![ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::HistoryBased,
                    count: 2,
                }],
                plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    count: 2,
                }],
                dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                    source: ResumeConfirmationSource::HistoryBased,
                    control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                }),
                dominant_resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                resumed_append_state: ResumedAppendState::Single,
                planner_prompt: "resume context".to_string(),
            },
        };
        let mut planner_rounds_used = 0;
        let decision = runtime
            .plan_next_turn(&turn, &profile, 0, 1, 0, &mut planner_rounds_used, 0)
            .await
            .expect("decision");

        assert!(decision.consumed_planner_round);
        assert!(!decision.non_consuming_resumed);
        let artifact = decision.planner_artifact.expect("planner artifact");
        assert_eq!(artifact.queue_update_action, Some(QueueUpdateAction::Stop));
        assert!(
            artifact.queue.steps[1]
                .instruction
                .contains("stop cleanly after history-based confirmation")
        );
    }

    #[tokio::test]
    async fn resumed_status_check_skips_planner_route_and_uses_context_summary() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_compaction_hook(Arc::new(HistoryWindowCompactionHook::new(1, 1)))
        .with_planner_router(Arc::new(ResumeQueueGuardRouter));

        let mut initial_profile = shell_auto_approved_profile();
        initial_profile.budget.max_steps = 2;
        let first = runtime
            .start_task("run a guarded queue".to_string(), initial_profile)
            .await
            .expect("start first task");
        assert!(first.final_output.contains("step budget exhausted"));

        let second = runtime
            .continue_session(
                first.session_id.clone(),
                "what should we do next".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("continue task");

        assert!(
            second
                .final_output
                .contains("status-check answer from session memory")
        );
        assert!(second.final_output.contains("remaining_queue_steps:"));
        assert!(second.final_output.contains("next_step:"));

        let resumed = runtime
            .resume_session(&first.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::StatusAnswerRecorded { source, content, .. }
                if *source == StatusAnswerSource::Memory
                    && content.contains("status-check answer from session memory")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorObservationRecorded {
                non_consuming_resumed,
                ..
            } if *non_consuming_resumed
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned {
                instruction,
                non_consuming_resumed,
                ..
            } if *non_consuming_resumed && instruction == "what should we do next"
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, reason, .. }
                if instruction == "shell:printf 'wrong resumed planner route\\n'"
                    && reason.contains("route resumed request via planner")
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { reason, .. }
                if reason.contains("resume unfinished queue directly from session memory")
        )));
    }

    #[tokio::test]
    async fn what_next_status_check_does_not_resume_unfinished_queue_directly() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_compaction_hook(Arc::new(HistoryWindowCompactionHook::new(1, 1)))
        .with_planner_router(Arc::new(ResumeQueueGuardRouter));

        let mut initial_profile = shell_auto_approved_profile();
        initial_profile.budget.max_steps = 2;
        let first = runtime
            .start_task("run a guarded queue".to_string(), initial_profile)
            .await
            .expect("start first task");
        assert!(first.final_output.contains("step budget exhausted"));

        let second = runtime
            .continue_session(
                first.session_id.clone(),
                "what next".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("continue task");

        assert!(
            second
                .final_output
                .contains("status-check answer from session memory")
        );
        assert!(second.final_output.contains("next_step:"));

        let resumed = runtime
            .resume_session(&first.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::StatusAnswerRecorded { source, content, .. }
                if *source == StatusAnswerSource::Memory
                    && content.contains("status-check answer from session memory")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorObservationRecorded {
                non_consuming_resumed,
                ..
            } if *non_consuming_resumed
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned {
                instruction,
                non_consuming_resumed,
                ..
            } if *non_consuming_resumed && instruction == "what next"
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TaskQueueRecorded { queue_update_action, .. }
                if *queue_update_action == QueueUpdateAction::Resume
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { reason, .. }
                if reason.contains("resume unfinished queue directly from session memory")
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, reason, .. }
                if instruction == "shell:printf 'wrong resumed planner route\\n'"
                    && reason.contains("route resumed request via planner")
        )));
    }

    #[tokio::test]
    async fn low_budget_status_follow_up_confirmation_resumes_queue_directly() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_compaction_hook(Arc::new(HistoryWindowCompactionHook::new(1, 1)))
        .with_planner_router(Arc::new(ResumeQueueGuardRouter));

        let mut initial_profile = shell_auto_approved_profile();
        initial_profile.budget.max_steps = 2;
        initial_profile.control_plane_policy.max_planner_rounds = 1;
        let first = runtime
            .start_task("run a guarded queue".to_string(), initial_profile)
            .await
            .expect("start first task");
        assert!(first.final_output.contains("step budget exhausted"));

        let status = runtime
            .continue_session(
                first.session_id.clone(),
                "what next".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("status check");
        assert!(
            status
                .final_output
                .contains("status-check answer from session memory")
        );

        let mut continue_profile = shell_auto_approved_profile();
        continue_profile.control_plane_policy.max_planner_rounds = 1;
        let second = runtime
            .continue_session(
                first.session_id.clone(),
                "go ahead".to_string(),
                continue_profile,
            )
            .await
            .expect("resume from status follow-up");
        assert!(!second.final_output.trim().is_empty());

        let resumed = runtime
            .resume_session(&first.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TaskQueueRecorded { queue_update_action, .. }
                if *queue_update_action == QueueUpdateAction::Resume
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::PlannerDecisionRecorded {
                request,
                consumed_planner_round,
                non_consuming_resumed,
                ..
            } if request == "go ahead" && !consumed_planner_round && *non_consuming_resumed
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { reason, .. }
                if reason.contains("low_budget_status_resume_confirmation=true")
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, reason, .. }
                if instruction == "shell:printf 'wrong resumed planner route\\n'"
                    && reason.contains("route resumed request via planner")
        )));

        let context = runtime
            .resume_context(&first.session_id)
            .await
            .expect("resume context");
        let packet = context.memory_packet.clone().expect("memory packet");
        assert_eq!(
            packet.active_queue_resume_provenance,
            Some(ResumeProvenance::LowBudgetStatusFollowUpConfirmation)
        );
        assert!(packet.resume_provenance_history.iter().any(|entry| {
            entry.provenance == ResumeProvenance::LowBudgetStatusFollowUpConfirmation
                && entry.count == 1
        }));
        let planner_prompt = context.planner_prompt_for("continue");
        assert!(planner_prompt.contains("provenance=Some(LowBudgetStatusFollowUpConfirmation)"));
    }

    #[test]
    fn weak_status_confirmation_requires_resume_provenance_history() {
        assert!(
            AgentRuntime::request_prefers_status_answer_resume_confirmation(
                "ok",
                1,
                &[ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::LowBudget,
                    count: 1,
                }],
                &[],
                None,
                &ResumedAppendState::None,
            )
        );
        assert!(
            !AgentRuntime::request_prefers_status_answer_resume_confirmation(
                "ok",
                1,
                &[],
                &[],
                None,
                &ResumedAppendState::None,
            )
        );
        assert!(
            AgentRuntime::request_prefers_status_answer_resume_confirmation(
                "ok",
                1,
                &[ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::HistoryBased,
                    count: 1,
                }],
                &[],
                None,
                &ResumedAppendState::None,
            )
        );
        assert!(
            !AgentRuntime::request_prefers_status_answer_resume_confirmation(
                "ok",
                1,
                &[ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::HistoryBased,
                    count: 1,
                }],
                &[],
                Some(&ResumeStopReason::HistoryBasedConfirmation),
                &ResumedAppendState::None,
            )
        );
        assert!(
            AgentRuntime::request_prefers_status_answer_resume_confirmation(
                "ok",
                1,
                &[],
                &[PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    count: 1,
                }],
                None,
                &ResumedAppendState::None,
            )
        );
        assert!(
            !AgentRuntime::request_prefers_status_answer_resume_confirmation(
                "ok",
                1,
                &[ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::LowBudget,
                    count: 2,
                }],
                &[PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    count: 2,
                }],
                None,
                &ResumedAppendState::Multiple,
            )
        );
    }

    #[test]
    fn weak_status_resume_shortcut_policy_requires_planner_for_stop_aware_chains() {
        assert_eq!(
            AgentRuntime::weak_status_resume_shortcut_policy(
                Some(&ResumeStopReason::HistoryBasedConfirmation),
                &ResumedAppendState::None,
            ),
            WeakStatusResumeShortcutPolicy::PlannerFallback
        );
        assert_eq!(
            AgentRuntime::weak_status_resume_shortcut_policy(
                Some(&ResumeStopReason::RepeatedContinuationPreservingConfirmation),
                &ResumedAppendState::Single,
            ),
            WeakStatusResumeShortcutPolicy::PlannerFallback
        );
        assert_eq!(
            AgentRuntime::weak_status_resume_shortcut_policy(None, &ResumedAppendState::Multiple,),
            WeakStatusResumeShortcutPolicy::PlannerFallback
        );
        assert_eq!(
            AgentRuntime::weak_status_resume_shortcut_policy(None, &ResumedAppendState::Single,),
            WeakStatusResumeShortcutPolicy::DirectResume
        );
    }

    #[test]
    fn strong_status_confirmation_blocks_repeated_stop_dominance_but_keeps_history_based_direct_resume()
     {
        assert!(
            !AgentRuntime::request_prefers_status_answer_resume_confirmation(
                "go ahead",
                1,
                &[ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::LowBudget,
                    count: 1,
                }],
                &[PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    count: 1,
                }],
                Some(&ResumeStopReason::RepeatedContinuationPreservingConfirmation),
                &ResumedAppendState::Single,
            )
        );
        assert!(
            !AgentRuntime::request_prefers_status_answer_resume_confirmation(
                "go ahead",
                1,
                &[ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::LowBudget,
                    count: 2,
                }],
                &[PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    count: 2,
                }],
                None,
                &ResumedAppendState::Multiple,
            )
        );
        assert!(
            AgentRuntime::request_prefers_status_answer_resume_confirmation(
                "go ahead",
                1,
                &[ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::HistoryBased,
                    count: 2,
                }],
                &[PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    count: 2,
                }],
                Some(&ResumeStopReason::HistoryBasedConfirmation),
                &ResumedAppendState::Multiple,
            )
        );
    }

    #[tokio::test]
    async fn history_based_status_confirmation_can_resume_without_low_budget() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_planner_router(Arc::new(ResumeQueueGuardRouter));

        let profile = shell_auto_approved_profile();
        let turn = CoordinatorTurn {
            prompt: "ok".to_string(),
            observation: CoordinatorObservation::ResumedInput {
                memory_present: true,
                memory_packet: Some(SessionMemoryPacket {
                    session_goal: Some("resume guarded queue".to_string()),
                    completed_steps: vec!["step one".to_string()],
                    open_steps: vec!["shell:printf 'step two\\n'".to_string()],
                    important_outputs: vec![],
                    tool_findings: vec![],
                    critic_findings: vec![],
                    pending_questions: vec![],
                    last_user_intent: Some("run a guarded queue".to_string()),
                    active_queue: Some(TaskQueue {
                        steps: vec![TaskStep {
                            id: TaskStepId::new(),
                            kind: TaskStepKind::Tool,
                            instruction: "shell:printf 'step two\\n'".to_string(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        }],
                    }),
                    active_queue_goal: Some("resume guarded queue".to_string()),
                    active_queue_done_condition: Some("queue exhausted".to_string()),
                    last_queue_update_action: Some(QueueUpdateAction::Resume),
                    active_queue_resume_provenance: Some(
                        ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                    ),
                    active_queue_resume_confirmation_source: Some(
                        ResumeConfirmationSource::HistoryBased,
                    ),
                    active_queue_trace_id: None,
                    active_queue_preplanned: Some(false),
                    status_answer_count: 1,
                    resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                        provenance: ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                        count: 1,
                    }],
                    resume_confirmation_source_history: vec![
                        ResumeConfirmationSourceHistoryEntry {
                            source: ResumeConfirmationSource::HistoryBased,
                            count: 1,
                        },
                    ],
                    plan_control_kind_history: vec![],
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::HistoryBased,
                        control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    }),
                    dominant_resume_stop_reason: None,
                    resumed_append_state: ResumedAppendState::None,
                    delegation_history: vec![],
                }),
                active_event_count: 4,
                prior_turns_completed: 2,
                status_answer_count: 1,
                resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                    provenance: ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                    count: 1,
                }],
                resume_confirmation_source_history: vec![ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::HistoryBased,
                    count: 1,
                }],
                plan_control_kind_history: vec![],
                dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                    source: ResumeConfirmationSource::HistoryBased,
                    control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                }),
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
                planner_prompt: "resume context".to_string(),
            },
        };
        let mut planner_rounds_used = 0;
        let decision = runtime
            .plan_next_turn(&turn, &profile, 0, 2, 0, &mut planner_rounds_used, 0)
            .await
            .expect("decision");

        assert!(!decision.consumed_planner_round);
        assert!(decision.non_consuming_resumed);
        assert_eq!(
            decision.queue_update_action,
            Some(QueueUpdateAction::Resume)
        );
        assert_eq!(
            decision.resume_provenance,
            Some(ResumeProvenance::HistoryBasedStatusFollowUpConfirmation)
        );
        assert!(
            decision
                .reason
                .contains("history_based_status_resume_confirmation=true")
        );
        assert!(
            !decision
                .reason
                .contains("low_budget_status_resume_confirmation=true")
        );
    }

    #[tokio::test]
    async fn repeated_resumed_append_weak_confirmation_uses_planner_instead_of_direct_resume() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_planner_router(Arc::new(ResumeQueueGuardRouter));

        let profile = shell_auto_approved_profile();
        let turn = CoordinatorTurn {
            prompt: "ok".to_string(),
            observation: CoordinatorObservation::ResumedInput {
                memory_present: true,
                memory_packet: Some(SessionMemoryPacket {
                    session_goal: Some("resume guarded queue".to_string()),
                    completed_steps: vec![],
                    open_steps: vec!["shell:printf 'step two\\n'".to_string()],
                    important_outputs: vec![],
                    tool_findings: vec![],
                    critic_findings: vec![],
                    pending_questions: vec![],
                    last_user_intent: Some("run a guarded queue".to_string()),
                    active_queue: Some(TaskQueue {
                        steps: vec![TaskStep {
                            id: TaskStepId::new(),
                            kind: TaskStepKind::Tool,
                            instruction: "shell:printf 'step two\\n'".to_string(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        }],
                    }),
                    active_queue_goal: Some("resume guarded queue".to_string()),
                    active_queue_done_condition: Some("queue exhausted".to_string()),
                    last_queue_update_action: Some(QueueUpdateAction::Append),
                    active_queue_resume_provenance: Some(
                        ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    ),
                    active_queue_resume_confirmation_source: Some(
                        ResumeConfirmationSource::LowBudget,
                    ),
                    active_queue_trace_id: None,
                    active_queue_preplanned: Some(false),
                    status_answer_count: 2,
                    resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                        provenance: ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                        count: 2,
                    }],
                    resume_confirmation_source_history: vec![
                        ResumeConfirmationSourceHistoryEntry {
                            source: ResumeConfirmationSource::LowBudget,
                            count: 2,
                        },
                    ],
                    plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                        count: 2,
                    }],
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::LowBudget,
                        control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    }),
                    dominant_resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    resumed_append_state: ResumedAppendState::Single,
                    delegation_history: vec![],
                }),
                active_event_count: 4,
                prior_turns_completed: 2,
                status_answer_count: 2,
                resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                    provenance: ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    count: 2,
                }],
                resume_confirmation_source_history: vec![ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::LowBudget,
                    count: 2,
                }],
                plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    count: 2,
                }],
                dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                    source: ResumeConfirmationSource::LowBudget,
                    control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                }),
                dominant_resume_stop_reason: Some(
                    ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                ),
                resumed_append_state: ResumedAppendState::Single,
                planner_prompt: "resume context".to_string(),
            },
        };
        let mut planner_rounds_used = 0;
        let decision = runtime
            .plan_next_turn(&turn, &profile, 0, 2, 0, &mut planner_rounds_used, 0)
            .await
            .expect("decision");

        assert!(decision.consumed_planner_round);
        assert!(!decision.non_consuming_resumed);
        assert_eq!(
            decision.queue_update_action,
            Some(QueueUpdateAction::Replace)
        );
        assert!(
            decision.planner_artifact.as_ref().is_some_and(|artifact| {
                artifact.decision.reason == "guard resumed planner route"
            })
        );
    }

    #[tokio::test]
    async fn repeated_resumed_append_strong_confirmation_uses_planner_instead_of_direct_resume() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_planner_router(Arc::new(ResumeQueueGuardRouter));

        let profile = shell_auto_approved_profile();
        let turn = CoordinatorTurn {
            prompt: "continue then".to_string(),
            observation: CoordinatorObservation::ResumedInput {
                memory_present: true,
                memory_packet: Some(SessionMemoryPacket {
                    session_goal: Some("resume guarded queue".to_string()),
                    completed_steps: vec![],
                    open_steps: vec!["shell:printf 'step two\\n'".to_string()],
                    important_outputs: vec![],
                    tool_findings: vec![],
                    critic_findings: vec![],
                    pending_questions: vec![],
                    last_user_intent: Some("run a guarded queue".to_string()),
                    active_queue: Some(TaskQueue {
                        steps: vec![TaskStep {
                            id: TaskStepId::new(),
                            kind: TaskStepKind::Tool,
                            instruction: "shell:printf 'step two\\n'".to_string(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        }],
                    }),
                    active_queue_goal: Some("resume guarded queue".to_string()),
                    active_queue_done_condition: Some("queue exhausted".to_string()),
                    last_queue_update_action: Some(QueueUpdateAction::Append),
                    active_queue_resume_provenance: Some(
                        ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    ),
                    active_queue_resume_confirmation_source: Some(
                        ResumeConfirmationSource::LowBudget,
                    ),
                    active_queue_trace_id: None,
                    active_queue_preplanned: Some(false),
                    status_answer_count: 2,
                    resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                        provenance: ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                        count: 2,
                    }],
                    resume_confirmation_source_history: vec![
                        ResumeConfirmationSourceHistoryEntry {
                            source: ResumeConfirmationSource::LowBudget,
                            count: 2,
                        },
                    ],
                    plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                        count: 2,
                    }],
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::LowBudget,
                        control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    }),
                    dominant_resume_stop_reason: None,
                    resumed_append_state: ResumedAppendState::Multiple,
                    delegation_history: vec![],
                }),
                active_event_count: 4,
                prior_turns_completed: 2,
                status_answer_count: 2,
                resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                    provenance: ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    count: 2,
                }],
                resume_confirmation_source_history: vec![ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::LowBudget,
                    count: 2,
                }],
                plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    count: 2,
                }],
                dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                    source: ResumeConfirmationSource::LowBudget,
                    control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                }),
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::Multiple,
                planner_prompt: "resume context".to_string(),
            },
        };
        let mut planner_rounds_used = 0;
        let decision = runtime
            .plan_next_turn(&turn, &profile, 0, 2, 0, &mut planner_rounds_used, 0)
            .await
            .expect("decision");

        assert!(decision.consumed_planner_round);
        assert!(!decision.non_consuming_resumed);
        assert_eq!(
            decision.queue_update_action,
            Some(QueueUpdateAction::Replace)
        );
        assert!(
            decision.planner_artifact.as_ref().is_some_and(|artifact| {
                artifact.decision.reason == "guard resumed planner route"
            })
        );
    }

    #[tokio::test]
    async fn repeated_stop_dominant_strong_confirmation_uses_planner_without_multiple_append_state()
    {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_planner_router(Arc::new(ResumeQueueGuardRouter));

        let profile = shell_auto_approved_profile();
        let turn = CoordinatorTurn {
            prompt: "go ahead".to_string(),
            observation: CoordinatorObservation::ResumedInput {
                memory_present: true,
                memory_packet: Some(SessionMemoryPacket {
                    session_goal: Some("resume guarded queue".to_string()),
                    completed_steps: vec![],
                    open_steps: vec!["shell:printf 'step two\\n'".to_string()],
                    important_outputs: vec![],
                    tool_findings: vec![],
                    critic_findings: vec![],
                    pending_questions: vec![],
                    last_user_intent: Some("run a guarded queue".to_string()),
                    active_queue: Some(TaskQueue {
                        steps: vec![TaskStep {
                            id: TaskStepId::new(),
                            kind: TaskStepKind::Tool,
                            instruction: "shell:printf 'step two\\n'".to_string(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        }],
                    }),
                    active_queue_goal: Some("resume guarded queue".to_string()),
                    active_queue_done_condition: Some("queue exhausted".to_string()),
                    last_queue_update_action: Some(QueueUpdateAction::Append),
                    active_queue_resume_provenance: Some(
                        ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    ),
                    active_queue_resume_confirmation_source: Some(
                        ResumeConfirmationSource::LowBudget,
                    ),
                    active_queue_trace_id: None,
                    active_queue_preplanned: Some(false),
                    status_answer_count: 2,
                    resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                        provenance: ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                        count: 2,
                    }],
                    resume_confirmation_source_history: vec![
                        ResumeConfirmationSourceHistoryEntry {
                            source: ResumeConfirmationSource::LowBudget,
                            count: 2,
                        },
                    ],
                    plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                        count: 2,
                    }],
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::LowBudget,
                        control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    }),
                    dominant_resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    resumed_append_state: ResumedAppendState::Single,
                    delegation_history: vec![],
                }),
                active_event_count: 4,
                prior_turns_completed: 2,
                status_answer_count: 2,
                resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                    provenance: ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    count: 2,
                }],
                resume_confirmation_source_history: vec![ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::LowBudget,
                    count: 2,
                }],
                plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    count: 2,
                }],
                dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                    source: ResumeConfirmationSource::LowBudget,
                    control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                }),
                dominant_resume_stop_reason: Some(
                    ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                ),
                resumed_append_state: ResumedAppendState::Single,
                planner_prompt: "resume context".to_string(),
            },
        };
        let mut planner_rounds_used = 0;
        let decision = runtime
            .plan_next_turn(&turn, &profile, 0, 2, 0, &mut planner_rounds_used, 0)
            .await
            .expect("decision");

        assert!(decision.consumed_planner_round);
        assert!(!decision.non_consuming_resumed);
        assert_eq!(
            decision.queue_update_action,
            Some(QueueUpdateAction::Replace)
        );
        assert!(
            decision.planner_artifact.as_ref().is_some_and(|artifact| {
                artifact.decision.reason == "guard resumed planner route"
            })
        );
    }

    #[tokio::test]
    async fn repeated_stop_wrap_up_request_uses_planner_without_multiple_append_state() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_planner_router(Arc::new(ModelBackedPlannerRouter));

        let profile = shell_auto_approved_profile();
        let turn = CoordinatorTurn {
            prompt: "finish it".to_string(),
            observation: CoordinatorObservation::ResumedInput {
                memory_present: true,
                memory_packet: Some(SessionMemoryPacket {
                    session_goal: Some("resume guarded queue".to_string()),
                    completed_steps: vec![],
                    open_steps: vec!["shell:printf 'step two\\n'".to_string()],
                    important_outputs: vec![],
                    tool_findings: vec![],
                    critic_findings: vec![],
                    pending_questions: vec![],
                    last_user_intent: Some("run a guarded queue".to_string()),
                    active_queue: Some(TaskQueue {
                        steps: vec![TaskStep {
                            id: TaskStepId::new(),
                            kind: TaskStepKind::Tool,
                            instruction: "shell:printf 'step two\\n'".to_string(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        }],
                    }),
                    active_queue_goal: Some("resume guarded queue".to_string()),
                    active_queue_done_condition: Some("queue exhausted".to_string()),
                    last_queue_update_action: Some(QueueUpdateAction::Append),
                    active_queue_resume_provenance: Some(
                        ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    ),
                    active_queue_resume_confirmation_source: Some(
                        ResumeConfirmationSource::LowBudget,
                    ),
                    active_queue_trace_id: None,
                    active_queue_preplanned: Some(true),
                    status_answer_count: 2,
                    resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                        provenance: ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                        count: 2,
                    }],
                    resume_confirmation_source_history: vec![
                        ResumeConfirmationSourceHistoryEntry {
                            source: ResumeConfirmationSource::LowBudget,
                            count: 2,
                        },
                    ],
                    plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                        count: 2,
                    }],
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::LowBudget,
                        control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    }),
                    dominant_resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    resumed_append_state: ResumedAppendState::Single,
                    delegation_history: vec![],
                }),
                active_event_count: 4,
                prior_turns_completed: 2,
                status_answer_count: 2,
                resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                    provenance: ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    count: 2,
                }],
                resume_confirmation_source_history: vec![ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::LowBudget,
                    count: 2,
                }],
                plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    count: 2,
                }],
                dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                    source: ResumeConfirmationSource::LowBudget,
                    control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                }),
                dominant_resume_stop_reason: Some(
                    ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                ),
                resumed_append_state: ResumedAppendState::Single,
                planner_prompt: "resume context".to_string(),
            },
        };
        let mut planner_rounds_used = 0;
        let decision = runtime
            .plan_next_turn(&turn, &profile, 0, 1, 0, &mut planner_rounds_used, 0)
            .await
            .expect("decision");

        assert!(decision.consumed_planner_round);
        assert!(!decision.non_consuming_resumed);
        assert!(decision.planner_artifact.is_some());
        assert_ne!(
            decision.queue_update_action,
            Some(QueueUpdateAction::Resume)
        );
    }

    #[tokio::test]
    async fn history_based_stop_dominant_weak_confirmation_uses_planner_instead_of_direct_resume() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_planner_router(Arc::new(ResumeQueueGuardRouter));

        let profile = shell_auto_approved_profile();
        let turn = CoordinatorTurn {
            prompt: "ok".to_string(),
            observation: CoordinatorObservation::ResumedInput {
                memory_present: true,
                memory_packet: Some(SessionMemoryPacket {
                    session_goal: Some("resume guarded queue".to_string()),
                    completed_steps: vec![],
                    open_steps: vec!["shell:printf 'step two\\n'".to_string()],
                    important_outputs: vec![],
                    tool_findings: vec![],
                    critic_findings: vec![],
                    pending_questions: vec![],
                    last_user_intent: Some("run a guarded queue".to_string()),
                    active_queue: Some(TaskQueue {
                        steps: vec![TaskStep {
                            id: TaskStepId::new(),
                            kind: TaskStepKind::Tool,
                            instruction: "shell:printf 'step two\\n'".to_string(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        }],
                    }),
                    active_queue_goal: Some("resume guarded queue".to_string()),
                    active_queue_done_condition: Some("queue exhausted".to_string()),
                    last_queue_update_action: Some(QueueUpdateAction::Resume),
                    active_queue_resume_provenance: Some(
                        ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                    ),
                    active_queue_resume_confirmation_source: Some(
                        ResumeConfirmationSource::HistoryBased,
                    ),
                    active_queue_trace_id: None,
                    active_queue_preplanned: Some(false),
                    status_answer_count: 2,
                    resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                        provenance: ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                        count: 2,
                    }],
                    resume_confirmation_source_history: vec![
                        ResumeConfirmationSourceHistoryEntry {
                            source: ResumeConfirmationSource::HistoryBased,
                            count: 2,
                        },
                    ],
                    plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                        count: 2,
                    }],
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::HistoryBased,
                        control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    }),
                    dominant_resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                    resumed_append_state: ResumedAppendState::None,
                    delegation_history: vec![],
                }),
                active_event_count: 4,
                prior_turns_completed: 2,
                status_answer_count: 2,
                resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                    provenance: ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                    count: 2,
                }],
                resume_confirmation_source_history: vec![ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::HistoryBased,
                    count: 2,
                }],
                plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    count: 2,
                }],
                dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                    source: ResumeConfirmationSource::HistoryBased,
                    control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                }),
                dominant_resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                resumed_append_state: ResumedAppendState::None,
                planner_prompt: "resume context".to_string(),
            },
        };
        let mut planner_rounds_used = 0;
        let decision = runtime
            .plan_next_turn(&turn, &profile, 0, 2, 0, &mut planner_rounds_used, 0)
            .await
            .expect("decision");

        assert!(decision.consumed_planner_round);
        assert!(!decision.non_consuming_resumed);
        assert_eq!(
            decision.queue_update_action,
            Some(QueueUpdateAction::Replace)
        );
        assert!(
            decision.planner_artifact.as_ref().is_some_and(|artifact| {
                artifact.decision.reason == "guard resumed planner route"
            })
        );
    }

    #[tokio::test]
    async fn history_based_stop_dominant_strong_confirmation_keeps_direct_resume() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_planner_router(Arc::new(ResumeQueueGuardRouter));

        let profile = shell_auto_approved_profile();
        let turn = CoordinatorTurn {
            prompt: "go ahead".to_string(),
            observation: CoordinatorObservation::ResumedInput {
                memory_present: true,
                memory_packet: Some(SessionMemoryPacket {
                    session_goal: Some("resume guarded queue".to_string()),
                    completed_steps: vec![],
                    open_steps: vec!["shell:printf 'step two\\n'".to_string()],
                    important_outputs: vec![],
                    tool_findings: vec![],
                    critic_findings: vec![],
                    pending_questions: vec![],
                    last_user_intent: Some("run a guarded queue".to_string()),
                    active_queue: Some(TaskQueue {
                        steps: vec![TaskStep {
                            id: TaskStepId::new(),
                            kind: TaskStepKind::Tool,
                            instruction: "shell:printf 'step two\\n'".to_string(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        }],
                    }),
                    active_queue_goal: Some("resume guarded queue".to_string()),
                    active_queue_done_condition: Some("queue exhausted".to_string()),
                    last_queue_update_action: Some(QueueUpdateAction::Resume),
                    active_queue_resume_provenance: Some(
                        ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                    ),
                    active_queue_resume_confirmation_source: Some(
                        ResumeConfirmationSource::HistoryBased,
                    ),
                    active_queue_trace_id: None,
                    active_queue_preplanned: Some(false),
                    status_answer_count: 2,
                    resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                        provenance: ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                        count: 2,
                    }],
                    resume_confirmation_source_history: vec![
                        ResumeConfirmationSourceHistoryEntry {
                            source: ResumeConfirmationSource::HistoryBased,
                            count: 2,
                        },
                    ],
                    plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                        count: 2,
                    }],
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::HistoryBased,
                        control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    }),
                    dominant_resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                    resumed_append_state: ResumedAppendState::None,
                    delegation_history: vec![],
                }),
                active_event_count: 4,
                prior_turns_completed: 2,
                status_answer_count: 2,
                resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                    provenance: ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                    count: 2,
                }],
                resume_confirmation_source_history: vec![ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::HistoryBased,
                    count: 2,
                }],
                plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    count: 2,
                }],
                dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                    source: ResumeConfirmationSource::HistoryBased,
                    control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                }),
                dominant_resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                resumed_append_state: ResumedAppendState::None,
                planner_prompt: "resume context".to_string(),
            },
        };
        let mut planner_rounds_used = 0;
        let decision = runtime
            .plan_next_turn(&turn, &profile, 0, 2, 0, &mut planner_rounds_used, 0)
            .await
            .expect("decision");

        assert!(!decision.consumed_planner_round);
        assert!(decision.non_consuming_resumed);
        assert_eq!(
            decision.queue_update_action,
            Some(QueueUpdateAction::Resume)
        );
        assert_eq!(
            decision.resume_provenance,
            Some(ResumeProvenance::HistoryBasedStatusFollowUpConfirmation)
        );
        assert!(
            decision
                .reason
                .contains("history_based_status_resume_confirmation=true")
        );
    }

    #[tokio::test]
    async fn history_based_status_confirmation_takes_precedence_over_low_budget_branch() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_planner_router(Arc::new(ResumeQueueGuardRouter));

        let mut profile = shell_auto_approved_profile();
        profile.control_plane_policy.max_planner_rounds = 1;
        let turn = CoordinatorTurn {
            prompt: "ok".to_string(),
            observation: CoordinatorObservation::ResumedInput {
                memory_present: true,
                memory_packet: Some(SessionMemoryPacket {
                    session_goal: Some("resume guarded queue".to_string()),
                    completed_steps: vec![],
                    open_steps: vec!["shell:printf 'step two\\n'".to_string()],
                    important_outputs: vec![],
                    tool_findings: vec![],
                    critic_findings: vec![],
                    pending_questions: vec![],
                    last_user_intent: Some("run a guarded queue".to_string()),
                    active_queue: Some(TaskQueue {
                        steps: vec![TaskStep {
                            id: TaskStepId::new(),
                            kind: TaskStepKind::Tool,
                            instruction: "shell:printf 'step two\\n'".to_string(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        }],
                    }),
                    active_queue_goal: Some("resume guarded queue".to_string()),
                    active_queue_done_condition: Some("queue exhausted".to_string()),
                    last_queue_update_action: Some(QueueUpdateAction::Resume),
                    active_queue_resume_provenance: Some(
                        ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                    ),
                    active_queue_resume_confirmation_source: Some(
                        ResumeConfirmationSource::HistoryBased,
                    ),
                    active_queue_trace_id: None,
                    active_queue_preplanned: Some(false),
                    status_answer_count: 1,
                    resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                        provenance: ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                        count: 1,
                    }],
                    resume_confirmation_source_history: vec![
                        ResumeConfirmationSourceHistoryEntry {
                            source: ResumeConfirmationSource::HistoryBased,
                            count: 1,
                        },
                    ],
                    plan_control_kind_history: vec![],
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::HistoryBased,
                        control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    }),
                    dominant_resume_stop_reason: None,
                    resumed_append_state: ResumedAppendState::None,
                    delegation_history: vec![],
                }),
                active_event_count: 4,
                prior_turns_completed: 2,
                status_answer_count: 1,
                resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                    provenance: ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                    count: 1,
                }],
                resume_confirmation_source_history: vec![ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::HistoryBased,
                    count: 1,
                }],
                plan_control_kind_history: vec![],
                dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                    source: ResumeConfirmationSource::HistoryBased,
                    control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                }),
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
                planner_prompt: "resume context".to_string(),
            },
        };
        let mut planner_rounds_used = 0;
        let decision = runtime
            .plan_next_turn(&turn, &profile, 0, 2, 0, &mut planner_rounds_used, 0)
            .await
            .expect("decision");

        assert_eq!(
            decision.resume_provenance,
            Some(ResumeProvenance::HistoryBasedStatusFollowUpConfirmation)
        );
        assert!(
            decision
                .reason
                .contains("history_based_status_resume_confirmation=true")
        );
        assert!(
            !decision
                .reason
                .contains("low_budget_status_resume_confirmation=true")
        );
    }

    #[tokio::test]
    async fn plan_control_kind_history_can_drive_history_based_status_confirmation() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_planner_router(Arc::new(ResumeQueueGuardRouter));

        let profile = shell_auto_approved_profile();
        let turn = CoordinatorTurn {
            prompt: "ok".to_string(),
            observation: CoordinatorObservation::ResumedInput {
                memory_present: true,
                memory_packet: Some(SessionMemoryPacket {
                    session_goal: Some("resume guarded queue".to_string()),
                    completed_steps: vec![],
                    open_steps: vec!["shell:printf 'step two\\n'".to_string()],
                    important_outputs: vec![],
                    tool_findings: vec![],
                    critic_findings: vec![],
                    pending_questions: vec![],
                    last_user_intent: Some("run a guarded queue".to_string()),
                    active_queue: Some(TaskQueue {
                        steps: vec![TaskStep {
                            id: TaskStepId::new(),
                            kind: TaskStepKind::Tool,
                            instruction: "shell:printf 'step two\\n'".to_string(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        }],
                    }),
                    active_queue_goal: Some("resume guarded queue".to_string()),
                    active_queue_done_condition: Some("queue exhausted".to_string()),
                    last_queue_update_action: Some(QueueUpdateAction::Resume),
                    active_queue_resume_provenance: None,
                    active_queue_resume_confirmation_source: None,
                    active_queue_trace_id: None,
                    active_queue_preplanned: Some(false),
                    status_answer_count: 1,
                    resume_provenance_history: vec![],
                    resume_confirmation_source_history: vec![],
                    plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                        count: 1,
                    }],
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::HistoryBased,
                        control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    }),
                    dominant_resume_stop_reason: None,
                    resumed_append_state: ResumedAppendState::None,
                    delegation_history: vec![],
                }),
                active_event_count: 4,
                prior_turns_completed: 2,
                status_answer_count: 1,
                resume_provenance_history: vec![],
                resume_confirmation_source_history: vec![],
                plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    count: 1,
                }],
                dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                    source: ResumeConfirmationSource::HistoryBased,
                    control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                }),
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
                planner_prompt: "resume context".to_string(),
            },
        };
        let mut planner_rounds_used = 0;
        let decision = runtime
            .plan_next_turn(&turn, &profile, 0, 2, 0, &mut planner_rounds_used, 0)
            .await
            .expect("decision");

        assert!(!decision.consumed_planner_round);
        assert!(decision.non_consuming_resumed);
        assert_eq!(
            decision.queue_update_action,
            Some(QueueUpdateAction::Resume)
        );
        assert_eq!(
            decision.resume_provenance,
            Some(ResumeProvenance::HistoryBasedStatusFollowUpConfirmation)
        );
        assert!(
            decision
                .reason
                .contains("history_based_status_resume_confirmation=true")
        );
        assert!(
            !decision
                .reason
                .contains("low_budget_status_resume_confirmation=true")
        );
    }

    #[tokio::test]
    async fn plan_control_kind_history_can_drive_low_budget_status_confirmation() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_planner_router(Arc::new(ResumeQueueGuardRouter));

        let mut profile = shell_auto_approved_profile();
        profile.control_plane_policy.max_planner_rounds = 1;
        let turn = CoordinatorTurn {
            prompt: "ok".to_string(),
            observation: CoordinatorObservation::ResumedInput {
                memory_present: true,
                memory_packet: Some(SessionMemoryPacket {
                    session_goal: Some("resume guarded queue".to_string()),
                    completed_steps: vec![],
                    open_steps: vec!["shell:printf 'step two\\n'".to_string()],
                    important_outputs: vec![],
                    tool_findings: vec![],
                    critic_findings: vec![],
                    pending_questions: vec![],
                    last_user_intent: Some("run a guarded queue".to_string()),
                    active_queue: Some(TaskQueue {
                        steps: vec![TaskStep {
                            id: TaskStepId::new(),
                            kind: TaskStepKind::Tool,
                            instruction: "shell:printf 'step two\\n'".to_string(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        }],
                    }),
                    active_queue_goal: Some("resume guarded queue".to_string()),
                    active_queue_done_condition: Some("queue exhausted".to_string()),
                    last_queue_update_action: Some(QueueUpdateAction::Resume),
                    active_queue_resume_provenance: None,
                    active_queue_resume_confirmation_source: None,
                    active_queue_trace_id: None,
                    active_queue_preplanned: Some(false),
                    status_answer_count: 1,
                    resume_provenance_history: vec![],
                    resume_confirmation_source_history: vec![],
                    plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                        count: 1,
                    }],
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::LowBudget,
                        control_kind: PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                    }),
                    dominant_resume_stop_reason: None,
                    resumed_append_state: ResumedAppendState::None,
                    delegation_history: vec![],
                }),
                active_event_count: 4,
                prior_turns_completed: 2,
                status_answer_count: 1,
                resume_provenance_history: vec![],
                resume_confirmation_source_history: vec![],
                plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                    count: 1,
                }],
                dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                    source: ResumeConfirmationSource::LowBudget,
                    control_kind: PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                }),
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
                planner_prompt: "resume context".to_string(),
            },
        };
        let mut planner_rounds_used = 0;
        let decision = runtime
            .plan_next_turn(&turn, &profile, 0, 2, 0, &mut planner_rounds_used, 0)
            .await
            .expect("decision");

        assert!(!decision.consumed_planner_round);
        assert!(decision.non_consuming_resumed);
        assert_eq!(
            decision.queue_update_action,
            Some(QueueUpdateAction::Resume)
        );
        assert_eq!(
            decision.resume_provenance,
            Some(ResumeProvenance::LowBudgetStatusFollowUpConfirmation)
        );
        assert!(
            !decision
                .reason
                .contains("history_based_status_resume_confirmation=true")
        );
        assert!(
            decision
                .reason
                .contains("low_budget_status_resume_confirmation=true")
        );
    }

    #[tokio::test]
    async fn dominant_resume_confirmation_pattern_overrides_mixed_history() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_planner_router(Arc::new(ResumeQueueGuardRouter));

        let mut profile = shell_auto_approved_profile();
        profile.control_plane_policy.max_planner_rounds = 1;
        let turn = CoordinatorTurn {
            prompt: "ok".to_string(),
            observation: CoordinatorObservation::ResumedInput {
                memory_present: true,
                memory_packet: Some(SessionMemoryPacket {
                    session_goal: Some("resume guarded queue".to_string()),
                    completed_steps: vec![],
                    open_steps: vec!["shell:printf 'step two\\n'".to_string()],
                    important_outputs: vec![],
                    tool_findings: vec![],
                    critic_findings: vec![],
                    pending_questions: vec![],
                    last_user_intent: Some("run a guarded queue".to_string()),
                    active_queue: Some(TaskQueue {
                        steps: vec![TaskStep {
                            id: TaskStepId::new(),
                            kind: TaskStepKind::Tool,
                            instruction: "shell:printf 'step two\\n'".to_string(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        }],
                    }),
                    active_queue_goal: Some("resume guarded queue".to_string()),
                    active_queue_done_condition: Some("queue exhausted".to_string()),
                    last_queue_update_action: Some(QueueUpdateAction::Resume),
                    active_queue_resume_provenance: Some(
                        ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    ),
                    active_queue_resume_confirmation_source: Some(
                        ResumeConfirmationSource::LowBudget,
                    ),
                    active_queue_trace_id: None,
                    active_queue_preplanned: Some(false),
                    status_answer_count: 1,
                    resume_provenance_history: vec![
                        ResumeProvenanceHistoryEntry {
                            provenance: ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                            count: 1,
                        },
                        ResumeProvenanceHistoryEntry {
                            provenance: ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                            count: 2,
                        },
                    ],
                    resume_confirmation_source_history: vec![
                        ResumeConfirmationSourceHistoryEntry {
                            source: ResumeConfirmationSource::HistoryBased,
                            count: 1,
                        },
                        ResumeConfirmationSourceHistoryEntry {
                            source: ResumeConfirmationSource::LowBudget,
                            count: 2,
                        },
                    ],
                    plan_control_kind_history: vec![
                        PlanControlKindHistoryEntry {
                            kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                            count: 1,
                        },
                        PlanControlKindHistoryEntry {
                            kind: PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                            count: 2,
                        },
                    ],
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::LowBudget,
                        control_kind: PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                    }),
                    dominant_resume_stop_reason: None,
                    resumed_append_state: ResumedAppendState::None,
                    delegation_history: vec![],
                }),
                active_event_count: 4,
                prior_turns_completed: 2,
                status_answer_count: 1,
                resume_provenance_history: vec![
                    ResumeProvenanceHistoryEntry {
                        provenance: ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                        count: 1,
                    },
                    ResumeProvenanceHistoryEntry {
                        provenance: ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                        count: 2,
                    },
                ],
                resume_confirmation_source_history: vec![
                    ResumeConfirmationSourceHistoryEntry {
                        source: ResumeConfirmationSource::HistoryBased,
                        count: 1,
                    },
                    ResumeConfirmationSourceHistoryEntry {
                        source: ResumeConfirmationSource::LowBudget,
                        count: 2,
                    },
                ],
                plan_control_kind_history: vec![
                    PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                        count: 1,
                    },
                    PlanControlKindHistoryEntry {
                        kind: PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                        count: 2,
                    },
                ],
                dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                    source: ResumeConfirmationSource::LowBudget,
                    control_kind: PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                }),
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
                planner_prompt: "resume context".to_string(),
            },
        };
        let mut planner_rounds_used = 0;
        let decision = runtime
            .plan_next_turn(&turn, &profile, 0, 2, 0, &mut planner_rounds_used, 0)
            .await
            .expect("decision");

        assert_eq!(
            decision.resume_provenance,
            Some(ResumeProvenance::LowBudgetStatusFollowUpConfirmation)
        );
        assert!(
            !decision
                .reason
                .contains("history_based_status_resume_confirmation=true")
        );
        assert!(
            decision
                .reason
                .contains("low_budget_status_resume_confirmation=true")
        );
    }

    #[tokio::test]
    async fn planner_frontloaded_history_based_confirmation_uses_stop_queue_action() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_planner_router(Arc::new(ModelBackedPlannerRouter));

        let mut profile = shell_auto_approved_profile();
        profile.control_plane_policy.max_planner_rounds = 1;
        let turn = CoordinatorTurn {
            prompt: "ok".to_string(),
            observation: CoordinatorObservation::ResumedInput {
                memory_present: true,
                memory_packet: None,
                active_event_count: 2,
                prior_turns_completed: 4,
                status_answer_count: 2,
                resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                    provenance: ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                    count: 1,
                }],
                resume_confirmation_source_history: vec![ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::HistoryBased,
                    count: 1,
                }],
                plan_control_kind_history: vec![],
                dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                    source: ResumeConfirmationSource::HistoryBased,
                    control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                }),
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
                planner_prompt: "resume context".to_string(),
            },
        };
        let mut planner_rounds_used = 0;
        let decision = runtime
            .plan_next_turn(&turn, &profile, 0, 2, 0, &mut planner_rounds_used, 0)
            .await
            .expect("decision");

        assert!(decision.consumed_planner_round);
        assert_eq!(decision.queue_update_action, Some(QueueUpdateAction::Stop));
        assert!(
            decision.planner_artifact.as_ref().is_some_and(
                |artifact| artifact.queue_update_action == Some(QueueUpdateAction::Stop)
            )
        );
    }

    #[tokio::test]
    async fn planner_frontloaded_low_budget_confirmation_keeps_replace_queue_action() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_planner_router(Arc::new(ModelBackedPlannerRouter));

        let mut profile = shell_auto_approved_profile();
        profile.control_plane_policy.max_planner_rounds = 1;
        let turn = CoordinatorTurn {
            prompt: "ok".to_string(),
            observation: CoordinatorObservation::ResumedInput {
                memory_present: true,
                memory_packet: None,
                active_event_count: 2,
                prior_turns_completed: 4,
                status_answer_count: 2,
                resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                    provenance: ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    count: 1,
                }],
                resume_confirmation_source_history: vec![ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::LowBudget,
                    count: 1,
                }],
                plan_control_kind_history: vec![],
                dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                    source: ResumeConfirmationSource::LowBudget,
                    control_kind: PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                }),
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
                planner_prompt: "resume context".to_string(),
            },
        };
        let mut planner_rounds_used = 0;
        let decision = runtime
            .plan_next_turn(&turn, &profile, 0, 2, 0, &mut planner_rounds_used, 0)
            .await
            .expect("decision");

        assert!(decision.consumed_planner_round);
        assert_eq!(
            decision.queue_update_action,
            Some(QueueUpdateAction::Replace)
        );
        assert!(decision.planner_artifact.as_ref().is_some_and(|artifact| {
            artifact.queue_update_action == Some(QueueUpdateAction::Replace)
        }));
    }

    #[tokio::test]
    async fn planner_frontloaded_resume_confirmation_preserves_dominant_control_kind() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_planner_router(Arc::new(ModelBackedPlannerRouter));

        let mut profile = shell_auto_approved_profile();
        profile.control_plane_policy.max_planner_rounds = 1;
        let turn = CoordinatorTurn {
            prompt: "ok".to_string(),
            observation: CoordinatorObservation::ResumedInput {
                memory_present: true,
                memory_packet: None,
                active_event_count: 2,
                prior_turns_completed: 4,
                status_answer_count: 2,
                resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                    provenance: ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    count: 2,
                }],
                resume_confirmation_source_history: vec![ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::LowBudget,
                    count: 2,
                }],
                plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    count: 2,
                }],
                dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                    source: ResumeConfirmationSource::LowBudget,
                    control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                }),
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
                planner_prompt: "resume context".to_string(),
            },
        };
        let mut planner_rounds_used = 0;
        let decision = runtime
            .plan_next_turn(&turn, &profile, 0, 2, 0, &mut planner_rounds_used, 0)
            .await
            .expect("decision");

        assert!(decision.consumed_planner_round);
        assert_eq!(
            decision
                .planner_artifact
                .as_ref()
                .and_then(|artifact| artifact.decision.control.as_ref())
                .map(|control| control.kind.clone()),
            Some(PlanControlKind::ResumedResumeConfirmationFollowUp)
        );
    }

    #[tokio::test]
    async fn planner_frontloaded_repeated_resume_confirmation_stops_after_multiple_appends() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_planner_router(Arc::new(ModelBackedPlannerRouter));

        let mut profile = shell_auto_approved_profile();
        profile.control_plane_policy.max_planner_rounds = 1;
        let turn = CoordinatorTurn {
            prompt: "ok".to_string(),
            observation: CoordinatorObservation::ResumedInput {
                memory_present: true,
                memory_packet: None,
                active_event_count: 2,
                prior_turns_completed: 4,
                status_answer_count: 2,
                resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                    provenance: ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    count: 2,
                }],
                resume_confirmation_source_history: vec![ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::LowBudget,
                    count: 2,
                }],
                plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    count: 2,
                }],
                dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                    source: ResumeConfirmationSource::LowBudget,
                    control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                }),
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::Multiple,
                planner_prompt: "resume context".to_string(),
            },
        };
        let mut planner_rounds_used = 0;
        let decision = runtime
            .plan_next_turn(&turn, &profile, 0, 2, 0, &mut planner_rounds_used, 0)
            .await
            .expect("decision");

        assert!(decision.consumed_planner_round);
        assert_eq!(
            decision
                .planner_artifact
                .as_ref()
                .and_then(|artifact| artifact.decision.control.as_ref())
                .map(|control| control.kind.clone()),
            Some(PlanControlKind::ResumedResumeConfirmationFollowUp)
        );
        assert!(decision.planner_artifact.is_some());
        assert_eq!(decision.queue_update_action, Some(QueueUpdateAction::Stop));
    }

    #[tokio::test]
    async fn repeated_resumed_append_confirmation_stops_even_without_low_budget() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir).with_planner_router(Arc::new(ModelBackedPlannerRouter));

        let profile = shell_auto_approved_profile();
        let turn = CoordinatorTurn {
            prompt: "ok".to_string(),
            observation: CoordinatorObservation::ResumedInput {
                memory_present: true,
                memory_packet: None,
                active_event_count: 2,
                prior_turns_completed: 4,
                status_answer_count: 2,
                resume_provenance_history: vec![ResumeProvenanceHistoryEntry {
                    provenance: ResumeProvenance::LowBudgetStatusFollowUpConfirmation,
                    count: 2,
                }],
                resume_confirmation_source_history: vec![ResumeConfirmationSourceHistoryEntry {
                    source: ResumeConfirmationSource::LowBudget,
                    count: 2,
                }],
                plan_control_kind_history: vec![PlanControlKindHistoryEntry {
                    kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    count: 2,
                }],
                dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                    source: ResumeConfirmationSource::LowBudget,
                    control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                }),
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::Multiple,
                planner_prompt: "resume context".to_string(),
            },
        };
        let mut planner_rounds_used = 0;
        let decision = runtime
            .plan_next_turn(&turn, &profile, 0, 2, 0, &mut planner_rounds_used, 0)
            .await
            .expect("decision");

        assert!(decision.consumed_planner_round);
        assert_eq!(decision.queue_update_action, Some(QueueUpdateAction::Stop));
        assert!(decision.planner_artifact.as_ref().is_some_and(|artifact| {
            artifact.queue.steps.get(1).is_some_and(|step| {
                step.instruction
                    .contains("stop after repeated continuation-preserving confirms")
            })
        }));
    }

    #[tokio::test]
    async fn low_budget_status_follow_up_confirmation_without_history_uses_planner() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_compaction_hook(Arc::new(HistoryWindowCompactionHook::new(1, 1)))
        .with_planner_router(Arc::new(ResumeQueueGuardRouter));

        let mut initial_profile = shell_auto_approved_profile();
        initial_profile.budget.max_steps = 2;
        initial_profile.control_plane_policy.max_planner_rounds = 1;
        let first = runtime
            .start_task("run a guarded queue".to_string(), initial_profile)
            .await
            .expect("start first task");
        assert!(first.final_output.contains("step budget exhausted"));

        let mut continue_profile = shell_auto_approved_profile();
        continue_profile.control_plane_policy.max_planner_rounds = 1;
        let second = runtime
            .continue_session(
                first.session_id.clone(),
                "go ahead".to_string(),
                continue_profile,
            )
            .await
            .expect("continue task");

        let resumed = runtime
            .resume_session(&first.session_id)
            .await
            .expect("resume");
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TaskQueueRecorded { queue_update_action, .. }
                if *queue_update_action == QueueUpdateAction::Resume
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { reason, .. }
                if reason.contains("low_budget_status_resume_confirmation=true")
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { reason, .. }
                if reason.contains("resume unfinished queue directly from session memory")
        )));
        assert!(!second.final_output.trim().is_empty());
    }

    #[tokio::test]
    async fn ambiguous_status_follow_up_uses_memory_after_prior_status_answer() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_compaction_hook(Arc::new(HistoryWindowCompactionHook::new(1, 1)))
        .with_planner_router(Arc::new(ResumeQueueGuardRouter));

        let mut initial_profile = shell_auto_approved_profile();
        initial_profile.budget.max_steps = 2;
        let first = runtime
            .start_task("run a guarded queue".to_string(), initial_profile)
            .await
            .expect("start first task");
        assert!(first.final_output.contains("step budget exhausted"));

        let second = runtime
            .continue_session(
                first.session_id.clone(),
                "what next".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("first status check");
        assert!(
            second
                .final_output
                .contains("status-check answer from session memory")
        );

        let third = runtime
            .continue_session(
                first.session_id.clone(),
                "then what".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("follow-up status check");
        assert!(
            third
                .final_output
                .contains("status-check answer from session memory")
        );

        let context = runtime
            .resume_context(&first.session_id)
            .await
            .expect("resume context");
        let packet = context.memory_packet.expect("memory packet");
        assert_eq!(packet.status_answer_count, 2);
    }

    #[tokio::test]
    async fn ambiguous_status_follow_up_without_history_still_uses_planner() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_compaction_hook(Arc::new(HistoryWindowCompactionHook::new(1, 1)))
        .with_planner_router(Arc::new(ResumeQueueGuardRouter));

        let mut initial_profile = shell_auto_approved_profile();
        initial_profile.budget.max_steps = 2;
        let first = runtime
            .start_task("run a guarded queue".to_string(), initial_profile)
            .await
            .expect("start first task");
        assert!(first.final_output.contains("step budget exhausted"));

        let second = runtime
            .continue_session(
                first.session_id.clone(),
                "then what".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("ambiguous follow-up");

        assert!(
            !second
                .final_output
                .contains("status-check answer from session memory")
        );

        let resumed = runtime
            .resume_session(&first.session_id)
            .await
            .expect("resume");
        assert!(
            !resumed
                .events
                .iter()
                .any(|event| matches!(event, ExecutionEvent::StatusAnswerRecorded { .. }))
        );
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::PlannerDecisionRecorded { request, .. }
                if serde_json::from_str::<PlannerContextPacket>(request)
                    .ok()
                    .is_some_and(|packet| matches!(
                        packet.observation,
                        PlannerObservation::ResumedInput {
                            status_answer_count: 0,
                            ..
                        }
                    ))
        )));

        let context = runtime
            .resume_context(&first.session_id)
            .await
            .expect("resume context");
        let packet = context.memory_packet.expect("memory packet");
        assert_eq!(packet.status_answer_count, 0);
    }

    #[tokio::test]
    async fn resumed_natural_language_turn_consumes_context_summary() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let content_dir = dir.path().join("content");
        tokio::fs::create_dir_all(&content_dir)
            .await
            .expect("create content dir");
        tokio::fs::write(content_dir.join("sample.txt"), "needle value")
            .await
            .expect("write");

        let initial = runtime
            .start_task(
                "search:needle:content".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        let continued = runtime
            .continue_session(
                initial.session_id.clone(),
                "what should we do next".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("continue task");

        assert!(
            continued
                .final_output
                .contains("status-check answer from session memory")
        );
        assert!(continued.final_output.contains("last_summary:"));
        assert!(continued.final_output.contains("last_final_output:"));

        let resumed = runtime
            .resume_session(&initial.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::PlannerPromptPrepared { preview, .. } if preview == "resumed planner prompt"
        )));
    }

    #[tokio::test]
    async fn resumed_status_check_without_active_queue_uses_memory_summary() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let content_dir = dir.path().join("content");
        tokio::fs::create_dir_all(&content_dir)
            .await
            .expect("create content dir");
        tokio::fs::write(content_dir.join("sample.txt"), "needle value")
            .await
            .expect("write");

        let initial = runtime
            .start_task(
                "search:needle:content".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        let continued = runtime
            .continue_session(
                initial.session_id.clone(),
                "what next".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("continue task");

        assert!(
            continued
                .final_output
                .contains("status-check answer from session memory")
        );
        assert!(continued.final_output.contains("remaining_queue_steps: 0"));
        assert!(continued.final_output.contains("next_step: none"));
        assert!(continued.final_output.contains("latest_tool_finding:"));
        assert!(!continued.final_output.contains("latest_tool_finding: none"));
    }

    #[tokio::test]
    async fn natural_language_worker_turn_uses_model_provider_binding() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let handle = runtime
            .start_task(
                "summarize the current workspace".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        assert!(
            handle
                .final_output
                .contains("model provider placeholder for coding-default")
        );
        assert!(
            handle
                .final_output
                .contains("request: summarize the current workspace")
        );

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::MessageMerged { content, .. } if content.contains("summarize the current workspace")
        )));
    }

    #[tokio::test]
    async fn delegatable_model_step_emits_worker_delegation_events() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_compaction_hook(Arc::new(HistoryWindowCompactionHook::new(1, 1)))
        .with_planner_router(Arc::new(DelegatingModelStepRouter));

        let handle = runtime
            .start_task(
                "delegate this model step".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        assert!(
            handle
                .final_output
                .contains("model provider placeholder for coding-default")
        );

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::AgentSpawned { role, .. } if *role == AgentRole::Worker
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::DelegationRequested { request, .. }
                if request.goal.contains("execute delegated step")
                    && request.result_contract.kind == DelegationResultKind::SummaryText
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::DelegationCompleted { result, .. }
                if result.status == DelegationStatus::Completed
                    && result.summary.contains("delegated step completed")
                    && result
                        .result_payload
                        .as_ref()
                        .is_some_and(|payload| payload.kind == DelegationResultKind::SummaryText)
        )));

        let context = runtime
            .resume_context(&handle.session_id)
            .await
            .expect("resume context");
        let packet = context.memory_packet.expect("memory packet");
        assert_eq!(packet.delegation_history.len(), 1);
        assert_eq!(
            packet.delegation_history[0].status,
            Some(DelegationStatus::Completed)
        );
        assert!(
            packet.delegation_history[0]
                .summary
                .as_deref()
                .is_some_and(|summary| summary.contains("delegated step completed"))
        );
        assert_eq!(
            packet.delegation_history[0].result_contract.kind,
            DelegationResultKind::SummaryText
        );

        let status = runtime
            .continue_session(
                handle.session_id.clone(),
                "what next".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("status from delegation memory");
        assert!(
            status
                .final_output
                .contains("status-check answer from session memory")
        );
        assert!(status.final_output.contains("delegation_results: 1"));
        assert!(
            status
                .final_output
                .contains("latest_delegation_summary: delegated step completed")
        );
    }

    #[tokio::test]
    async fn action_delegation_merge_directive_can_replace_parent_queue() {
        let dir = tempdir().expect("tempdir");
        let mut brain_registry = BrainRegistry::default();
        brain_registry.register_model("model.stub", || Arc::new(NullBrainProvider));
        brain_registry.register_action("action.directive", || Arc::new(DirectiveActionProvider));
        let runtime = runtime_for(&dir)
            .with_brain_registry(brain_registry)
            .with_planner_router(Arc::new(ModelBackedPlannerRouter));
        let mut profile = shell_auto_approved_profile();
        profile.brain_bindings = vec!["model.stub".to_string(), "action.directive".to_string()];

        let handle = runtime
            .start_task("delegate run action sync".to_string(), profile)
            .await
            .expect("start task");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::DelegationCompleted { result, .. }
                if result.status == DelegationStatus::Completed
                    && result.result_payload.as_ref().is_some_and(|payload| {
                        payload.kind == DelegationResultKind::ActionResult
                            && payload.content.get("action").and_then(|value| value.as_str())
                                == Some("sync")
                            && payload.content.get("payload").is_some()
                            && payload.content.get("status").and_then(|value| value.as_str())
                                == Some("placeholder")
                    })
                    && result.merge_directive.as_ref().is_some_and(|directive| {
                        directive.action == QueueUpdateAction::Replace
                            && directive.steps.first().is_some_and(|step| {
                                step.instruction == "shell:printf 'action directive merged\\n'"
                            })
                    })
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::PlannerDecisionRecorded { decision, .. }
                if decision.reason == "planner accepted structured delegation merge directive"
                    && decision.instruction.as_deref()
                        == Some("shell:printf 'action directive merged\\n'")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TaskQueueRecorded { queue_update_action, queue, .. }
                if *queue_update_action == QueueUpdateAction::Replace
                    && queue.steps.first().is_some_and(|step| {
                        step.instruction == "shell:printf 'action directive merged\\n'"
                    })
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::MessageMerged { content, .. }
                if content.contains("action directive merged")
        )));

        let context = runtime
            .resume_context(&handle.session_id)
            .await
            .expect("resume context");
        let packet = context.memory_packet.expect("memory packet");
        assert_eq!(packet.delegation_history.len(), 1);
        assert_eq!(
            packet.delegation_history[0].result_contract.kind,
            DelegationResultKind::ActionResult
        );
    }

    #[tokio::test]
    async fn knowledge_delegation_merge_directive_can_append_parent_queue() {
        let dir = tempdir().expect("tempdir");
        let mut brain_registry = BrainRegistry::default();
        brain_registry.register_model("model.stub", || Arc::new(NullBrainProvider));
        brain_registry.register_knowledge("knowledge.directive", || {
            Arc::new(DirectiveKnowledgeProvider)
        });
        let runtime = runtime_for(&dir)
            .with_brain_registry(brain_registry)
            .with_planner_router(Arc::new(ModelBackedPlannerRouter));
        let mut profile = shell_auto_approved_profile();
        profile.brain_bindings = vec!["model.stub".to_string(), "knowledge.directive".to_string()];

        let handle = runtime
            .start_task("delegate look up workspace layout".to_string(), profile)
            .await
            .expect("start task");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::DelegationCompleted { result, .. }
                if result.status == DelegationStatus::Completed
                    && result.result_payload.as_ref().is_some_and(|payload| {
                        payload.kind == DelegationResultKind::KnowledgeResult
                            && payload.content.get("query").and_then(|value| value.as_str())
                                == Some("workspace layout")
                            && payload.content.get("status").and_then(|value| value.as_str())
                                == Some("placeholder")
                    })
                    && result.merge_directive.as_ref().is_some_and(|directive| {
                        directive.action == QueueUpdateAction::Append
                            && directive.steps.first().is_some_and(|step| {
                                step.instruction == "shell:printf 'knowledge directive merged\\n'"
                            })
                    })
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::PlannerDecisionRecorded { decision, .. }
                if decision.reason == "planner accepted structured delegation merge directive"
                    && decision.instruction.as_deref()
                        == Some("shell:printf 'knowledge directive merged\\n'")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TaskQueueRecorded { queue_update_action, queue, .. }
                if *queue_update_action == QueueUpdateAction::Append
                    && queue.steps.first().is_some_and(|step| {
                        step.instruction == "shell:printf 'knowledge directive merged\\n'"
                    })
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::MessageMerged { content, .. }
                if content.contains("knowledge directive merged")
        )));
    }

    #[tokio::test]
    async fn model_backed_planner_can_emit_explicit_delegation_step() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir).with_planner_router(Arc::new(ModelBackedPlannerRouter));
        let mut profile = shell_auto_approved_profile();
        profile
            .brain_bindings
            .push("knowledge.placeholder".to_string());

        let handle = runtime
            .start_task("delegate look up workspace layout".to_string(), profile)
            .await
            .expect("start task");

        assert!(
            handle
                .final_output
                .contains("model provider placeholder for coding-default")
        );
        assert!(handle.final_output.contains("\"DelegationCompleted\""));

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::PlannerDecisionRecorded { planning_artifact, .. }
                if planning_artifact.queue.steps.first().is_some_and(|step| {
                    step.kind == TaskStepKind::Delegation
                })
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::DelegationRequested { request, .. }
                if request.goal.contains("execute delegated step `knowledge:workspace layout`")
                    && request.result_contract.kind == DelegationResultKind::KnowledgeResult
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TaskQueueRecorded { queue_update_action, queue, .. }
                if *queue_update_action == QueueUpdateAction::Append
                    && queue.steps.first().is_some_and(|step| step.kind == TaskStepKind::Model)
        )));
    }

    #[tokio::test]
    async fn delegation_completion_records_typed_replanning_observation() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_compaction_hook(Arc::new(HistoryWindowCompactionHook::new(1, 1)))
        .with_planner_router(Arc::new(ReplanningTestRouter::default()));

        let handle = runtime
            .start_task(
                "delegate this model step".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");
        assert!(
            handle
                .final_output
                .contains("model provider placeholder for coding-default")
        );

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorObservationRecorded { observation, .. }
                if matches!(
                    observation,
                    PlannerObservation::DelegationCompleted(observation)
                        if observation.status == DelegationStatus::Completed
                            && observation.result_contract.kind == DelegationResultKind::SummaryText
                            && observation
                                .result_payload
                                .as_ref()
                                .is_some_and(|payload| payload.kind == DelegationResultKind::SummaryText)
                            && observation.merge_directive.is_none()
                )
        )));
    }

    #[tokio::test]
    async fn knowledge_prompt_uses_bound_knowledge_provider() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile.planner_router_binding = "heuristic".to_string();
        profile
            .brain_bindings
            .push("knowledge.placeholder".to_string());

        let handle = runtime
            .start_task("knowledge:workspace layout".to_string(), profile)
            .await
            .expect("start task");

        assert_eq!(
            handle.final_output.trim(),
            "knowledge placeholder for workspace layout"
        );
    }

    #[tokio::test]
    async fn initial_natural_language_can_route_to_knowledge_path() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile
            .brain_bindings
            .push("knowledge.placeholder".to_string());

        let handle = runtime
            .start_task("look up workspace layout".to_string(), profile)
            .await
            .expect("start task");

        assert!(
            handle
                .final_output
                .contains("model provider placeholder for coding-default")
        );
        assert!(handle.final_output.contains("\"DelegationCompleted\""));
        assert!(
            handle
                .final_output
                .contains("execute delegated step `knowledge:workspace layout`")
        );
        assert!(
            handle
                .final_output
                .contains("\"originating_request\":\"look up workspace layout\"")
        );

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        let trace_id = resumed.events.iter().find_map(|event| match event {
            ExecutionEvent::PlannerDecisionRecorded {
                trace_id,
                request,
                decision,
                ..
            } if serde_json::from_str::<PlannerContextPacket>(request)
                .ok()
                .is_some_and(|packet| {
                    packet.request == "look up workspace layout"
                        && matches!(packet.observation, PlannerObservation::InitialInput)
                })
                && decision.path == PlannedExecutionPath::Knowledge =>
            {
                Some(trace_id.clone())
            }
            _ => None,
        });
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { trace_id: event_trace_id, instruction, .. }
                if trace_id.is_some()
                    && *event_trace_id == trace_id
                    && instruction == "knowledge:workspace layout"
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::MessageMerged { trace_id: event_trace_id, content, .. }
                if trace_id.is_some()
                    && *event_trace_id == trace_id
                    && content.contains("knowledge placeholder for workspace layout")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::PlannerDecisionRecorded { request, decision, .. }
                if serde_json::from_str::<PlannerContextPacket>(request)
                    .ok()
                    .is_some_and(|packet| {
                        packet.request == "look up workspace layout"
                            && matches!(packet.observation, PlannerObservation::InitialInput)
                    }) && decision.path == PlannedExecutionPath::Knowledge
                    && decision.instruction.as_deref() == Some("knowledge:workspace layout")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, .. } if instruction == "knowledge:workspace layout"
        )));
    }

    #[tokio::test]
    async fn action_prompt_uses_bound_action_provider() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile
            .brain_bindings
            .push("action.placeholder".to_string());

        let handle = runtime
            .start_task(
                "action:plan_step:{\"step\":\"inspect\"}".to_string(),
                profile,
            )
            .await
            .expect("start task");

        assert!(handle.final_output.contains("\"action\": \"plan_step\""));
        assert!(handle.final_output.contains("\"step\": \"inspect\""));
        assert!(handle.final_output.contains("\"status\": \"placeholder\""));
    }

    #[tokio::test]
    async fn resumed_natural_language_can_route_to_action_path() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile
            .brain_bindings
            .push("action.placeholder".to_string());

        let initial = runtime
            .start_task(
                "shell:printf 'first run\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        let continued = runtime
            .continue_session(
                initial.session_id.clone(),
                "run action plan_step".to_string(),
                profile,
            )
            .await
            .expect("continue task");

        assert!(
            continued
                .final_output
                .contains("model provider placeholder for coding-default")
        );
        assert!(continued.final_output.contains("\"ExternalResult\""));
        assert!(continued.final_output.contains("\"kind\":\"action\""));
        assert!(
            continued
                .final_output
                .contains("\"originating_request\":\"run action plan_step\"")
        );

        let resumed = runtime
            .resume_session(&initial.session_id)
            .await
            .expect("resume");
        let trace_id = resumed.events.iter().find_map(|event| match event {
            ExecutionEvent::PlannerDecisionRecorded {
                trace_id,
                request,
                decision,
                ..
            } if serde_json::from_str::<PlannerContextPacket>(request)
                .ok()
                .is_some_and(|packet| {
                    packet.request == "run action plan_step"
                        && matches!(packet.observation, PlannerObservation::ResumedInput { .. })
                })
                && decision.path == PlannedExecutionPath::Action =>
            {
                Some(trace_id.clone())
            }
            _ => None,
        });
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::MessageMerged { trace_id: event_trace_id, content, .. }
                if trace_id.is_some()
                    && *event_trace_id == trace_id
                    && content.contains("\"action\": \"plan_step\"")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::PlannerDecisionRecorded { request, decision, .. }
                if serde_json::from_str::<PlannerContextPacket>(request)
                    .ok()
                    .is_some_and(|packet| {
                        packet.request == "run action plan_step"
                            && matches!(packet.observation, PlannerObservation::ResumedInput { .. })
                    }) && decision.path == PlannedExecutionPath::Action
                    && decision.instruction.as_deref() == Some("action:plan_step:{}")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, .. } if instruction == "action:plan_step:{}"
        )));
    }

    #[tokio::test]
    async fn explicit_knowledge_prompt_fails_without_knowledge_binding() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let error = runtime
            .start_task(
                "knowledge:workspace layout".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect_err("knowledge prompt should fail without binding");

        assert!(
            error
                .to_string()
                .contains("does not provide a knowledge binding")
        );
    }

    #[tokio::test]
    async fn resumed_plain_text_request_can_route_to_last_output_tool_plan() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let initial = runtime
            .start_task(
                "shell:printf 'first run\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        let continued = runtime
            .continue_session(
                initial.session_id.clone(),
                "repeat last output".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("continue task");

        assert!(
            continued
                .final_output
                .contains("model provider placeholder for coding-default")
        );
        assert!(continued.final_output.contains("\"ExternalResult\""));
        assert!(
            continued
                .final_output
                .contains("\"result_summary\":\"first run\"")
        );
        assert!(
            continued
                .final_output
                .contains("\"originating_request\":\"repeat last output\"")
        );

        let resumed = runtime
            .resume_session(&initial.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, .. } if instruction.starts_with("shell:printf '%s\\n' 'first run")
        )));
    }

    #[tokio::test]
    async fn resumed_last_output_replay_treats_output_as_printf_data() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);

        let initial = runtime
            .start_task(
                "shell:printf '%s\\n' 'percent %s \\c keep'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        let continued = runtime
            .continue_session(
                initial.session_id.clone(),
                "repeat last output".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("continue task");

        assert!(
            continued
                .final_output
                .contains("\"result_summary\":\"percent %s \\\\c keep\"")
        );

        let resumed = runtime
            .resume_session(&initial.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, .. }
                if instruction == "shell:printf '%s\\n' 'percent %s \\c keep'"
        )));
    }

    #[tokio::test]
    async fn custom_planner_router_can_override_resumed_routing() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_compaction_hook(Arc::new(HistoryWindowCompactionHook::new(4, 6)))
        .with_planner_router(Arc::new(FixedPlannerRouter {
            instruction: "shell:printf 'router override\\n'".to_string(),
        }));

        let initial = runtime
            .start_task(
                "shell:printf 'first run\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        let continued = runtime
            .continue_session(
                initial.session_id.clone(),
                "anything".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("continue task");

        assert_eq!(continued.final_output.trim(), "router override");

        let resumed = runtime
            .resume_session(&initial.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, .. } if instruction == "shell:printf 'router override\\n'"
        )));
    }

    #[tokio::test]
    async fn disabled_profile_router_skips_resumed_heuristic_routing() {
        let dir = tempdir().expect("tempdir");
        let mut disabled_router_profile = shell_auto_approved_profile();
        disabled_router_profile.planner_router_binding = "disabled".to_string();
        let registry = PlannerRouterRegistry::with_builtins();
        let runtime = runtime_for(&dir).with_planner_router(
            AgentRuntime::planner_router_for_profile(&disabled_router_profile, &registry)
                .expect("resolve planner router"),
        );
        let initial = runtime
            .start_task(
                "shell:printf 'first run\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        let continued = runtime
            .continue_session(
                initial.session_id.clone(),
                "repeat last output".to_string(),
                disabled_router_profile,
            )
            .await
            .expect("continue task");

        assert!(
            continued
                .final_output
                .contains("model provider placeholder for coding-default")
        );
        assert!(
            continued
                .final_output
                .contains("request: repeat last output")
        );
        assert_ne!(continued.final_output.trim(), "first run");

        let resumed = runtime
            .resume_session(&initial.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, .. } if instruction == "repeat last output"
        )));
    }

    #[test]
    fn planner_router_registry_resolves_builtin_binding() {
        let registry = PlannerRouterRegistry::with_builtins();
        assert!(registry.resolve("heuristic").is_ok());
        assert!(registry.resolve("model-backed").is_ok());
        assert!(registry.resolve("disabled").is_ok());
        assert!(registry.resolve("missing").is_err());
    }

    #[test]
    fn capability_registry_validates_builtin_profiles() {
        let registry = CapabilityRegistry::with_builtins();
        let checked_in_coding_profile: AgentProfile =
            serde_json::from_str(include_str!("../../../profiles/coding-default.json"))
                .expect("load checked-in coding profile");
        let checked_in_domain_profile: AgentProfile =
            serde_json::from_str(include_str!("../../../profiles/domain-blank.json"))
                .expect("load checked-in domain profile");

        registry
            .validate_profile(&AgentProfile::coding_default())
            .expect("default coding profile should validate");
        registry
            .validate_profile(&checked_in_coding_profile)
            .expect("checked-in coding profile should validate");
        registry
            .validate_profile(&shell_auto_approved_profile())
            .expect("explicit shell test profile should validate");
        registry
            .validate_profile(&AgentProfile::blank_domain("domain-blank"))
            .expect("domain profile should validate");
        registry
            .validate_profile(&checked_in_domain_profile)
            .expect("checked-in domain profile should validate");
    }

    #[test]
    fn capability_registry_rejects_unknown_brain_binding() {
        let registry = CapabilityRegistry::with_builtins();
        let mut profile = shell_auto_approved_profile();
        profile.brain_bindings = vec!["model.missing".to_string()];

        let error = registry
            .validate_profile(&profile)
            .expect_err("unknown brain binding should fail");
        assert!(
            error
                .to_string()
                .contains("unknown brain binding `model.missing`")
        );
    }

    #[test]
    fn capability_registry_rejects_non_model_planner_brain_binding() {
        let registry = CapabilityRegistry::with_builtins();
        let mut profile = shell_auto_approved_profile();
        profile.planner_brain_binding = Some("knowledge.placeholder".to_string());

        let error = registry
            .validate_profile(&profile)
            .expect_err("non-model planner binding should fail");
        assert!(
            error
                .to_string()
                .contains("must resolve to a model provider")
        );
    }

    #[test]
    fn capability_registry_rejects_unknown_planner_router_binding() {
        let registry = CapabilityRegistry::with_builtins();
        let mut profile = shell_auto_approved_profile();
        profile.planner_router_binding = "planner.missing".to_string();

        let error = registry
            .validate_profile(&profile)
            .expect_err("unknown planner binding should fail");
        assert!(
            error
                .to_string()
                .contains("unknown planner router binding `planner.missing`")
        );
    }

    #[test]
    fn capability_registry_rejects_permission_allowlist_tools_not_enabled() {
        let registry = CapabilityRegistry::with_builtins();
        let mut profile = shell_auto_approved_profile();
        profile.tool_allowlist.retain(|tool| tool != "shell");

        let error = registry
            .validate_profile(&profile)
            .expect_err("permission allowlist must be a subset of tool allowlist");
        assert!(error.to_string().contains(
            "permission allowlist contains tool `shell` that is not enabled in tool_allowlist"
        ));
    }

    #[tokio::test]
    async fn noop_post_turn_hook_preserves_worker_follow_up_behavior() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir)
            .with_planner_router(Arc::new(PostTurnToolStopRouter))
            .with_post_turn_hook(Arc::new(NoopPostTurnHook));

        let handle = runtime
            .start_task(
                "shell:printf 'initial tool\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        assert_eq!(handle.final_output.trim(), "follow-up tool");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, .. }
                if instruction == "shell:printf 'follow-up tool\\n'"
        )));
    }

    #[tokio::test]
    async fn post_turn_hook_can_stop_after_completed_worker_tool_turn() {
        let dir = tempdir().expect("tempdir");
        let hook = Arc::new(RecordingPostTurnHook::new(true));
        let runtime = runtime_for(&dir)
            .with_planner_router(Arc::new(PostTurnToolStopRouter))
            .with_post_turn_hook(hook.clone());

        let handle = runtime
            .start_task(
                "shell:printf 'initial tool\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        assert_eq!(handle.final_output.trim(), "initial tool");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TurnCompleted {
                actor: AgentRole::Worker,
                outcome,
                continue_to_next: false,
                ..
            } if outcome == "completed"
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TurnCompleted {
                actor: AgentRole::Worker,
                outcome,
                continue_to_next: true,
                ..
            } if outcome == "completed"
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, .. }
                if instruction == "shell:printf 'follow-up tool\\n'"
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallRequested { call, .. }
                if call.tool_name == "shell"
                    && call.arguments.to_string().contains("follow-up tool")
        )));
    }

    #[tokio::test]
    async fn post_turn_hook_context_includes_worker_tool_metadata() {
        let dir = tempdir().expect("tempdir");
        let hook = Arc::new(RecordingPostTurnHook::new(false));
        let runtime = runtime_for(&dir)
            .with_planner_router(Arc::new(PostTurnToolStopRouter))
            .with_post_turn_hook(hook.clone());

        let handle = runtime
            .start_task(
                "shell:printf 'initial tool\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallRequested { call, .. } if call.tool_name == "shell"
        )));
        let contexts = hook.snapshot();
        let worker_tool_context = contexts
            .iter()
            .find(|context| {
                context.actor == AgentRole::Worker
                    && context.turn_index == 2
                    && context.outcome == "completed"
                    && context.continue_to_next
                    && context
                        .tool
                        .as_ref()
                        .is_some_and(|tool| tool.tool_name == "shell")
            })
            .unwrap_or_else(|| panic!("worker tool post-turn context: {contexts:?}"));

        assert_eq!(worker_tool_context.actor, AgentRole::Worker);
        assert_eq!(worker_tool_context.turn_index, 2);
        assert_eq!(worker_tool_context.outcome, "completed");
        assert!(worker_tool_context.continue_to_next);
        assert_eq!(worker_tool_context.session_id, handle.session_id);
        assert_eq!(
            worker_tool_context
                .tool
                .as_ref()
                .expect("tool identity")
                .tool_name,
            "shell"
        );
    }

    #[tokio::test]
    async fn post_turn_command_queue_can_cancel_session_before_follow_up_turn_is_consumed() {
        let dir = tempdir().expect("tempdir");
        let reason = "post-turn hook cancel";
        let hook = Arc::new(DispatchingCancelSessionPostTurnHook::new(reason));
        let runtime = runtime_for(&dir)
            .with_compaction_hook(Arc::new(HistoryWindowCompactionHook::new(1, 1)))
            .with_planner_router(Arc::new(PostTurnToolStopRouter))
            .with_post_turn_hook(hook.clone());

        let handle = runtime
            .start_task(
                "shell:printf 'initial tool\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        assert_eq!(handle.state, ExecutionState::Cancelled);
        assert_eq!(handle.final_output, format!("session cancelled: {reason}"));
        assert!(
            runtime
                .session_command_queues
                .lock()
                .expect("session command queues")
                .is_empty()
        );

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        let snapshot = resumed.latest_snapshot.as_ref().expect("snapshot");
        assert_eq!(snapshot.state, ExecutionState::Cancelled);
        assert_eq!(snapshot.turns_completed, 2);
        assert_eq!(
            snapshot.turns_completed,
            resumed
                .events
                .iter()
                .filter(|event| matches!(event, ExecutionEvent::TurnCompleted { .. }))
                .count() as u32
        );
        assert_eq!(
            snapshot.last_compaction_seq,
            resumed
                .latest_compaction
                .as_ref()
                .map(|compaction| compaction.seq)
        );
        assert!(snapshot.last_compaction_seq.is_some());
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TurnCompleted {
                actor: AgentRole::Worker,
                outcome,
                continue_to_next: false,
                ..
            } if outcome == "completed"
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::SessionCancelled { reason: cancelled_reason }
                if cancelled_reason == reason
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, .. }
                if instruction == "shell:printf 'follow-up tool\\n'"
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallRequested { call, .. }
                if call.tool_name == "shell"
                    && call.arguments.to_string().contains("follow-up tool")
        )));

        let control_request = runtime
            .inspect_control_request(&handle.session_id)
            .await
            .expect("inspect control request")
            .expect("cancel control request");
        assert_eq!(control_request.kind, ControlRequestKind::SessionCancel);
        assert_eq!(control_request.state, ControlRequestState::Resolved);
        assert_eq!(control_request.target.session_id, handle.session_id);
        assert_eq!(control_request.target.task_id, Some(handle.task_id.clone()));
        assert_eq!(
            control_request.summary,
            Some(ControlRequestResolutionSummary::Cancelled {
                reason: Some(reason.to_string()),
            })
        );

        let contexts = hook.snapshot();
        assert!(contexts.iter().any(|context| {
            context.session_id == handle.session_id
                && context.actor == AgentRole::Worker
                && context.outcome == "completed"
                && context
                    .tool
                    .as_ref()
                    .is_some_and(|tool| tool.tool_name == "shell")
        }));
    }

    #[tokio::test]
    async fn post_turn_command_queue_drains_once_and_clears_session_local_state() {
        let dir = tempdir().expect("tempdir");
        let reason = "post-turn hook cancel";
        let runtime = runtime_for(&dir)
            .with_planner_router(Arc::new(PostTurnToolStopRouter))
            .with_post_turn_hook(Arc::new(DispatchingCancelSessionPostTurnHook::new(reason)));

        let handle = runtime
            .start_task(
                "shell:printf 'initial tool\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert_eq!(
            resumed
                .events
                .iter()
                .filter(|event| matches!(
                    event,
                    ExecutionEvent::SessionCancelled { reason: cancelled_reason }
                        if cancelled_reason == reason
                ))
                .count(),
            1
        );
        assert!(
            runtime
                .session_command_queues
                .lock()
                .expect("session command queues")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn deferred_live_cancel_drains_at_next_post_turn_boundary_before_follow_up_turn_is_consumed()
     {
        let dir = tempdir().expect("tempdir");
        let runtime =
            Arc::new(runtime_for(&dir).with_planner_router(Arc::new(PostTurnToolStopRouter)));
        let session_id = SessionId("deferred-live-cancel-boundary".to_string());

        let started = runtime
            .start_task_live_with_session_id(
                session_id.clone(),
                "shell:printf 'initial tool\\n'; sleep 1".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start live task");

        let mut observed_started = false;
        for _ in 0..20 {
            let resumed = runtime
                .resume_session(&session_id)
                .await
                .expect("resume while live session is running");
            observed_started = resumed.events.iter().any(|event| {
                matches!(
                    event,
                    ExecutionEvent::ToolCallStdoutChunk { chunk, .. } if chunk == "initial tool\n"
                )
            });
            if observed_started {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(
            observed_started,
            "deferred-cancel live run should become observable"
        );

        let reason = "deferred live cancel";
        runtime
            .cancel_after_current_turn(&started.live, reason.to_string())
            .expect("queue deferred live cancel");

        let finished = started.completion.await.expect("join").expect("run result");
        assert_eq!(finished.state, ExecutionState::Cancelled);
        assert_eq!(
            finished.final_output,
            format!("session cancelled: {reason}")
        );

        let resumed = runtime.resume_session(&session_id).await.expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TurnCompleted {
                actor: AgentRole::Worker,
                outcome,
                continue_to_next: false,
                ..
            } if outcome == "completed"
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TurnCompleted {
                actor: AgentRole::Worker,
                outcome,
                continue_to_next: true,
                ..
            } if outcome == "completed"
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::SessionCancelled { reason: cancelled_reason }
                if cancelled_reason == reason
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, .. }
                if instruction == "shell:printf 'follow-up tool\\n'"
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallRequested { call, .. }
                if call.tool_name == "shell"
                    && call.arguments.to_string().contains("follow-up tool")
        )));
    }

    #[tokio::test]
    async fn deferred_live_cancel_projects_same_resolved_control_request_as_immediate_cancel() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            Arc::new(runtime_for(&dir).with_planner_router(Arc::new(PostTurnToolStopRouter)));
        let reason = "same cancel projection";

        let deferred_session_id = SessionId("deferred-live-cancel-control-request".to_string());
        let deferred = runtime
            .start_task_live_with_session_id(
                deferred_session_id.clone(),
                "shell:printf 'initial tool\\n'; sleep 1".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start deferred live task");

        let mut observed_deferred = false;
        for _ in 0..20 {
            let resumed = runtime
                .resume_session(&deferred_session_id)
                .await
                .expect("resume deferred live session");
            observed_deferred = resumed.events.iter().any(|event| {
                matches!(
                    event,
                    ExecutionEvent::ToolCallStdoutChunk { chunk, .. } if chunk == "initial tool\n"
                )
            });
            if observed_deferred {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(
            observed_deferred,
            "deferred live session should become observable"
        );

        runtime
            .cancel_after_current_turn(&deferred.live, reason.to_string())
            .expect("queue deferred live cancel");
        let deferred_finished = deferred
            .completion
            .await
            .expect("join")
            .expect("run result");
        let deferred_request = assert_session_cancel_control_request(
            &runtime,
            &deferred_session_id,
            &deferred_finished.task_id,
            reason,
        )
        .await;

        let immediate_session_id = SessionId("immediate-live-cancel-control-request".to_string());
        let immediate = runtime
            .start_task_live_with_session_id(
                immediate_session_id.clone(),
                "shell:printf 'started\\n'; sleep 1".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start immediate live task");

        let mut observed_immediate = false;
        for _ in 0..20 {
            let resumed = runtime
                .resume_session(&immediate_session_id)
                .await
                .expect("resume immediate live session");
            observed_immediate = resumed.events.iter().any(|event| {
                matches!(
                    event,
                    ExecutionEvent::ToolCallStdoutChunk { chunk, .. } if chunk == "started\n"
                )
            });
            if observed_immediate {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(
            observed_immediate,
            "immediate live session should become observable"
        );

        runtime
            .interrupt_live_session(&immediate.live, reason.to_string())
            .await
            .expect("interrupt live session");
        let immediate_finished = immediate
            .completion
            .await
            .expect("join")
            .expect("run result");
        let immediate_request = assert_session_cancel_control_request(
            &runtime,
            &immediate_session_id,
            &immediate_finished.task_id,
            reason,
        )
        .await;

        assert_eq!(deferred_request.kind, immediate_request.kind);
        assert_eq!(deferred_request.state, immediate_request.state);
        assert_eq!(deferred_request.summary, immediate_request.summary);
    }

    #[test]
    fn deferred_live_cancel_coalesces_same_generation_requests_before_boundary() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId("deferred-live-cancel-coalesce-before-boundary".to_string());
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);
        let live_handle = LiveSessionHandle {
            session_id: session_id.clone(),
            task_id,
            generation: lease.generation,
        };

        let first_reason = "first deferred cancel";
        let second_reason = "second deferred cancel";
        runtime
            .cancel_after_current_turn(&live_handle, first_reason.to_string())
            .expect("queue first deferred live cancel");
        runtime
            .cancel_after_current_turn(&live_handle, second_reason.to_string())
            .expect("coalesce second deferred live cancel");

        let queued = runtime
            .session_command_queues
            .lock()
            .expect("session command queues");
        let queue = queued
            .get(&AgentRuntime::session_command_queue_key(&session_id, lease))
            .expect("generation queue should exist");
        assert_eq!(
            queue.len(),
            1,
            "same-generation deferred cancels should coalesce into one queued command"
        );
        let Some(RuntimeCommand::CancelSession(command)) = queue.front() else {
            panic!("expected queued deferred cancel command");
        };
        assert_eq!(command.reason, first_reason);

        drop(queued);
        runtime.unregister_live_session(&session_id, lease);
    }

    #[tokio::test]
    async fn deferred_live_cancel_same_generation_duplicates_preserve_single_resolution_summary() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            Arc::new(runtime_for(&dir).with_planner_router(Arc::new(PostTurnToolStopRouter)));
        let session_id = SessionId("deferred-live-cancel-single-resolution-summary".to_string());

        let started = runtime
            .start_task_live_with_session_id(
                session_id.clone(),
                "shell:printf 'initial tool\\n'; sleep 1".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start live task");

        let mut observed_started = false;
        for _ in 0..20 {
            let resumed = runtime
                .resume_session(&session_id)
                .await
                .expect("resume while live session is running");
            observed_started = resumed.events.iter().any(|event| {
                matches!(
                    event,
                    ExecutionEvent::ToolCallStdoutChunk { chunk, .. } if chunk == "initial tool\n"
                )
            });
            if observed_started {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(
            observed_started,
            "deferred-cancel live run should become observable"
        );

        let first_reason = "first deferred cancel";
        let second_reason = "second deferred cancel";
        runtime
            .cancel_after_current_turn(&started.live, first_reason.to_string())
            .expect("queue first deferred live cancel");
        runtime
            .cancel_after_current_turn(&started.live, second_reason.to_string())
            .expect("coalesce second deferred live cancel");

        let finished = started.completion.await.expect("join").expect("run result");
        assert_eq!(finished.state, ExecutionState::Cancelled);
        assert_eq!(
            finished.final_output,
            format!("session cancelled: {first_reason}")
        );

        let resumed = runtime.resume_session(&session_id).await.expect("resume");
        assert_eq!(
            resumed
                .events
                .iter()
                .filter(|event| matches!(
                    event,
                    ExecutionEvent::SessionCancelled { reason }
                        if reason == first_reason || reason == second_reason
                ))
                .count(),
            1
        );
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::SessionCancelled { reason } if reason == first_reason
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::SessionCancelled { reason } if reason == second_reason
        )));
        let control_request = runtime
            .inspect_control_request(&session_id)
            .await
            .expect("inspect control request")
            .expect("cancel control request");
        assert_eq!(
            control_request.summary,
            Some(ControlRequestResolutionSummary::Cancelled {
                reason: Some(first_reason.to_string()),
            })
        );
        assert!(
            runtime
                .session_command_queues
                .lock()
                .expect("session command queues")
                .is_empty()
        );
    }

    #[test]
    fn stale_live_handle_cannot_queue_deferred_cancel_for_newer_generation() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId("stale-deferred-live-handle".to_string());
        let first_task_id = TaskId::new();
        let second_task_id = TaskId::new();
        let first_lease = runtime.register_live_session(&session_id, &first_task_id);
        let stale_handle = LiveSessionHandle {
            session_id: session_id.clone(),
            task_id: first_task_id,
            generation: first_lease.generation,
        };

        let second_lease = runtime.register_live_session(&session_id, &second_task_id);
        let current_handle = LiveSessionHandle {
            session_id: session_id.clone(),
            task_id: second_task_id.clone(),
            generation: second_lease.generation,
        };

        let error = runtime
            .cancel_after_current_turn(&stale_handle, "stale deferred cancel".to_string())
            .expect_err("stale live handle should not queue deferred cancel");
        assert!(
            error
                .to_string()
                .contains("cannot queue deferred cancel for stale live session handle")
        );
        assert!(
            runtime
                .pop_next_live_session_command(&session_id, first_lease)
                .is_none()
        );
        assert!(
            runtime
                .pop_next_live_session_command(&session_id, second_lease)
                .is_none()
        );

        runtime
            .cancel_after_current_turn(&current_handle, "current deferred cancel".to_string())
            .expect("current live handle can queue deferred cancel");
        let Some(RuntimeCommand::CancelSession(command)) =
            runtime.pop_next_live_session_command(&session_id, second_lease)
        else {
            panic!("expected current generation deferred cancel command");
        };
        assert_eq!(command.reason, "current deferred cancel");
        runtime.unregister_live_session(&session_id, second_lease);
    }

    #[test]
    fn older_generation_pending_deferred_cancel_does_not_block_new_generation_enqueue() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId("deferred-live-cancel-generation-isolation".to_string());
        let first_task_id = TaskId::new();
        let first_lease = runtime.register_live_session(&session_id, &first_task_id);
        let first_handle = LiveSessionHandle {
            session_id: session_id.clone(),
            task_id: first_task_id,
            generation: first_lease.generation,
        };
        runtime
            .cancel_after_current_turn(&first_handle, "older generation command".to_string())
            .expect("queue older generation deferred cancel");

        let second_task_id = TaskId::new();
        let second_lease = runtime.register_live_session(&session_id, &second_task_id);
        let second_handle = LiveSessionHandle {
            session_id: session_id.clone(),
            task_id: second_task_id,
            generation: second_lease.generation,
        };
        runtime
            .cancel_after_current_turn(&second_handle, "newer generation command".to_string())
            .expect("queue newer generation deferred cancel");

        let Some(RuntimeCommand::CancelSession(newer_command)) =
            runtime.pop_next_live_session_command(&session_id, second_lease)
        else {
            panic!("expected current generation deferred cancel");
        };
        assert_eq!(newer_command.reason, "newer generation command");
        let Some(RuntimeCommand::CancelSession(older_command)) =
            runtime.pop_next_live_session_command(&session_id, first_lease)
        else {
            panic!("expected older generation deferred cancel");
        };
        assert_eq!(older_command.reason, "older generation command");

        runtime.unregister_live_session(&session_id, second_lease);
    }

    #[test]
    fn deferred_live_cancel_does_not_report_success_if_live_generation_unregistered_before_enqueue()
    {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId("deferred-live-cancel-admission-race".to_string());
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);
        let live_handle = LiveSessionHandle {
            session_id: session_id.clone(),
            task_id,
            generation: lease.generation,
        };

        install_deferred_live_session_command_admission_test_hook(
            session_id.clone(),
            DeferredLiveSessionCommandAdmissionTestAction::UnregisterCurrent,
        );

        let error = runtime
            .cancel_after_current_turn(&live_handle, "lost live generation".to_string())
            .expect_err("stale deferred cancel admission should fail");
        assert!(
            error
                .to_string()
                .contains("cannot queue deferred cancel for stale live session handle")
        );
        assert!(matches!(
            runtime.inspect_live_session(&session_id),
            LiveSessionAttachResult::NotLive
        ));
        assert!(
            runtime
                .pop_next_live_session_command(&session_id, lease)
                .is_none(),
            "no orphaned queued command should remain for the unregistered generation"
        );
        assert!(
            runtime
                .session_command_queues
                .lock()
                .expect("session command queues")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn deferred_live_cancel_clears_generation_local_queue_after_finalize() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            Arc::new(runtime_for(&dir).with_planner_router(Arc::new(PostTurnToolStopRouter)));
        let session_id = SessionId("deferred-live-cancel-queue-cleanup".to_string());

        let started = runtime
            .start_task_live_with_session_id(
                session_id.clone(),
                "shell:printf 'initial tool\\n'; sleep 1".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start live task");

        let mut observed_started = false;
        for _ in 0..100 {
            let resumed = runtime
                .resume_session(&session_id)
                .await
                .expect("resume while deferred live session is running");
            observed_started = resumed.events.iter().any(|event| {
                matches!(
                    event,
                    ExecutionEvent::ToolCallStdoutChunk { chunk, .. } if chunk == "initial tool\n"
                )
            });
            if observed_started {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(
            observed_started,
            "deferred live session should become observable"
        );

        runtime
            .cancel_after_current_turn(&started.live, "queue cleanup".to_string())
            .expect("queue deferred cancel");
        started.completion.await.expect("join").expect("run result");

        assert!(
            runtime
                .session_command_queues
                .lock()
                .expect("session command queues")
                .is_empty()
        );
        assert!(
            runtime
                .pop_next_live_session_command(
                    &session_id,
                    LiveSessionLease {
                        generation: started.live.generation,
                    },
                )
                .is_none()
        );
    }

    #[tokio::test]
    async fn deferred_live_cancel_arriving_during_post_turn_boundary_keeps_worker_turn_stopped() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            Arc::new(runtime_for(&dir).with_planner_router(Arc::new(PostTurnToolStopRouter)));
        let session_id = SessionId("deferred-live-cancel-late-boundary-race".to_string());

        let started = runtime
            .start_task_live_with_session_id(
                session_id.clone(),
                "shell:printf 'initial tool\\n'; sleep 1".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start live task");

        let mut observed_started = false;
        for _ in 0..100 {
            let resumed = runtime
                .resume_session(&session_id)
                .await
                .expect("resume while deferred live session is running");
            observed_started = resumed.events.iter().any(|event| {
                matches!(
                    event,
                    ExecutionEvent::ToolCallStdoutChunk { chunk, .. } if chunk == "initial tool\n"
                )
            });
            if observed_started {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(
            observed_started,
            "deferred live session should become observable"
        );

        let (observed_boundary, release_boundary) =
            install_live_session_command_boundary_test_hook(session_id.clone());
        let reason = "late deferred live cancel";
        let runtime_for_enqueue = runtime.clone();
        let live_handle = started.live.clone();
        let boundary_enqueue = tokio::spawn(async move {
            observed_boundary.notified().await;
            runtime_for_enqueue
                .cancel_after_current_turn(&live_handle, reason.to_string())
                .expect("queue deferred cancel during boundary");
            release_boundary.notify_waiters();
        });

        let finished = started.completion.await.expect("join").expect("run result");
        boundary_enqueue.await.expect("boundary enqueue task");
        clear_live_session_command_boundary_test_hook(&session_id);

        assert_eq!(finished.state, ExecutionState::Cancelled);
        assert_eq!(
            finished.final_output,
            format!("session cancelled: {reason}")
        );

        let resumed = runtime.resume_session(&session_id).await.expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TurnCompleted {
                actor: AgentRole::Worker,
                outcome,
                continue_to_next: false,
                ..
            } if outcome == "completed"
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TurnCompleted {
                actor: AgentRole::Worker,
                outcome,
                continue_to_next: true,
                ..
            } if outcome == "completed"
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::SessionCancelled { reason: cancelled_reason }
                if cancelled_reason == reason
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, .. }
                if instruction == "shell:printf 'follow-up tool\\n'"
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallRequested { call, .. }
                if call.tool_name == "shell"
                    && call.arguments.to_string().contains("follow-up tool")
        )));
    }

    #[tokio::test]
    async fn deferred_live_cancel_arriving_during_boundary_coalesces_without_residue() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            Arc::new(runtime_for(&dir).with_planner_router(Arc::new(PostTurnToolStopRouter)));
        let session_id = SessionId("deferred-live-cancel-late-boundary-coalesce".to_string());

        let started = runtime
            .start_task_live_with_session_id(
                session_id.clone(),
                "shell:printf 'initial tool\\n'; sleep 1".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start live task");

        let mut observed_started = false;
        for _ in 0..20 {
            let resumed = runtime
                .resume_session(&session_id)
                .await
                .expect("resume while deferred live session is running");
            observed_started = resumed.events.iter().any(|event| {
                matches!(
                    event,
                    ExecutionEvent::ToolCallStdoutChunk { chunk, .. } if chunk == "initial tool\n"
                )
            });
            if observed_started {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(
            observed_started,
            "deferred live session should become observable"
        );

        let first_reason = "first late deferred live cancel";
        let second_reason = "second late deferred live cancel";
        runtime
            .cancel_after_current_turn(&started.live, first_reason.to_string())
            .expect("queue first deferred cancel");

        let (observed_cancel_resolution, release_cancel_resolution) =
            install_session_cancel_resolution_test_hook(session_id.clone());
        let runtime_for_enqueue = runtime.clone();
        let live_handle = started.live.clone();
        let completion = started.completion;
        let finish_task = tokio::spawn(async move { completion.await.expect("join") });

        observed_cancel_resolution.notified().await;
        runtime_for_enqueue
            .cancel_after_current_turn(&live_handle, second_reason.to_string())
            .expect("coalesce second deferred cancel during boundary drain");
        assert!(
            runtime
                .session_command_queues
                .lock()
                .expect("session command queues")
                .get(&AgentRuntime::session_command_queue_key(
                    &session_id,
                    LiveSessionLease {
                        generation: started.live.generation,
                    },
                ))
                .is_none(),
            "coalesced late deferred cancel should not leave a second queued command"
        );
        release_cancel_resolution.notify_waiters();

        let finished = finish_task.await.expect("finish task").expect("run result");
        clear_session_cancel_resolution_test_hook(&session_id);

        assert_eq!(finished.state, ExecutionState::Cancelled);
        assert_eq!(
            finished.final_output,
            format!("session cancelled: {first_reason}")
        );

        let resumed = runtime.resume_session(&session_id).await.expect("resume");
        assert_eq!(
            resumed
                .events
                .iter()
                .filter(|event| matches!(
                    event,
                    ExecutionEvent::SessionCancelled { reason }
                        if reason == first_reason || reason == second_reason
                ))
                .count(),
            1
        );
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::SessionCancelled { reason } if reason == first_reason
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::SessionCancelled { reason } if reason == second_reason
        )));
        let control_request = runtime
            .inspect_control_request(&session_id)
            .await
            .expect("inspect control request")
            .expect("cancel control request");
        assert_eq!(
            control_request.summary,
            Some(ControlRequestResolutionSummary::Cancelled {
                reason: Some(first_reason.to_string()),
            })
        );
        assert!(
            runtime
                .session_command_queues
                .lock()
                .expect("session command queues")
                .is_empty()
        );
        assert!(
            runtime
                .pop_next_live_session_command(
                    &session_id,
                    LiveSessionLease {
                        generation: started.live.generation,
                    },
                )
                .is_none()
        );
    }

    #[tokio::test]
    async fn attached_reconnect_deferred_cancel_drains_at_next_boundary_before_follow_up_turn() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            Arc::new(runtime_for(&dir).with_planner_router(Arc::new(PostTurnToolStopRouter)));
        let session_id = SessionId("attached-reconnect-deferred-cancel-success".to_string());

        let started = runtime
            .start_task_live_with_session_id(
                session_id.clone(),
                "shell:printf 'initial tool\\n'; sleep 1".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start live task");
        let attached = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("attach reconnect");
        let AttachReconnectAttemptResult::Attached(attached) = attached else {
            panic!("expected attached reconnect handle");
        };

        let mut observed_started = false;
        for _ in 0..50 {
            let resumed = runtime
                .resume_session(&session_id)
                .await
                .expect("resume while attached deferred cancel is running");
            observed_started = resumed.events.iter().any(|event| {
                matches!(
                    event,
                    ExecutionEvent::ToolCallStdoutChunk { chunk, .. } if chunk == "initial tool\n"
                )
            });
            if observed_started {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(observed_started, "live session should become observable");

        let reason = "attached deferred cancel";
        runtime
            .cancel_attached_reconnect_after_current_turn(&attached, reason.to_string())
            .expect("queue attached reconnect deferred cancel");

        let finished = started.completion.await.expect("join").expect("run result");
        assert_eq!(finished.state, ExecutionState::Cancelled);
        assert_eq!(
            finished.final_output,
            format!("session cancelled: {reason}")
        );

        let resumed = runtime.resume_session(&session_id).await.expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::SessionCancelled { reason: cancelled_reason }
                if cancelled_reason == reason
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, .. }
                if instruction == "shell:printf 'follow-up tool\\n'"
        )));
    }

    #[tokio::test]
    async fn released_attached_reconnect_handle_cannot_queue_deferred_cancel_or_leave_orphan_queue()
    {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId("released-attached-reconnect-deferred-cancel".to_string());
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        let attached = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("attach reconnect");
        let AttachReconnectAttemptResult::Attached(attached) = attached else {
            panic!("expected attached reconnect handle");
        };
        assert!(runtime.release_attach_reconnect_claim(&attached.claim));

        let error = runtime
            .cancel_attached_reconnect_after_current_turn(
                &attached,
                "released reconnect deferred cancel".to_string(),
            )
            .expect_err("released reconnect claim should not queue deferred cancel");
        assert!(
            error
                .to_string()
                .contains("cannot queue deferred cancel without current reconnect ownership")
        );
        assert!(
            runtime
                .pop_next_live_session_command(&session_id, lease)
                .is_none(),
            "released claim must not leave an orphaned queued command"
        );
        assert!(
            runtime
                .session_command_queues
                .lock()
                .expect("session command queues")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn older_same_generation_claim_cannot_queue_deferred_cancel_after_reclaim() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId("older-same-generation-attached-deferred-cancel".to_string());
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);

        let first = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("first attach reconnect");
        let AttachReconnectAttemptResult::Attached(first_handle) = first else {
            panic!("expected first attached reconnect handle");
        };
        assert!(runtime.release_attach_reconnect_claim(&first_handle.claim));

        let second = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("second attach reconnect");
        let AttachReconnectAttemptResult::Attached(second_handle) = second else {
            panic!("expected second attached reconnect handle");
        };

        let error = runtime
            .cancel_attached_reconnect_after_current_turn(
                &first_handle,
                "older reconnect deferred cancel".to_string(),
            )
            .expect_err("older claim should not queue deferred cancel");
        assert!(
            error
                .to_string()
                .contains("cannot queue deferred cancel without current reconnect ownership")
        );

        runtime
            .cancel_attached_reconnect_after_current_turn(
                &second_handle,
                "current reconnect deferred cancel".to_string(),
            )
            .expect("current claim queues deferred cancel");
        let Some(RuntimeCommand::CancelSession(command)) =
            runtime.pop_next_live_session_command(&session_id, lease)
        else {
            panic!("expected queued deferred cancel command");
        };
        assert_eq!(command.reason, "current reconnect deferred cancel");
    }

    #[tokio::test]
    async fn attached_reconnect_deferred_cancel_coalesces_with_existing_live_handle_cancel() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId("attached-reconnect-deferred-cancel-coalesces".to_string());
        let task_id = TaskId::new();
        let lease = runtime.register_live_session(&session_id, &task_id);
        let live_handle = LiveSessionHandle {
            session_id: session_id.clone(),
            task_id,
            generation: lease.generation,
        };

        let attached = runtime
            .attach_reconnect_session(&session_id)
            .await
            .expect("attach reconnect");
        let AttachReconnectAttemptResult::Attached(attached) = attached else {
            panic!("expected attached reconnect handle");
        };

        runtime
            .cancel_after_current_turn(&live_handle, "live deferred cancel".to_string())
            .expect("queue deferred cancel via live handle");
        runtime
            .cancel_attached_reconnect_after_current_turn(
                &attached,
                "attached deferred cancel".to_string(),
            )
            .expect("coalesce attached deferred cancel");

        let queued = runtime
            .session_command_queues
            .lock()
            .expect("session command queues");
        let queue = queued
            .get(&AgentRuntime::session_command_queue_key(&session_id, lease))
            .expect("generation queue should exist");
        assert_eq!(
            queue.len(),
            1,
            "deferred cancels should coalesce per generation"
        );
        let Some(RuntimeCommand::CancelSession(command)) = queue.front() else {
            panic!("expected queued deferred cancel command");
        };
        assert_eq!(command.reason, "live deferred cancel");
    }

    #[test]
    fn stale_generation_command_queue_does_not_leak_into_newer_generation() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let first_task_id = TaskId::new();
        let second_task_id = TaskId::new();
        let first_lease = runtime.register_live_session(&session_id, &first_task_id);

        runtime.enqueue_live_session_command(
            &session_id,
            first_lease,
            RuntimeCommand::cancel_session(
                session_id.clone(),
                "older generation command".to_string(),
            ),
        );

        let second_lease = runtime.register_live_session(&session_id, &second_task_id);
        runtime.enqueue_live_session_command(
            &session_id,
            second_lease,
            RuntimeCommand::cancel_session(
                session_id.clone(),
                "newer generation command".to_string(),
            ),
        );

        runtime.unregister_live_session(&session_id, first_lease);

        let Some(RuntimeCommand::CancelSession(command)) =
            runtime.pop_next_live_session_command(&session_id, second_lease)
        else {
            panic!("expected current live generation command");
        };
        assert_eq!(command.reason, "newer generation command");
        let Some(RuntimeCommand::CancelSession(command)) =
            runtime.pop_next_live_session_command(&session_id, first_lease)
        else {
            panic!("expected stale generation command to remain isolated");
        };
        assert_eq!(command.reason, "older generation command");

        runtime.unregister_live_session(&session_id, second_lease);
    }

    #[test]
    fn current_generation_command_queue_cleanup_keeps_older_generation_queue_isolated() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let session_id = SessionId::new();
        let first_task_id = TaskId::new();
        let second_task_id = TaskId::new();
        let first_lease = runtime.register_live_session(&session_id, &first_task_id);
        let second_lease = runtime.register_live_session(&session_id, &second_task_id);

        runtime.enqueue_live_session_command(
            &session_id,
            first_lease,
            RuntimeCommand::cancel_session(
                session_id.clone(),
                "older generation command".to_string(),
            ),
        );
        runtime.enqueue_live_session_command(
            &session_id,
            second_lease,
            RuntimeCommand::cancel_session(
                session_id.clone(),
                "newer generation command".to_string(),
            ),
        );

        runtime.unregister_live_session(&session_id, second_lease);

        assert!(
            runtime
                .pop_next_live_session_command(&session_id, second_lease)
                .is_none(),
            "newer generation cleanup should clear only its own queue"
        );
        let Some(RuntimeCommand::CancelSession(command)) =
            runtime.pop_next_live_session_command(&session_id, first_lease)
        else {
            panic!("expected older generation queue to survive newer cleanup");
        };
        assert_eq!(command.reason, "older generation command");

        runtime.unregister_live_session(&session_id, first_lease);
    }

    #[tokio::test]
    async fn post_turn_hook_error_finalizes_failed_session_and_clears_live_state() {
        let dir = tempdir().expect("tempdir");
        let runtime = Arc::new(
            runtime_for(&dir)
                .with_planner_router(Arc::new(PostTurnToolStopRouter))
                .with_post_turn_hook(Arc::new(FailingPostTurnHook)),
        );

        let started = runtime
            .start_task_live(
                "shell:printf 'initial tool\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start live task");
        let session_id = started.live.session_id.clone();

        let finished = started.completion.await.expect("join").expect("run result");
        assert_eq!(finished.state, ExecutionState::Failed);
        assert!(finished.final_output.contains("initial tool"));
        assert!(
            finished
                .final_output
                .contains("post-turn hook failed: test post-turn hook failure")
        );
        assert!(matches!(
            runtime.inspect_live_session(&session_id),
            LiveSessionAttachResult::NotLive
        ));

        let resumed = runtime.resume_session(&session_id).await.expect("resume");
        assert_eq!(
            resumed
                .latest_snapshot
                .as_ref()
                .map(|snapshot| &snapshot.state),
            Some(&ExecutionState::Failed)
        );
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TurnCompleted {
                actor: AgentRole::Worker,
                outcome,
                continue_to_next: false,
                ..
            } if outcome == "completed"
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TurnCompleted {
                actor: AgentRole::Worker,
                outcome,
                continue_to_next: true,
                ..
            } if outcome == "completed"
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::SessionCompleted { final_output }
                if final_output.contains("post-turn hook failed: test post-turn hook failure")
        )));
    }

    #[tokio::test]
    async fn tool_success_can_trigger_replanning_follow_up_turn() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            runtime_for(&dir).with_planner_router(Arc::new(ReplanningTestRouter::default()));

        let handle = runtime
            .start_task(
                "shell:printf 'initial tool\\n'".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        assert_eq!(handle.final_output.trim(), "follow-up tool");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        let follow_up_call_id = resumed
            .events
            .iter()
            .find_map(|event| match event {
                ExecutionEvent::ToolCallRequested { call, .. }
                    if call.tool_name == "shell"
                        && call.arguments.to_string().contains("follow-up tool") =>
                {
                    Some(call.id.clone())
                }
                _ => None,
            })
            .expect("follow-up shell tool call should be requested");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallRequested { call, .. }
                if call.tool_name == "shell"
                    && call.arguments.to_string().contains("follow-up tool")
                    && call.id == follow_up_call_id
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallApproved { call_id, .. } if *call_id == follow_up_call_id
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallStarted { call_id, tool_name, .. }
                if *call_id == follow_up_call_id && tool_name == "shell"
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallStdoutChunk { call_id, chunk, .. }
                if *call_id == follow_up_call_id && chunk.contains("follow-up tool")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallCompleted { call_id, result, .. }
                if *call_id == follow_up_call_id
                    && result.success
                    && result
                        .output
                        .get("stdout")
                        .and_then(|value| value.as_str())
                        .is_some_and(|stdout| stdout.contains("follow-up tool"))
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorObservationRecorded {
                observation: PlannerObservation::ExternalResult(
                    ExternalObservationRequest {
                        kind,
                        tool_name: Some(tool_name),
                        result_summary,
                        ..
                    },
                ),
                ..
            } if kind == "tool"
                && tool_name == "shell"
                && result_summary.contains("follow-up tool")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::PlannerDecisionRecorded { request, .. }
                if serde_json::from_str::<PlannerContextPacket>(request)
                    .ok()
                    .is_some_and(|packet| {
                        matches!(packet.observation, PlannerObservation::ExternalResult(_))
                            && packet.request == "shell:printf 'initial tool\\n'"
                            && packet.originating_request.as_deref()
                                == Some("shell:printf 'initial tool\\n'")
                    })
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, .. }
                if instruction == "shell:printf 'follow-up tool\\n'"
        )));
    }

    #[tokio::test]
    async fn tool_failure_can_trigger_replanning_when_critic_is_disabled() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            runtime_for(&dir).with_planner_router(Arc::new(ReplanningTestRouter::default()));
        let mut profile = shell_auto_approved_profile();
        profile.sub_agent_policy.critic_review_mode = CriticReviewMode::Never;

        let handle = runtime
            .start_task("shell:false".to_string(), profile)
            .await
            .expect("start task");

        assert_eq!(handle.final_output.trim(), "tool failure recovery");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallFailed { error, .. }
                if error.kind == ToolErrorKind::ExecutionFailed
                    && error.message.contains("shell command failed")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorObservationRecorded {
                observation: PlannerObservation::ToolFailure(ToolFailureObservation {
                    failure_kind,
                    recovery_class: Some(RecoveryClass::ToolExecution),
                    tool_name: Some(tool_name),
                    error_kind: Some(error_kind),
                    error_message,
                    ..
                }),
                ..
            } if failure_kind == "tool"
                && tool_name == "shell"
                && *error_kind == ToolErrorKind::ExecutionFailed
                && error_message.contains("tool execution failed")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, reason, .. }
                if instruction == "shell:printf 'tool failure recovery\\n'"
                    && reason.contains("replan after tool failure")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::PlannerDecisionRecorded { request, .. }
                if serde_json::from_str::<PlannerContextPacket>(request)
                    .ok()
                    .is_some_and(|packet| {
                        matches!(
                            packet.observation,
                            PlannerObservation::ToolFailure(ToolFailureObservation {
                                tool_name: Some(ref tool_name),
                                recovery_class: Some(RecoveryClass::ToolExecution),
                                error_kind: Some(ToolErrorKind::ExecutionFailed),
                                ..
                            }) if tool_name == "shell"
                        )
            })
        )));
    }

    #[tokio::test]
    async fn planner_exhaustion_after_tool_failure_records_recovery_class() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            runtime_for(&dir).with_planner_router(Arc::new(ReplanningTestRouter::default()));
        let mut profile = shell_auto_approved_profile();
        profile.sub_agent_policy.critic_review_mode = CriticReviewMode::Never;
        profile.control_plane_policy.max_planner_rounds = 0;

        let handle = runtime
            .start_task("shell:false".to_string(), profile)
            .await
            .expect("start task");

        assert_eq!(handle.state, ExecutionState::Failed);
        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorObservationRecorded {
                observation: PlannerObservation::ToolFailure(ToolFailureObservation {
                    recovery_class: Some(RecoveryClass::ToolExecution),
                    ..
                }),
                control_plane_budget,
                ..
            } if control_plane_budget.remaining_planner_rounds == 0
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::BudgetExhausted {
                recovery_class: Some(RecoveryClass::PlannerExhausted),
                ..
            }
        )));
    }

    #[tokio::test]
    async fn tool_validation_failure_preserves_typed_error_kind_in_replanning() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            runtime_for(&dir).with_planner_router(Arc::new(ReplanningTestRouter::default()));
        let mut profile = shell_auto_approved_profile();
        profile.sub_agent_policy.critic_review_mode = CriticReviewMode::Never;

        let handle = runtime
            .start_task("shell:".to_string(), profile)
            .await
            .expect("start task");

        assert_eq!(handle.final_output.trim(), "validation recovery");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::PlannerDecisionRecorded { request, .. }
                if serde_json::from_str::<PlannerContextPacket>(request)
                    .ok()
                    .is_some_and(|packet| {
                        matches!(
                            packet.observation,
                            PlannerObservation::ToolFailure(ToolFailureObservation {
                                tool_name: Some(ref tool_name),
                                recovery_class: Some(RecoveryClass::ToolExecution),
                                error_kind: Some(ToolErrorKind::Validation),
                                ..
                            }) if tool_name == "shell"
                        )
                    })
        )));
    }

    #[tokio::test]
    async fn permission_denial_can_trigger_replanning() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            runtime_for(&dir).with_planner_router(Arc::new(ReplanningTestRouter::default()));
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.allowlist = vec!["filesystem".to_string()];
        profile.permission_policy.auto_allow = true;

        let handle = runtime
            .start_task("shell:printf 'deny recovery\\n'".to_string(), profile)
            .await
            .expect("start task");

        assert_eq!(handle.state, ExecutionState::Completed);

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::ToolCallDenied { reason, .. }
                if reason.contains("not auto-approved")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, reason, .. }
                if instruction == "fs:list:."
                    && reason.contains("replan after permission denial")
        )));
    }

    #[tokio::test]
    async fn planner_probe_without_artifact_does_not_consume_last_round() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir).with_planner_router(Arc::new(ModelBackedPlannerRouter));
        let mut profile = shell_auto_approved_profile();
        profile.control_plane_policy.max_planner_rounds = 1;
        let brains = runtime
            .brain_registry
            .resolve_for_profile(&profile)
            .expect("resolve brains");
        let mut planner_rounds_used = 0;

        let initial_probe = AgentRuntime::planner_context_packet(
            "shell:printf 'deny recovery\\n'",
            None,
            PlannerObservation::InitialInput,
            None,
            &profile,
            0,
            0,
            planner_rounds_used,
            0,
        );
        let initial_routed = runtime
            .route_request_with_policy(
                &initial_probe,
                None,
                &profile,
                Some(&brains),
                &mut planner_rounds_used,
            )
            .await;
        assert!(initial_routed.is_none());
        assert_eq!(planner_rounds_used, 0);

        let deny_probe = AgentRuntime::planner_context_packet(
            "shell:printf 'deny recovery\\n'",
            Some("shell:printf 'deny recovery\\n'"),
            PlannerObservation::PermissionDenied(PermissionDeniedObservation {
                originating_request: "shell:printf 'deny recovery\\n'".to_string(),
                tool_name: "shell".to_string(),
                denial_reason: "tool shell is not auto-approved".to_string(),
            }),
            None,
            &profile,
            0,
            0,
            planner_rounds_used,
            0,
        );
        let deny_routed = runtime
            .route_request_with_policy(
                &deny_probe,
                None,
                &profile,
                Some(&brains),
                &mut planner_rounds_used,
            )
            .await;
        assert!(deny_routed.is_some());
        assert_eq!(planner_rounds_used, 1);
    }

    #[tokio::test]
    async fn tool_timeout_can_trigger_replanning_when_critic_is_disabled() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            runtime_for(&dir).with_planner_router(Arc::new(ReplanningTestRouter::default()));
        let mut profile = shell_auto_approved_profile();
        profile.sub_agent_policy.critic_review_mode = CriticReviewMode::Never;
        profile.timeout_secs = 1;

        let handle = runtime
            .start_task("shell:sleep 2".to_string(), profile)
            .await
            .expect("start task");

        assert_eq!(handle.final_output.trim(), "timeout recovery");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, reason, .. }
                if instruction == "shell:printf 'timeout recovery\\n'"
                    && reason.contains("replan after tool timeout")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorObservationRecorded {
                observation: PlannerObservation::Timeout(TimeoutObservation {
                    timeout_kind,
                    recovery_class: Some(RecoveryClass::Timeout),
                    ..
                }),
                ..
            } if timeout_kind == "tool"
        )));
    }

    #[tokio::test]
    async fn review_observation_can_trigger_replanning_when_critic_cannot_spawn() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            runtime_for(&dir).with_planner_router(Arc::new(ReplanningTestRouter::default()));
        let mut profile = shell_auto_approved_profile();
        profile.sub_agent_policy.critic_review_mode = CriticReviewMode::Always;
        profile.sub_agent_policy.max_children_per_task = 1;

        let handle = runtime
            .start_task("shell:printf 'review me\\n'".to_string(), profile)
            .await
            .expect("start task");

        assert_eq!(handle.final_output.trim(), "review follow-up");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, reason, .. }
                if instruction == "shell:printf 'review follow-up\\n'"
                    && reason.contains("replan after review observation")
        )));
    }

    #[tokio::test]
    async fn default_model_backed_router_understands_external_result_follow_up() {
        let profile = shell_auto_approved_profile();
        let brains = BrainRegistry::with_builtins()
            .resolve_for_profile(&profile)
            .expect("resolve brains");
        let router = ModelBackedPlannerRouter;

        let decision = router
            .route_request(
                "{\"kind\":\"tool\",\"originating_request\":\"summarize the workspace\",\"tool_name\":\"shell\",\"result_summary\":\"listed files\"}",
                None,
                &profile,
                Some(&brains),
            )
            .await
            .expect("route follow-up");

        assert_eq!(decision.decision.path, PlannedExecutionPath::Model);
        assert_eq!(decision.decision.instruction, None);
    }

    #[tokio::test]
    async fn default_model_backed_router_understands_tool_failure_observation() {
        let profile = shell_auto_approved_profile();
        let brains = BrainRegistry::with_builtins()
            .resolve_for_profile(&profile)
            .expect("resolve brains");
        let router = ModelBackedPlannerRouter;

        let decision = router
            .route_request(
                &serde_json::to_string(&ToolFailureObservation {
                    originating_request: "summarize the workspace".to_string(),
                    failure_kind: "tool".to_string(),
                    recovery_class: Some(RecoveryClass::ToolExecution),
                    tool_name: Some("shell".to_string()),
                    error_kind: Some(ToolErrorKind::ExecutionFailed),
                    error_message: "tool execution failed: denied".to_string(),
                })
                .expect("serialize observation"),
                None,
                &profile,
                Some(&brains),
            )
            .await
            .expect("route failure observation");

        assert_eq!(decision.decision.path, PlannedExecutionPath::Model);
        assert_eq!(decision.decision.instruction, None);
    }

    #[tokio::test]
    async fn default_model_backed_router_understands_review_observation() {
        let profile = shell_auto_approved_profile();
        let brains = BrainRegistry::with_builtins()
            .resolve_for_profile(&profile)
            .expect("resolve brains");
        let router = ModelBackedPlannerRouter;

        let decision = router
            .route_request(
                &serde_json::to_string(&ReviewObservation {
                    originating_request: "summarize the workspace".to_string(),
                    review_reason: "review successful worker turn".to_string(),
                })
                .expect("serialize observation"),
                None,
                &profile,
                Some(&brains),
            )
            .await
            .expect("route review observation");

        assert_eq!(decision.decision.path, PlannedExecutionPath::Model);
        assert_eq!(decision.decision.instruction, None);
    }

    #[tokio::test]
    async fn default_model_backed_router_understands_timeout_observation() {
        let profile = shell_auto_approved_profile();
        let brains = BrainRegistry::with_builtins()
            .resolve_for_profile(&profile)
            .expect("resolve brains");
        let router = ModelBackedPlannerRouter;

        let decision = router
            .route_request(
                &serde_json::to_string(&TimeoutObservation {
                    originating_request: "summarize the workspace".to_string(),
                    timeout_kind: "brain".to_string(),
                    recovery_class: Some(RecoveryClass::Timeout),
                    detail: "brain execution timed out".to_string(),
                })
                .expect("serialize observation"),
                None,
                &profile,
                Some(&brains),
            )
            .await
            .expect("route timeout observation");

        assert_eq!(decision.decision.path, PlannedExecutionPath::Model);
        assert_eq!(decision.decision.instruction, None);
    }

    #[tokio::test]
    async fn default_model_backed_router_understands_critic_review_observation() {
        let profile = shell_auto_approved_profile();
        let brains = BrainRegistry::with_builtins()
            .resolve_for_profile(&profile)
            .expect("resolve brains");
        let router = ModelBackedPlannerRouter;

        let decision = router
            .route_request(
                &serde_json::to_string(&CriticReviewObservation {
                    originating_request: "shell:exit 1".to_string(),
                    critique: "critic review: investigate failure path".to_string(),
                })
                .expect("serialize observation"),
                None,
                &profile,
                Some(&brains),
            )
            .await
            .expect("route critic observation");

        assert_eq!(decision.decision.path, PlannedExecutionPath::Model);
        assert_eq!(
            decision.decision.instruction.as_deref(),
            Some("shell:exit 1")
        );
    }

    #[tokio::test]
    async fn model_backed_router_prefers_typed_planner_artifact_response() {
        let mut registry = BrainRegistry::default();
        registry.register_model("model.typed-planner", || {
            Arc::new(TypedPlannerArtifactModelProvider)
        });
        let profile = AgentProfile {
            planner_brain_binding: Some("model.typed-planner".to_string()),
            critic_brain_binding: Some("model.typed-planner".to_string()),
            brain_bindings: vec!["model.typed-planner".to_string()],
            ..shell_auto_approved_profile()
        };
        let brains = registry
            .resolve_for_profile(&profile)
            .expect("resolve brains");
        let router = ModelBackedPlannerRouter;

        let decision = router
            .route_request("summarize workspace", None, &profile, Some(&brains))
            .await
            .expect("route typed planner artifact");

        assert_eq!(decision.decision.path, PlannedExecutionPath::Tool);
        assert_eq!(
            decision.decision.instruction.as_deref(),
            Some("shell:printf 'typed planner artifact\\n'")
        );
    }

    #[tokio::test]
    async fn model_backed_router_uses_explicit_planner_binding() {
        let mut registry = BrainRegistry::default();
        registry.register_model("model.stub", || Arc::new(NullBrainProvider));
        registry.register_model("model.typed-planner", || {
            Arc::new(TypedPlannerArtifactModelProvider)
        });
        let profile = AgentProfile {
            planner_brain_binding: Some("model.typed-planner".to_string()),
            brain_bindings: vec!["model.stub".to_string()],
            ..shell_auto_approved_profile()
        };
        let brains = registry
            .resolve_for_profile(&profile)
            .expect("resolve brains");
        let router = ModelBackedPlannerRouter;

        let decision = router
            .route_request("summarize workspace", None, &profile, Some(&brains))
            .await
            .expect("route typed planner artifact");

        assert_eq!(
            decision.decision.instruction.as_deref(),
            Some("shell:printf 'typed planner artifact\\n'")
        );
    }

    #[tokio::test]
    async fn critic_review_prefers_typed_critic_response() {
        let dir = tempdir().expect("tempdir");
        let mut brain_registry = BrainRegistry::default();
        brain_registry.register_model("model.typed-critic", || {
            Arc::new(TypedCriticReviewModelProvider)
        });
        let runtime = runtime_for(&dir).with_brain_registry(brain_registry);
        let mut profile = shell_auto_approved_profile();
        profile.brain_bindings = vec!["model.typed-critic".to_string()];
        profile.planner_brain_binding = Some("model.typed-critic".to_string());
        profile.critic_brain_binding = Some("model.typed-critic".to_string());

        let critique = runtime
            .execute_critic_review(
                &profile,
                &runtime
                    .brain_registry
                    .resolve_for_profile(&profile)
                    .expect("resolve brains"),
                "shell:false",
            )
            .await
            .expect("critic review");

        assert_eq!(critique, "typed critic review");
    }

    #[tokio::test]
    async fn critic_review_uses_explicit_critic_binding() {
        let dir = tempdir().expect("tempdir");
        let mut brain_registry = BrainRegistry::default();
        brain_registry.register_model("model.stub", || Arc::new(NullBrainProvider));
        brain_registry.register_model("model.typed-critic", || {
            Arc::new(TypedCriticReviewModelProvider)
        });
        let runtime = runtime_for(&dir).with_brain_registry(brain_registry);
        let mut profile = shell_auto_approved_profile();
        profile.brain_bindings = vec!["model.stub".to_string()];
        profile.critic_brain_binding = Some("model.typed-critic".to_string());

        let critique = runtime
            .execute_critic_review(
                &profile,
                &runtime
                    .brain_registry
                    .resolve_for_profile(&profile)
                    .expect("resolve brains"),
                "shell:false",
            )
            .await
            .expect("critic review");

        assert_eq!(critique, "typed critic review");
    }

    #[tokio::test]
    async fn planner_timeout_policy_skips_slow_planner_route() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir).with_planner_router(Arc::new(SlowPlannerRouter));
        let mut profile = shell_auto_approved_profile();
        profile.control_plane_policy.planner_timeout_secs = 0;

        let handle = runtime
            .start_task("summarize workspace".to_string(), profile)
            .await
            .expect("start task");

        assert!(handle.final_output.contains("model provider placeholder"));

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(
            !resumed
                .events
                .iter()
                .any(|event| matches!(event, ExecutionEvent::PlannerDecisionRecorded { .. }))
        );
    }

    #[tokio::test]
    async fn low_planner_budget_frontloads_follow_up_into_single_queue() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir).with_planner_router(Arc::new(ModelBackedPlannerRouter));
        let mut profile = shell_auto_approved_profile();
        profile
            .brain_bindings
            .push("knowledge.placeholder".to_string());
        profile.control_plane_policy.max_planner_rounds = 1;

        let handle = runtime
            .start_task("look up workspace layout".to_string(), profile)
            .await
            .expect("start task");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");

        assert_eq!(
            resumed
                .events
                .iter()
                .filter(|event| matches!(event, ExecutionEvent::PlannerDecisionRecorded { .. }))
                .count(),
            1
        );
        assert_eq!(
            resumed
                .events
                .iter()
                .filter(|event| matches!(event, ExecutionEvent::TaskStepCompleted { .. }))
                .count(),
            2
        );
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TaskQueueRecorded { queue, .. }
                if queue.steps.len() == 2
                    && queue.steps[0].instruction == "knowledge:workspace layout"
                    && queue.steps[1]
                        .instruction
                        .contains("summarize the knowledge result and finish the task")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::MessageMerged { content, .. }
                if content.contains("knowledge placeholder for workspace layout")
        )));
    }

    #[tokio::test]
    async fn low_planner_budget_frontloads_permission_denied_recovery_into_single_queue() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir).with_planner_router(Arc::new(ModelBackedPlannerRouter));
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.allowlist = vec!["filesystem".to_string()];
        profile.permission_policy.auto_allow = true;
        profile.control_plane_policy.max_planner_rounds = 1;

        let handle = runtime
            .start_task("shell:printf 'deny recovery\\n'".to_string(), profile)
            .await
            .expect("start task");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");

        assert_eq!(
            resumed
                .events
                .iter()
                .filter(|event| matches!(event, ExecutionEvent::PlannerDecisionRecorded { .. }))
                .count(),
            1
        );
        assert_eq!(
            resumed
                .events
                .iter()
                .filter(|event| matches!(event, ExecutionEvent::TaskStepCompleted { .. }))
                .count(),
            2
        );
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TaskQueueRecorded { queue, .. }
                if queue.steps.len() == 2
                    && queue.steps.iter().all(|step| step.kind == TaskStepKind::Model)
                    && queue.steps[1]
                        .instruction
                        .contains("finish the control-path recovery for request `shell:printf 'deny recovery\\n'`")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::MessageMerged { content, .. }
                if content.contains("finish the control-path recovery for request `shell:printf 'deny recovery\\n'`")
        )));
    }

    #[tokio::test]
    async fn low_planner_budget_frontloads_timeout_recovery_into_single_queue() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir).with_planner_router(Arc::new(ModelBackedPlannerRouter));
        let mut profile = shell_auto_approved_profile();
        profile.sub_agent_policy.critic_review_mode = CriticReviewMode::Never;
        profile.timeout_secs = 1;
        profile.control_plane_policy.max_planner_rounds = 1;

        let handle = runtime
            .start_task("shell:sleep 2".to_string(), profile)
            .await
            .expect("start task");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");

        assert_eq!(
            resumed
                .events
                .iter()
                .filter(|event| matches!(event, ExecutionEvent::PlannerDecisionRecorded { .. }))
                .count(),
            1
        );
        assert_eq!(
            resumed
                .events
                .iter()
                .filter(|event| matches!(event, ExecutionEvent::TaskStepCompleted { .. }))
                .count(),
            2
        );
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TaskQueueRecorded { queue, .. }
                if queue.steps.len() == 2
                    && queue.steps.iter().all(|step| step.kind == TaskStepKind::Model)
                    && queue.steps[1]
                        .instruction
                        .contains("recover from the timeout and finish the task for request `shell:sleep 2`")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::MessageMerged { content, .. }
                if content.contains("recover from the timeout and finish the task for request `shell:sleep 2`")
        )));
    }

    #[tokio::test]
    async fn low_planner_budget_frontloads_delegation_merge_into_single_queue() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir).with_planner_router(Arc::new(ModelBackedPlannerRouter));
        let mut profile = shell_auto_approved_profile();
        profile
            .brain_bindings
            .push("knowledge.placeholder".to_string());
        profile.control_plane_policy.max_planner_rounds = 2;

        let handle = runtime
            .start_task("delegate look up workspace layout".to_string(), profile)
            .await
            .expect("start task");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");

        assert_eq!(
            resumed
                .events
                .iter()
                .filter(|event| matches!(event, ExecutionEvent::PlannerDecisionRecorded { .. }))
                .count(),
            2
        );
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TaskQueueRecorded {
                queue_update_action,
                queue,
                ..
            } if *queue_update_action == QueueUpdateAction::Append
                && queue.steps.len() == 2
                && queue.steps.iter().all(|step| step.kind == TaskStepKind::Model)
                && queue.steps[1]
                    .instruction
                    .contains("integrate the delegated result and finish the task for request `delegate look up workspace layout`")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::MessageMerged { content, .. }
                if content.contains("integrate the delegated result and finish the task for request `delegate look up workspace layout`")
        )));
    }

    #[tokio::test]
    async fn critic_timeout_policy_uses_control_plane_timeout() {
        let dir = tempdir().expect("tempdir");
        let mut brain_registry = BrainRegistry::default();
        brain_registry.register_model("model.slow-critic", || Arc::new(SlowCriticModelProvider));
        let runtime = runtime_for(&dir).with_brain_registry(brain_registry);
        let mut profile = shell_auto_approved_profile();
        profile.brain_bindings = vec!["model.slow-critic".to_string()];
        profile.planner_brain_binding = Some("model.slow-critic".to_string());
        profile.critic_brain_binding = Some("model.slow-critic".to_string());
        profile.control_plane_policy.critic_timeout_secs = 0;
        profile.timeout_secs = 5;

        let handle = runtime
            .start_task("shell:false".to_string(), profile)
            .await
            .expect("start task");

        assert!(
            handle
                .final_output
                .contains("critic review: investigate failure path")
        );

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::MessageMerged { content, .. }
                if content.contains("critic review: investigate failure path")
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorObservationRecorded {
                observation: PlannerObservation::Timeout(TimeoutObservation { timeout_kind, .. }),
                ..
            } if timeout_kind == "critic"
        )));
    }

    #[tokio::test]
    async fn max_critic_reviews_policy_forces_review_fallback_path() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            runtime_for(&dir).with_planner_router(Arc::new(ReplanningTestRouter::default()));
        let mut profile = shell_auto_approved_profile();
        profile.sub_agent_policy.critic_review_mode = CriticReviewMode::Always;
        profile.control_plane_policy.max_critic_reviews = 0;

        let handle = runtime
            .start_task("shell:printf 'review me\\n'".to_string(), profile)
            .await
            .expect("start task");

        assert_eq!(handle.final_output.trim(), "review follow-up");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TurnStarted {
                actor: AgentRole::Critic,
                ..
            }
        )));
    }

    #[tokio::test]
    async fn external_result_model_follow_up_stops_without_directive() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = shell_auto_approved_profile();
        profile
            .brain_bindings
            .push("knowledge.placeholder".to_string());

        let handle = runtime
            .start_task("look up workspace layout".to_string(), profile)
            .await
            .expect("start task");
        assert_eq!(handle.state, ExecutionState::Completed);

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::MessageMerged { content, .. }
                if content.contains("knowledge placeholder for workspace layout")
        )));
        assert!(!resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { reason, .. }
                if reason.contains("model requested explicit follow-up after observation")
        )));
    }

    #[tokio::test]
    async fn external_result_model_follow_up_executes_explicit_next_step() {
        let dir = tempdir().expect("tempdir");
        let mut brain_registry = BrainRegistry::default();
        brain_registry.register_model("model.follow-up", || {
            Arc::new(FollowUpDirectiveModelProvider)
        });
        brain_registry.register_knowledge("knowledge.placeholder", || Arc::new(NullBrainProvider));
        let runtime = runtime_for(&dir).with_brain_registry(brain_registry);
        let mut profile = shell_auto_approved_profile();
        profile.planner_router_binding = "heuristic".to_string();
        profile.planner_brain_binding = Some("model.follow-up".to_string());
        profile.critic_brain_binding = Some("model.follow-up".to_string());
        profile.brain_bindings = vec![
            "model.follow-up".to_string(),
            "knowledge.placeholder".to_string(),
        ];

        let handle = runtime
            .start_task("look up workspace layout".to_string(), profile)
            .await
            .expect("start task");

        assert_eq!(handle.final_output.trim(), "model follow-up");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::PlannerDecisionRecorded { decision, .. }
                if decision.reason == "model emitted explicit queue follow-up after external result"
                    && decision.instruction.as_deref() == Some("shell:printf 'model follow-up\\n'")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, reason, .. }
                if instruction == "shell:printf 'model follow-up\\n'"
                    && reason.contains("model requested explicit follow-up after observation")
        )));
    }

    #[tokio::test]
    async fn model_follow_up_append_is_recorded_in_queue_events() {
        let dir = tempdir().expect("tempdir");
        let mut brain_registry = BrainRegistry::default();
        brain_registry.register_model("model.append-follow-up", || {
            Arc::new(AppendFollowUpDirectiveModelProvider)
        });
        brain_registry.register_knowledge("knowledge.placeholder", || Arc::new(NullBrainProvider));
        let runtime = runtime_for(&dir).with_brain_registry(brain_registry);
        let mut profile = shell_auto_approved_profile();
        profile.planner_router_binding = "heuristic".to_string();
        profile.planner_brain_binding = Some("model.append-follow-up".to_string());
        profile.critic_brain_binding = Some("model.append-follow-up".to_string());
        profile.brain_bindings = vec![
            "model.append-follow-up".to_string(),
            "knowledge.placeholder".to_string(),
        ];

        let handle = runtime
            .start_task("look up workspace layout".to_string(), profile)
            .await
            .expect("start task");

        assert_eq!(handle.final_output.trim(), "appended follow-up");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::TaskQueueRecorded {
                queue_update_action,
                queue,
                ..
            } if *queue_update_action == QueueUpdateAction::Append
                && queue.steps.iter().any(|step| step.instruction == "shell:printf 'appended follow-up\\n'")
        )));
    }

    #[test]
    fn model_follow_up_directive_parser_accepts_structured_json() {
        let directive = AgentRuntime::parse_model_follow_up_directive(
            "{\"action\":\"Replace\",\"steps\":[{\"id\":\"step-1\",\"kind\":\"Knowledge\",\"instruction\":\"knowledge:workspace layout\",\"status\":\"Planned\",\"delegatable\":false}],\"summary\":\"tool observed\"}",
        )
        .expect("parse directive");

        assert_eq!(directive.action, QueueUpdateAction::Replace);
        assert_eq!(directive.steps[0].instruction, "knowledge:workspace layout");
        assert_eq!(directive.summary.as_deref(), Some("tool observed"));
    }

    #[test]
    fn count_prior_planner_rounds_ignores_non_consuming_decisions() {
        let planner_decision = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("model step".to_string()),
            reason: "planner route".to_string(),
            confidence: 0.9,
            control: None,
            payload: json!({}),
        };
        let resume_decision = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("resume step".to_string()),
            reason: "resume queue".to_string(),
            confidence: 0.8,
            control: None,
            payload: json!({}),
        };
        let budget = ControlPlaneBudgetSnapshot {
            remaining_planner_rounds: 1,
            remaining_critic_reviews: 1,
            planner_timeout_secs: 5,
            critic_timeout_secs: 5,
        };
        let events = vec![
            ExecutionEvent::PlannerDecisionRecorded {
                trace_id: PlanningTraceId::new(),
                turn_index: 1,
                preplanned: false,
                consumed_planner_round: true,
                non_consuming_resumed: false,
                request: "initial".to_string(),
                planning_artifact: PlanningArtifact {
                    goal: "initial".to_string(),
                    queue: TaskQueue { steps: Vec::new() },
                    queue_update_action: Some(QueueUpdateAction::Replace),
                    decision: planner_decision.clone(),
                    done_condition: "done".to_string(),
                    replan_reason: "initial route".to_string(),
                },
                decision: planner_decision,
                control_plane_budget: budget.clone(),
            },
            ExecutionEvent::PlannerDecisionRecorded {
                trace_id: PlanningTraceId::new(),
                turn_index: 2,
                preplanned: true,
                consumed_planner_round: false,
                non_consuming_resumed: true,
                request: "continue".to_string(),
                planning_artifact: PlanningArtifact {
                    goal: "resume".to_string(),
                    queue: TaskQueue { steps: Vec::new() },
                    queue_update_action: Some(QueueUpdateAction::Resume),
                    decision: resume_decision.clone(),
                    done_condition: "done".to_string(),
                    replan_reason: "resume".to_string(),
                },
                decision: resume_decision,
                control_plane_budget: budget,
            },
        ];

        assert_eq!(AgentRuntime::count_prior_planner_rounds(&events), 1);
    }

    #[test]
    fn session_memory_packet_reconstructs_resume_confirmation_source_history_from_plan_control() {
        let trace_id = PlanningTraceId::new();
        let task_step_id = TaskStepId::new();
        let decision = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("ok".to_string()),
            reason: "resumed confirmation".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                frontloaded: false,
                follow_up_goal: Some("wrap up resumed work".to_string()),
                delegation_result_kind: None,
                confirmation_source: None,
                status_answer_count: Some(1),
                resume_stop_reason: None,
            }),
            payload: json!({}),
        };
        let artifact = PlanningArtifact {
            goal: "resume queue".to_string(),
            queue: TaskQueue {
                steps: vec![TaskStep {
                    id: task_step_id.clone(),
                    kind: TaskStepKind::Tool,
                    instruction: "shell:printf 'step two\\n'".to_string(),
                    status: TaskStepStatus::Planned,
                    delegatable: false,
                }],
            },
            queue_update_action: Some(QueueUpdateAction::Resume),
            decision: decision.clone(),
            done_condition: "queue exhausted".to_string(),
            replan_reason: "resume".to_string(),
        };
        let events = vec![
            ExecutionEvent::PlannerDecisionRecorded {
                trace_id: trace_id.clone(),
                turn_index: 1,
                preplanned: false,
                consumed_planner_round: false,
                non_consuming_resumed: true,
                request: "ok".to_string(),
                planning_artifact: artifact.clone(),
                decision,
                control_plane_budget: ControlPlaneBudgetSnapshot {
                    remaining_planner_rounds: 1,
                    remaining_critic_reviews: 1,
                    planner_timeout_secs: 5,
                    critic_timeout_secs: 5,
                },
            },
            ExecutionEvent::TaskQueueRecorded {
                trace_id: Some(trace_id),
                turn_index: 1,
                preplanned: false,
                queue_update_action: QueueUpdateAction::Resume,
                resume_provenance: None,
                resume_confirmation_source: None,
                plan_control_kind: None,
                resume_stop_reason: None,
                queue: artifact.queue.clone(),
                goal: artifact.goal.clone(),
                done_condition: artifact.done_condition.clone(),
                replan_reason: artifact.replan_reason.clone(),
            },
        ];

        let packet = AgentRuntime::session_memory_packet(&events, "");

        assert_eq!(
            packet.active_queue_resume_confirmation_source,
            Some(ResumeConfirmationSource::HistoryBased)
        );
        assert!(
            packet
                .resume_confirmation_source_history
                .iter()
                .any(|entry| {
                    entry.source == ResumeConfirmationSource::HistoryBased && entry.count == 1
                })
        );
    }

    #[test]
    fn session_memory_packet_prefers_explicit_plan_control_confirmation_source() {
        let decision = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("ok".to_string()),
            reason: "resumed confirmation".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                frontloaded: false,
                follow_up_goal: Some("wrap up resumed work".to_string()),
                delegation_result_kind: None,
                confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                status_answer_count: Some(1),
                resume_stop_reason: None,
            }),
            payload: json!({}),
        };
        let events = vec![ExecutionEvent::PlannerDecisionRecorded {
            trace_id: PlanningTraceId::new(),
            turn_index: 1,
            preplanned: false,
            consumed_planner_round: false,
            non_consuming_resumed: true,
            request: "ok".to_string(),
            planning_artifact: PlanningArtifact {
                goal: "resume queue".to_string(),
                queue: TaskQueue { steps: Vec::new() },
                queue_update_action: Some(QueueUpdateAction::Resume),
                decision: decision.clone(),
                done_condition: "queue exhausted".to_string(),
                replan_reason: "resume".to_string(),
            },
            decision,
            control_plane_budget: ControlPlaneBudgetSnapshot {
                remaining_planner_rounds: 1,
                remaining_critic_reviews: 1,
                planner_timeout_secs: 5,
                critic_timeout_secs: 5,
            },
        }];

        let packet = AgentRuntime::session_memory_packet(&events, "");

        assert!(
            packet
                .resume_confirmation_source_history
                .iter()
                .any(|entry| {
                    entry.source == ResumeConfirmationSource::LowBudget && entry.count == 1
                })
        );
        assert!(
            !packet
                .resume_confirmation_source_history
                .iter()
                .any(|entry| { entry.source == ResumeConfirmationSource::HistoryBased })
        );
    }

    #[test]
    fn session_memory_packet_reconstructs_resumed_append_state() {
        let trace_id = PlanningTraceId::new();
        let events = vec![
            ExecutionEvent::TaskQueueRecorded {
                trace_id: Some(trace_id.clone()),
                turn_index: 1,
                preplanned: false,
                queue_update_action: QueueUpdateAction::Append,
                resume_provenance: None,
                resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                resume_stop_reason: None,
                queue: TaskQueue { steps: Vec::new() },
                goal: "resume queue".to_string(),
                done_condition: "queue exhausted".to_string(),
                replan_reason: "append one".to_string(),
            },
            ExecutionEvent::TaskQueueRecorded {
                trace_id: Some(trace_id),
                turn_index: 2,
                preplanned: false,
                queue_update_action: QueueUpdateAction::Append,
                resume_provenance: None,
                resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                resume_stop_reason: None,
                queue: TaskQueue { steps: Vec::new() },
                goal: "resume queue".to_string(),
                done_condition: "queue exhausted".to_string(),
                replan_reason: "append two".to_string(),
            },
        ];

        let packet = AgentRuntime::session_memory_packet(&events, "");

        assert_eq!(packet.resumed_append_state, ResumedAppendState::Multiple);
    }

    #[tokio::test]
    async fn knowledge_success_can_trigger_replanning_follow_up_turn() {
        let dir = tempdir().expect("tempdir");
        let runtime =
            runtime_for(&dir).with_planner_router(Arc::new(ReplanningTestRouter::default()));
        let mut profile = shell_auto_approved_profile();
        profile
            .brain_bindings
            .push("knowledge.placeholder".to_string());

        let handle = runtime
            .start_task("knowledge:workspace layout".to_string(), profile)
            .await
            .expect("start task");

        assert_eq!(handle.final_output.trim(), "knowledge follow-up");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CoordinatorPlanned { instruction, .. }
                if instruction == "shell:printf 'knowledge follow-up\\n'"
        )));
    }

    #[tokio::test]
    async fn planner_queue_can_execute_multiple_steps_without_replanning() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir).with_planner_router(Arc::new(MultiStepPlannerRouter));

        let handle = runtime
            .start_task(
                "run a two step queue".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        assert_eq!(handle.final_output.trim(), "second queue step");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");

        let queue_recorded = resumed
            .events
            .iter()
            .filter(|event| matches!(event, ExecutionEvent::TaskQueueRecorded { .. }))
            .count();
        let step_started = resumed
            .events
            .iter()
            .filter(|event| matches!(event, ExecutionEvent::TaskStepStarted { .. }))
            .count();
        let step_completed = resumed
            .events
            .iter()
            .filter(|event| matches!(event, ExecutionEvent::TaskStepCompleted { .. }))
            .count();

        assert_eq!(queue_recorded, 1);
        assert_eq!(step_started, 2);
        assert_eq!(step_completed, 2);
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::MessageMerged { content, .. } if content.contains("first queue step")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::MessageMerged { content, .. } if content.contains("second queue step")
        )));
    }

    #[tokio::test]
    async fn planner_queue_continues_after_model_step_without_replanning() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir).with_planner_router(Arc::new(MixedQueuePlannerRouter));

        let handle = runtime
            .start_task(
                "run a tool model tool queue".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        assert_eq!(handle.final_output.trim(), "after model");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");

        assert_eq!(
            resumed
                .events
                .iter()
                .filter(|event| matches!(event, ExecutionEvent::TaskQueueRecorded { .. }))
                .count(),
            1
        );
        assert_eq!(
            resumed
                .events
                .iter()
                .filter(|event| matches!(event, ExecutionEvent::TaskStepStarted { .. }))
                .count(),
            3
        );
        assert_eq!(
            resumed
                .events
                .iter()
                .filter(|event| matches!(event, ExecutionEvent::TaskStepCompleted { .. }))
                .count(),
            3
        );
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::MessageMerged { content, .. }
                if content.contains("request: summarize the intermediate result")
        )));
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::MessageMerged { content, .. } if content.contains("after model")
        )));
    }

    #[tokio::test]
    async fn resume_context_carries_queue_aware_memory_packet() {
        let dir = tempdir().expect("tempdir");
        let runtime = AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
        .with_compaction_hook(Arc::new(HistoryWindowCompactionHook::new(1, 1)))
        .with_planner_router(Arc::new(MultiStepPlannerRouter));

        let handle = runtime
            .start_task(
                "run a two step queue".to_string(),
                shell_auto_approved_profile(),
            )
            .await
            .expect("start task");

        let resumed = runtime
            .resume_session(&handle.session_id)
            .await
            .expect("resume");
        assert!(resumed.events.iter().any(|event| matches!(
            event,
            ExecutionEvent::CompactionRequested { reason, .. }
                if reason == "runtime turn compaction checkpoint"
        )));

        let context = runtime
            .resume_context(&handle.session_id)
            .await
            .expect("resume context");
        let packet = context.memory_packet.clone().expect("memory packet");

        assert_eq!(
            packet.last_queue_update_action,
            Some(QueueUpdateAction::Replace)
        );
        assert!(packet.active_queue_trace_id.is_some());
        assert_eq!(packet.active_queue_preplanned, Some(false));
        let active_queue = packet.active_queue.expect("active queue snapshot");
        assert_eq!(active_queue.steps.len(), 2);
        assert!(
            active_queue
                .steps
                .iter()
                .all(|step| matches!(step.status, TaskStepStatus::Completed))
        );
        let planner_prompt = context.planner_prompt_for("what next");
        assert!(planner_prompt.contains("active_queue_memory:"));
        assert!(planner_prompt.contains("trace_id="));
        assert!(planner_prompt.contains("action=Some(Replace)"));
        assert!(planner_prompt.contains("preplanned=Some(false)"));
    }

    #[tokio::test]
    async fn resume_context_accepts_legacy_compaction_with_nested_legacy_memory_packet() {
        let dir = tempdir().expect("tempdir");
        let state_dir = dir.path().join("state");
        let store = Arc::new(FileSessionStore::new(&state_dir));
        let runtime = AgentRuntime::new(
            store.clone(),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        );

        let session_id = SessionId::new();
        let task_id = TaskId::new();
        store
            .append(
                &session_id,
                &ExecutionEvent::SessionStarted {
                    session_id: session_id.clone(),
                    task_id: task_id.clone(),
                    input: "continue old state".to_string(),
                },
            )
            .await
            .expect("append");
        store
            .snapshot(&SessionSnapshot {
                session_id: session_id.clone(),
                task_id,
                seq: 1,
                turns_completed: 1,
                last_compaction_seq: Some(1),
                state: ExecutionState::Running,
                final_output: None,
                pending_approval: None,
                events_written: 1,
            })
            .await
            .expect("snapshot");

        let compaction_dir = state_dir.join("compactions").join(session_id.0.as_str());
        fs::create_dir_all(&compaction_dir)
            .await
            .expect("compaction dir");
        fs::write(
            compaction_dir.join("00000000000000000001.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
                "session_id": session_id,
                "seq": 1,
                "source_event_count": 1,
                "active_events_from_seq": 1,
                "turns_compacted": 1,
                "summary": "legacy summary",
                "memory_packet": {
                    "session_goal": "inspect workspace",
                    "completed_steps": ["search workspace"],
                    "open_steps": ["summarize findings"],
                    "important_outputs": ["planner file found"]
                }
            }))
            .expect("legacy compaction json"),
        )
        .await
        .expect("write legacy compaction");

        let context = runtime
            .resume_context(&session_id)
            .await
            .expect("resume context");
        let packet = context.memory_packet.as_ref().expect("memory packet");

        assert_eq!(context.summary.as_deref(), Some("legacy summary"));
        assert_eq!(packet.session_goal.as_deref(), Some("inspect workspace"));
        assert_eq!(packet.completed_steps, vec!["search workspace"]);
        assert_eq!(packet.open_steps, vec!["summarize findings"]);
        assert_eq!(packet.important_outputs, vec!["planner file found"]);
        assert_eq!(packet.status_answer_count, 0);
        assert_eq!(packet.resumed_append_state, ResumedAppendState::None);
        assert!(packet.resume_provenance_history.is_empty());
        assert!(packet.resume_confirmation_source_history.is_empty());
        assert!(packet.plan_control_kind_history.is_empty());
        assert_eq!(packet.dominant_resume_confirmation_pattern, None);
        assert_eq!(packet.dominant_resume_stop_reason, None);

        let planner_prompt = context.planner_prompt_for("continue");
        assert!(planner_prompt.contains("\"session_goal\":\"inspect workspace\""));
        assert!(planner_prompt.contains("summary: legacy summary"));
    }

    #[tokio::test]
    async fn resume_context_carries_preplanned_queue_provenance() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir).with_planner_router(Arc::new(ModelBackedPlannerRouter));
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.allowlist = vec!["filesystem".to_string()];
        profile.permission_policy.auto_allow = true;
        profile.control_plane_policy.max_planner_rounds = 1;

        let handle = runtime
            .start_task("shell:printf 'deny recovery\\n'".to_string(), profile)
            .await
            .expect("start task");

        let context = runtime
            .resume_context(&handle.session_id)
            .await
            .expect("resume context");
        let packet = context.memory_packet.clone().expect("memory packet");

        assert_eq!(packet.active_queue_preplanned, Some(true));
        let planner_prompt = context.planner_prompt_for("continue");
        assert!(planner_prompt.contains("preplanned=Some(true)"));
    }

    #[tokio::test]
    async fn resume_context_carries_plan_control_kind_history() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir).with_planner_router(Arc::new(ModelBackedPlannerRouter));
        let mut profile = shell_auto_approved_profile();
        profile.permission_policy.allowlist = vec!["filesystem".to_string()];
        profile.permission_policy.auto_allow = true;
        profile.control_plane_policy.max_planner_rounds = 1;

        let handle = runtime
            .start_task("shell:printf 'deny recovery\\n'".to_string(), profile)
            .await
            .expect("start task");

        let context = runtime
            .resume_context(&handle.session_id)
            .await
            .expect("resume context");
        let packet = context.memory_packet.clone().expect("memory packet");

        assert!(
            packet
                .plan_control_kind_history
                .iter()
                .any(|entry| { entry.kind == PlanControlKind::ControlFollowUp && entry.count > 0 })
        );
        let planner_request = AgentRuntime::planner_context_packet(
            "ok",
            Some("ok"),
            PlannerObservation::ResumedInput {
                memory_present: true,
                active_event_count: context.active_events.len(),
                prior_turns_completed: context.turns_completed,
                status_answer_count: packet.status_answer_count,
                resume_provenance_history: packet.resume_provenance_history.clone(),
                resume_confirmation_source_history: packet
                    .resume_confirmation_source_history
                    .clone(),
                plan_control_kind_history: packet.plan_control_kind_history.clone(),
                dominant_resume_confirmation_pattern: packet
                    .dominant_resume_confirmation_pattern
                    .clone(),
                dominant_resume_stop_reason: packet.dominant_resume_stop_reason.clone(),
                resumed_append_state: packet.resumed_append_state.clone(),
            },
            Some(packet.clone()),
            &shell_auto_approved_profile(),
            context.turns_completed,
            0,
            0,
            0,
        );
        let parsed = AgentRuntime::planner_context_packet_from_request(&planner_request)
            .expect("planner packet");
        assert!(
            parsed
                .plan_control_kind_history
                .iter()
                .any(|entry| { entry.kind == PlanControlKind::ControlFollowUp && entry.count > 0 })
        );
    }
}
