use anyhow::{Context, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use uuid::Uuid;

macro_rules! id_type {
    ($name:ident) => {
        #[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
        pub struct $name(pub String);

        impl $name {
            #[must_use]
            pub fn new() -> Self {
                Self(Uuid::now_v7().to_string())
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }
    };
}

id_type!(AgentId);
id_type!(TaskId);
id_type!(SessionId);
id_type!(EventId);
id_type!(ToolCallId);
id_type!(PendingToolApprovalId);
id_type!(ControlRequestId);
id_type!(RemoteControlRequestId);
id_type!(PlanningTraceId);
id_type!(TaskStepId);

impl From<&PendingToolApprovalId> for ControlRequestId {
    fn from(value: &PendingToolApprovalId) -> Self {
        Self(value.0.clone())
    }
}

impl From<PendingToolApprovalId> for ControlRequestId {
    fn from(value: PendingToolApprovalId) -> Self {
        Self(value.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum RuntimeCommandId {
    CancelSession,
    ApprovePendingToolApproval,
    DenyPendingToolApproval,
    ReleaseAttachedReconnect,
    InterruptAttachedReconnect,
    DeferredCancelAttachedReconnect,
}

impl RuntimeCommandId {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CancelSession => "runtime.cancel-session",
            Self::ApprovePendingToolApproval => "runtime.approve-pending-tool-approval",
            Self::DenyPendingToolApproval => "runtime.deny-pending-tool-approval",
            Self::ReleaseAttachedReconnect => "runtime.release-attached-reconnect",
            Self::InterruptAttachedReconnect => "runtime.interrupt-attached-reconnect",
            Self::DeferredCancelAttachedReconnect => "runtime.deferred-cancel-attached-reconnect",
        }
    }

    #[must_use]
    pub const fn cli_name(self) -> &'static str {
        match self {
            Self::CancelSession => "cancel",
            Self::ApprovePendingToolApproval => "approve-pending-tool-approval",
            Self::DenyPendingToolApproval => "deny-pending-tool-approval",
            Self::ReleaseAttachedReconnect => "release-attached-reconnect",
            Self::InterruptAttachedReconnect => "interrupt-attached-reconnect",
            Self::DeferredCancelAttachedReconnect => "deferred-cancel-attached-reconnect",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum RuntimeCommandKind {
    SessionControl,
    ControlRequest,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum RuntimeCommandScope {
    Runtime,
    Session,
    PendingToolApproval,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RuntimeCommandAvailability {
    pub scope: RuntimeCommandScope,
    pub requires_session: bool,
    pub supports_persisted_session: bool,
    pub supports_live_session: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RuntimeCommandMetadata {
    pub id: RuntimeCommandId,
    pub name: String,
    pub kind: RuntimeCommandKind,
    pub immediate: bool,
    pub user_invocable: bool,
    pub availability: RuntimeCommandAvailability,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CancelSessionCommand {
    pub session_id: SessionId,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PendingToolApprovalCommandSelector {
    pub call_id: ToolCallId,
    pub request_id: Option<PendingToolApprovalId>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PendingToolApprovalCommandTarget {
    pub session_id: SessionId,
    pub selector: PendingToolApprovalCommandSelector,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AttachedReconnectLeaseToken {
    pub session_id: SessionId,
    pub task_id: TaskId,
    pub generation: u64,
    pub claim_id: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApprovePendingToolApprovalCommand {
    pub target: PendingToolApprovalCommandTarget,
    pub profile: AgentProfile,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DenyPendingToolApprovalCommand {
    pub target: PendingToolApprovalCommandTarget,
    pub reason: String,
    pub profile: AgentProfile,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ReleaseAttachedReconnectCommand {
    pub lease: AttachedReconnectLeaseToken,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct InterruptAttachedReconnectCommand {
    pub lease: AttachedReconnectLeaseToken,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DeferredCancelAttachedReconnectCommand {
    pub lease: AttachedReconnectLeaseToken,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub enum RuntimeCommand {
    CancelSession(CancelSessionCommand),
    ApprovePendingToolApproval(ApprovePendingToolApprovalCommand),
    DenyPendingToolApproval(DenyPendingToolApprovalCommand),
    ReleaseAttachedReconnect(ReleaseAttachedReconnectCommand),
    InterruptAttachedReconnect(InterruptAttachedReconnectCommand),
    DeferredCancelAttachedReconnect(DeferredCancelAttachedReconnectCommand),
}

impl RuntimeCommand {
    #[must_use]
    pub fn cancel_session(session_id: SessionId, reason: impl Into<String>) -> Self {
        Self::CancelSession(CancelSessionCommand {
            session_id,
            reason: reason.into(),
        })
    }

    #[must_use]
    pub fn approve_pending_tool_approval(
        target: PendingToolApprovalCommandTarget,
        profile: AgentProfile,
    ) -> Self {
        Self::ApprovePendingToolApproval(ApprovePendingToolApprovalCommand { target, profile })
    }

    #[must_use]
    pub fn deny_pending_tool_approval(
        target: PendingToolApprovalCommandTarget,
        reason: impl Into<String>,
        profile: AgentProfile,
    ) -> Self {
        Self::DenyPendingToolApproval(DenyPendingToolApprovalCommand {
            target,
            reason: reason.into(),
            profile,
        })
    }

    #[must_use]
    pub fn release_attached_reconnect(lease: AttachedReconnectLeaseToken) -> Self {
        Self::ReleaseAttachedReconnect(ReleaseAttachedReconnectCommand { lease })
    }

    #[must_use]
    pub fn interrupt_attached_reconnect(
        lease: AttachedReconnectLeaseToken,
        reason: impl Into<String>,
    ) -> Self {
        Self::InterruptAttachedReconnect(InterruptAttachedReconnectCommand {
            lease,
            reason: reason.into(),
        })
    }

    #[must_use]
    pub fn deferred_cancel_attached_reconnect(
        lease: AttachedReconnectLeaseToken,
        reason: impl Into<String>,
    ) -> Self {
        Self::DeferredCancelAttachedReconnect(DeferredCancelAttachedReconnectCommand {
            lease,
            reason: reason.into(),
        })
    }

    #[must_use]
    pub const fn id(&self) -> RuntimeCommandId {
        match self {
            Self::CancelSession(_) => RuntimeCommandId::CancelSession,
            Self::ApprovePendingToolApproval(_) => RuntimeCommandId::ApprovePendingToolApproval,
            Self::DenyPendingToolApproval(_) => RuntimeCommandId::DenyPendingToolApproval,
            Self::ReleaseAttachedReconnect(_) => RuntimeCommandId::ReleaseAttachedReconnect,
            Self::InterruptAttachedReconnect(_) => RuntimeCommandId::InterruptAttachedReconnect,
            Self::DeferredCancelAttachedReconnect(_) => {
                RuntimeCommandId::DeferredCancelAttachedReconnect
            }
        }
    }

    #[must_use]
    pub fn metadata(&self) -> RuntimeCommandMetadata {
        RuntimeCommandMetadata::builtin(self.id())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum AgentRole {
    Coordinator,
    Worker,
    Critic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum TurnStopDriver {
    Command,
    Policy,
    Recovery,
    Failure,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ToolPermissionLevel {
    ReadOnly,
    Execute,
    Write,
    Network,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ToolErrorKind {
    Validation,
    PermissionDenied,
    ExecutionFailed,
    Timeout,
    Cancelled,
    NotImplemented,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ToolSpec {
    pub name: String,
    pub input_schema: Value,
    pub output_schema: Value,
    pub permission: ToolPermissionLevel,
    pub auto_allowed: bool,
    pub streaming: bool,
    pub error_kinds: Vec<ToolErrorKind>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ToolCall {
    pub id: ToolCallId,
    pub tool_name: String,
    pub arguments: Value,
    pub requested_by: AgentId,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PendingToolApproval {
    #[serde(default)]
    pub request_id: Option<PendingToolApprovalId>,
    pub trace_id: Option<PlanningTraceId>,
    pub task_step_id: Option<TaskStepId>,
    #[serde(default)]
    pub turn_index: Option<u32>,
    #[serde(default)]
    pub worker_prompt: Option<String>,
    #[serde(default)]
    pub worker_source_request: Option<String>,
    pub call: ToolCall,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ControlRequestKind {
    ToolApproval,
    SessionCancel,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ControlRequestState {
    Open,
    Resolved,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ControlRequestResolutionSummary {
    Approved,
    Denied {
        reason: String,
    },
    Cancelled {
        #[serde(default)]
        reason: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ControlRequestTarget {
    pub session_id: SessionId,
    #[serde(default)]
    pub task_id: Option<TaskId>,
    #[serde(default)]
    pub tool_call_id: Option<ToolCallId>,
    #[serde(default)]
    pub live_generation: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ControlRequestRecord {
    pub request_id: ControlRequestId,
    pub kind: ControlRequestKind,
    pub target: ControlRequestTarget,
    pub state: ControlRequestState,
    #[serde(default)]
    pub summary: Option<ControlRequestResolutionSummary>,
}

impl ControlRequestId {
    #[must_use]
    pub fn fallback_pending_tool_approval(session_id: &SessionId, call_id: &ToolCallId) -> Self {
        Self(format!(
            "legacy-pending-approval:{}:{}",
            session_id.0, call_id.0
        ))
    }

    #[must_use]
    pub fn fallback_session_cancel(session_id: &SessionId, seq: u64) -> Self {
        Self(format!("legacy-session-cancel:{}:{seq}", session_id.0))
    }
}

impl ControlRequestRecord {
    #[must_use]
    pub fn pending_tool_approval(
        session_id: SessionId,
        task_id: Option<TaskId>,
        pending_approval: &PendingToolApproval,
    ) -> Self {
        Self {
            request_id: pending_approval
                .request_id
                .as_ref()
                .map(ControlRequestId::from)
                .unwrap_or_else(|| {
                    ControlRequestId::fallback_pending_tool_approval(
                        &session_id,
                        &pending_approval.call.id,
                    )
                }),
            kind: ControlRequestKind::ToolApproval,
            target: ControlRequestTarget {
                session_id,
                task_id,
                tool_call_id: Some(pending_approval.call.id.clone()),
                live_generation: None,
            },
            state: ControlRequestState::Open,
            summary: None,
        }
    }

    #[must_use]
    pub fn cancelled_session(
        request_id: ControlRequestId,
        session_id: SessionId,
        task_id: TaskId,
        live_generation: Option<u64>,
        reason: Option<String>,
    ) -> Self {
        Self {
            request_id,
            kind: ControlRequestKind::SessionCancel,
            target: ControlRequestTarget {
                session_id,
                task_id: Some(task_id),
                tool_call_id: None,
                live_generation,
            },
            state: ControlRequestState::Resolved,
            summary: Some(ControlRequestResolutionSummary::Cancelled { reason }),
        }
    }

    #[must_use]
    pub fn resolved_tool_approval(
        session_id: SessionId,
        task_id: Option<TaskId>,
        pending_approval: &PendingToolApproval,
        summary: ControlRequestResolutionSummary,
    ) -> Self {
        Self {
            request_id: pending_approval
                .request_id
                .as_ref()
                .map(ControlRequestId::from)
                .unwrap_or_else(|| {
                    ControlRequestId::fallback_pending_tool_approval(
                        &session_id,
                        &pending_approval.call.id,
                    )
                }),
            kind: ControlRequestKind::ToolApproval,
            target: ControlRequestTarget {
                session_id,
                task_id,
                tool_call_id: Some(pending_approval.call.id.clone()),
                live_generation: None,
            },
            state: ControlRequestState::Resolved,
            summary: Some(summary),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum RemoteControlActorRole {
    Controller,
    Viewer,
    ReconnectingController,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum RemoteControlRequestKind {
    CancelSession,
    ApprovePendingToolApproval,
    DenyPendingToolApproval,
    ReleaseAttachedReconnect,
    InterruptAttachedReconnect,
    DeferredCancelAttachedReconnect,
    AttachController,
    AttachViewer,
    ReconnectController,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum RemoteControlTarget {
    Session {
        session_id: SessionId,
        #[serde(default)]
        generation: Option<u64>,
    },
    PendingApproval {
        session_id: SessionId,
        call_id: ToolCallId,
        #[serde(default)]
        request_id: Option<PendingToolApprovalId>,
    },
    ReconnectLease {
        session_id: SessionId,
        lease: AttachedReconnectLeaseToken,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum RemoteControlBoundarySummary {
    Attachable {
        task_id: TaskId,
        generation: u64,
    },
    OwnershipConflict {
        task_id: TaskId,
        generation: u64,
    },
    CurrentOwner {
        task_id: TaskId,
        generation: u64,
        claim_id: u64,
    },
    Released {
        task_id: TaskId,
        generation: u64,
    },
    Reclaimed {
        task_id: TaskId,
        generation: u64,
    },
    StaleLiveGeneration {
        task_id: TaskId,
        generation: u64,
    },
    WaitingForApproval {
        #[serde(default)]
        task_id: Option<TaskId>,
        call_id: ToolCallId,
        #[serde(default)]
        request_id: Option<PendingToolApprovalId>,
    },
    Terminalizing {
        task_id: TaskId,
        generation: u64,
    },
    Cancelled {
        task_id: TaskId,
        #[serde(default)]
        live_generation: Option<u64>,
        #[serde(default)]
        final_output: Option<String>,
    },
    Completed {
        task_id: TaskId,
        #[serde(default)]
        final_output: Option<String>,
    },
    Failed {
        task_id: TaskId,
        #[serde(default)]
        final_output: Option<String>,
    },
    TimedOut {
        task_id: TaskId,
        #[serde(default)]
        final_output: Option<String>,
    },
    Missing,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub enum RemoteControlRequestPayload {
    None,
    SessionReason {
        reason: String,
    },
    PendingApprovalResolution {
        #[serde(default)]
        reason: Option<String>,
        profile: AgentProfile,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RemoteControlRequestEnvelope {
    pub request_id: RemoteControlRequestId,
    pub session_id: SessionId,
    pub actor_role: RemoteControlActorRole,
    pub kind: RemoteControlRequestKind,
    pub target: RemoteControlTarget,
    pub payload: RemoteControlRequestPayload,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum RemoteControlResponseOutcome {
    Admitted,
    Blocked,
    Completed,
    Stale,
    Rejected,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RemoteControlAttachmentPayload {
    pub actor_role: RemoteControlActorRole,
    pub lease: AttachedReconnectLeaseToken,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RemoteControlResponseEnvelope {
    pub request_id: RemoteControlRequestId,
    pub session_id: SessionId,
    pub outcome: RemoteControlResponseOutcome,
    #[serde(default)]
    pub boundary: Option<RemoteControlBoundarySummary>,
    #[serde(default)]
    pub control_request: Option<ControlRequestRecord>,
    #[serde(default)]
    pub resolution_summary: Option<ControlRequestResolutionSummary>,
    #[serde(default)]
    pub attach_payload: Option<RemoteControlAttachmentPayload>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RemoteControlCancelEnvelope {
    pub request_id: RemoteControlRequestId,
    pub cancelled_request_id: RemoteControlRequestId,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum RemoteControlRequestLifecycleState {
    Admitted,
    Blocked,
    Completed,
    Stale,
    Rejected,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RemoteControlRequestRecord {
    pub request_id: RemoteControlRequestId,
    pub session_id: SessionId,
    pub actor_role: RemoteControlActorRole,
    pub kind: RemoteControlRequestKind,
    pub target: RemoteControlTarget,
    pub payload: RemoteControlRequestPayload,
    pub state: RemoteControlRequestLifecycleState,
    #[serde(default)]
    pub boundary: Option<RemoteControlBoundarySummary>,
    #[serde(default)]
    pub control_request: Option<ControlRequestRecord>,
    #[serde(default)]
    pub resolution_summary: Option<ControlRequestResolutionSummary>,
    #[serde(default)]
    pub attach_payload: Option<RemoteControlAttachmentPayload>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub cancelled_by: Option<RemoteControlRequestId>,
    #[serde(default)]
    pub cancel_reason: Option<String>,
}

impl RemoteControlRequestRecord {
    #[must_use]
    pub fn from_response(
        request: &RemoteControlRequestEnvelope,
        response: &RemoteControlResponseEnvelope,
    ) -> Self {
        Self {
            request_id: request.request_id.clone(),
            session_id: request.session_id.clone(),
            actor_role: request.actor_role.clone(),
            kind: request.kind.clone(),
            target: request.target.clone(),
            payload: request.payload.clone(),
            state: match response.outcome {
                RemoteControlResponseOutcome::Admitted => {
                    RemoteControlRequestLifecycleState::Admitted
                }
                RemoteControlResponseOutcome::Blocked => {
                    RemoteControlRequestLifecycleState::Blocked
                }
                RemoteControlResponseOutcome::Completed => {
                    RemoteControlRequestLifecycleState::Completed
                }
                RemoteControlResponseOutcome::Stale => RemoteControlRequestLifecycleState::Stale,
                RemoteControlResponseOutcome::Rejected => {
                    RemoteControlRequestLifecycleState::Rejected
                }
            },
            boundary: response.boundary.clone(),
            control_request: response.control_request.clone(),
            resolution_summary: response.resolution_summary.clone(),
            attach_payload: response.attach_payload.clone(),
            message: response.message.clone(),
            cancelled_by: None,
            cancel_reason: None,
        }
    }

    #[must_use]
    pub fn apply_cancel(&self, cancel: &RemoteControlCancelEnvelope) -> Option<Self> {
        if cancel.cancelled_request_id != self.request_id {
            return None;
        }

        let mut next = self.clone();
        next.state = RemoteControlRequestLifecycleState::Cancelled;
        next.cancelled_by = Some(cancel.request_id.clone());
        next.cancel_reason = Some(cancel.reason.clone());
        Some(next)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RemoteControlSessionSnapshot {
    pub session_id: SessionId,
    #[serde(default)]
    pub boundary: Option<RemoteControlBoundarySummary>,
    #[serde(default)]
    pub control_request: Option<ControlRequestRecord>,
    pub requests: Vec<RemoteControlRequestRecord>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RemoteManagerAttachAdmissionView {
    pub actor_role: RemoteControlActorRole,
    pub outcome: RemoteControlResponseOutcome,
    #[serde(default)]
    pub boundary: Option<RemoteControlBoundarySummary>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RemoteManagerSessionView {
    pub actor_role: RemoteControlActorRole,
    pub snapshot: RemoteControlSessionSnapshot,
    pub attach_admission: RemoteManagerAttachAdmissionView,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RemoteManagerRequestResult {
    pub response: RemoteControlResponseEnvelope,
    pub request_record: RemoteControlRequestRecord,
    pub view: RemoteManagerSessionView,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RemoteManagerCancelResult {
    #[serde(default)]
    pub cancelled_record: Option<RemoteControlRequestRecord>,
    pub view: RemoteManagerSessionView,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub enum RemoteManagerBridgeInboundMessage {
    Open {
        session_id: SessionId,
        actor_role: RemoteControlActorRole,
    },
    Request {
        session_id: SessionId,
        actor_role: RemoteControlActorRole,
        request: RemoteControlRequestEnvelope,
    },
    Cancel {
        session_id: SessionId,
        actor_role: RemoteControlActorRole,
        cancel: RemoteControlCancelEnvelope,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub enum RemoteManagerBridgeOutboundMessage {
    Opened(RemoteManagerSessionView),
    RequestResult(RemoteManagerRequestResult),
    CancelResult(RemoteManagerCancelResult),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct SessionSnapshotRemoteControlRequestsKey {
    session_id: SessionId,
    seq: u64,
}

static SESSION_SNAPSHOT_REMOTE_CONTROL_REQUESTS: LazyLock<
    Mutex<HashMap<SessionSnapshotRemoteControlRequestsKey, Vec<RemoteControlRequestRecord>>>,
> = LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ToolError {
    pub kind: ToolErrorKind,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ToolResult {
    pub success: bool,
    pub output: Value,
    pub error: Option<ToolError>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PermissionPolicy {
    pub allowlist: Vec<String>,
    pub auto_allow: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ExecutionBudget {
    pub max_tool_calls: u32,
    pub max_steps: u32,
    pub max_spawn_depth: u8,
}

impl Default for ExecutionBudget {
    fn default() -> Self {
        Self {
            max_tool_calls: 4,
            max_steps: 12,
            max_spawn_depth: 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ControlPlanePolicy {
    pub planner_timeout_secs: u64,
    pub critic_timeout_secs: u64,
    pub max_planner_rounds: u32,
    pub max_critic_reviews: u32,
}

impl Default for ControlPlanePolicy {
    fn default() -> Self {
        Self {
            planner_timeout_secs: 5,
            critic_timeout_secs: 5,
            max_planner_rounds: 12,
            max_critic_reviews: 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ControlPlaneBudgetSnapshot {
    pub remaining_planner_rounds: u32,
    pub remaining_critic_reviews: u32,
    pub planner_timeout_secs: u64,
    pub critic_timeout_secs: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum WorkerSpawnStrategy {
    Never,
    ToolCalls,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum CriticReviewMode {
    Never,
    OnFailure,
    Always,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SubAgentPolicy {
    pub worker_spawn_strategy: WorkerSpawnStrategy,
    pub critic_review_mode: CriticReviewMode,
    pub max_children_per_task: u8,
}

impl Default for SubAgentPolicy {
    fn default() -> Self {
        Self {
            worker_spawn_strategy: WorkerSpawnStrategy::ToolCalls,
            critic_review_mode: CriticReviewMode::OnFailure,
            max_children_per_task: 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum MessageRole {
    User,
    Assistant,
    System,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Message {
    pub role: MessageRole,
    pub content: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConversationTurn {
    pub request: Message,
    pub response: Option<Message>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum PlannedExecutionPath {
    Tool,
    Model,
    Knowledge,
    Action,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum TaskStepStatus {
    Planned,
    InProgress,
    Completed,
    Failed,
    Skipped,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum TaskStepKind {
    Tool,
    Model,
    Knowledge,
    Action,
    Delegation,
    CriticReview,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TaskStep {
    pub id: TaskStepId,
    pub kind: TaskStepKind,
    pub instruction: String,
    pub status: TaskStepStatus,
    pub delegatable: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TaskQueue {
    pub steps: Vec<TaskStep>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PlanDecision {
    pub path: PlannedExecutionPath,
    pub instruction: Option<String>,
    pub reason: String,
    pub confidence: f32,
    #[serde(default)]
    pub control: Option<PlanControlMetadata>,
    pub payload: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum PlanControlKind {
    DelegationStep,
    DelegationMergeDirective,
    DelegationResultMerge,
    FrontloadedFollowUp,
    ControlFollowUp,
    ExternalResultFollowUp,
    ExplicitFollowUp,
    ResumedStatusFollowUp,
    ResumedResumeConfirmationFollowUp,
    ResumedHistoryConfirmationFollowUp,
    ResumedLowBudgetConfirmationFollowUp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PlanControlMetadata {
    pub kind: PlanControlKind,
    #[serde(default)]
    pub frontloaded: bool,
    #[serde(default)]
    pub follow_up_goal: Option<String>,
    #[serde(default)]
    pub delegation_result_kind: Option<DelegationResultKind>,
    #[serde(default)]
    pub confirmation_source: Option<ResumeConfirmationSource>,
    #[serde(default)]
    pub status_answer_count: Option<usize>,
    #[serde(default)]
    pub resume_stop_reason: Option<ResumeStopReason>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PlanningArtifact {
    pub goal: String,
    pub queue: TaskQueue,
    #[serde(default)]
    pub queue_update_action: Option<QueueUpdateAction>,
    pub decision: PlanDecision,
    pub done_condition: String,
    pub replan_reason: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub enum PlannerObservation {
    InitialInput,
    ResumedInput {
        memory_present: bool,
        active_event_count: usize,
        prior_turns_completed: u32,
        #[serde(default)]
        status_answer_count: usize,
        #[serde(default)]
        resume_provenance_history: Vec<ResumeProvenanceHistoryEntry>,
        #[serde(default)]
        resume_confirmation_source_history: Vec<ResumeConfirmationSourceHistoryEntry>,
        #[serde(default)]
        plan_control_kind_history: Vec<PlanControlKindHistoryEntry>,
        #[serde(default)]
        dominant_resume_confirmation_pattern: Option<ResumeConfirmationPattern>,
        #[serde(default)]
        dominant_resume_stop_reason: Option<ResumeStopReason>,
        #[serde(default)]
        resumed_append_state: ResumedAppendState,
    },
    ExternalResult(ExternalObservationRequest),
    ToolFailure(ToolFailureObservation),
    ReviewRequest(ReviewObservation),
    CriticReview(CriticReviewObservation),
    DelegationCompleted(DelegationObservation),
    PermissionDenied(PermissionDeniedObservation),
    Timeout(TimeoutObservation),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PlannerContextPacket {
    pub request: String,
    pub originating_request: Option<String>,
    pub observation: PlannerObservation,
    pub memory_packet: Option<SessionMemoryPacket>,
    #[serde(default)]
    pub status_answer_count: usize,
    #[serde(default)]
    pub resume_provenance_history: Vec<ResumeProvenanceHistoryEntry>,
    #[serde(default)]
    pub resume_confirmation_source_history: Vec<ResumeConfirmationSourceHistoryEntry>,
    #[serde(default)]
    pub plan_control_kind_history: Vec<PlanControlKindHistoryEntry>,
    #[serde(default)]
    pub dominant_resume_confirmation_pattern: Option<ResumeConfirmationPattern>,
    #[serde(default)]
    pub dominant_resume_stop_reason: Option<ResumeStopReason>,
    #[serde(default)]
    pub resumed_append_state: ResumedAppendState,
    pub remaining_steps: u32,
    pub remaining_tool_calls: u32,
    pub timeout_secs: u64,
    pub critic_review_mode: CriticReviewMode,
    pub control_plane_budget: ControlPlaneBudgetSnapshot,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum QueueUpdateAction {
    Resume,
    Append,
    Replace,
    Stop,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum ResumeConfirmationSource {
    LowBudget,
    HistoryBased,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum ResumeStopReason {
    HistoryBasedConfirmation,
    RepeatedContinuationPreservingConfirmation,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum ResumeProvenance {
    ExplicitContinue,
    LowBudgetPreplannedWrapUp,
    LowBudgetStatusFollowUpConfirmation,
    HistoryBasedStatusFollowUpConfirmation,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ResumeProvenanceHistoryEntry {
    pub provenance: ResumeProvenance,
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ResumeConfirmationSourceHistoryEntry {
    pub source: ResumeConfirmationSource,
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PlanControlKindHistoryEntry {
    pub kind: PlanControlKind,
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ResumeConfirmationPattern {
    pub source: ResumeConfirmationSource,
    pub control_kind: PlanControlKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub enum ResumedAppendState {
    #[default]
    None,
    Single,
    Multiple,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ModelFollowUpDirective {
    pub action: QueueUpdateAction,
    pub steps: Vec<TaskStep>,
    pub summary: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DelegationMergeDirective {
    pub action: QueueUpdateAction,
    pub steps: Vec<TaskStep>,
    pub summary: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ExternalObservationRequest {
    pub kind: String,
    pub originating_request: String,
    pub tool_name: Option<String>,
    pub result_summary: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum RecoveryClass {
    PromptTooLong,
    OutputLimit,
    Timeout,
    ToolExecution,
    ModelFailure,
    PlannerExhausted,
    BudgetExhausted,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ToolFailureObservation {
    pub originating_request: String,
    pub failure_kind: String,
    #[serde(default)]
    pub recovery_class: Option<RecoveryClass>,
    #[serde(default)]
    pub tool_name: Option<String>,
    #[serde(default)]
    pub error_kind: Option<ToolErrorKind>,
    pub error_message: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ReviewObservation {
    pub originating_request: String,
    pub review_reason: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CriticReviewObservation {
    pub originating_request: String,
    pub critique: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DelegationObservation {
    pub originating_request: String,
    pub task_step_id: TaskStepId,
    pub goal: String,
    pub expected_output: String,
    pub result_contract: DelegationResultContract,
    pub status: DelegationStatus,
    pub summary: String,
    pub produced_output: Option<String>,
    pub result_payload: Option<DelegationResultPayload>,
    pub merge_directive: Option<DelegationMergeDirective>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PermissionDeniedObservation {
    pub originating_request: String,
    pub tool_name: String,
    pub denial_reason: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TimeoutObservation {
    pub originating_request: String,
    pub timeout_kind: String,
    #[serde(default)]
    pub recovery_class: Option<RecoveryClass>,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SessionMemoryPacket {
    #[serde(default)]
    pub session_goal: Option<String>,
    #[serde(default)]
    pub completed_steps: Vec<String>,
    #[serde(default)]
    pub open_steps: Vec<String>,
    #[serde(default)]
    pub important_outputs: Vec<String>,
    #[serde(default)]
    pub tool_findings: Vec<String>,
    #[serde(default)]
    pub critic_findings: Vec<String>,
    #[serde(default)]
    pub pending_questions: Vec<String>,
    #[serde(default)]
    pub last_user_intent: Option<String>,
    #[serde(default)]
    pub active_queue: Option<TaskQueue>,
    #[serde(default)]
    pub active_queue_goal: Option<String>,
    #[serde(default)]
    pub active_queue_done_condition: Option<String>,
    #[serde(default)]
    pub last_queue_update_action: Option<QueueUpdateAction>,
    #[serde(default)]
    pub active_queue_resume_provenance: Option<ResumeProvenance>,
    #[serde(default)]
    pub active_queue_resume_confirmation_source: Option<ResumeConfirmationSource>,
    #[serde(default)]
    pub active_queue_trace_id: Option<PlanningTraceId>,
    #[serde(default)]
    pub active_queue_preplanned: Option<bool>,
    #[serde(default)]
    pub status_answer_count: usize,
    #[serde(default)]
    pub resume_provenance_history: Vec<ResumeProvenanceHistoryEntry>,
    #[serde(default)]
    pub resume_confirmation_source_history: Vec<ResumeConfirmationSourceHistoryEntry>,
    #[serde(default)]
    pub plan_control_kind_history: Vec<PlanControlKindHistoryEntry>,
    #[serde(default)]
    pub dominant_resume_confirmation_pattern: Option<ResumeConfirmationPattern>,
    #[serde(default)]
    pub dominant_resume_stop_reason: Option<ResumeStopReason>,
    #[serde(default)]
    pub resumed_append_state: ResumedAppendState,
    #[serde(default)]
    pub delegation_history: Vec<DelegationMemoryEntry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CompactionArtifactV2 {
    pub memory_packet: SessionMemoryPacket,
    pub active_events_from_seq: u64,
    pub source_event_count: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DelegationRequest {
    pub parent_step_id: TaskStepId,
    pub goal: String,
    pub expected_output: String,
    pub result_contract: DelegationResultContract,
    pub allowed_tools: Vec<String>,
    pub budget: ExecutionBudget,
    pub timeout_secs: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum DelegationResultKind {
    SummaryText,
    KnowledgeResult,
    ActionResult,
    CriticReview,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DelegationResultContract {
    pub kind: DelegationResultKind,
    pub format: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum DelegationStatus {
    Completed,
    Failed,
    Skipped,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum StatusAnswerSource {
    Memory,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DelegationMemoryEntry {
    pub task_step_id: TaskStepId,
    pub goal: String,
    pub expected_output: String,
    pub result_contract: DelegationResultContract,
    pub status: Option<DelegationStatus>,
    pub summary: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DelegationResultPayload {
    pub kind: DelegationResultKind,
    pub content: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DelegationResult {
    pub status: DelegationStatus,
    pub summary: String,
    pub produced_output: Option<String>,
    pub result_payload: Option<DelegationResultPayload>,
    pub merge_directive: Option<DelegationMergeDirective>,
    #[serde(default)]
    pub critic_notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AgentProfile {
    pub name: String,
    pub role_policy: Vec<AgentRole>,
    pub sub_agent_policy: SubAgentPolicy,
    #[serde(default)]
    pub control_plane_policy: ControlPlanePolicy,
    pub planner_router_binding: String,
    pub tool_allowlist: Vec<String>,
    #[serde(default)]
    pub planner_brain_binding: Option<String>,
    #[serde(default)]
    pub critic_brain_binding: Option<String>,
    pub brain_bindings: Vec<String>,
    pub budget: ExecutionBudget,
    pub timeout_secs: u64,
    pub result_schema: String,
    pub permission_policy: PermissionPolicy,
}

impl AgentProfile {
    #[must_use]
    pub fn coding_default() -> Self {
        Self {
            name: "coding-default".to_string(),
            role_policy: vec![AgentRole::Coordinator, AgentRole::Worker, AgentRole::Critic],
            sub_agent_policy: SubAgentPolicy::default(),
            control_plane_policy: ControlPlanePolicy::default(),
            planner_router_binding: "model-backed".to_string(),
            tool_allowlist: vec![
                "shell".to_string(),
                "filesystem".to_string(),
                "search".to_string(),
            ],
            planner_brain_binding: Some("model.stub".to_string()),
            critic_brain_binding: Some("model.stub".to_string()),
            brain_bindings: vec!["model.stub".to_string()],
            budget: ExecutionBudget::default(),
            timeout_secs: 5,
            result_schema: "text/plain".to_string(),
            permission_policy: PermissionPolicy {
                allowlist: vec!["filesystem".to_string(), "search".to_string()],
                auto_allow: true,
            },
        }
    }

    #[must_use]
    pub fn blank_domain(name: &str) -> Self {
        Self {
            name: name.to_string(),
            role_policy: vec![AgentRole::Coordinator, AgentRole::Worker],
            sub_agent_policy: SubAgentPolicy {
                worker_spawn_strategy: WorkerSpawnStrategy::Never,
                critic_review_mode: CriticReviewMode::Never,
                max_children_per_task: 0,
            },
            control_plane_policy: ControlPlanePolicy {
                max_critic_reviews: 0,
                ..ControlPlanePolicy::default()
            },
            planner_router_binding: "disabled".to_string(),
            tool_allowlist: Vec::new(),
            planner_brain_binding: None,
            critic_brain_binding: None,
            brain_bindings: vec!["knowledge.placeholder".to_string()],
            budget: ExecutionBudget::default(),
            timeout_secs: 5,
            result_schema: "application/json".to_string(),
            permission_policy: PermissionPolicy {
                allowlist: Vec::new(),
                auto_allow: false,
            },
        }
    }

    #[must_use]
    pub fn file_name(name: &str) -> String {
        format!("{name}.json")
    }

    #[must_use]
    pub fn path_in(dir: impl AsRef<Path>, name: &str) -> PathBuf {
        dir.as_ref().join(Self::file_name(name))
    }

    pub fn load_from_path(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let content = fs::read_to_string(path)
            .with_context(|| format!("failed to read profile file {}", path.display()))?;
        let profile = serde_json::from_str::<Self>(&content)
            .with_context(|| format!("failed to parse profile file {}", path.display()))?;
        Ok(profile)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ApprovalDecision {
    Allow,
    Pending { reason: String },
    Deny { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ExecutionState {
    Idle,
    Running,
    WaitingForApproval,
    RunningTool,
    Completed,
    Failed,
    Cancelled,
    TimedOut,
}

impl RuntimeCommandMetadata {
    #[must_use]
    pub fn builtin(id: RuntimeCommandId) -> Self {
        match id {
            RuntimeCommandId::CancelSession => Self {
                id,
                name: id.cli_name().to_string(),
                kind: RuntimeCommandKind::SessionControl,
                immediate: true,
                user_invocable: true,
                availability: RuntimeCommandAvailability {
                    scope: RuntimeCommandScope::Session,
                    requires_session: true,
                    supports_persisted_session: true,
                    supports_live_session: true,
                },
            },
            RuntimeCommandId::ApprovePendingToolApproval => Self {
                id,
                name: id.cli_name().to_string(),
                kind: RuntimeCommandKind::ControlRequest,
                immediate: true,
                user_invocable: true,
                availability: RuntimeCommandAvailability {
                    scope: RuntimeCommandScope::PendingToolApproval,
                    requires_session: true,
                    supports_persisted_session: true,
                    supports_live_session: false,
                },
            },
            RuntimeCommandId::DenyPendingToolApproval => Self {
                id,
                name: id.cli_name().to_string(),
                kind: RuntimeCommandKind::ControlRequest,
                immediate: true,
                user_invocable: true,
                availability: RuntimeCommandAvailability {
                    scope: RuntimeCommandScope::PendingToolApproval,
                    requires_session: true,
                    supports_persisted_session: true,
                    supports_live_session: false,
                },
            },
            RuntimeCommandId::ReleaseAttachedReconnect => Self {
                id,
                name: id.cli_name().to_string(),
                kind: RuntimeCommandKind::SessionControl,
                immediate: true,
                user_invocable: true,
                availability: RuntimeCommandAvailability {
                    scope: RuntimeCommandScope::Session,
                    requires_session: true,
                    supports_persisted_session: false,
                    supports_live_session: true,
                },
            },
            RuntimeCommandId::InterruptAttachedReconnect => Self {
                id,
                name: id.cli_name().to_string(),
                kind: RuntimeCommandKind::SessionControl,
                immediate: true,
                user_invocable: true,
                availability: RuntimeCommandAvailability {
                    scope: RuntimeCommandScope::Session,
                    requires_session: true,
                    supports_persisted_session: false,
                    supports_live_session: true,
                },
            },
            RuntimeCommandId::DeferredCancelAttachedReconnect => Self {
                id,
                name: id.cli_name().to_string(),
                kind: RuntimeCommandKind::SessionControl,
                immediate: true,
                user_invocable: true,
                availability: RuntimeCommandAvailability {
                    scope: RuntimeCommandScope::Session,
                    requires_session: true,
                    supports_persisted_session: false,
                    supports_live_session: true,
                },
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CancelSessionCommandOutput {
    pub session_id: SessionId,
    pub task_id: TaskId,
    pub state: ExecutionState,
    pub final_output: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PendingToolApprovalCommandOutput {
    pub session_id: SessionId,
    pub task_id: TaskId,
    pub state: ExecutionState,
    pub final_output: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AttachedReconnectCommandOutput {
    pub lease: AttachedReconnectLeaseToken,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum RuntimeCommandOutput {
    CancelSession(CancelSessionCommandOutput),
    ApprovePendingToolApproval(PendingToolApprovalCommandOutput),
    DenyPendingToolApproval(PendingToolApprovalCommandOutput),
    ReleaseAttachedReconnect(AttachedReconnectCommandOutput),
    InterruptAttachedReconnect(CancelSessionCommandOutput),
    DeferredCancelAttachedReconnect(AttachedReconnectCommandOutput),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RuntimeCommandResult {
    pub metadata: RuntimeCommandMetadata,
    pub output: RuntimeCommandOutput,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub enum ExecutionEvent {
    SessionStarted {
        session_id: SessionId,
        task_id: TaskId,
        input: String,
    },
    SessionResumed {
        session_id: SessionId,
    },
    ContextWindowRestored {
        active_events_from_seq: u64,
        active_event_count: u32,
        summary_present: bool,
        turns_completed: u32,
    },
    AgentSpawned {
        agent_id: AgentId,
        role: AgentRole,
        depth: u8,
        spawned_by: Option<AgentId>,
    },
    TurnStarted {
        turn_index: u32,
        actor: AgentRole,
        prompt: String,
    },
    TurnCompleted {
        turn_index: u32,
        actor: AgentRole,
        outcome: String,
        continue_to_next: bool,
        #[serde(default)]
        stop_driver: Option<TurnStopDriver>,
    },
    CoordinatorObservationRecorded {
        trace_id: Option<PlanningTraceId>,
        task_step_id: Option<TaskStepId>,
        turn_index: u32,
        preplanned: bool,
        #[serde(default)]
        non_consuming_resumed: bool,
        observation: PlannerObservation,
        control_plane_budget: ControlPlaneBudgetSnapshot,
    },
    CoordinatorPlanned {
        trace_id: Option<PlanningTraceId>,
        task_step_id: Option<TaskStepId>,
        turn_index: u32,
        preplanned: bool,
        #[serde(default)]
        non_consuming_resumed: bool,
        next_actor: AgentRole,
        instruction: String,
        reason: String,
    },
    PlannerDecisionRecorded {
        trace_id: PlanningTraceId,
        turn_index: u32,
        preplanned: bool,
        consumed_planner_round: bool,
        #[serde(default)]
        non_consuming_resumed: bool,
        request: String,
        planning_artifact: PlanningArtifact,
        decision: PlanDecision,
        control_plane_budget: ControlPlaneBudgetSnapshot,
    },
    TaskQueueRecorded {
        trace_id: Option<PlanningTraceId>,
        turn_index: u32,
        preplanned: bool,
        queue_update_action: QueueUpdateAction,
        #[serde(default)]
        resume_provenance: Option<ResumeProvenance>,
        #[serde(default)]
        resume_confirmation_source: Option<ResumeConfirmationSource>,
        #[serde(default)]
        plan_control_kind: Option<PlanControlKind>,
        #[serde(default)]
        resume_stop_reason: Option<ResumeStopReason>,
        queue: TaskQueue,
        goal: String,
        done_condition: String,
        replan_reason: String,
    },
    TaskStepStarted {
        trace_id: Option<PlanningTraceId>,
        task_step_id: TaskStepId,
        instruction: String,
    },
    TaskStepCompleted {
        trace_id: Option<PlanningTraceId>,
        task_step_id: TaskStepId,
        summary: String,
    },
    TaskStepFailed {
        trace_id: Option<PlanningTraceId>,
        task_step_id: TaskStepId,
        reason: String,
    },
    DelegationRequested {
        trace_id: Option<PlanningTraceId>,
        task_step_id: TaskStepId,
        request: DelegationRequest,
    },
    DelegationCompleted {
        trace_id: Option<PlanningTraceId>,
        task_step_id: TaskStepId,
        result: DelegationResult,
    },
    PlannerPromptPrepared {
        turn_index: u32,
        summary_present: bool,
        active_event_count: u32,
        preview: String,
    },
    StateChanged {
        from: ExecutionState,
        to: ExecutionState,
    },
    ToolCallRequested {
        trace_id: Option<PlanningTraceId>,
        task_step_id: Option<TaskStepId>,
        call: ToolCall,
    },
    ToolCallApproved {
        trace_id: Option<PlanningTraceId>,
        task_step_id: Option<TaskStepId>,
        call_id: ToolCallId,
    },
    ToolCallDenied {
        trace_id: Option<PlanningTraceId>,
        task_step_id: Option<TaskStepId>,
        call_id: ToolCallId,
        reason: String,
    },
    ToolCallStarted {
        trace_id: Option<PlanningTraceId>,
        task_step_id: Option<TaskStepId>,
        call_id: ToolCallId,
        tool_name: String,
    },
    ToolCallStdoutChunk {
        trace_id: Option<PlanningTraceId>,
        task_step_id: Option<TaskStepId>,
        call_id: ToolCallId,
        chunk: String,
    },
    ToolCallCompleted {
        trace_id: Option<PlanningTraceId>,
        task_step_id: Option<TaskStepId>,
        call_id: ToolCallId,
        result: ToolResult,
    },
    ToolCallFailed {
        trace_id: Option<PlanningTraceId>,
        task_step_id: Option<TaskStepId>,
        call_id: ToolCallId,
        error: ToolError,
    },
    BudgetExhausted {
        remaining: u32,
        #[serde(default)]
        recovery_class: Option<RecoveryClass>,
    },
    MessageMerged {
        trace_id: Option<PlanningTraceId>,
        task_step_id: Option<TaskStepId>,
        content: String,
    },
    StatusAnswerRecorded {
        trace_id: Option<PlanningTraceId>,
        task_step_id: Option<TaskStepId>,
        source: StatusAnswerSource,
        content: String,
    },
    CompactionRequested {
        upto_seq: u64,
        reason: String,
    },
    CompactionCompleted {
        upto_seq: u64,
        summary: String,
    },
    SessionSnapshotted {
        seq: u64,
    },
    SessionCompleted {
        final_output: String,
    },
    SessionCancelled {
        reason: String,
    },
    SessionTimedOut,
}

impl ExecutionState {
    #[must_use]
    pub fn transition(&self, event: &ExecutionEvent) -> Self {
        match event {
            ExecutionEvent::SessionStarted { .. }
            | ExecutionEvent::SessionResumed { .. }
            | ExecutionEvent::ContextWindowRestored { .. }
            | ExecutionEvent::AgentSpawned { .. }
            | ExecutionEvent::TurnStarted { .. }
            | ExecutionEvent::CoordinatorObservationRecorded { .. }
            | ExecutionEvent::CoordinatorPlanned { .. }
            | ExecutionEvent::PlannerDecisionRecorded { .. }
            | ExecutionEvent::TaskQueueRecorded { .. }
            | ExecutionEvent::TaskStepStarted { .. }
            | ExecutionEvent::TaskStepCompleted { .. }
            | ExecutionEvent::TaskStepFailed { .. }
            | ExecutionEvent::DelegationRequested { .. }
            | ExecutionEvent::DelegationCompleted { .. }
            | ExecutionEvent::PlannerPromptPrepared { .. }
            | ExecutionEvent::ToolCallRequested { .. }
            | ExecutionEvent::ToolCallApproved { .. }
            | ExecutionEvent::ToolCallStarted { .. }
            | ExecutionEvent::ToolCallStdoutChunk { .. }
            | ExecutionEvent::MessageMerged { .. }
            | ExecutionEvent::StatusAnswerRecorded { .. }
            | ExecutionEvent::CompactionRequested { .. }
            | ExecutionEvent::CompactionCompleted { .. } => match event {
                ExecutionEvent::ToolCallRequested { .. } => Self::WaitingForApproval,
                ExecutionEvent::ToolCallStarted { .. } => Self::RunningTool,
                _ => Self::Running,
            },
            ExecutionEvent::TurnCompleted { .. } | ExecutionEvent::SessionSnapshotted { .. } => {
                self.clone()
            }
            ExecutionEvent::StateChanged { to, .. } => to.clone(),
            ExecutionEvent::ToolCallDenied { .. }
            | ExecutionEvent::ToolCallFailed { .. }
            | ExecutionEvent::BudgetExhausted { .. } => Self::Failed,
            ExecutionEvent::SessionCompleted { .. } => Self::Completed,
            ExecutionEvent::SessionCancelled { .. } => Self::Cancelled,
            ExecutionEvent::SessionTimedOut => Self::TimedOut,
            ExecutionEvent::ToolCallCompleted { .. } => Self::Running,
        }
    }
}

#[derive(Clone, Debug, PartialEq, JsonSchema)]
pub struct SessionSnapshot {
    pub session_id: SessionId,
    pub task_id: TaskId,
    pub seq: u64,
    pub turns_completed: u32,
    pub last_compaction_seq: Option<u64>,
    pub state: ExecutionState,
    pub final_output: Option<String>,
    #[serde(default)]
    pub pending_approval: Option<PendingToolApproval>,
    pub events_written: u64,
}

#[derive(Serialize, Deserialize)]
struct SessionSnapshotSerde {
    session_id: SessionId,
    task_id: TaskId,
    seq: u64,
    turns_completed: u32,
    last_compaction_seq: Option<u64>,
    state: ExecutionState,
    final_output: Option<String>,
    #[serde(default)]
    pending_approval: Option<PendingToolApproval>,
    events_written: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    remote_control_requests: Vec<RemoteControlRequestRecord>,
}

impl SessionSnapshot {
    fn remote_control_requests_key(&self) -> SessionSnapshotRemoteControlRequestsKey {
        SessionSnapshotRemoteControlRequestsKey {
            session_id: self.session_id.clone(),
            seq: self.seq,
        }
    }

    fn store_remote_control_requests_for_key(
        key: SessionSnapshotRemoteControlRequestsKey,
        mut requests: Vec<RemoteControlRequestRecord>,
    ) {
        requests.sort_by(|left, right| left.request_id.0.cmp(&right.request_id.0));
        let mut registry = SESSION_SNAPSHOT_REMOTE_CONTROL_REQUESTS
            .lock()
            .expect("session snapshot remote control requests");
        if requests.is_empty() {
            registry.remove(&key);
        } else {
            registry.insert(key, requests);
        }
    }

    #[must_use]
    pub fn with_remote_control_requests(self, requests: Vec<RemoteControlRequestRecord>) -> Self {
        Self::store_remote_control_requests_for_key(self.remote_control_requests_key(), requests);
        self
    }

    #[must_use]
    pub fn remote_control_requests(&self) -> Vec<RemoteControlRequestRecord> {
        SESSION_SNAPSHOT_REMOTE_CONTROL_REQUESTS
            .lock()
            .expect("session snapshot remote control requests")
            .get(&self.remote_control_requests_key())
            .cloned()
            .unwrap_or_default()
    }
}

impl Serialize for SessionSnapshot {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        SessionSnapshotSerde {
            session_id: self.session_id.clone(),
            task_id: self.task_id.clone(),
            seq: self.seq,
            turns_completed: self.turns_completed,
            last_compaction_seq: self.last_compaction_seq,
            state: self.state.clone(),
            final_output: self.final_output.clone(),
            pending_approval: self.pending_approval.clone(),
            events_written: self.events_written,
            remote_control_requests: self.remote_control_requests(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for SessionSnapshot {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let decoded = SessionSnapshotSerde::deserialize(deserializer)?;
        let snapshot = Self {
            session_id: decoded.session_id,
            task_id: decoded.task_id,
            seq: decoded.seq,
            turns_completed: decoded.turns_completed,
            last_compaction_seq: decoded.last_compaction_seq,
            state: decoded.state,
            final_output: decoded.final_output,
            pending_approval: decoded.pending_approval,
            events_written: decoded.events_written,
        };
        Self::store_remote_control_requests_for_key(
            snapshot.remote_control_requests_key(),
            decoded.remote_control_requests,
        );
        Ok(snapshot)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SessionCompaction {
    pub session_id: SessionId,
    pub seq: u64,
    pub source_event_count: u64,
    pub active_events_from_seq: u64,
    pub turns_compacted: u32,
    pub summary: String,
    #[serde(default)]
    pub memory_packet: Option<SessionMemoryPacket>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn state_machine_moves_through_tool_flow() {
        let idle = ExecutionState::Idle;
        let requested = idle.transition(&ExecutionEvent::ToolCallRequested {
            trace_id: None,
            task_step_id: None,
            call: ToolCall {
                id: ToolCallId::new(),
                tool_name: "shell".to_string(),
                arguments: Value::Null,
                requested_by: AgentId::new(),
            },
        });
        assert_eq!(requested, ExecutionState::WaitingForApproval);

        let running_tool = requested.transition(&ExecutionEvent::ToolCallStarted {
            trace_id: None,
            task_step_id: None,
            call_id: ToolCallId::new(),
            tool_name: "shell".to_string(),
        });
        assert_eq!(running_tool, ExecutionState::RunningTool);

        let completed = running_tool.transition(&ExecutionEvent::SessionCompleted {
            final_output: "ok".to_string(),
        });
        assert_eq!(completed, ExecutionState::Completed);

        let cancelled = running_tool.transition(&ExecutionEvent::SessionCancelled {
            reason: "user interrupt".to_string(),
        });
        assert_eq!(cancelled, ExecutionState::Cancelled);
    }

    #[test]
    fn execution_event_round_trips() {
        for event in [
            ExecutionEvent::TurnCompleted {
                turn_index: 2,
                actor: AgentRole::Worker,
                outcome: "stop requested".to_string(),
                continue_to_next: false,
                stop_driver: Some(TurnStopDriver::Command),
            },
            ExecutionEvent::StatusAnswerRecorded {
                trace_id: Some(PlanningTraceId::new()),
                task_step_id: Some(TaskStepId::new()),
                source: StatusAnswerSource::Memory,
                content: "status answer".to_string(),
            },
            ExecutionEvent::SessionCancelled {
                reason: "user interrupt".to_string(),
            },
        ] {
            let json = serde_json::to_string(&event).expect("serialize");
            let decoded: ExecutionEvent = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(decoded, event);
        }
    }

    #[test]
    fn legacy_turn_completed_defaults_stop_driver_to_none() {
        let json = r#"{
          "TurnCompleted": {
            "turn_index": 4,
            "actor": "Coordinator",
            "outcome": "legacy completion",
            "continue_to_next": true
          }
        }"#;

        let decoded: ExecutionEvent = serde_json::from_str(json).expect("deserialize");
        assert_eq!(
            decoded,
            ExecutionEvent::TurnCompleted {
                turn_index: 4,
                actor: AgentRole::Coordinator,
                outcome: "legacy completion".to_string(),
                continue_to_next: true,
                stop_driver: None,
            }
        );
    }

    #[test]
    fn pending_tool_approval_deserializes_without_request_id() {
        let json = serde_json::json!({
            "trace_id": PlanningTraceId::new(),
            "task_step_id": TaskStepId::new(),
            "turn_index": 3,
            "worker_prompt": "shell:printf legacy",
            "worker_source_request": "run legacy request",
            "call": {
                "id": ToolCallId::new(),
                "tool_name": "shell",
                "arguments": Value::Null,
                "requested_by": AgentId::new(),
            }
        });

        let pending: PendingToolApproval =
            serde_json::from_value(json).expect("deserialize legacy pending approval");

        assert_eq!(pending.request_id, None);
        assert_eq!(pending.turn_index, Some(3));
        assert_eq!(
            pending.worker_prompt.as_deref(),
            Some("shell:printf legacy")
        );
    }

    #[test]
    fn control_request_record_reuses_pending_request_id_when_present() {
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let request_id = PendingToolApprovalId::new();
        let pending = PendingToolApproval {
            request_id: Some(request_id.clone()),
            trace_id: None,
            task_step_id: None,
            turn_index: None,
            worker_prompt: None,
            worker_source_request: None,
            call: ToolCall {
                id: ToolCallId::new(),
                tool_name: "shell".to_string(),
                arguments: Value::Null,
                requested_by: AgentId::new(),
            },
        };

        let record = ControlRequestRecord::pending_tool_approval(
            session_id.clone(),
            Some(task_id.clone()),
            &pending,
        );

        assert_eq!(record.request_id, ControlRequestId::from(request_id));
        assert_eq!(record.kind, ControlRequestKind::ToolApproval);
        assert_eq!(record.state, ControlRequestState::Open);
        assert_eq!(record.target.session_id, session_id);
        assert_eq!(record.target.task_id, Some(task_id));
        assert_eq!(record.target.tool_call_id, Some(pending.call.id));
        assert_eq!(record.summary, None);
    }

    #[test]
    fn control_request_record_falls_back_for_legacy_pending_request_without_request_id() {
        let session_id = SessionId("session-legacy".to_string());
        let call_id = ToolCallId("call-legacy".to_string());
        let pending = PendingToolApproval {
            request_id: None,
            trace_id: None,
            task_step_id: None,
            turn_index: None,
            worker_prompt: None,
            worker_source_request: None,
            call: ToolCall {
                id: call_id,
                tool_name: "shell".to_string(),
                arguments: Value::Null,
                requested_by: AgentId::new(),
            },
        };

        let record =
            ControlRequestRecord::pending_tool_approval(session_id.clone(), None, &pending);

        assert_eq!(
            record.request_id,
            ControlRequestId("legacy-pending-approval:session-legacy:call-legacy".to_string())
        );
        assert_eq!(record.target.session_id, session_id);
        assert_eq!(record.state, ControlRequestState::Open);
    }

    #[test]
    fn control_request_record_projects_resolved_tool_approval_summary() {
        let session_id = SessionId("session-approved".to_string());
        let task_id = TaskId("task-approved".to_string());
        let request_id = PendingToolApprovalId("request-approved".to_string());
        let pending = PendingToolApproval {
            request_id: Some(request_id.clone()),
            trace_id: None,
            task_step_id: None,
            turn_index: None,
            worker_prompt: None,
            worker_source_request: None,
            call: ToolCall {
                id: ToolCallId("call-approved".to_string()),
                tool_name: "shell".to_string(),
                arguments: Value::Null,
                requested_by: AgentId::new(),
            },
        };

        let record = ControlRequestRecord::resolved_tool_approval(
            session_id.clone(),
            Some(task_id.clone()),
            &pending,
            ControlRequestResolutionSummary::Approved,
        );

        assert_eq!(record.request_id, ControlRequestId::from(request_id));
        assert_eq!(record.kind, ControlRequestKind::ToolApproval);
        assert_eq!(record.state, ControlRequestState::Resolved);
        assert_eq!(record.target.session_id, session_id);
        assert_eq!(record.target.task_id, Some(task_id));
        assert_eq!(record.target.tool_call_id, Some(pending.call.id));
        assert_eq!(
            record.summary,
            Some(ControlRequestResolutionSummary::Approved)
        );
    }

    #[test]
    fn legacy_session_snapshot_defaults_pending_approval() {
        let snapshot: SessionSnapshot = serde_json::from_value(serde_json::json!({
            "session_id": "session-legacy",
            "task_id": "task-legacy",
            "seq": 1,
            "turns_completed": 0,
            "last_compaction_seq": null,
            "state": "Running",
            "final_output": null,
            "events_written": 1
        }))
        .expect("deserialize legacy snapshot");

        assert_eq!(snapshot.pending_approval, None);
        assert!(snapshot.remote_control_requests().is_empty());
    }

    #[test]
    fn session_snapshot_remote_control_requests_round_trip() {
        let session_id = SessionId("session-remote-round-trip".to_string());
        let task_id = TaskId("task-remote-round-trip".to_string());
        let record = RemoteControlRequestRecord {
            request_id: RemoteControlRequestId("remote-round-trip-request".to_string()),
            session_id: session_id.clone(),
            actor_role: RemoteControlActorRole::Viewer,
            kind: RemoteControlRequestKind::AttachViewer,
            target: RemoteControlTarget::Session {
                session_id: session_id.clone(),
                generation: Some(7),
            },
            payload: RemoteControlRequestPayload::None,
            state: RemoteControlRequestLifecycleState::Admitted,
            boundary: Some(RemoteControlBoundarySummary::CurrentOwner {
                task_id: task_id.clone(),
                generation: 7,
                claim_id: 3,
            }),
            control_request: None,
            resolution_summary: None,
            attach_payload: None,
            message: Some("viewer admitted".to_string()),
            cancelled_by: None,
            cancel_reason: None,
        };
        let snapshot = SessionSnapshot {
            session_id: session_id.clone(),
            task_id: task_id,
            seq: 42,
            turns_completed: 3,
            last_compaction_seq: Some(21),
            state: ExecutionState::Completed,
            final_output: Some("done".to_string()),
            pending_approval: None,
            events_written: 42,
        }
        .with_remote_control_requests(vec![record.clone()]);

        let encoded = serde_json::to_value(&snapshot).expect("serialize snapshot");
        assert_eq!(
            encoded
                .get("remote_control_requests")
                .and_then(Value::as_array)
                .map(std::vec::Vec::len),
            Some(1)
        );

        let decoded: SessionSnapshot =
            serde_json::from_value(encoded).expect("deserialize snapshot with remote requests");
        assert_eq!(decoded.session_id, session_id);
        assert_eq!(decoded.remote_control_requests(), vec![record]);
    }

    #[test]
    fn legacy_coordinator_planned_defaults_non_consuming_resumed_to_false() {
        let json = r#"{
          "CoordinatorPlanned": {
            "trace_id": null,
            "task_step_id": null,
            "turn_index": 3,
            "preplanned": true,
            "next_actor": "Worker",
            "instruction": "resume work",
            "reason": "legacy event"
          }
        }"#;

        let decoded: ExecutionEvent = serde_json::from_str(json).expect("deserialize");
        assert_eq!(
            decoded,
            ExecutionEvent::CoordinatorPlanned {
                trace_id: None,
                task_step_id: None,
                turn_index: 3,
                preplanned: true,
                non_consuming_resumed: false,
                next_actor: AgentRole::Worker,
                instruction: "resume work".to_string(),
                reason: "legacy event".to_string(),
            }
        );
    }

    #[test]
    fn legacy_planner_decision_recorded_defaults_non_consuming_resumed_to_false() {
        let json = r#"{
          "PlannerDecisionRecorded": {
            "trace_id": "trace-legacy-plan",
            "turn_index": 2,
            "preplanned": false,
            "consumed_planner_round": true,
            "request": "look up docs",
            "planning_artifact": {
              "goal": "look up docs",
              "queue": {
                "steps": [{
                  "id": "step-legacy-plan",
                  "kind": "Knowledge",
                  "instruction": "knowledge:docs",
                  "status": "Planned",
                  "delegatable": false
                }]
              },
              "decision": {
                "path": "Knowledge",
                "instruction": "knowledge:docs",
                "reason": "legacy planner output",
                "confidence": 0.9,
                "payload": {}
              },
              "done_condition": "queue exhausted",
              "replan_reason": "legacy"
            },
            "decision": {
              "path": "Knowledge",
              "instruction": "knowledge:docs",
              "reason": "legacy planner output",
              "confidence": 0.9,
              "payload": {}
            },
            "control_plane_budget": {
              "remaining_planner_rounds": 5,
              "remaining_critic_reviews": 1,
              "planner_timeout_secs": 5,
              "critic_timeout_secs": 3
            }
          }
        }"#;

        let decoded: ExecutionEvent = serde_json::from_str(json).expect("deserialize");
        let ExecutionEvent::PlannerDecisionRecorded {
            non_consuming_resumed,
            decision,
            planning_artifact,
            ..
        } = decoded
        else {
            panic!("expected planner decision recorded");
        };

        assert!(!non_consuming_resumed);
        assert_eq!(decision.control, None);
        assert_eq!(planning_artifact.queue_update_action, None);
    }

    #[test]
    fn legacy_task_queue_recorded_defaults_resume_metadata() {
        let json = r#"{
          "TaskQueueRecorded": {
            "trace_id": "trace-legacy-queue",
            "turn_index": 3,
            "preplanned": false,
            "queue_update_action": "Resume",
            "queue": {
              "steps": [{
                "id": "step-legacy-queue",
                "kind": "Knowledge",
                "instruction": "continue resumed flow",
                "status": "Planned",
                "delegatable": false
              }]
            },
            "goal": "continue resumed flow",
            "done_condition": "queue exhausted",
            "replan_reason": "legacy resume queue artifact"
          }
        }"#;

        let decoded: ExecutionEvent = serde_json::from_str(json).expect("deserialize");
        let ExecutionEvent::TaskQueueRecorded {
            resume_provenance,
            resume_confirmation_source,
            plan_control_kind,
            resume_stop_reason,
            ..
        } = decoded
        else {
            panic!("expected task queue recorded");
        };

        assert_eq!(resume_provenance, None);
        assert_eq!(resume_confirmation_source, None);
        assert_eq!(plan_control_kind, None);
        assert_eq!(resume_stop_reason, None);
    }

    #[test]
    fn legacy_coordinator_observation_recorded_defaults_resumed_metadata() {
        let json = r#"{
          "CoordinatorObservationRecorded": {
            "trace_id": "trace-legacy-observation",
            "task_step_id": null,
            "turn_index": 4,
            "preplanned": false,
            "observation": {
              "ResumedInput": {
                "memory_present": true,
                "active_event_count": 2,
                "prior_turns_completed": 1
              }
            },
            "control_plane_budget": {
              "remaining_planner_rounds": 5,
              "remaining_critic_reviews": 1,
              "planner_timeout_secs": 5,
              "critic_timeout_secs": 3
            }
          }
        }"#;

        let decoded: ExecutionEvent = serde_json::from_str(json).expect("deserialize");
        let ExecutionEvent::CoordinatorObservationRecorded {
            non_consuming_resumed,
            observation,
            ..
        } = decoded
        else {
            panic!("expected coordinator observation recorded");
        };

        assert!(!non_consuming_resumed);
        assert_eq!(
            observation,
            PlannerObservation::ResumedInput {
                memory_present: true,
                active_event_count: 2,
                prior_turns_completed: 1,
                status_answer_count: 0,
                resume_provenance_history: vec![],
                resume_confirmation_source_history: vec![],
                plan_control_kind_history: vec![],
                dominant_resume_confirmation_pattern: None,
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
            }
        );
    }

    #[test]
    fn agent_profile_loads_from_json_file() {
        let dir = tempdir().expect("tempdir");
        let path = AgentProfile::path_in(dir.path(), "coding-default");
        let original = AgentProfile::coding_default();
        let data = serde_json::to_string_pretty(&original).expect("serialize");
        fs::write(&path, data).expect("write profile");

        let loaded = AgentProfile::load_from_path(&path).expect("load profile");
        assert_eq!(loaded, original);
    }

    #[test]
    fn checked_in_coding_profile_does_not_auto_approve_shell() {
        let profile: AgentProfile =
            serde_json::from_str(include_str!("../../../profiles/coding-default.json"))
                .expect("load checked-in coding profile");

        assert!(profile.tool_allowlist.contains(&"shell".to_string()));
        assert!(
            !profile
                .permission_policy
                .allowlist
                .contains(&"shell".to_string())
        );
    }

    #[test]
    fn legacy_agent_profile_defaults_new_control_plane_and_brain_fields() {
        let profile: AgentProfile = serde_json::from_value(serde_json::json!({
            "name": "legacy-coding",
            "role_policy": ["Coordinator", "Worker", "Critic"],
            "sub_agent_policy": {
                "worker_spawn_strategy": "ToolCalls",
                "critic_review_mode": "OnFailure",
                "max_children_per_task": 2
            },
            "planner_router_binding": "model-backed",
            "tool_allowlist": ["shell", "filesystem", "search"],
            "brain_bindings": ["model.stub"],
            "budget": {
                "max_tool_calls": 4,
                "max_steps": 12,
                "max_spawn_depth": 1
            },
            "timeout_secs": 5,
            "result_schema": "text/plain",
            "permission_policy": {
                "allowlist": ["filesystem", "search"],
                "auto_allow": true
            }
        }))
        .expect("deserialize legacy agent profile");

        assert_eq!(profile.name, "legacy-coding");
        assert_eq!(profile.control_plane_policy, ControlPlanePolicy::default());
        assert_eq!(profile.planner_brain_binding, None);
        assert_eq!(profile.critic_brain_binding, None);
    }

    #[test]
    fn load_legacy_agent_profile_file_defaults_new_control_plane_and_brain_fields() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("legacy-coding.json");
        fs::write(
            &path,
            serde_json::to_string_pretty(&serde_json::json!({
                "name": "legacy-coding",
                "role_policy": ["Coordinator", "Worker", "Critic"],
                "sub_agent_policy": {
                    "worker_spawn_strategy": "ToolCalls",
                    "critic_review_mode": "OnFailure",
                    "max_children_per_task": 2
                },
                "planner_router_binding": "model-backed",
                "tool_allowlist": ["shell", "filesystem", "search"],
                "brain_bindings": ["model.stub"],
                "budget": {
                    "max_tool_calls": 4,
                    "max_steps": 12,
                    "max_spawn_depth": 1
                },
                "timeout_secs": 5,
                "result_schema": "text/plain",
                "permission_policy": {
                    "allowlist": ["filesystem", "search"],
                    "auto_allow": true
                }
            }))
            .expect("serialize legacy profile"),
        )
        .expect("write legacy profile");

        let profile = AgentProfile::load_from_path(&path).expect("load legacy profile");
        assert_eq!(profile.name, "legacy-coding");
        assert_eq!(profile.control_plane_policy, ControlPlanePolicy::default());
        assert_eq!(profile.planner_brain_binding, None);
        assert_eq!(profile.critic_brain_binding, None);
    }

    #[test]
    fn load_legacy_domain_profile_file_defaults_new_control_plane_and_brain_fields() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("legacy-domain.json");
        fs::write(
            &path,
            serde_json::to_string_pretty(&serde_json::json!({
                "name": "legacy-domain",
                "role_policy": ["Coordinator", "Worker"],
                "sub_agent_policy": {
                    "worker_spawn_strategy": "Never",
                    "critic_review_mode": "Never",
                    "max_children_per_task": 0
                },
                "planner_router_binding": "disabled",
                "tool_allowlist": [],
                "brain_bindings": ["knowledge.placeholder"],
                "budget": {
                    "max_tool_calls": 4,
                    "max_steps": 12,
                    "max_spawn_depth": 1
                },
                "timeout_secs": 5,
                "result_schema": "application/json",
                "permission_policy": {
                    "allowlist": [],
                    "auto_allow": false
                }
            }))
            .expect("serialize legacy domain profile"),
        )
        .expect("write legacy domain profile");

        let profile = AgentProfile::load_from_path(&path).expect("load legacy domain profile");
        assert_eq!(profile.name, "legacy-domain");
        assert_eq!(profile.control_plane_policy, ControlPlanePolicy::default());
        assert_eq!(profile.planner_brain_binding, None);
        assert_eq!(profile.critic_brain_binding, None);
    }

    #[test]
    fn legacy_domain_profile_defaults_new_control_plane_and_brain_fields() {
        let profile: AgentProfile = serde_json::from_value(serde_json::json!({
            "name": "legacy-domain",
            "role_policy": ["Coordinator", "Worker"],
            "sub_agent_policy": {
                "worker_spawn_strategy": "Never",
                "critic_review_mode": "Never",
                "max_children_per_task": 0
            },
            "planner_router_binding": "disabled",
            "tool_allowlist": [],
            "brain_bindings": ["knowledge.placeholder"],
            "budget": {
                "max_tool_calls": 4,
                "max_steps": 12,
                "max_spawn_depth": 1
            },
            "timeout_secs": 5,
            "result_schema": "application/json",
            "permission_policy": {
                "allowlist": [],
                "auto_allow": false
            }
        }))
        .expect("deserialize legacy domain profile");

        assert_eq!(profile.name, "legacy-domain");
        assert_eq!(profile.control_plane_policy, ControlPlanePolicy::default());
        assert_eq!(profile.planner_brain_binding, None);
        assert_eq!(profile.critic_brain_binding, None);
    }

    #[test]
    fn checked_in_coding_profile_matches_constructor() {
        let profile: AgentProfile =
            serde_json::from_str(include_str!("../../../profiles/coding-default.json"))
                .expect("load checked-in coding profile");

        assert_eq!(profile, AgentProfile::coding_default());
    }

    #[test]
    fn coding_default_constructor_does_not_auto_approve_shell() {
        let profile = AgentProfile::coding_default();

        assert!(profile.tool_allowlist.contains(&"shell".to_string()));
        assert!(
            !profile
                .permission_policy
                .allowlist
                .contains(&"shell".to_string())
        );
    }

    #[test]
    fn checked_in_domain_blank_profile_matches_constructor() {
        let profile: AgentProfile =
            serde_json::from_str(include_str!("../../../profiles/domain-blank.json"))
                .expect("load checked-in domain profile");

        assert_eq!(profile, AgentProfile::blank_domain("domain-blank"));
    }

    #[test]
    fn model_follow_up_directive_round_trips() {
        let directive = ModelFollowUpDirective {
            action: QueueUpdateAction::Replace,
            steps: vec![TaskStep {
                id: TaskStepId::new(),
                kind: TaskStepKind::Tool,
                instruction: "shell:printf 'next\\n'".to_string(),
                status: TaskStepStatus::Planned,
                delegatable: false,
            }],
            summary: Some("observed shell result".to_string()),
        };

        let json = serde_json::to_string(&directive).expect("serialize");
        let decoded: ModelFollowUpDirective = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, directive);
    }

    #[test]
    fn plan_decision_control_metadata_round_trips() {
        let decision = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("follow up".to_string()),
            reason: "planner front-loaded a control-path follow-up".to_string(),
            confidence: 0.79,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                frontloaded: true,
                follow_up_goal: Some("finish the resumed confirmation flow".to_string()),
                delegation_result_kind: None,
                confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                status_answer_count: Some(2),
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({
                "kind": "legacy-frontloaded-follow-up"
            }),
        };

        let json = serde_json::to_string(&decision).expect("serialize");
        let decoded: PlanDecision = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, decision);
    }

    #[test]
    fn legacy_plan_decision_defaults_control_metadata() {
        let decision: PlanDecision = serde_json::from_value(serde_json::json!({
            "path": "Knowledge",
            "instruction": "knowledge:docs",
            "reason": "legacy planner output",
            "confidence": 0.9,
            "payload": {}
        }))
        .expect("deserialize legacy plan decision");

        assert_eq!(decision.path, PlannedExecutionPath::Knowledge);
        assert_eq!(decision.instruction.as_deref(), Some("knowledge:docs"));
        assert_eq!(decision.reason, "legacy planner output");
        assert_eq!(decision.confidence, 0.9);
        assert_eq!(decision.control, None);
        assert_eq!(decision.payload, serde_json::json!({}));
    }

    #[test]
    fn legacy_plan_control_metadata_defaults_optional_fields() {
        let control: PlanControlMetadata = serde_json::from_value(serde_json::json!({
            "kind": "ResumedHistoryConfirmationFollowUp"
        }))
        .expect("deserialize legacy plan control metadata");

        assert_eq!(
            control.kind,
            PlanControlKind::ResumedHistoryConfirmationFollowUp
        );
        assert!(!control.frontloaded);
        assert_eq!(control.follow_up_goal, None);
        assert_eq!(control.delegation_result_kind, None);
        assert_eq!(control.confirmation_source, None);
        assert_eq!(control.status_answer_count, None);
        assert_eq!(control.resume_stop_reason, None);
    }

    #[test]
    fn legacy_planning_artifact_defaults_queue_update_action() {
        let artifact: PlanningArtifact = serde_json::from_value(serde_json::json!({
            "goal": "look up docs",
            "queue": {
                "steps": [{
                    "id": "step-legacy-plan",
                    "kind": "Knowledge",
                    "instruction": "knowledge:docs",
                    "status": "Planned",
                    "delegatable": false
                }]
            },
            "decision": {
                "path": "Knowledge",
                "instruction": "knowledge:docs",
                "reason": "legacy planner output",
                "confidence": 0.9,
                "payload": {}
            },
            "done_condition": "queue exhausted",
            "replan_reason": "legacy"
        }))
        .expect("deserialize legacy planning artifact");

        assert_eq!(artifact.goal, "look up docs");
        assert_eq!(artifact.queue.steps.len(), 1);
        assert_eq!(artifact.queue_update_action, None);
        assert_eq!(artifact.decision.path, PlannedExecutionPath::Knowledge);
        assert_eq!(artifact.decision.control, None);
        assert_eq!(artifact.done_condition, "queue exhausted");
        assert_eq!(artifact.replan_reason, "legacy");
    }

    #[test]
    fn external_observation_request_round_trips() {
        let request = ExternalObservationRequest {
            kind: "tool".to_string(),
            originating_request: "summarize workspace".to_string(),
            tool_name: Some("shell".to_string()),
            result_summary: "listed files".to_string(),
        };

        let json = serde_json::to_string(&request).expect("serialize");
        let decoded: ExternalObservationRequest = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, request);
    }

    #[test]
    fn tool_failure_observation_round_trips() {
        let observation = ToolFailureObservation {
            originating_request: "inspect workspace".to_string(),
            failure_kind: "tool".to_string(),
            recovery_class: Some(RecoveryClass::ToolExecution),
            tool_name: Some("shell".to_string()),
            error_kind: Some(ToolErrorKind::ExecutionFailed),
            error_message: "tool execution failed: denied".to_string(),
        };

        let json = serde_json::to_string(&observation).expect("serialize");
        let decoded: ToolFailureObservation = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, observation);
    }

    #[test]
    fn legacy_tool_failure_observation_defaults_typed_fields() {
        let decoded: ToolFailureObservation = serde_json::from_str(
            r#"{"originating_request":"inspect workspace","failure_kind":"tool","error_message":"tool execution failed: denied"}"#,
        )
        .expect("deserialize legacy observation");

        assert_eq!(decoded.originating_request, "inspect workspace");
        assert_eq!(decoded.failure_kind, "tool");
        assert_eq!(decoded.recovery_class, None);
        assert_eq!(decoded.tool_name, None);
        assert_eq!(decoded.error_kind, None);
        assert_eq!(decoded.error_message, "tool execution failed: denied");
    }

    #[test]
    fn review_observation_round_trips() {
        let observation = ReviewObservation {
            originating_request: "summarize workspace".to_string(),
            review_reason: "review successful worker turn".to_string(),
        };

        let json = serde_json::to_string(&observation).expect("serialize");
        let decoded: ReviewObservation = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, observation);
    }

    #[test]
    fn permission_denied_observation_round_trips() {
        let observation = PermissionDeniedObservation {
            originating_request: "inspect workspace".to_string(),
            tool_name: "shell".to_string(),
            denial_reason: "tool shell is not auto-approved".to_string(),
        };

        let json = serde_json::to_string(&observation).expect("serialize");
        let decoded: PermissionDeniedObservation =
            serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, observation);
    }

    #[test]
    fn timeout_observation_round_trips() {
        let observation = TimeoutObservation {
            originating_request: "inspect workspace".to_string(),
            timeout_kind: "brain".to_string(),
            recovery_class: Some(RecoveryClass::Timeout),
            detail: "brain execution timed out".to_string(),
        };

        let json = serde_json::to_string(&observation).expect("serialize");
        let decoded: TimeoutObservation = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, observation);
    }

    #[test]
    fn critic_review_observation_round_trips() {
        let observation = CriticReviewObservation {
            originating_request: "shell:exit 1".to_string(),
            critique: "critic review: investigate failure path".to_string(),
        };

        let json = serde_json::to_string(&observation).expect("serialize");
        let decoded: CriticReviewObservation = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, observation);
    }

    #[test]
    fn delegation_observation_round_trips() {
        let observation = DelegationObservation {
            originating_request: "summarize delegated work".to_string(),
            task_step_id: TaskStepId("step-1".to_string()),
            goal: "execute delegated step `summarize delegated work`".to_string(),
            expected_output: "delegated step result".to_string(),
            result_contract: DelegationResultContract {
                kind: DelegationResultKind::SummaryText,
                format: "text/plain".to_string(),
            },
            status: DelegationStatus::Completed,
            summary: "delegated step completed".to_string(),
            produced_output: Some("delegated step completed".to_string()),
            result_payload: Some(DelegationResultPayload {
                kind: DelegationResultKind::SummaryText,
                content: Value::String("delegated step completed".to_string()),
            }),
            merge_directive: None,
        };

        let json = serde_json::to_string(&observation).expect("serialize");
        let decoded: DelegationObservation = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, observation);
    }

    #[test]
    fn legacy_delegation_result_defaults_critic_notes() {
        let result: DelegationResult = serde_json::from_value(serde_json::json!({
            "status": "Completed",
            "summary": "delegated step completed",
            "produced_output": "delegated step completed",
            "result_payload": {
                "kind": "SummaryText",
                "content": "delegated step completed"
            },
            "merge_directive": null
        }))
        .expect("deserialize legacy delegation result");

        assert_eq!(result.status, DelegationStatus::Completed);
        assert_eq!(result.summary, "delegated step completed");
        assert_eq!(
            result.produced_output.as_deref(),
            Some("delegated step completed")
        );
        assert_eq!(
            result.result_payload.as_ref().map(|payload| &payload.kind),
            Some(&DelegationResultKind::SummaryText)
        );
        assert_eq!(result.merge_directive, None);
        assert!(result.critic_notes.is_empty());
    }

    #[test]
    fn planner_context_packet_round_trips() {
        let packet = PlannerContextPacket {
            request: "inspect workspace".to_string(),
            originating_request: Some("search for planner".to_string()),
            observation: PlannerObservation::ExternalResult(ExternalObservationRequest {
                kind: "tool".to_string(),
                originating_request: "search for planner".to_string(),
                tool_name: Some("search".to_string()),
                result_summary: "found file".to_string(),
            }),
            memory_packet: Some(SessionMemoryPacket {
                session_goal: Some("inspect workspace".to_string()),
                completed_steps: vec!["search workspace".to_string()],
                open_steps: vec!["summarize findings".to_string()],
                important_outputs: vec!["planner file found".to_string()],
                tool_findings: vec!["search hit".to_string()],
                critic_findings: vec![],
                pending_questions: vec![],
                last_user_intent: Some("inspect workspace".to_string()),
                active_queue: Some(TaskQueue {
                    steps: vec![TaskStep {
                        id: TaskStepId("step-1".to_string()),
                        kind: TaskStepKind::Model,
                        instruction: "summarize findings".to_string(),
                        status: TaskStepStatus::Planned,
                        delegatable: false,
                    }],
                }),
                active_queue_goal: Some("inspect workspace".to_string()),
                active_queue_done_condition: Some("queue exhausted".to_string()),
                last_queue_update_action: Some(QueueUpdateAction::Replace),
                active_queue_resume_provenance: None,
                active_queue_resume_confirmation_source: None,
                active_queue_trace_id: Some(PlanningTraceId("trace-1".to_string())),
                active_queue_preplanned: Some(false),
                status_answer_count: 1,
                resume_provenance_history: vec![],
                resume_confirmation_source_history: vec![],
                plan_control_kind_history: vec![],
                dominant_resume_confirmation_pattern: None,
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
                delegation_history: vec![DelegationMemoryEntry {
                    task_step_id: TaskStepId("step-1".to_string()),
                    goal: "delegate summary".to_string(),
                    expected_output: "delegated step result".to_string(),
                    result_contract: DelegationResultContract {
                        kind: DelegationResultKind::SummaryText,
                        format: "text/plain".to_string(),
                    },
                    status: Some(DelegationStatus::Completed),
                    summary: Some("delegated step completed".to_string()),
                }],
            }),
            status_answer_count: 1,
            resume_provenance_history: vec![],
            resume_confirmation_source_history: vec![],
            plan_control_kind_history: vec![],
            dominant_resume_confirmation_pattern: None,
            dominant_resume_stop_reason: None,
            resumed_append_state: ResumedAppendState::None,
            remaining_steps: 8,
            remaining_tool_calls: 3,
            timeout_secs: 5,
            critic_review_mode: CriticReviewMode::OnFailure,
            control_plane_budget: ControlPlaneBudgetSnapshot {
                remaining_planner_rounds: 7,
                remaining_critic_reviews: 1,
                planner_timeout_secs: 5,
                critic_timeout_secs: 3,
            },
        };

        let json = serde_json::to_string(&packet).expect("serialize");
        let decoded: PlannerContextPacket = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, packet);

        let legacy_json = serde_json::json!({
            "request": "resume work",
            "originating_request": "resume work",
            "observation": {
                "ResumedInput": {
                    "memory_present": true,
                    "active_event_count": 2,
                    "prior_turns_completed": 1
                }
            },
            "memory_packet": null,
            "status_answer_count": 3,
            "remaining_steps": 8,
            "remaining_tool_calls": 3,
            "timeout_secs": 5,
            "critic_review_mode": "OnFailure",
            "control_plane_budget": {
                "remaining_planner_rounds": 7,
                "remaining_critic_reviews": 1,
                "planner_timeout_secs": 5,
                "critic_timeout_secs": 3
            }
        });
        let resumed_decoded: PlannerContextPacket =
            serde_json::from_value(legacy_json).expect("deserialize legacy resumed packet");
        assert_eq!(
            resumed_decoded.observation,
            PlannerObservation::ResumedInput {
                memory_present: true,
                active_event_count: 2,
                prior_turns_completed: 1,
                status_answer_count: 0,
                resume_provenance_history: vec![],
                resume_confirmation_source_history: vec![],
                plan_control_kind_history: vec![],
                dominant_resume_confirmation_pattern: None,
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
            }
        );
    }

    #[test]
    fn legacy_planner_context_packet_defaults_top_level_resumed_fields() {
        let packet: PlannerContextPacket = serde_json::from_value(serde_json::json!({
            "request": "inspect workspace",
            "originating_request": null,
            "observation": "InitialInput",
            "memory_packet": null,
            "remaining_steps": 8,
            "remaining_tool_calls": 3,
            "timeout_secs": 5,
            "critic_review_mode": "OnFailure",
            "control_plane_budget": {
                "remaining_planner_rounds": 7,
                "remaining_critic_reviews": 1,
                "planner_timeout_secs": 5,
                "critic_timeout_secs": 3
            }
        }))
        .expect("deserialize legacy planner context packet");

        assert_eq!(packet.request, "inspect workspace");
        assert_eq!(packet.originating_request, None);
        assert_eq!(packet.observation, PlannerObservation::InitialInput);
        assert_eq!(packet.memory_packet, None);
        assert_eq!(packet.status_answer_count, 0);
        assert!(packet.resume_provenance_history.is_empty());
        assert!(packet.resume_confirmation_source_history.is_empty());
        assert!(packet.plan_control_kind_history.is_empty());
        assert_eq!(packet.dominant_resume_confirmation_pattern, None);
        assert_eq!(packet.dominant_resume_stop_reason, None);
        assert_eq!(packet.resumed_append_state, ResumedAppendState::None);
    }

    #[test]
    fn legacy_planner_context_packet_defaults_nested_memory_packet_fields() {
        let packet: PlannerContextPacket = serde_json::from_value(serde_json::json!({
            "request": "inspect workspace",
            "originating_request": null,
            "observation": "InitialInput",
            "memory_packet": {
                "session_goal": "inspect workspace",
                "completed_steps": ["search workspace"],
                "open_steps": ["summarize findings"],
                "important_outputs": ["planner file found"]
            },
            "remaining_steps": 8,
            "remaining_tool_calls": 3,
            "timeout_secs": 5,
            "critic_review_mode": "OnFailure",
            "control_plane_budget": {
                "remaining_planner_rounds": 7,
                "remaining_critic_reviews": 1,
                "planner_timeout_secs": 5,
                "critic_timeout_secs": 3
            }
        }))
        .expect("deserialize legacy planner context packet with nested legacy memory packet");

        assert_eq!(packet.request, "inspect workspace");
        let memory_packet = packet.memory_packet.expect("memory packet");
        assert_eq!(
            memory_packet.session_goal.as_deref(),
            Some("inspect workspace")
        );
        assert_eq!(memory_packet.completed_steps, vec!["search workspace"]);
        assert_eq!(memory_packet.open_steps, vec!["summarize findings"]);
        assert_eq!(memory_packet.important_outputs, vec!["planner file found"]);
        assert!(memory_packet.tool_findings.is_empty());
        assert!(memory_packet.critic_findings.is_empty());
        assert!(memory_packet.pending_questions.is_empty());
        assert_eq!(memory_packet.last_user_intent, None);
        assert_eq!(memory_packet.active_queue, None);
        assert_eq!(memory_packet.last_queue_update_action, None);
        assert_eq!(memory_packet.status_answer_count, 0);
        assert!(memory_packet.resume_provenance_history.is_empty());
        assert!(memory_packet.resume_confirmation_source_history.is_empty());
        assert!(memory_packet.plan_control_kind_history.is_empty());
        assert_eq!(memory_packet.dominant_resume_confirmation_pattern, None);
        assert_eq!(memory_packet.dominant_resume_stop_reason, None);
        assert_eq!(memory_packet.resumed_append_state, ResumedAppendState::None);
        assert!(memory_packet.delegation_history.is_empty());
    }

    #[test]
    fn legacy_session_memory_packet_defaults_typed_fields() {
        let packet: SessionMemoryPacket = serde_json::from_value(serde_json::json!({
            "session_goal": "inspect workspace",
            "completed_steps": ["search workspace"],
            "open_steps": ["summarize findings"],
            "important_outputs": ["planner file found"]
        }))
        .expect("deserialize legacy memory packet");

        assert_eq!(packet.session_goal.as_deref(), Some("inspect workspace"));
        assert_eq!(packet.completed_steps, vec!["search workspace"]);
        assert_eq!(packet.open_steps, vec!["summarize findings"]);
        assert_eq!(packet.important_outputs, vec!["planner file found"]);
        assert!(packet.tool_findings.is_empty());
        assert!(packet.critic_findings.is_empty());
        assert!(packet.pending_questions.is_empty());
        assert_eq!(packet.last_user_intent, None);
        assert_eq!(packet.active_queue, None);
        assert_eq!(packet.active_queue_goal, None);
        assert_eq!(packet.active_queue_done_condition, None);
        assert_eq!(packet.last_queue_update_action, None);
        assert_eq!(packet.active_queue_resume_provenance, None);
        assert_eq!(packet.active_queue_resume_confirmation_source, None);
        assert_eq!(packet.active_queue_trace_id, None);
        assert_eq!(packet.active_queue_preplanned, None);
        assert_eq!(packet.status_answer_count, 0);
        assert!(packet.resume_provenance_history.is_empty());
        assert!(packet.resume_confirmation_source_history.is_empty());
        assert!(packet.plan_control_kind_history.is_empty());
        assert_eq!(packet.dominant_resume_confirmation_pattern, None);
        assert_eq!(packet.dominant_resume_stop_reason, None);
        assert_eq!(packet.resumed_append_state, ResumedAppendState::None);
        assert!(packet.delegation_history.is_empty());
    }

    #[test]
    fn legacy_session_compaction_defaults_memory_packet() {
        let compaction: SessionCompaction = serde_json::from_value(serde_json::json!({
            "session_id": "session-1",
            "seq": 7,
            "source_event_count": 12,
            "active_events_from_seq": 5,
            "turns_compacted": 3,
            "summary": "compacted old session state"
        }))
        .expect("deserialize legacy session compaction");

        assert_eq!(compaction.session_id, SessionId("session-1".to_string()));
        assert_eq!(compaction.seq, 7);
        assert_eq!(compaction.source_event_count, 12);
        assert_eq!(compaction.active_events_from_seq, 5);
        assert_eq!(compaction.turns_compacted, 3);
        assert_eq!(compaction.summary, "compacted old session state");
        assert_eq!(compaction.memory_packet, None);
    }

    #[test]
    fn legacy_session_compaction_defaults_nested_memory_packet_fields() {
        let compaction: SessionCompaction = serde_json::from_value(serde_json::json!({
            "session_id": "session-1",
            "seq": 7,
            "source_event_count": 12,
            "active_events_from_seq": 5,
            "turns_compacted": 3,
            "summary": "compacted old session state",
            "memory_packet": {
                "session_goal": "inspect workspace",
                "completed_steps": ["search workspace"],
                "open_steps": ["summarize findings"],
                "important_outputs": ["planner file found"]
            }
        }))
        .expect("deserialize legacy session compaction with nested legacy packet");

        assert_eq!(compaction.session_id, SessionId("session-1".to_string()));
        assert_eq!(compaction.summary, "compacted old session state");
        let packet = compaction.memory_packet.expect("memory packet");
        assert_eq!(packet.session_goal.as_deref(), Some("inspect workspace"));
        assert_eq!(packet.completed_steps, vec!["search workspace"]);
        assert_eq!(packet.open_steps, vec!["summarize findings"]);
        assert_eq!(packet.important_outputs, vec!["planner file found"]);
        assert!(packet.tool_findings.is_empty());
        assert!(packet.critic_findings.is_empty());
        assert!(packet.pending_questions.is_empty());
        assert_eq!(packet.last_user_intent, None);
        assert_eq!(packet.active_queue, None);
        assert_eq!(packet.last_queue_update_action, None);
        assert_eq!(packet.status_answer_count, 0);
        assert!(packet.resume_provenance_history.is_empty());
        assert!(packet.resume_confirmation_source_history.is_empty());
        assert!(packet.plan_control_kind_history.is_empty());
        assert_eq!(packet.dominant_resume_confirmation_pattern, None);
        assert_eq!(packet.dominant_resume_stop_reason, None);
        assert_eq!(packet.resumed_append_state, ResumedAppendState::None);
        assert!(packet.delegation_history.is_empty());
    }

    #[test]
    fn legacy_resumed_input_observation_defaults_typed_fields() {
        let observation: PlannerObservation = serde_json::from_value(serde_json::json!({
            "ResumedInput": {
                "memory_present": true,
                "active_event_count": 2,
                "prior_turns_completed": 1
            }
        }))
        .expect("deserialize legacy resumed input observation");

        assert_eq!(
            observation,
            PlannerObservation::ResumedInput {
                memory_present: true,
                active_event_count: 2,
                prior_turns_completed: 1,
                status_answer_count: 0,
                resume_provenance_history: vec![],
                resume_confirmation_source_history: vec![],
                plan_control_kind_history: vec![],
                dominant_resume_confirmation_pattern: None,
                dominant_resume_stop_reason: None,
                resumed_append_state: ResumedAppendState::None,
            }
        );
    }

    #[test]
    fn runtime_cancel_command_metadata_stays_runtime_first() {
        let command = RuntimeCommand::cancel_session(
            SessionId("session-1".to_string()),
            "user cancel".to_string(),
        );
        let metadata = command.metadata();

        assert_eq!(command.id(), RuntimeCommandId::CancelSession);
        assert_eq!(metadata.id, RuntimeCommandId::CancelSession);
        assert_eq!(metadata.name, "cancel");
        assert_eq!(metadata.kind, RuntimeCommandKind::SessionControl);
        assert!(metadata.immediate);
        assert!(metadata.user_invocable);
        assert_eq!(metadata.availability.scope, RuntimeCommandScope::Session);
        assert!(metadata.availability.requires_session);
        assert!(metadata.availability.supports_persisted_session);
        assert!(metadata.availability.supports_live_session);
    }

    #[test]
    fn runtime_pending_tool_approval_commands_use_control_request_metadata() {
        let target = PendingToolApprovalCommandTarget {
            session_id: SessionId("session-1".to_string()),
            selector: PendingToolApprovalCommandSelector {
                call_id: ToolCallId("call-1".to_string()),
                request_id: Some(PendingToolApprovalId("request-1".to_string())),
            },
        };
        let approve = RuntimeCommand::approve_pending_tool_approval(
            target.clone(),
            AgentProfile::coding_default(),
        );
        let deny = RuntimeCommand::deny_pending_tool_approval(
            target,
            "deny".to_string(),
            AgentProfile::coding_default(),
        );
        let release = RuntimeCommand::release_attached_reconnect(AttachedReconnectLeaseToken {
            session_id: SessionId("session-2".to_string()),
            task_id: TaskId("task-2".to_string()),
            generation: 2,
            claim_id: 9,
        });
        let interrupt = RuntimeCommand::interrupt_attached_reconnect(
            AttachedReconnectLeaseToken {
                session_id: SessionId("session-3".to_string()),
                task_id: TaskId("task-3".to_string()),
                generation: 4,
                claim_id: 12,
            },
            "interrupt".to_string(),
        );
        let deferred_cancel = RuntimeCommand::deferred_cancel_attached_reconnect(
            AttachedReconnectLeaseToken {
                session_id: SessionId("session-4".to_string()),
                task_id: TaskId("task-4".to_string()),
                generation: 5,
                claim_id: 13,
            },
            "defer cancel".to_string(),
        );

        let approve_metadata = approve.metadata();
        assert_eq!(approve.id(), RuntimeCommandId::ApprovePendingToolApproval);
        assert_eq!(
            approve_metadata.id,
            RuntimeCommandId::ApprovePendingToolApproval
        );
        assert_eq!(approve_metadata.name, "approve-pending-tool-approval");
        assert_eq!(approve_metadata.kind, RuntimeCommandKind::ControlRequest);
        assert!(approve_metadata.immediate);
        assert!(approve_metadata.user_invocable);
        assert_eq!(
            approve_metadata.availability.scope,
            RuntimeCommandScope::PendingToolApproval
        );
        assert!(approve_metadata.availability.requires_session);
        assert!(approve_metadata.availability.supports_persisted_session);
        assert!(!approve_metadata.availability.supports_live_session);

        let deny_metadata = deny.metadata();
        assert_eq!(deny.id(), RuntimeCommandId::DenyPendingToolApproval);
        assert_eq!(deny_metadata.id, RuntimeCommandId::DenyPendingToolApproval);
        assert_eq!(deny_metadata.name, "deny-pending-tool-approval");
        assert_eq!(deny_metadata.kind, RuntimeCommandKind::ControlRequest);
        assert_eq!(
            deny_metadata.availability.scope,
            RuntimeCommandScope::PendingToolApproval
        );
        assert!(deny_metadata.availability.requires_session);
        assert!(deny_metadata.availability.supports_persisted_session);
        assert!(!deny_metadata.availability.supports_live_session);

        let release_metadata = release.metadata();
        assert_eq!(release.id(), RuntimeCommandId::ReleaseAttachedReconnect);
        assert_eq!(
            release_metadata.id,
            RuntimeCommandId::ReleaseAttachedReconnect
        );
        assert_eq!(release_metadata.name, "release-attached-reconnect");
        assert_eq!(release_metadata.kind, RuntimeCommandKind::SessionControl);
        assert_eq!(
            release_metadata.availability.scope,
            RuntimeCommandScope::Session
        );
        assert!(release_metadata.availability.requires_session);
        assert!(!release_metadata.availability.supports_persisted_session);
        assert!(release_metadata.availability.supports_live_session);

        let interrupt_metadata = interrupt.metadata();
        assert_eq!(interrupt.id(), RuntimeCommandId::InterruptAttachedReconnect);
        assert_eq!(
            interrupt_metadata.id,
            RuntimeCommandId::InterruptAttachedReconnect
        );
        assert_eq!(interrupt_metadata.name, "interrupt-attached-reconnect");
        assert_eq!(interrupt_metadata.kind, RuntimeCommandKind::SessionControl);
        assert_eq!(
            interrupt_metadata.availability.scope,
            RuntimeCommandScope::Session
        );
        assert!(interrupt_metadata.availability.requires_session);
        assert!(!interrupt_metadata.availability.supports_persisted_session);
        assert!(interrupt_metadata.availability.supports_live_session);

        let deferred_cancel_metadata = deferred_cancel.metadata();
        assert_eq!(
            deferred_cancel.id(),
            RuntimeCommandId::DeferredCancelAttachedReconnect
        );
        assert_eq!(
            deferred_cancel_metadata.id,
            RuntimeCommandId::DeferredCancelAttachedReconnect
        );
        assert_eq!(
            deferred_cancel_metadata.name,
            "deferred-cancel-attached-reconnect"
        );
        assert_eq!(
            deferred_cancel_metadata.kind,
            RuntimeCommandKind::SessionControl
        );
        assert_eq!(
            deferred_cancel_metadata.availability.scope,
            RuntimeCommandScope::Session
        );
        assert!(deferred_cancel_metadata.availability.requires_session);
        assert!(
            !deferred_cancel_metadata
                .availability
                .supports_persisted_session
        );
        assert!(deferred_cancel_metadata.availability.supports_live_session);
    }

    #[test]
    fn runtime_command_result_round_trips() {
        let result = RuntimeCommandResult {
            metadata: RuntimeCommandMetadata::builtin(RuntimeCommandId::CancelSession),
            output: RuntimeCommandOutput::CancelSession(CancelSessionCommandOutput {
                session_id: SessionId("session-1".to_string()),
                task_id: TaskId("task-1".to_string()),
                state: ExecutionState::Cancelled,
                final_output: "session cancelled: user cancel".to_string(),
            }),
        };

        let json = serde_json::to_string(&result).expect("serialize");
        let decoded: RuntimeCommandResult = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, result);
    }

    #[test]
    fn runtime_pending_tool_approval_command_result_round_trips() {
        let result = RuntimeCommandResult {
            metadata: RuntimeCommandMetadata::builtin(RuntimeCommandId::ApprovePendingToolApproval),
            output: RuntimeCommandOutput::ApprovePendingToolApproval(
                PendingToolApprovalCommandOutput {
                    session_id: SessionId("session-1".to_string()),
                    task_id: TaskId("task-1".to_string()),
                    state: ExecutionState::Completed,
                    final_output: "approved".to_string(),
                },
            ),
        };

        let json = serde_json::to_string(&result).expect("serialize");
        let decoded: RuntimeCommandResult = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, result);
    }

    #[test]
    fn runtime_attached_reconnect_command_result_round_trips() {
        let result = RuntimeCommandResult {
            metadata: RuntimeCommandMetadata::builtin(RuntimeCommandId::ReleaseAttachedReconnect),
            output: RuntimeCommandOutput::ReleaseAttachedReconnect(
                AttachedReconnectCommandOutput {
                    lease: AttachedReconnectLeaseToken {
                        session_id: SessionId("session-1".to_string()),
                        task_id: TaskId("task-1".to_string()),
                        generation: 3,
                        claim_id: 11,
                    },
                },
            ),
        };

        let json = serde_json::to_string(&result).expect("serialize");
        let decoded: RuntimeCommandResult = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, result);
    }

    #[test]
    fn runtime_attached_reconnect_interrupt_command_result_round_trips() {
        let result = RuntimeCommandResult {
            metadata: RuntimeCommandMetadata::builtin(RuntimeCommandId::InterruptAttachedReconnect),
            output: RuntimeCommandOutput::InterruptAttachedReconnect(CancelSessionCommandOutput {
                session_id: SessionId("session-1".to_string()),
                task_id: TaskId("task-1".to_string()),
                state: ExecutionState::Cancelled,
                final_output: "session cancelled: interrupt".to_string(),
            }),
        };

        let json = serde_json::to_string(&result).expect("serialize");
        let decoded: RuntimeCommandResult = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, result);
    }

    #[test]
    fn runtime_attached_reconnect_deferred_cancel_command_result_round_trips() {
        let result = RuntimeCommandResult {
            metadata: RuntimeCommandMetadata::builtin(
                RuntimeCommandId::DeferredCancelAttachedReconnect,
            ),
            output: RuntimeCommandOutput::DeferredCancelAttachedReconnect(
                AttachedReconnectCommandOutput {
                    lease: AttachedReconnectLeaseToken {
                        session_id: SessionId("session-1".to_string()),
                        task_id: TaskId("task-1".to_string()),
                        generation: 3,
                        claim_id: 11,
                    },
                },
            ),
        };

        let json = serde_json::to_string(&result).expect("serialize");
        let decoded: RuntimeCommandResult = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, result);
    }

    #[test]
    fn attached_reconnect_lease_token_round_trips() {
        let token = AttachedReconnectLeaseToken {
            session_id: SessionId("session-1".to_string()),
            task_id: TaskId("task-1".to_string()),
            generation: 7,
            claim_id: 42,
        };

        let json = serde_json::to_string(&token).expect("serialize");
        let decoded: AttachedReconnectLeaseToken =
            serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, token);
    }

    #[test]
    fn remote_control_request_envelope_round_trips() {
        let envelope = RemoteControlRequestEnvelope {
            request_id: RemoteControlRequestId("remote-request-1".to_string()),
            session_id: SessionId("session-1".to_string()),
            actor_role: RemoteControlActorRole::Controller,
            kind: RemoteControlRequestKind::ApprovePendingToolApproval,
            target: RemoteControlTarget::PendingApproval {
                session_id: SessionId("session-1".to_string()),
                call_id: ToolCallId("call-1".to_string()),
                request_id: Some(PendingToolApprovalId("pending-1".to_string())),
            },
            payload: RemoteControlRequestPayload::PendingApprovalResolution {
                reason: None,
                profile: AgentProfile::coding_default(),
            },
        };

        let json = serde_json::to_string(&envelope).expect("serialize");
        let decoded: RemoteControlRequestEnvelope =
            serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, envelope);
    }

    #[test]
    fn remote_control_response_envelope_round_trips() {
        let pending = PendingToolApproval {
            request_id: Some(PendingToolApprovalId("pending-1".to_string())),
            trace_id: None,
            task_step_id: None,
            turn_index: Some(3),
            worker_prompt: None,
            worker_source_request: None,
            call: ToolCall {
                id: ToolCallId("call-1".to_string()),
                tool_name: "shell".to_string(),
                arguments: serde_json::json!({"command":"printf test"}),
                requested_by: AgentId("worker-1".to_string()),
            },
        };
        let response = RemoteControlResponseEnvelope {
            request_id: RemoteControlRequestId("remote-request-1".to_string()),
            session_id: SessionId("session-1".to_string()),
            outcome: RemoteControlResponseOutcome::Completed,
            boundary: Some(RemoteControlBoundarySummary::WaitingForApproval {
                task_id: Some(TaskId("task-1".to_string())),
                call_id: ToolCallId("call-1".to_string()),
                request_id: Some(PendingToolApprovalId("pending-1".to_string())),
            }),
            control_request: Some(ControlRequestRecord::resolved_tool_approval(
                SessionId("session-1".to_string()),
                Some(TaskId("task-1".to_string())),
                &pending,
                ControlRequestResolutionSummary::Approved,
            )),
            resolution_summary: Some(ControlRequestResolutionSummary::Approved),
            attach_payload: None,
            message: Some("approved".to_string()),
        };

        let json = serde_json::to_string(&response).expect("serialize");
        let decoded: RemoteControlResponseEnvelope =
            serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, response);
    }

    #[test]
    fn remote_control_response_envelope_round_trips_attach_payload() {
        let response = RemoteControlResponseEnvelope {
            request_id: RemoteControlRequestId("remote-request-attach".to_string()),
            session_id: SessionId("session-attach".to_string()),
            outcome: RemoteControlResponseOutcome::Completed,
            boundary: Some(RemoteControlBoundarySummary::Released {
                task_id: TaskId("task-attach".to_string()),
                generation: 11,
            }),
            control_request: None,
            resolution_summary: None,
            attach_payload: Some(RemoteControlAttachmentPayload {
                actor_role: RemoteControlActorRole::ReconnectingController,
                lease: AttachedReconnectLeaseToken {
                    session_id: SessionId("session-attach".to_string()),
                    task_id: TaskId("task-attach".to_string()),
                    generation: 11,
                    claim_id: 5,
                },
            }),
            message: Some("attached".to_string()),
        };

        let json = serde_json::to_string(&response).expect("serialize");
        let decoded: RemoteControlResponseEnvelope =
            serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, response);
    }

    #[test]
    fn remote_control_cancel_envelope_round_trips() {
        let envelope = RemoteControlCancelEnvelope {
            request_id: RemoteControlRequestId("remote-request-2".to_string()),
            cancelled_request_id: RemoteControlRequestId("remote-request-1".to_string()),
            reason: "viewer disconnected".to_string(),
        };

        let json = serde_json::to_string(&envelope).expect("serialize");
        let decoded: RemoteControlCancelEnvelope =
            serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, envelope);
    }

    #[test]
    fn remote_manager_session_view_round_trips_without_runtime_handle_fields() {
        let view = RemoteManagerSessionView {
            actor_role: RemoteControlActorRole::Viewer,
            snapshot: RemoteControlSessionSnapshot {
                session_id: SessionId("session-manager".to_string()),
                boundary: Some(RemoteControlBoundarySummary::CurrentOwner {
                    task_id: TaskId("task-manager".to_string()),
                    generation: 3,
                    claim_id: 7,
                }),
                control_request: None,
                requests: vec![],
            },
            attach_admission: RemoteManagerAttachAdmissionView {
                actor_role: RemoteControlActorRole::Viewer,
                outcome: RemoteControlResponseOutcome::Admitted,
                boundary: Some(RemoteControlBoundarySummary::CurrentOwner {
                    task_id: TaskId("task-manager".to_string()),
                    generation: 3,
                    claim_id: 7,
                }),
                message: None,
            },
        };

        let json = serde_json::to_value(&view).expect("serialize");
        let decoded: RemoteManagerSessionView =
            serde_json::from_value(json.clone()).expect("deserialize");

        assert_eq!(decoded, view);
        assert!(json.get("attach_payload").is_none());
        assert!(json.get("lease").is_none());
        assert!(
            json.get("attach_admission")
                .and_then(serde_json::Value::as_object)
                .is_some()
        );
    }

    #[test]
    fn remote_manager_request_result_round_trips() {
        let request = RemoteControlRequestEnvelope {
            request_id: RemoteControlRequestId("remote-manager-request".to_string()),
            session_id: SessionId("session-manager-request".to_string()),
            actor_role: RemoteControlActorRole::Controller,
            kind: RemoteControlRequestKind::CancelSession,
            target: RemoteControlTarget::Session {
                session_id: SessionId("session-manager-request".to_string()),
                generation: Some(4),
            },
            payload: RemoteControlRequestPayload::SessionReason {
                reason: "manager request".to_string(),
            },
        };
        let response = RemoteControlResponseEnvelope {
            request_id: request.request_id.clone(),
            session_id: request.session_id.clone(),
            outcome: RemoteControlResponseOutcome::Completed,
            boundary: Some(RemoteControlBoundarySummary::Cancelled {
                task_id: TaskId("task-manager-request".to_string()),
                live_generation: None,
                final_output: Some("session cancelled: manager request".to_string()),
            }),
            control_request: None,
            resolution_summary: None,
            attach_payload: None,
            message: None,
        };
        let request_record = RemoteControlRequestRecord::from_response(&request, &response);
        let result = RemoteManagerRequestResult {
            response,
            request_record,
            view: RemoteManagerSessionView {
                actor_role: RemoteControlActorRole::Controller,
                snapshot: RemoteControlSessionSnapshot {
                    session_id: request.session_id.clone(),
                    boundary: Some(RemoteControlBoundarySummary::Cancelled {
                        task_id: TaskId("task-manager-request".to_string()),
                        live_generation: None,
                        final_output: Some("session cancelled: manager request".to_string()),
                    }),
                    control_request: None,
                    requests: vec![],
                },
                attach_admission: RemoteManagerAttachAdmissionView {
                    actor_role: RemoteControlActorRole::Controller,
                    outcome: RemoteControlResponseOutcome::Blocked,
                    boundary: Some(RemoteControlBoundarySummary::Cancelled {
                        task_id: TaskId("task-manager-request".to_string()),
                        live_generation: None,
                        final_output: Some("session cancelled: manager request".to_string()),
                    }),
                    message: Some("session is cancelled".to_string()),
                },
            },
        };

        let json = serde_json::to_string(&result).expect("serialize");
        let decoded: RemoteManagerRequestResult = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, result);
    }

    #[test]
    fn remote_manager_cancel_result_round_trips() {
        let request = RemoteControlRequestEnvelope {
            request_id: RemoteControlRequestId("remote-manager-cancelled".to_string()),
            session_id: SessionId("session-manager-cancel".to_string()),
            actor_role: RemoteControlActorRole::Viewer,
            kind: RemoteControlRequestKind::AttachViewer,
            target: RemoteControlTarget::Session {
                session_id: SessionId("session-manager-cancel".to_string()),
                generation: Some(4),
            },
            payload: RemoteControlRequestPayload::None,
        };
        let response = RemoteControlResponseEnvelope {
            request_id: request.request_id.clone(),
            session_id: request.session_id.clone(),
            outcome: RemoteControlResponseOutcome::Admitted,
            boundary: Some(RemoteControlBoundarySummary::Attachable {
                task_id: TaskId("task-manager-cancel".to_string()),
                generation: 4,
            }),
            control_request: None,
            resolution_summary: None,
            attach_payload: None,
            message: None,
        };
        let cancelled_record = RemoteControlRequestRecord::from_response(&request, &response)
            .apply_cancel(&RemoteControlCancelEnvelope {
                request_id: RemoteControlRequestId("remote-manager-cancel-marker".to_string()),
                cancelled_request_id: request.request_id.clone(),
                reason: "viewer disconnected".to_string(),
            })
            .expect("cancel should apply");
        let result = RemoteManagerCancelResult {
            cancelled_record: Some(cancelled_record),
            view: RemoteManagerSessionView {
                actor_role: RemoteControlActorRole::Viewer,
                snapshot: RemoteControlSessionSnapshot {
                    session_id: request.session_id.clone(),
                    boundary: Some(RemoteControlBoundarySummary::Attachable {
                        task_id: TaskId("task-manager-cancel".to_string()),
                        generation: 4,
                    }),
                    control_request: None,
                    requests: vec![],
                },
                attach_admission: RemoteManagerAttachAdmissionView {
                    actor_role: RemoteControlActorRole::Viewer,
                    outcome: RemoteControlResponseOutcome::Admitted,
                    boundary: Some(RemoteControlBoundarySummary::Attachable {
                        task_id: TaskId("task-manager-cancel".to_string()),
                        generation: 4,
                    }),
                    message: None,
                },
            },
        };

        let json = serde_json::to_string(&result).expect("serialize");
        let decoded: RemoteManagerCancelResult = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, result);
    }

    #[test]
    fn remote_manager_bridge_messages_round_trip() {
        let request = RemoteControlRequestEnvelope {
            request_id: RemoteControlRequestId("remote-manager-message-request".to_string()),
            session_id: SessionId("session-manager-message".to_string()),
            actor_role: RemoteControlActorRole::Controller,
            kind: RemoteControlRequestKind::CancelSession,
            target: RemoteControlTarget::Session {
                session_id: SessionId("session-manager-message".to_string()),
                generation: Some(9),
            },
            payload: RemoteControlRequestPayload::SessionReason {
                reason: "message bridge request".to_string(),
            },
        };
        let cancel = RemoteControlCancelEnvelope {
            request_id: RemoteControlRequestId("remote-manager-message-cancel".to_string()),
            cancelled_request_id: request.request_id.clone(),
            reason: "bridge dropped".to_string(),
        };

        let open = RemoteManagerBridgeInboundMessage::Open {
            session_id: request.session_id.clone(),
            actor_role: RemoteControlActorRole::Viewer,
        };
        let forwarded = RemoteManagerBridgeInboundMessage::Request {
            session_id: request.session_id.clone(),
            actor_role: RemoteControlActorRole::Viewer,
            request: request.clone(),
        };
        let cancelled = RemoteManagerBridgeInboundMessage::Cancel {
            session_id: request.session_id.clone(),
            actor_role: RemoteControlActorRole::Viewer,
            cancel: cancel.clone(),
        };

        for message in [open, forwarded, cancelled] {
            let json = serde_json::to_string(&message).expect("serialize inbound");
            let decoded: RemoteManagerBridgeInboundMessage =
                serde_json::from_str(&json).expect("deserialize inbound");
            assert_eq!(decoded, message);
        }

        let opened_view = RemoteManagerSessionView {
            actor_role: RemoteControlActorRole::Viewer,
            snapshot: RemoteControlSessionSnapshot {
                session_id: request.session_id.clone(),
                boundary: Some(RemoteControlBoundarySummary::Attachable {
                    task_id: TaskId("task-manager-message".to_string()),
                    generation: 9,
                }),
                control_request: None,
                requests: vec![],
            },
            attach_admission: RemoteManagerAttachAdmissionView {
                actor_role: RemoteControlActorRole::Viewer,
                outcome: RemoteControlResponseOutcome::Admitted,
                boundary: Some(RemoteControlBoundarySummary::Attachable {
                    task_id: TaskId("task-manager-message".to_string()),
                    generation: 9,
                }),
                message: None,
            },
        };
        let response = RemoteControlResponseEnvelope {
            request_id: request.request_id.clone(),
            session_id: request.session_id.clone(),
            outcome: RemoteControlResponseOutcome::Completed,
            boundary: Some(RemoteControlBoundarySummary::Cancelled {
                task_id: TaskId("task-manager-message".to_string()),
                live_generation: None,
                final_output: Some("session cancelled: message bridge request".to_string()),
            }),
            control_request: None,
            resolution_summary: None,
            attach_payload: None,
            message: None,
        };
        let request_record = RemoteControlRequestRecord::from_response(&request, &response);
        let cancel_record = request_record
            .apply_cancel(&cancel)
            .expect("cancel should apply to request result");

        let outbound_messages = [
            RemoteManagerBridgeOutboundMessage::Opened(opened_view.clone()),
            RemoteManagerBridgeOutboundMessage::RequestResult(RemoteManagerRequestResult {
                response,
                request_record,
                view: opened_view.clone(),
            }),
            RemoteManagerBridgeOutboundMessage::CancelResult(RemoteManagerCancelResult {
                cancelled_record: Some(cancel_record),
                view: opened_view,
            }),
        ];

        for message in outbound_messages {
            let json = serde_json::to_string(&message).expect("serialize outbound");
            let decoded: RemoteManagerBridgeOutboundMessage =
                serde_json::from_str(&json).expect("deserialize outbound");
            assert_eq!(decoded, message);
        }
    }

    #[test]
    fn remote_control_request_record_round_trips() {
        let request = RemoteControlRequestEnvelope {
            request_id: RemoteControlRequestId("remote-record-1".to_string()),
            session_id: SessionId("session-record".to_string()),
            actor_role: RemoteControlActorRole::Controller,
            kind: RemoteControlRequestKind::CancelSession,
            target: RemoteControlTarget::Session {
                session_id: SessionId("session-record".to_string()),
                generation: Some(7),
            },
            payload: RemoteControlRequestPayload::SessionReason {
                reason: "requested by record".to_string(),
            },
        };
        let response = RemoteControlResponseEnvelope {
            request_id: request.request_id.clone(),
            session_id: request.session_id.clone(),
            outcome: RemoteControlResponseOutcome::Admitted,
            boundary: Some(RemoteControlBoundarySummary::Attachable {
                task_id: TaskId("task-record".to_string()),
                generation: 7,
            }),
            control_request: None,
            resolution_summary: None,
            attach_payload: None,
            message: None,
        };
        let record = RemoteControlRequestRecord::from_response(&request, &response);

        let json = serde_json::to_string(&record).expect("serialize");
        let decoded: RemoteControlRequestRecord = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, record);
        assert_eq!(decoded.state, RemoteControlRequestLifecycleState::Admitted);
    }

    #[test]
    fn remote_control_request_record_projects_cancel_envelope() {
        let request = RemoteControlRequestEnvelope {
            request_id: RemoteControlRequestId("remote-record-2".to_string()),
            session_id: SessionId("session-record".to_string()),
            actor_role: RemoteControlActorRole::Controller,
            kind: RemoteControlRequestKind::ApprovePendingToolApproval,
            target: RemoteControlTarget::PendingApproval {
                session_id: SessionId("session-record".to_string()),
                call_id: ToolCallId("call-record".to_string()),
                request_id: Some(PendingToolApprovalId("pending-record".to_string())),
            },
            payload: RemoteControlRequestPayload::PendingApprovalResolution {
                reason: Some("approved by controller".to_string()),
                profile: AgentProfile::coding_default(),
            },
        };
        let response = RemoteControlResponseEnvelope {
            request_id: request.request_id.clone(),
            session_id: request.session_id.clone(),
            outcome: RemoteControlResponseOutcome::Admitted,
            boundary: Some(RemoteControlBoundarySummary::WaitingForApproval {
                task_id: Some(TaskId("task-record".to_string())),
                call_id: ToolCallId("call-record".to_string()),
                request_id: Some(PendingToolApprovalId("pending-record".to_string())),
            }),
            control_request: None,
            resolution_summary: None,
            attach_payload: None,
            message: None,
        };
        let record = RemoteControlRequestRecord::from_response(&request, &response);
        let cancel = RemoteControlCancelEnvelope {
            request_id: RemoteControlRequestId("remote-record-cancel".to_string()),
            cancelled_request_id: request.request_id.clone(),
            reason: "controller disconnected".to_string(),
        };
        let cancelled = record
            .apply_cancel(&cancel)
            .expect("cancel should apply to matching request");

        assert_eq!(
            cancelled.state,
            RemoteControlRequestLifecycleState::Cancelled
        );
        assert_eq!(cancelled.cancelled_by, Some(cancel.request_id));
        assert_eq!(
            cancelled.cancel_reason,
            Some("controller disconnected".to_string())
        );
    }

    #[test]
    fn remote_control_request_record_projects_attach_payload() {
        let request = RemoteControlRequestEnvelope {
            request_id: RemoteControlRequestId("remote-record-attach".to_string()),
            session_id: SessionId("session-attach".to_string()),
            actor_role: RemoteControlActorRole::Controller,
            kind: RemoteControlRequestKind::AttachController,
            target: RemoteControlTarget::Session {
                session_id: SessionId("session-attach".to_string()),
                generation: Some(11),
            },
            payload: RemoteControlRequestPayload::None,
        };
        let attach_payload = RemoteControlAttachmentPayload {
            actor_role: RemoteControlActorRole::Controller,
            lease: AttachedReconnectLeaseToken {
                session_id: SessionId("session-attach".to_string()),
                task_id: TaskId("task-attach".to_string()),
                generation: 11,
                claim_id: 5,
            },
        };
        let response = RemoteControlResponseEnvelope {
            request_id: request.request_id.clone(),
            session_id: request.session_id.clone(),
            outcome: RemoteControlResponseOutcome::Completed,
            boundary: Some(RemoteControlBoundarySummary::Released {
                task_id: TaskId("task-attach".to_string()),
                generation: 11,
            }),
            control_request: None,
            resolution_summary: None,
            attach_payload: Some(attach_payload.clone()),
            message: Some("attached".to_string()),
        };
        let record = RemoteControlRequestRecord::from_response(&request, &response);

        let json = serde_json::to_string(&record).expect("serialize");
        let decoded: RemoteControlRequestRecord = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, record);
        assert_eq!(decoded.attach_payload, Some(attach_payload));
        assert_eq!(decoded.state, RemoteControlRequestLifecycleState::Completed);
    }

    #[test]
    fn remote_control_session_snapshot_round_trips() {
        let snapshot = RemoteControlSessionSnapshot {
            session_id: SessionId("session-snapshot".to_string()),
            boundary: Some(RemoteControlBoundarySummary::Attachable {
                task_id: TaskId("task-snapshot".to_string()),
                generation: 3,
            }),
            control_request: None,
            requests: vec![],
        };

        let json = serde_json::to_string(&snapshot).expect("serialize");
        let decoded: RemoteControlSessionSnapshot =
            serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, snapshot);
    }

    #[test]
    fn remote_control_session_snapshot_carries_completed_attach_request_with_attach_payload() {
        let request = RemoteControlRequestEnvelope {
            request_id: RemoteControlRequestId("remote-snapshot-attach".to_string()),
            session_id: SessionId("session-snapshot-attach".to_string()),
            actor_role: RemoteControlActorRole::Controller,
            kind: RemoteControlRequestKind::AttachController,
            target: RemoteControlTarget::Session {
                session_id: SessionId("session-snapshot-attach".to_string()),
                generation: Some(11),
            },
            payload: RemoteControlRequestPayload::None,
        };
        let attach_payload = RemoteControlAttachmentPayload {
            actor_role: RemoteControlActorRole::Controller,
            lease: AttachedReconnectLeaseToken {
                session_id: SessionId("session-snapshot-attach".to_string()),
                task_id: TaskId("task-snapshot-attach".to_string()),
                generation: 11,
                claim_id: 8,
            },
        };
        let response = RemoteControlResponseEnvelope {
            request_id: request.request_id.clone(),
            session_id: request.session_id.clone(),
            outcome: RemoteControlResponseOutcome::Completed,
            boundary: Some(RemoteControlBoundarySummary::Released {
                task_id: TaskId("task-snapshot-attach".to_string()),
                generation: 11,
            }),
            control_request: None,
            resolution_summary: None,
            attach_payload: Some(attach_payload.clone()),
            message: Some("attached".to_string()),
        };
        let request_record = RemoteControlRequestRecord::from_response(&request, &response);
        let snapshot = RemoteControlSessionSnapshot {
            session_id: request.session_id.clone(),
            boundary: response.boundary.clone(),
            control_request: response.control_request.clone(),
            requests: vec![request_record],
        };

        let json = serde_json::to_string(&snapshot).expect("serialize");
        let decoded: RemoteControlSessionSnapshot =
            serde_json::from_str(&json).expect("deserialize");

        assert_eq!(decoded, snapshot);
        assert_eq!(decoded.requests.len(), 1);
        assert_eq!(decoded.requests[0].attach_payload, Some(attach_payload));
        assert_eq!(
            decoded.requests[0].state,
            RemoteControlRequestLifecycleState::Completed
        );
    }

    #[test]
    fn remote_control_session_snapshot_carries_admitted_viewer_attach_without_attach_payload() {
        let request = RemoteControlRequestEnvelope {
            request_id: RemoteControlRequestId("remote-snapshot-viewer".to_string()),
            session_id: SessionId("session-snapshot-viewer".to_string()),
            actor_role: RemoteControlActorRole::Viewer,
            kind: RemoteControlRequestKind::AttachViewer,
            target: RemoteControlTarget::Session {
                session_id: SessionId("session-snapshot-viewer".to_string()),
                generation: Some(5),
            },
            payload: RemoteControlRequestPayload::None,
        };
        let response = RemoteControlResponseEnvelope {
            request_id: request.request_id.clone(),
            session_id: request.session_id.clone(),
            outcome: RemoteControlResponseOutcome::Admitted,
            boundary: Some(RemoteControlBoundarySummary::Attachable {
                task_id: TaskId("task-snapshot-viewer".to_string()),
                generation: 5,
            }),
            control_request: None,
            resolution_summary: None,
            attach_payload: None,
            message: Some("viewer admitted".to_string()),
        };
        let request_record = RemoteControlRequestRecord::from_response(&request, &response);
        let snapshot = RemoteControlSessionSnapshot {
            session_id: request.session_id.clone(),
            boundary: response.boundary.clone(),
            control_request: response.control_request.clone(),
            requests: vec![request_record],
        };

        let json = serde_json::to_string(&snapshot).expect("serialize");
        let decoded: RemoteControlSessionSnapshot =
            serde_json::from_str(&json).expect("deserialize");

        assert_eq!(decoded, snapshot);
        assert_eq!(decoded.requests.len(), 1);
        assert_eq!(decoded.requests[0].attach_payload, None);
        assert_eq!(
            decoded.requests[0].actor_role,
            RemoteControlActorRole::Viewer
        );
        assert_eq!(
            decoded.requests[0].state,
            RemoteControlRequestLifecycleState::Admitted
        );
    }
}
