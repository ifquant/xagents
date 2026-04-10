use anyhow::{Result, anyhow};
use async_trait::async_trait;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use xagents_core::{AgentProfile, Message, MessageRole};

#[async_trait]
pub trait ModelProvider: Send + Sync {
    async fn complete(&self, messages: &[Message], profile: &AgentProfile) -> Result<String>;
}

#[async_trait]
pub trait KnowledgeProvider: Send + Sync {
    async fn retrieve(&self, query: &str, profile: &AgentProfile) -> Result<Value>;
}

#[async_trait]
pub trait ActionProvider: Send + Sync {
    async fn invoke(&self, action: &str, payload: Value, profile: &AgentProfile) -> Result<Value>;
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

#[derive(Default)]
pub struct BrainProviders {
    pub model: Option<Arc<dyn ModelProvider>>,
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
        self.resolve_bindings(&profile.brain_bindings)
    }
}

#[derive(Default)]
pub struct NullBrainProvider;

#[async_trait]
impl ModelProvider for NullBrainProvider {
    async fn complete(&self, messages: &[Message], profile: &AgentProfile) -> Result<String> {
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

        if planner_context.starts_with("planner router mode: model-backed") {
            return Ok(Self::planner_route(
                planner_context,
                last_user_message,
                profile,
            ));
        }

        Ok(format!(
            "model provider placeholder for {} | planner: {} | request: {}",
            profile.name, planner_context, last_user_message
        ))
    }
}

#[async_trait]
impl KnowledgeProvider for NullBrainProvider {
    async fn retrieve(&self, query: &str, _profile: &AgentProfile) -> Result<Value> {
        Ok(Value::String(format!("knowledge placeholder for {query}")))
    }
}

#[async_trait]
impl ActionProvider for NullBrainProvider {
    async fn invoke(&self, action: &str, payload: Value, _profile: &AgentProfile) -> Result<Value> {
        Ok(serde_json::json!({
            "action": action,
            "payload": payload,
            "status": "placeholder",
        }))
    }
}

impl NullBrainProvider {
    fn planner_route(planner_context: &str, request: &str, profile: &AgentProfile) -> String {
        let lower = request.trim().to_ascii_lowercase();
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

        if lower.contains(':') {
            return "route:none".to_string();
        }

        if let Some(term) = lower
            .strip_prefix("search for ")
            .or_else(|| lower.strip_prefix("find "))
        {
            let term = term.trim();
            if has_search && !term.is_empty() {
                return format!("route:search:{term}:.");
            }
        }

        if let Some(path) = lower
            .strip_prefix("read ")
            .or_else(|| lower.strip_prefix("open "))
        {
            let path = path.trim();
            if has_filesystem && !path.is_empty() {
                return format!("route:fs:read:{path}");
            }
        }

        if let Some(path) = lower.strip_prefix("list ") {
            let path = path.trim();
            if has_filesystem && !path.is_empty() {
                return format!("route:fs:list:{path}");
            }
        }

        if let Some(query) = lower
            .strip_prefix("look up ")
            .or_else(|| lower.strip_prefix("research "))
            .or_else(|| lower.strip_prefix("recall "))
        {
            let query = query.trim();
            if has_knowledge && !query.is_empty() {
                return format!("route:knowledge:{query}");
            }
        }

        if let Some(name) = lower
            .strip_prefix("run action ")
            .or_else(|| lower.strip_prefix("invoke action "))
            .or_else(|| lower.strip_prefix("trigger action "))
        {
            let name = name.trim();
            if has_action && !name.is_empty() {
                return format!("route:action:{name}:{{}}");
            }
        }

        if matches!(
            lower.as_str(),
            "repeat last output" | "show last output" | "what was the last output"
        ) && has_shell
        {
            if let Some(last_output) = planner_context
                .lines()
                .find_map(|line| line.strip_prefix("last final output:"))
                .map(str::trim)
                .filter(|value| !value.is_empty() && *value != "none")
            {
                let escaped = last_output.replace('\'', "'\"'\"'");
                return format!("route:shell:printf '{escaped}\\n'");
            }
        }

        if has_model {
            "route:model".to_string()
        } else if has_knowledge {
            format!("route:knowledge:{request}")
        } else if profile.result_schema == "application/json" && has_action {
            "route:action:default:{}".to_string()
        } else {
            "route:none".to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BrainBindingKind, BrainRegistry};
    use xagents_core::AgentProfile;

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
}
