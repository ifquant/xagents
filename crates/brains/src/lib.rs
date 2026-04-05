use anyhow::Result;
use async_trait::async_trait;
use xagents_core::{AgentProfile, Message};
use serde_json::Value;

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
