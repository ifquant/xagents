use anyhow::Result;
use async_trait::async_trait;
use xagents_core::{
    AgentId, AgentProfile, AgentRole, ApprovalDecision, CriticReviewMode, ExecutionEvent,
    ExecutionState, SessionId, SessionSnapshot, TaskId, ToolCall, ToolCallId, ToolError,
    ToolErrorKind, WorkerSpawnStrategy,
};
use xagents_session::{SessionRecord, SessionStore};
use xagents_tools::{ToolContext, ToolExecutor};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::time::{Duration, timeout};
use tracing::instrument;

#[derive(Clone, Debug)]
pub struct SessionHandle {
    pub session_id: SessionId,
    pub task_id: TaskId,
    pub final_output: String,
    pub state: ExecutionState,
}

#[async_trait]
pub trait PermissionGate: Send + Sync {
    async fn evaluate(&self, tool_call: &ToolCall, profile: &AgentProfile) -> ApprovalDecision;
}

#[derive(Default)]
pub struct StaticPermissionGate;

#[async_trait]
impl PermissionGate for StaticPermissionGate {
    async fn evaluate(&self, tool_call: &ToolCall, profile: &AgentProfile) -> ApprovalDecision {
        let allowed = profile.permission_policy.allowlist.contains(&tool_call.tool_name)
            && profile.tool_allowlist.contains(&tool_call.tool_name);
        if allowed && profile.permission_policy.auto_allow {
            ApprovalDecision::Allow
        } else {
            ApprovalDecision::Deny {
                reason: format!("tool {} is not auto-approved", tool_call.tool_name),
            }
        }
    }
}

pub struct AgentRuntime {
    session_store: Arc<dyn SessionStore>,
    tool_executor: Arc<dyn ToolExecutor>,
    permission_gate: Arc<dyn PermissionGate>,
    working_dir: PathBuf,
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
            working_dir: working_dir.into(),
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

    async fn persist_event(&self, session_id: &SessionId, events: &mut Vec<ExecutionEvent>, event: ExecutionEvent) -> Result<ExecutionState> {
        let next_state = events
            .last()
            .map_or(ExecutionState::Idle, |previous| ExecutionState::Idle.transition(previous))
            .transition(&event);
        self.session_store.append(session_id, &event).await?;
        events.push(event);
        Ok(next_state)
    }

    fn build_tool_call(&self, input: &str, worker_id: AgentId) -> ToolCall {
        if let Some(rest) = input.strip_prefix("search:") {
            let mut parts = rest.splitn(2, ':');
            let pattern = parts.next().unwrap_or_default();
            let path = parts.next().unwrap_or(".");
            ToolCall {
                id: ToolCallId::new(),
                tool_name: "search".to_string(),
                arguments: json!({ "pattern": pattern, "path": path }),
                requested_by: worker_id,
            }
        } else if let Some(path) = input.strip_prefix("fs:read:") {
            ToolCall {
                id: ToolCallId::new(),
                tool_name: "filesystem".to_string(),
                arguments: json!({ "action": "read", "path": path }),
                requested_by: worker_id,
            }
        } else if let Some(path) = input.strip_prefix("fs:list:") {
            ToolCall {
                id: ToolCallId::new(),
                tool_name: "filesystem".to_string(),
                arguments: json!({ "action": "list", "path": path }),
                requested_by: worker_id,
            }
        } else if let Some(command) = input.strip_prefix("shell:") {
            ToolCall {
                id: ToolCallId::new(),
                tool_name: "shell".to_string(),
                arguments: json!({ "command": command }),
                requested_by: worker_id,
            }
        } else {
            ToolCall {
                id: ToolCallId::new(),
                tool_name: "shell".to_string(),
                arguments: json!({ "command": "printf 'runtime placeholder task executed\\n'" }),
                requested_by: worker_id,
            }
        }
    }

    #[instrument(skip(self, profile))]
    pub async fn start_task(&self, input: String, profile: AgentProfile) -> Result<SessionHandle> {
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let coordinator_id = AgentId::new();
        let worker_id = AgentId::new();
        let mut events = Vec::new();
        let mut spawned_children = 0_u8;

        self
            .persist_event(
                &session_id,
                &mut events,
                ExecutionEvent::SessionStarted {
                    session_id: session_id.clone(),
                    task_id: task_id.clone(),
                    input: input.clone(),
                },
            )
            .await?;
        self
            .persist_event(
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
            let state = self
                .persist_event(
                    &session_id,
                    &mut events,
                    ExecutionEvent::ToolCallDenied {
                        call_id: ToolCallId::new(),
                        reason: "worker spawning disabled by profile".to_string(),
                    },
                )
                .await?;
            let final_output = "worker spawning disabled by profile".to_string();
            self.finalize_session(&session_id, &task_id, &events, state.clone(), final_output.clone())
                .await?;
            return Ok(SessionHandle {
                session_id,
                task_id,
                final_output,
                state,
            });
        }

        if !Self::can_spawn_child(&profile, 0) || !Self::can_spawn_more_children(&profile, spawned_children) {
            let state = self
                .persist_event(
                    &session_id,
                    &mut events,
                    ExecutionEvent::ToolCallDenied {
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
            self.finalize_session(&session_id, &task_id, &events, state.clone(), final_output.clone())
                .await?;
            return Ok(SessionHandle {
                session_id,
                task_id,
                final_output,
                state,
            });
        }

        self
            .persist_event(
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
            let state = self
                .persist_event(
                    &session_id,
                    &mut events,
                    ExecutionEvent::BudgetExhausted { remaining: 0 },
                )
                .await?;
            let final_output = "budget exhausted before tool call".to_string();
            self.finalize_session(&session_id, &task_id, &events, state.clone(), final_output.clone())
                .await?;
            return Ok(SessionHandle {
                session_id,
                task_id,
                final_output,
                state,
            });
        }

        let tool_call = self.build_tool_call(&input, worker_id.clone());
        self
            .persist_event(
                &session_id,
                &mut events,
                ExecutionEvent::ToolCallRequested {
                    call: tool_call.clone(),
                },
            )
            .await?;

        match self.permission_gate.evaluate(&tool_call, &profile).await {
            ApprovalDecision::Allow => {
                self
                    .persist_event(
                        &session_id,
                        &mut events,
                        ExecutionEvent::ToolCallApproved {
                            call_id: tool_call.id.clone(),
                        },
                    )
                    .await?;
            }
            ApprovalDecision::Deny { reason } => {
                let state = self
                    .persist_event(
                        &session_id,
                        &mut events,
                        ExecutionEvent::ToolCallDenied {
                            call_id: tool_call.id.clone(),
                            reason: reason.clone(),
                        },
                    )
                    .await?;
                let final_output = format!("tool denied: {reason}");
                self.finalize_session(&session_id, &task_id, &events, state.clone(), final_output.clone())
                    .await?;
                return Ok(SessionHandle {
                    session_id,
                    task_id,
                    final_output,
                    state,
                });
            }
        }

        self
            .persist_event(
                &session_id,
                &mut events,
                ExecutionEvent::ToolCallStarted {
                    call_id: tool_call.id.clone(),
                    tool_name: tool_call.tool_name.clone(),
                },
            )
            .await?;

        let tool_context = ToolContext {
            working_dir: self.working_dir.clone(),
        };
        let execution = self.tool_executor.execute(&tool_call, &tool_context);

        let execution_result = timeout(Duration::from_secs(profile.timeout_secs), execution).await;
        let (state, mut final_output, failed) = match execution_result {
            Ok(Ok(tool_result)) if tool_result.success => {
                if let Some(stdout) = tool_result.output.get("stdout").and_then(|value| value.as_str()) {
                    if !stdout.trim().is_empty() {
                        self
                            .persist_event(
                                &session_id,
                                &mut events,
                                ExecutionEvent::ToolCallStdoutChunk {
                                    call_id: tool_call.id.clone(),
                                    chunk: stdout.to_string(),
                                },
                            )
                            .await?;
                    }
                }

                self
                    .persist_event(
                        &session_id,
                        &mut events,
                        ExecutionEvent::ToolCallCompleted {
                            call_id: tool_call.id.clone(),
                            result: tool_result.clone(),
                        },
                    )
                    .await?;
                let merged = merge_result(&input, &tool_result);
                let state = self
                    .persist_event(
                        &session_id,
                        &mut events,
                        ExecutionEvent::MessageMerged {
                            content: merged.clone(),
                        },
                    )
                    .await?;
                (state, merged, false)
            }
            Ok(Ok(tool_result)) => {
                let error = tool_result.error.unwrap_or(ToolError {
                    kind: ToolErrorKind::ExecutionFailed,
                    message: "tool failed without explicit error".to_string(),
                });
                let state = self
                    .persist_event(
                        &session_id,
                        &mut events,
                        ExecutionEvent::ToolCallFailed {
                            call_id: tool_call.id.clone(),
                            error: error.clone(),
                        },
                    )
                    .await?;
                (state, format!("tool execution failed: {}", error.message), true)
            }
            Ok(Err(error)) => {
                let error = ToolError {
                    kind: ToolErrorKind::ExecutionFailed,
                    message: error.to_string(),
                };
                let state = self
                    .persist_event(
                        &session_id,
                        &mut events,
                        ExecutionEvent::ToolCallFailed {
                            call_id: tool_call.id.clone(),
                            error: error.clone(),
                        },
                    )
                    .await?;
                (state, format!("tool execution failed: {}", error.message), true)
            }
            Err(_) => {
                let state = self
                    .persist_event(&session_id, &mut events, ExecutionEvent::SessionTimedOut)
                    .await?;
                (state, "task timed out".to_string(), true)
            }
        };

        let should_spawn_critic = match profile.sub_agent_policy.critic_review_mode {
            CriticReviewMode::Never => false,
            CriticReviewMode::OnFailure => failed,
            CriticReviewMode::Always => true,
        };

        if should_spawn_critic
            && Self::can_spawn_child(&profile, 0)
            && Self::can_spawn_more_children(&profile, spawned_children)
        {
            let critic_id = AgentId::new();
            self
                .persist_event(
                    &session_id,
                    &mut events,
                    ExecutionEvent::AgentSpawned {
                        agent_id: critic_id,
                        role: AgentRole::Critic,
                        depth: 1,
                        spawned_by: Some(coordinator_id.clone()),
                    },
                )
                .await?;
            let critique = if failed {
                format!("critic review: investigate failure path for input `{input}`")
            } else {
                format!("critic review: successful execution path accepted for input `{input}`")
            };
            self
                .persist_event(
                    &session_id,
                    &mut events,
                    ExecutionEvent::MessageMerged {
                        content: critique.clone(),
                    },
                )
                .await?;
            final_output = format!("{final_output}\n{critique}");
        }

        self.finalize_session(&session_id, &task_id, &events, state.clone(), final_output.clone())
            .await?;
        Ok(SessionHandle {
            session_id,
            task_id,
            final_output,
            state,
        })
    }

    async fn finalize_session(
        &self,
        session_id: &SessionId,
        task_id: &TaskId,
        events: &[ExecutionEvent],
        state: ExecutionState,
        final_output: String,
    ) -> Result<()> {
        self.session_store
            .append(
                session_id,
                &ExecutionEvent::SessionCompleted {
                    final_output: final_output.clone(),
                },
            )
            .await?;
        self.session_store
            .snapshot(&SessionSnapshot {
                session_id: session_id.clone(),
                task_id: task_id.clone(),
                seq: events.len() as u64 + 1,
                state,
                final_output: Some(final_output),
                events_written: events.len() as u64 + 1,
            })
            .await?;
        self.session_store
            .append(
                session_id,
                &ExecutionEvent::SessionSnapshotted {
                    seq: events.len() as u64 + 1,
                },
            )
            .await?;
        Ok(())
    }

    pub async fn resume_session(&self, session_id: &SessionId) -> Result<SessionRecord> {
        self.session_store.resume(session_id).await
    }
}

fn merge_result(input: &str, tool_result: &xagents_core::ToolResult) -> String {
    let stdout = tool_result
        .output
        .get("stdout")
        .and_then(|value| value.as_str())
        .or_else(|| tool_result.output.get("content").and_then(|value| value.as_str()))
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
    use xagents_core::ExecutionState;
    use xagents_session::FileSessionStore;
    use xagents_tools::BasicToolExecutor;
    use tempfile::tempdir;

    fn runtime_for(dir: &tempfile::TempDir) -> AgentRuntime {
        AgentRuntime::new(
            Arc::new(FileSessionStore::new(dir.path().join("state"))),
            Arc::new(BasicToolExecutor),
            Arc::new(StaticPermissionGate),
            dir.path(),
        )
    }

    #[tokio::test]
    async fn full_shell_flow_persists_session() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let handle = runtime
            .start_task("shell:printf 'hello runtime\\n'".to_string(), AgentProfile::coding_default())
            .await
            .expect("start task");

        assert_eq!(handle.state, ExecutionState::Running);
        assert_eq!(handle.final_output.trim(), "hello runtime");

        let resumed = runtime.resume_session(&handle.session_id).await.expect("resume");
        assert!(resumed.events.len() >= 4);
        assert!(resumed.latest_snapshot.is_some());
    }

    #[tokio::test]
    async fn permission_denial_fails_the_task() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = AgentProfile::coding_default();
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
    async fn budget_exhaustion_is_reported() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = AgentProfile::coding_default();
        profile.budget.max_tool_calls = 0;

        let handle = runtime
            .start_task("shell:printf 'deny\\n'".to_string(), profile)
            .await
            .expect("start task");

        assert_eq!(handle.state, ExecutionState::Failed);
        assert!(handle.final_output.contains("budget exhausted"));
    }

    #[tokio::test]
    async fn spawn_depth_limit_is_enforced() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = AgentProfile::coding_default();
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
        let mut profile = AgentProfile::coding_default();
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
            .start_task("shell:false".to_string(), AgentProfile::coding_default())
            .await
            .expect("start task");

        assert!(handle.final_output.contains("critic review"));
    }

    #[tokio::test]
    async fn timeout_is_reported() {
        let dir = tempdir().expect("tempdir");
        let runtime = runtime_for(&dir);
        let mut profile = AgentProfile::coding_default();
        profile.timeout_secs = 0;

        let handle = runtime
            .start_task("shell:sleep 1".to_string(), profile)
            .await
            .expect("start task");

        assert_eq!(handle.state, ExecutionState::TimedOut);
        assert!(handle.final_output.starts_with("task timed out"));
    }
}
