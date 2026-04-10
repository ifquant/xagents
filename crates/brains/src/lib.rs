use anyhow::Result;
use async_trait::async_trait;
use serde_json::Value;
use std::collections::HashMap;
use xagents_core::{AgentProfile, Message};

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

#[derive(Clone, Debug, Default)]
pub struct BrainRegistry {
    bindings: HashMap<String, BrainBindingKind>,
}

impl BrainRegistry {
    #[must_use]
    pub fn with_builtins() -> Self {
        let mut registry = Self::default();
        registry.register("model.stub", BrainBindingKind::Model);
        registry.register("knowledge.placeholder", BrainBindingKind::Knowledge);
        registry.register("action.placeholder", BrainBindingKind::Action);
        registry
    }

    pub fn register(&mut self, binding: &str, kind: BrainBindingKind) {
        self.bindings.insert(binding.to_string(), kind);
    }

    #[must_use]
    pub fn resolve(&self, binding: &str) -> Option<BrainBindingKind> {
        self.bindings.get(binding).copied()
    }

    pub fn validate_bindings(&self, bindings: &[String]) -> Result<()> {
        for binding in bindings {
            self.resolve(binding)
                .ok_or_else(|| anyhow::anyhow!("unknown brain binding `{binding}`"))?;
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct NullBrainProvider;

#[async_trait]
impl ModelProvider for NullBrainProvider {
    async fn complete(&self, _messages: &[Message], profile: &AgentProfile) -> Result<String> {
        Ok(format!("model provider placeholder for {}", profile.name))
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

#[cfg(test)]
mod tests {
    use super::{BrainBindingKind, BrainRegistry};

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
}
