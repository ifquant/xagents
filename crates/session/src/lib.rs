use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::fs;
use tokio::fs::File;
use tokio::io::AsyncWriteExt;
use xagents_core::{
    ControlPlaneBudgetSnapshot, ControlRequestId, ControlRequestRecord,
    ControlRequestResolutionSummary, ExecutionEvent, PendingToolApproval, PlanControlKind,
    PlannedExecutionPath, PlannerObservation, PlanningTraceId, QueueUpdateAction,
    ResumeConfirmationPattern, ResumeProvenance, ResumeStopReason, SessionCompaction, SessionId,
    SessionMemoryPacket, SessionSnapshot, ToolCallId,
};

pub use xagents_core::ResumeConfirmationSource;

#[derive(Clone, Debug)]
pub struct SessionRecord {
    pub session_id: SessionId,
    pub events: Vec<ExecutionEvent>,
    pub active_events: Vec<ExecutionEvent>,
    pub latest_snapshot: Option<SessionSnapshot>,
    pub latest_compaction: Option<SessionCompaction>,
    pub planning_trace_summaries: Vec<PlanningTraceSummary>,
}

#[derive(Clone, Debug)]
pub struct ResumedContext {
    pub summary: Option<String>,
    pub memory_packet: Option<SessionMemoryPacket>,
    pub active_window_start_seq: u64,
    pub active_events: Vec<ExecutionEvent>,
    pub pending_tool_approval: Option<PendingToolApproval>,
    pub turns_completed: u32,
    pub final_output: Option<String>,
}

#[derive(Clone, Debug)]
pub struct PlanningTraceRecord {
    pub trace_id: PlanningTraceId,
    pub events: Vec<ExecutionEvent>,
}

#[derive(Clone, Debug)]
struct ResolvedPendingToolApprovalProjection {
    pending_approval: PendingToolApproval,
    summary: ControlRequestResolutionSummary,
    resolved_event_index: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanningTraceNode {
    pub index: usize,
    pub kind: PlanningTraceNodeKind,
    pub event_name: &'static str,
    pub summary: String,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PlanningTraceNodeKind {
    Observe,
    ResumeObserve,
    PreparedObserve,
    PreparedResumeObserve,
    Plan,
    ResumePlan,
    ResumeAppendPlan,
    PreparedPlan,
    PreparedResumePlan,
    StepStart,
    StepComplete,
    Execute,
    Merge,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanningTraceSummary {
    pub trace_id: PlanningTraceId,
    pub request: Option<String>,
    pub path: Option<PlannedExecutionPath>,
    #[serde(default)]
    pub plan_control_kind: Option<PlanControlKind>,
    pub instruction: Option<String>,
    pub outcome: Option<String>,
    #[serde(default)]
    pub observation_count: usize,
    #[serde(default)]
    pub resume_count: usize,
    #[serde(default)]
    pub resume_provenance: Option<ResumeProvenance>,
    #[serde(default)]
    pub resume_confirmation_source: Option<ResumeConfirmationSource>,
    #[serde(default)]
    pub resume_stop_reason: Option<ResumeStopReason>,
    #[serde(default)]
    pub dominant_resume_stop_reason: Option<ResumeStopReason>,
    #[serde(default)]
    pub dominant_resume_confirmation_pattern: Option<ResumeConfirmationPattern>,
    #[serde(default)]
    pub planner_rounds_consumed: usize,
    #[serde(default)]
    pub non_consuming_resumed_count: usize,
    #[serde(default)]
    pub status_answer_count: usize,
    #[serde(default)]
    pub resumed_append_count: usize,
    pub event_count: usize,
    #[serde(default)]
    pub last_updated_at_ns: u128,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanningTraceSort {
    Recent,
    Events,
    PlanControlKind,
    StopAwareOutcome,
    PlannerRoundsConsumed,
    NonConsumingResumed,
    StatusAnswers,
    ResumedAppendPlans,
    TraceId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanningTraceQuery {
    pub path: Option<PlannedExecutionPath>,
    pub plan_control_kind: Option<PlanControlKind>,
    pub outcome: Option<String>,
    pub resume_provenance: Option<ResumeProvenance>,
    pub resume_confirmation_source: Option<ResumeConfirmationSource>,
    pub resume_stop_reason: Option<ResumeStopReason>,
    pub dominant_resume_stop_reason: Option<ResumeStopReason>,
    pub dominant_resume_confirmation_source: Option<ResumeConfirmationSource>,
    pub dominant_resume_confirmation_control_kind: Option<PlanControlKind>,
    pub planner_rounds_consumed_min: Option<usize>,
    pub planner_rounds_consumed_max: Option<usize>,
    pub non_consuming_resumed_min: Option<usize>,
    pub non_consuming_resumed_max: Option<usize>,
    pub status_answer_min: Option<usize>,
    pub status_answer_max: Option<usize>,
    pub resumed_append_min: Option<usize>,
    pub resumed_append_max: Option<usize>,
    pub updated_after_ns: Option<u128>,
    pub updated_before_ns: Option<u128>,
    pub compare_updated_after_ns: Option<u128>,
    pub compare_updated_before_ns: Option<u128>,
    pub group_by: Vec<PlanningTraceGroupBy>,
    pub bucket_size_ns: Option<u128>,
    pub top_groups_limit: Option<usize>,
    pub sort: PlanningTraceSort,
    pub offset: usize,
    pub limit: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanningTraceQueryResult {
    pub total: usize,
    pub offset: usize,
    pub returned: usize,
    pub traces: Vec<PlanningTraceSummary>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionTraceSummary {
    pub session_id: SessionId,
    pub trace: PlanningTraceSummary,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlobalPlanningTraceQueryResult {
    pub total_sessions: usize,
    pub matched_sessions: usize,
    pub total: usize,
    pub offset: usize,
    pub returned: usize,
    pub stats: PlanningTraceAggregateStats,
    pub comparison: Option<PlanningTraceAggregateComparison>,
    pub traces: Vec<SessionTraceSummary>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanningTraceAggregateStats {
    pub plan_control_kind_counts: BTreeMap<String, usize>,
    pub grouped_by: Vec<PlanningTraceGroupBy>,
    pub bucket_size_ns: Option<u128>,
    pub top_groups_limit: Option<usize>,
    pub planner_rounds_consumed_total: usize,
    pub consuming_traces: usize,
    pub non_consuming_resumed_total: usize,
    pub non_consuming_resumed_traces: usize,
    pub status_answer_total: usize,
    pub status_answer_traces: usize,
    pub resumed_append_total: usize,
    pub resumed_append_traces: usize,
    pub resumed_append_state_counts: BTreeMap<String, usize>,
    pub resume_provenance_counts: BTreeMap<String, usize>,
    pub resume_confirmation_source_counts: BTreeMap<String, usize>,
    pub resume_stop_reason_counts: BTreeMap<String, usize>,
    pub dominant_resume_stop_reason_counts: BTreeMap<String, usize>,
    pub dominant_resume_confirmation_pattern_counts: BTreeMap<String, usize>,
    pub stop_aware_outcome_counts: BTreeMap<String, usize>,
    pub path_counts: BTreeMap<String, usize>,
    pub outcome_counts: BTreeMap<String, usize>,
    pub grouped_counts: BTreeMap<String, usize>,
    pub time_buckets: BTreeMap<String, usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanningTraceAggregateComparison {
    pub plan_control_kind_deltas: BTreeMap<String, isize>,
    pub baseline_stats: PlanningTraceAggregateStats,
    pub resumed_append_state_deltas: BTreeMap<String, isize>,
    pub resume_provenance_deltas: BTreeMap<String, isize>,
    pub resume_confirmation_source_deltas: BTreeMap<String, isize>,
    pub resume_stop_reason_deltas: BTreeMap<String, isize>,
    pub dominant_resume_stop_reason_deltas: BTreeMap<String, isize>,
    pub dominant_resume_confirmation_pattern_deltas: BTreeMap<String, isize>,
    pub stop_aware_outcome_deltas: BTreeMap<String, isize>,
    pub path_deltas: BTreeMap<String, isize>,
    pub outcome_deltas: BTreeMap<String, isize>,
    pub grouped_deltas: BTreeMap<String, isize>,
    pub time_bucket_deltas: BTreeMap<String, isize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanningTraceGroupBy {
    Path,
    Outcome,
    StopAwareOutcome,
    PlanControlKind,
    ResumeStopReason,
    DominantResumeStopReason,
    ResumedAppendState,
    ResumeStopReasonResumedAppendState,
    PathResumeStopReasonResumedAppendState,
    OutcomeResumeStopReasonResumedAppendState,
    ResumeStopReasonDominantResumeConfirmationPattern,
    OutcomeResumeStopReasonDominantResumeConfirmationPattern,
    PathOutcomeResumeStopReasonDominantResumeConfirmationPattern,
    DominantResumeConfirmationPattern,
    PathDominantResumeConfirmationPattern,
    OutcomeDominantResumeConfirmationPattern,
    PathResumedAppendState,
    OutcomeResumedAppendState,
    ResumeConfirmationSourceResumedAppendState,
    PathResumeConfirmationSourceResumedAppendState,
    OutcomeResumeConfirmationSourceResumedAppendState,
    ResumeConfirmationSourcePlanControlKind,
    OutcomeResumeConfirmationSourcePlanControlKind,
    PathOutcome,
    PathOutcomeDominantResumeConfirmationPattern,
    PathOutcomeResumedAppendState,
    PathPlanControlKind,
    OutcomePlanControlKind,
    PathOutcomePlanControlKind,
    PathResumeConfirmationSourcePlanControlKind,
}

impl ResumedContext {
    #[must_use]
    pub fn planner_prompt_for(&self, request: &str) -> String {
        let summary = self.summary.as_deref().unwrap_or("none");
        let final_output = self.final_output.as_deref().unwrap_or("none");
        let active_queue_summary = self
            .memory_packet
            .as_ref()
            .and_then(|packet| {
                packet.active_queue.as_ref().map(|queue| {
                    format!(
                        "trace_id={}; preplanned={:?}; action={:?}; provenance={:?}; confirmation_source={:?}; goal={}; steps={}",
                        packet
                            .active_queue_trace_id
                            .as_ref()
                            .map(|trace_id| trace_id.0.as_str())
                            .unwrap_or("none"),
                        packet.active_queue_preplanned,
                        packet.last_queue_update_action,
                        packet.active_queue_resume_provenance,
                        packet.active_queue_resume_confirmation_source,
                        packet.active_queue_goal.as_deref().unwrap_or("none"),
                        queue.steps.len()
                    )
                })
            })
            .unwrap_or_else(|| "none".to_string());
        let delegation_summary = self
            .memory_packet
            .as_ref()
            .map(|packet| {
                let completed = packet
                    .delegation_history
                    .iter()
                    .filter(|entry| entry.status.is_some())
                    .count();
                format!(
                    "total={}; completed={}",
                    packet.delegation_history.len(),
                    completed
                )
            })
            .unwrap_or_else(|| "none".to_string());
        let memory_packet = self
            .memory_packet
            .as_ref()
            .map(|packet| serde_json::to_string(packet).unwrap_or_else(|_| "invalid".to_string()))
            .unwrap_or_else(|| "none".to_string());
        format!(
            "resumed planner prompt\ncompleted turns: {}\nactive window start seq: {}\nactive events: {}\nsummary: {}\nactive_queue_memory: {}\ndelegation_memory: {}\nmemory_packet: {}\nlast final output: {}\nnew request: {}",
            self.turns_completed,
            self.active_window_start_seq,
            self.active_events.len(),
            summary,
            active_queue_summary,
            delegation_summary,
            memory_packet,
            final_output,
            request
        )
    }
}

impl SessionRecord {
    fn take_pending_tool_approval(
        pending: &mut Vec<PendingToolApproval>,
        call_id: &ToolCallId,
    ) -> Option<PendingToolApproval> {
        pending
            .iter()
            .position(|approval| approval.call.id == *call_id)
            .map(|index| pending.remove(index))
    }

    fn snapshot_pending_with_request_id(
        snapshot: Option<&SessionSnapshot>,
        call_id: &ToolCallId,
    ) -> Option<PendingToolApproval> {
        snapshot
            .and_then(|value| value.pending_approval.as_ref())
            .filter(|pending| pending.call.id == *call_id && pending.request_id.is_some())
            .cloned()
    }

    fn cancelled_reason_from_events(events: &[ExecutionEvent]) -> Option<String> {
        events.iter().rev().find_map(|event| match event {
            ExecutionEvent::SessionCancelled { reason } => Some(reason.clone()),
            _ => None,
        })
    }

    fn cancelled_reason_from_snapshot(snapshot: &SessionSnapshot) -> Option<String> {
        snapshot
            .final_output
            .as_deref()
            .and_then(|output| output.strip_prefix("session cancelled: "))
            .map(ToOwned::to_owned)
    }

    fn resolved_pending_tool_approval_from_events(
        events: &[ExecutionEvent],
        snapshot: Option<&SessionSnapshot>,
    ) -> Option<ResolvedPendingToolApprovalProjection> {
        let mut pending = Vec::<PendingToolApproval>::new();
        let mut current_worker_turn: Option<(u32, String)> = None;
        let mut latest_resolved = None;

        for (index, event) in events.iter().enumerate() {
            match event {
                ExecutionEvent::TurnStarted {
                    turn_index,
                    actor: xagents_core::AgentRole::Worker,
                    prompt,
                } => {
                    current_worker_turn = Some((*turn_index, prompt.clone()));
                }
                ExecutionEvent::ToolCallRequested {
                    trace_id,
                    task_step_id,
                    call,
                } => {
                    pending.retain(|approval| approval.call.id != call.id);
                    let (turn_index, worker_prompt) = current_worker_turn.clone().unzip();
                    pending.push(PendingToolApproval {
                        request_id: None,
                        trace_id: trace_id.clone(),
                        task_step_id: task_step_id.clone(),
                        turn_index,
                        worker_source_request: worker_prompt.clone(),
                        worker_prompt,
                        call: call.clone(),
                    });
                }
                ExecutionEvent::ToolCallApproved { call_id, .. } => {
                    if let Some(mut approval) =
                        Self::take_pending_tool_approval(&mut pending, call_id)
                    {
                        if approval.request_id.is_none() {
                            approval = Self::snapshot_pending_with_request_id(snapshot, call_id)
                                .unwrap_or(approval);
                        }
                        latest_resolved = Some(ResolvedPendingToolApprovalProjection {
                            pending_approval: approval,
                            summary: ControlRequestResolutionSummary::Approved,
                            resolved_event_index: index,
                        });
                    }
                }
                ExecutionEvent::ToolCallDenied {
                    call_id, reason, ..
                } => {
                    if let Some(mut approval) =
                        Self::take_pending_tool_approval(&mut pending, call_id)
                    {
                        if approval.request_id.is_none() {
                            approval = Self::snapshot_pending_with_request_id(snapshot, call_id)
                                .unwrap_or(approval);
                        }
                        latest_resolved = Some(ResolvedPendingToolApprovalProjection {
                            pending_approval: approval,
                            summary: ControlRequestResolutionSummary::Denied {
                                reason: reason.clone(),
                            },
                            resolved_event_index: index,
                        });
                    }
                }
                ExecutionEvent::ToolCallStarted { call_id, .. }
                | ExecutionEvent::ToolCallStdoutChunk { call_id, .. }
                | ExecutionEvent::ToolCallCompleted { call_id, .. }
                | ExecutionEvent::ToolCallFailed { call_id, .. } => {
                    let _ = Self::take_pending_tool_approval(&mut pending, call_id);
                }
                ExecutionEvent::SessionCancelled { reason } => {
                    if let Some(mut approval) = pending.pop() {
                        if approval.request_id.is_none() {
                            approval =
                                Self::snapshot_pending_with_request_id(snapshot, &approval.call.id)
                                    .unwrap_or(approval);
                        }
                        latest_resolved = Some(ResolvedPendingToolApprovalProjection {
                            pending_approval: approval,
                            summary: ControlRequestResolutionSummary::Cancelled {
                                reason: Some(reason.clone()),
                            },
                            resolved_event_index: index,
                        });
                    }
                    pending.clear();
                }
                _ => {}
            }
        }

        latest_resolved
    }

    fn resolved_pending_tool_approval_from_snapshot(
        snapshot: &SessionSnapshot,
        events: &[ExecutionEvent],
    ) -> Option<ResolvedPendingToolApprovalProjection> {
        let pending = snapshot.pending_approval.clone()?;
        let snapshot_event_count = snapshot.events_written as usize;

        for (index, event) in events.iter().enumerate().skip(snapshot_event_count) {
            match event {
                ExecutionEvent::ToolCallApproved { call_id, .. } if *call_id == pending.call.id => {
                    return Some(ResolvedPendingToolApprovalProjection {
                        pending_approval: pending,
                        summary: ControlRequestResolutionSummary::Approved,
                        resolved_event_index: index,
                    });
                }
                ExecutionEvent::ToolCallDenied {
                    call_id, reason, ..
                } if *call_id == pending.call.id => {
                    return Some(ResolvedPendingToolApprovalProjection {
                        pending_approval: pending,
                        summary: ControlRequestResolutionSummary::Denied {
                            reason: reason.clone(),
                        },
                        resolved_event_index: index,
                    });
                }
                ExecutionEvent::SessionCancelled { reason } => {
                    return Some(ResolvedPendingToolApprovalProjection {
                        pending_approval: pending,
                        summary: ControlRequestResolutionSummary::Cancelled {
                            reason: Some(reason.clone()),
                        },
                        resolved_event_index: index,
                    });
                }
                _ => {}
            }
        }

        None
    }

    fn resolved_pending_tool_approval_record(&self) -> Option<ControlRequestRecord> {
        let snapshot = self.latest_snapshot.as_ref();
        let from_events = Self::resolved_pending_tool_approval_from_events(&self.events, snapshot);
        let from_snapshot = snapshot.and_then(|value| {
            Self::resolved_pending_tool_approval_from_snapshot(value, &self.events)
        });

        let resolved = match (from_events, from_snapshot) {
            (Some(from_events), Some(from_snapshot)) => {
                if from_snapshot.resolved_event_index >= from_events.resolved_event_index {
                    from_snapshot
                } else {
                    from_events
                }
            }
            (Some(from_events), None) => from_events,
            (None, Some(from_snapshot)) => from_snapshot,
            (None, None) => return None,
        };

        Some(ControlRequestRecord::resolved_tool_approval(
            self.session_id.clone(),
            snapshot.map(|value| value.task_id.clone()),
            &resolved.pending_approval,
            resolved.summary,
        ))
    }

    #[must_use]
    pub fn pending_tool_approval_from_events(
        events: &[ExecutionEvent],
    ) -> Option<PendingToolApproval> {
        let mut pending = Vec::<PendingToolApproval>::new();
        let mut current_worker_turn: Option<(u32, String)> = None;
        for event in events {
            match event {
                ExecutionEvent::TurnStarted {
                    turn_index,
                    actor: xagents_core::AgentRole::Worker,
                    prompt,
                } => {
                    current_worker_turn = Some((*turn_index, prompt.clone()));
                }
                ExecutionEvent::ToolCallRequested {
                    trace_id,
                    task_step_id,
                    call,
                } => {
                    pending.retain(|approval| approval.call.id != call.id);
                    let (turn_index, worker_prompt) = current_worker_turn.clone().unzip();
                    pending.push(PendingToolApproval {
                        request_id: None,
                        trace_id: trace_id.clone(),
                        task_step_id: task_step_id.clone(),
                        turn_index,
                        worker_source_request: worker_prompt.clone(),
                        worker_prompt,
                        call: call.clone(),
                    });
                }
                ExecutionEvent::ToolCallApproved { call_id, .. }
                | ExecutionEvent::ToolCallDenied { call_id, .. }
                | ExecutionEvent::ToolCallStarted { call_id, .. }
                | ExecutionEvent::ToolCallStdoutChunk { call_id, .. }
                | ExecutionEvent::ToolCallCompleted { call_id, .. }
                | ExecutionEvent::ToolCallFailed { call_id, .. } => {
                    pending.retain(|approval| &approval.call.id != call_id);
                }
                ExecutionEvent::SessionCancelled { .. } => {
                    pending.clear();
                }
                _ => {}
            }
        }
        pending.pop()
    }

    #[must_use]
    pub fn pending_tool_approval_for_resume(&self) -> Option<PendingToolApproval> {
        let snapshot = self.latest_snapshot.as_ref();
        let snapshot_pending = snapshot.and_then(|snapshot| snapshot.pending_approval.clone());

        if let Some(mut pending) = Self::pending_tool_approval_from_events(&self.events) {
            if let Some(snapshot_pending) = snapshot_pending.as_ref()
                && snapshot_pending.call.id == pending.call.id
                && pending.request_id.is_none()
            {
                pending.request_id = snapshot_pending.request_id.clone();
            }
            return Some(pending);
        }

        let snapshot = snapshot?;
        let pending = snapshot_pending?;
        let snapshot_event_count = snapshot.events_written as usize;
        let resolved_after_snapshot =
            self.events
                .iter()
                .skip(snapshot_event_count)
                .any(|event| match event {
                    ExecutionEvent::ToolCallApproved { call_id, .. }
                    | ExecutionEvent::ToolCallDenied { call_id, .. }
                    | ExecutionEvent::ToolCallStarted { call_id, .. }
                    | ExecutionEvent::ToolCallStdoutChunk { call_id, .. }
                    | ExecutionEvent::ToolCallCompleted { call_id, .. }
                    | ExecutionEvent::ToolCallFailed { call_id, .. } => *call_id == pending.call.id,
                    ExecutionEvent::SessionCancelled { .. } => true,
                    _ => false,
                });
        if resolved_after_snapshot {
            None
        } else {
            Some(pending)
        }
    }

    #[must_use]
    pub fn resumed_context(&self) -> ResumedContext {
        let active_window_start_seq = self
            .latest_compaction
            .as_ref()
            .map_or(1, |compaction| compaction.active_events_from_seq);
        let turns_completed = self
            .latest_snapshot
            .as_ref()
            .map_or(0, |snapshot| snapshot.turns_completed);
        let final_output = self
            .latest_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.final_output.clone());
        let summary = self
            .latest_compaction
            .as_ref()
            .map(|compaction| compaction.summary.clone());
        let memory_packet = self
            .latest_compaction
            .as_ref()
            .and_then(|compaction| compaction.memory_packet.clone());

        ResumedContext {
            summary,
            memory_packet,
            active_window_start_seq,
            active_events: self.active_events.clone(),
            pending_tool_approval: self.pending_tool_approval_for_resume(),
            turns_completed,
            final_output,
        }
    }

    #[must_use]
    pub fn inspect_control_request(&self) -> Option<ControlRequestRecord> {
        if let Some(pending_approval) = self.pending_tool_approval_for_resume() {
            return Some(ControlRequestRecord::pending_tool_approval(
                self.session_id.clone(),
                self.latest_snapshot
                    .as_ref()
                    .map(|snapshot| snapshot.task_id.clone()),
                &pending_approval,
            ));
        }

        if let Some(resolved_pending_approval) = self.resolved_pending_tool_approval_record() {
            return Some(resolved_pending_approval);
        }

        let snapshot = self.latest_snapshot.as_ref()?;
        if snapshot.state != xagents_core::ExecutionState::Cancelled {
            return None;
        }

        let reason = Self::cancelled_reason_from_events(&self.events)
            .or_else(|| Self::cancelled_reason_from_snapshot(snapshot));

        Some(ControlRequestRecord::cancelled_session(
            ControlRequestId::fallback_session_cancel(&snapshot.session_id, snapshot.seq),
            snapshot.session_id.clone(),
            snapshot.task_id.clone(),
            None,
            reason,
        ))
    }

    #[must_use]
    pub fn planning_traces(&self) -> Vec<PlanningTraceRecord> {
        let mut traces: BTreeMap<String, Vec<ExecutionEvent>> = BTreeMap::new();

        for event in &self.events {
            if let Some(trace_id) = planning_trace_id_for_event(event) {
                traces
                    .entry(trace_id.0.clone())
                    .or_default()
                    .push(event.clone());
            }
        }

        traces
            .into_iter()
            .map(|(trace_id, events)| PlanningTraceRecord {
                trace_id: PlanningTraceId(trace_id),
                events,
            })
            .collect()
    }

    #[must_use]
    pub fn planning_trace(&self, trace_id: &PlanningTraceId) -> Option<PlanningTraceRecord> {
        self.planning_traces()
            .into_iter()
            .find(|trace| trace.trace_id == *trace_id)
    }

    #[must_use]
    pub fn planning_trace_summaries(&self) -> Vec<PlanningTraceSummary> {
        if self.planning_trace_summaries.is_empty() {
            rebuild_trace_summaries_from_events(&self.events, 0)
        } else {
            self.planning_trace_summaries.clone()
        }
    }

    #[must_use]
    pub fn query_planning_trace_summaries(
        &self,
        query: &PlanningTraceQuery,
    ) -> PlanningTraceQueryResult {
        query_trace_summaries(self.planning_trace_summaries(), query)
    }
}

impl PlanningTraceRecord {
    #[must_use]
    pub fn nodes(&self) -> Vec<PlanningTraceNode> {
        self.events
            .iter()
            .enumerate()
            .map(|(index, event)| PlanningTraceNode::from_event(index, event))
            .collect()
    }
}

impl PlanningTraceSummary {
    fn confirmation_source_from_resume_provenance(
        resume_provenance: Option<&ResumeProvenance>,
    ) -> Option<ResumeConfirmationSource> {
        match resume_provenance {
            Some(ResumeProvenance::LowBudgetStatusFollowUpConfirmation) => {
                Some(ResumeConfirmationSource::LowBudget)
            }
            Some(ResumeProvenance::HistoryBasedStatusFollowUpConfirmation) => {
                Some(ResumeConfirmationSource::HistoryBased)
            }
            _ => None,
        }
    }

    #[must_use]
    pub fn from_trace(trace: &PlanningTraceRecord) -> Self {
        let mut summary = Self {
            trace_id: trace.trace_id.clone(),
            request: None,
            path: None,
            plan_control_kind: None,
            instruction: None,
            outcome: None,
            observation_count: 0,
            resume_count: 0,
            resume_provenance: None,
            resume_confirmation_source: None,
            resume_stop_reason: None,
            dominant_resume_stop_reason: None,
            dominant_resume_confirmation_pattern: None,
            planner_rounds_consumed: 0,
            non_consuming_resumed_count: 0,
            status_answer_count: 0,
            resumed_append_count: 0,
            event_count: 0,
            last_updated_at_ns: 0,
        };

        for (event_index, event) in trace.events.iter().enumerate() {
            summary.apply_event(event, (event_index as u128) + 1);
        }

        summary
    }

    fn apply_event(&mut self, event: &ExecutionEvent, updated_at_ns: u128) {
        self.event_count += 1;
        self.last_updated_at_ns = updated_at_ns.max(self.last_updated_at_ns);

        match event {
            ExecutionEvent::PlannerDecisionRecorded {
                request,
                decision,
                consumed_planner_round,
                non_consuming_resumed,
                ..
            } => {
                if self.request.is_none() {
                    self.request = Some(request.clone());
                }
                if self.path.is_none() {
                    self.path = Some(decision.path.clone());
                }
                if self.plan_control_kind.is_none() {
                    self.plan_control_kind = decision
                        .control
                        .as_ref()
                        .map(|control| control.kind.clone());
                }
                if self.resume_confirmation_source.is_none() {
                    self.resume_confirmation_source = decision
                        .control
                        .as_ref()
                        .and_then(|control| control.confirmation_source.clone());
                }
                if self.resume_stop_reason.is_none() {
                    self.resume_stop_reason = decision
                        .control
                        .as_ref()
                        .and_then(|control| control.resume_stop_reason.clone());
                }
                if self.dominant_resume_confirmation_pattern.is_none() {
                    self.dominant_resume_confirmation_pattern =
                        decision.control.as_ref().and_then(|control| {
                            control.confirmation_source.clone().map(|source| {
                                ResumeConfirmationPattern {
                                    source,
                                    control_kind: control.kind.clone(),
                                }
                            })
                        });
                }
                self.status_answer_count = decision
                    .control
                    .as_ref()
                    .and_then(|control| control.status_answer_count)
                    .map_or(self.status_answer_count, |count| {
                        self.status_answer_count.max(count)
                    });
                if self.instruction.is_none() {
                    self.instruction = decision.instruction.clone();
                }
                if *consumed_planner_round {
                    self.planner_rounds_consumed += 1;
                }
                if *non_consuming_resumed {
                    self.non_consuming_resumed_count += 1;
                }
            }
            ExecutionEvent::CoordinatorPlanned { instruction, .. } => {
                if self.instruction.is_none() {
                    self.instruction = Some(instruction.clone());
                }
            }
            ExecutionEvent::TaskStepCompleted { summary, .. } => {
                self.outcome = Some(format!("task_step_completed:{summary}"));
            }
            ExecutionEvent::TaskStepFailed { reason, .. } => {
                self.outcome = Some(format!("task_step_failed:{reason}"));
            }
            ExecutionEvent::CoordinatorObservationRecorded {
                observation,
                non_consuming_resumed,
                ..
            } => {
                self.observation_count += 1;
                if *non_consuming_resumed {
                    self.non_consuming_resumed_count += 1;
                }
                if self.dominant_resume_stop_reason.is_none()
                    && let PlannerObservation::ResumedInput {
                        dominant_resume_stop_reason,
                        ..
                    } = observation
                {
                    self.dominant_resume_stop_reason = dominant_resume_stop_reason.clone();
                }
            }
            ExecutionEvent::TaskQueueRecorded {
                queue_update_action,
                resume_provenance,
                resume_confirmation_source,
                plan_control_kind,
                resume_stop_reason,
                ..
            } => {
                if *queue_update_action == QueueUpdateAction::Resume {
                    self.resume_count += 1;
                    self.resume_provenance = resume_provenance.clone();
                    self.resume_confirmation_source =
                        Self::confirmation_source_from_resume_provenance(
                            resume_provenance.as_ref(),
                        );
                } else if *queue_update_action == QueueUpdateAction::Append
                    && matches!(
                        plan_control_kind,
                        Some(
                            PlanControlKind::ResumedResumeConfirmationFollowUp
                                | PlanControlKind::ResumedLowBudgetConfirmationFollowUp
                                | PlanControlKind::ResumedHistoryConfirmationFollowUp
                        )
                    )
                {
                    self.resumed_append_count += 1;
                    if self.plan_control_kind.is_none() {
                        self.plan_control_kind = plan_control_kind.clone();
                    }
                    if self.resume_confirmation_source.is_none() {
                        self.resume_confirmation_source =
                            resume_confirmation_source.clone().or_else(|| {
                                Self::confirmation_source_from_resume_provenance(
                                    resume_provenance.as_ref(),
                                )
                            });
                    }
                } else if *queue_update_action == QueueUpdateAction::Stop {
                    if self.resume_stop_reason.is_none() {
                        self.resume_stop_reason = resume_stop_reason.clone();
                    }
                    if self.outcome.is_none() {
                        self.outcome = stop_aware_outcome_label(
                            resume_stop_reason
                                .as_ref()
                                .or(self.resume_stop_reason.as_ref()),
                        )
                        .map(std::string::ToString::to_string);
                    }
                }
            }
            ExecutionEvent::ToolCallCompleted { .. } => {
                self.outcome = Some("tool_completed".to_string());
            }
            ExecutionEvent::ToolCallFailed { .. } => {
                self.outcome = Some("tool_failed".to_string());
            }
            ExecutionEvent::ToolCallDenied { .. } => {
                self.outcome = Some("tool_denied".to_string());
            }
            ExecutionEvent::DelegationCompleted { result, .. } => {
                self.outcome = Some(format!("delegation_{:?}", result.status));
            }
            ExecutionEvent::StatusAnswerRecorded { .. } => {
                self.status_answer_count += 1;
                if self.outcome.is_none() {
                    self.outcome = Some("status_answered".to_string());
                }
            }
            ExecutionEvent::SessionCancelled { .. } => {
                self.outcome = Some("cancelled".to_string());
            }
            ExecutionEvent::MessageMerged { .. } => {
                if self.outcome.is_none() {
                    self.outcome = Some("message_merged".to_string());
                }
            }
            _ => {}
        }
    }
}

impl PlanningTraceNode {
    fn from_event(index: usize, event: &ExecutionEvent) -> Self {
        let (kind, event_name, summary) = describe_trace_event(event);
        Self {
            index,
            kind,
            event_name,
            summary,
        }
    }
}

fn describe_trace_event(event: &ExecutionEvent) -> (PlanningTraceNodeKind, &'static str, String) {
    match event {
        ExecutionEvent::CoordinatorObservationRecorded {
            observation,
            control_plane_budget,
            preplanned,
            non_consuming_resumed,
            ..
        } => (
            if *non_consuming_resumed {
                if *preplanned {
                    PlanningTraceNodeKind::PreparedResumeObserve
                } else {
                    PlanningTraceNodeKind::ResumeObserve
                }
            } else if *preplanned {
                PlanningTraceNodeKind::PreparedObserve
            } else {
                PlanningTraceNodeKind::Observe
            },
            "CoordinatorObservationRecorded",
            format!(
                "{} non_consuming_resumed={} {}",
                describe_planner_observation(observation),
                non_consuming_resumed,
                describe_control_plane_budget(control_plane_budget)
            ),
        ),
        ExecutionEvent::PlannerDecisionRecorded {
            decision,
            control_plane_budget,
            preplanned,
            consumed_planner_round,
            non_consuming_resumed,
            ..
        } => (
            if *non_consuming_resumed {
                if *preplanned {
                    PlanningTraceNodeKind::PreparedResumePlan
                } else {
                    PlanningTraceNodeKind::ResumePlan
                }
            } else if *preplanned {
                PlanningTraceNodeKind::PreparedPlan
            } else {
                PlanningTraceNodeKind::Plan
            },
            "PlannerDecisionRecorded",
            format!(
                "path={:?} instruction={} confidence={:.2} reason={} control={} frontloaded={} planner_round_consumed={} non_consuming_resumed={} {}",
                decision.path,
                preview_option(decision.instruction.as_deref()),
                decision.confidence,
                preview_text(&decision.reason),
                preview_option(
                    decision
                        .control
                        .as_ref()
                        .map(|control| format!("{:?}", control.kind))
                        .as_deref()
                ),
                decision
                    .control
                    .as_ref()
                    .is_some_and(|control| control.frontloaded),
                consumed_planner_round,
                non_consuming_resumed,
                describe_control_plane_budget(control_plane_budget)
            ),
        ),
        ExecutionEvent::CoordinatorPlanned {
            next_actor,
            instruction,
            reason,
            preplanned,
            non_consuming_resumed,
            ..
        } => (
            if *non_consuming_resumed {
                if *preplanned {
                    PlanningTraceNodeKind::PreparedResumePlan
                } else {
                    PlanningTraceNodeKind::ResumePlan
                }
            } else if *preplanned {
                PlanningTraceNodeKind::PreparedPlan
            } else {
                PlanningTraceNodeKind::Plan
            },
            "CoordinatorPlanned",
            format!(
                "next_actor={next_actor:?} instruction={} reason={} non_consuming_resumed={}",
                preview_text(instruction),
                preview_text(reason),
                non_consuming_resumed
            ),
        ),
        ExecutionEvent::TaskQueueRecorded {
            queue_update_action,
            resume_provenance,
            resume_confirmation_source,
            plan_control_kind,
            resume_stop_reason,
            queue,
            goal,
            done_condition,
            preplanned,
            ..
        } => (
            if *queue_update_action == QueueUpdateAction::Resume {
                if *preplanned {
                    PlanningTraceNodeKind::PreparedResumePlan
                } else {
                    PlanningTraceNodeKind::ResumePlan
                }
            } else if *queue_update_action == QueueUpdateAction::Append
                && matches!(
                    plan_control_kind,
                    Some(
                        PlanControlKind::ResumedResumeConfirmationFollowUp
                            | PlanControlKind::ResumedLowBudgetConfirmationFollowUp
                            | PlanControlKind::ResumedHistoryConfirmationFollowUp
                    )
                )
            {
                PlanningTraceNodeKind::ResumeAppendPlan
            } else if *preplanned {
                PlanningTraceNodeKind::PreparedPlan
            } else {
                PlanningTraceNodeKind::Plan
            },
            "TaskQueueRecorded",
            format!(
                "action={queue_update_action:?} provenance={resume_provenance:?} confirmation_source={resume_confirmation_source:?} plan_control_kind={plan_control_kind:?} resume_stop_reason={resume_stop_reason:?} stop_outcome={} goal={} steps={} done_condition={}",
                preview_option(stop_aware_outcome_label(resume_stop_reason.as_ref())),
                preview_text(goal),
                queue.steps.len(),
                preview_text(done_condition)
            ),
        ),
        ExecutionEvent::TaskStepStarted {
            instruction,
            task_step_id,
            ..
        } => (
            PlanningTraceNodeKind::StepStart,
            "TaskStepStarted",
            format!(
                "task_step_id={} instruction={}",
                task_step_id.0,
                preview_text(instruction)
            ),
        ),
        ExecutionEvent::TaskStepCompleted {
            task_step_id,
            summary,
            ..
        } => (
            PlanningTraceNodeKind::StepComplete,
            "TaskStepCompleted",
            format!(
                "task_step_id={} summary={}",
                task_step_id.0,
                preview_text(summary)
            ),
        ),
        ExecutionEvent::TaskStepFailed {
            task_step_id,
            reason,
            ..
        } => (
            PlanningTraceNodeKind::StepComplete,
            "TaskStepFailed",
            format!(
                "task_step_id={} reason={}",
                task_step_id.0,
                preview_text(reason)
            ),
        ),
        ExecutionEvent::DelegationRequested {
            task_step_id,
            request,
            ..
        } => (
            PlanningTraceNodeKind::Execute,
            "DelegationRequested",
            format!(
                "task_step_id={} goal={} expected_output={} contract={:?}",
                task_step_id.0,
                preview_text(&request.goal),
                preview_text(&request.expected_output),
                request.result_contract.kind
            ),
        ),
        ExecutionEvent::DelegationCompleted {
            task_step_id,
            result,
            ..
        } => (
            PlanningTraceNodeKind::Execute,
            "DelegationCompleted",
            format!(
                "task_step_id={} status={:?} summary={} payload={} merge={}",
                task_step_id.0,
                result.status,
                preview_text(&result.summary),
                preview_option(
                    result
                        .result_payload
                        .as_ref()
                        .map(|payload| preview_json(&payload.content))
                        .as_deref()
                ),
                preview_option(
                    result
                        .merge_directive
                        .as_ref()
                        .and_then(|directive| directive.steps.first())
                        .map(|step| step.instruction.as_str())
                )
            ),
        ),
        ExecutionEvent::ToolCallRequested { call, .. } => (
            PlanningTraceNodeKind::Execute,
            "ToolCallRequested",
            format!(
                "tool={} call_id={} args={}",
                call.tool_name,
                call.id.0,
                preview_json(&call.arguments)
            ),
        ),
        ExecutionEvent::ToolCallApproved { call_id, .. } => (
            PlanningTraceNodeKind::Execute,
            "ToolCallApproved",
            format!("call_id={}", call_id.0),
        ),
        ExecutionEvent::ToolCallDenied {
            call_id, reason, ..
        } => (
            PlanningTraceNodeKind::Execute,
            "ToolCallDenied",
            format!("call_id={} reason={}", call_id.0, preview_text(reason)),
        ),
        ExecutionEvent::ToolCallStarted {
            call_id, tool_name, ..
        } => (
            PlanningTraceNodeKind::Execute,
            "ToolCallStarted",
            format!("tool={tool_name} call_id={}", call_id.0),
        ),
        ExecutionEvent::ToolCallStdoutChunk { call_id, chunk, .. } => (
            PlanningTraceNodeKind::Execute,
            "ToolCallStdoutChunk",
            format!("call_id={} chunk={}", call_id.0, preview_text(chunk)),
        ),
        ExecutionEvent::ToolCallCompleted {
            call_id, result, ..
        } => (
            PlanningTraceNodeKind::Execute,
            "ToolCallCompleted",
            format!(
                "call_id={} success={} output={}",
                call_id.0,
                result.success,
                preview_json(&result.output)
            ),
        ),
        ExecutionEvent::ToolCallFailed { call_id, error, .. } => (
            PlanningTraceNodeKind::Execute,
            "ToolCallFailed",
            format!(
                "call_id={} error_kind={:?} message={}",
                call_id.0,
                error.kind,
                preview_text(&error.message)
            ),
        ),
        ExecutionEvent::BudgetExhausted {
            remaining,
            recovery_class,
        } => (
            PlanningTraceNodeKind::Execute,
            "BudgetExhausted",
            format!(
                "remaining={} recovery_class={}",
                remaining,
                preview_option(
                    recovery_class
                        .as_ref()
                        .map(|class| format!("{class:?}"))
                        .as_deref()
                )
            ),
        ),
        ExecutionEvent::StatusAnswerRecorded {
            source, content, ..
        } => (
            PlanningTraceNodeKind::Merge,
            "StatusAnswerRecorded",
            format!("source={source:?} {}", preview_text(content)),
        ),
        ExecutionEvent::SessionCancelled { reason } => (
            PlanningTraceNodeKind::Merge,
            "SessionCancelled",
            format!("reason={}", preview_text(reason)),
        ),
        ExecutionEvent::MessageMerged { content, .. } => (
            PlanningTraceNodeKind::Merge,
            "MessageMerged",
            preview_text(content),
        ),
        _ => unreachable!("non-trace event should not be grouped into PlanningTraceRecord"),
    }
}

fn describe_planner_observation(observation: &PlannerObservation) -> String {
    match observation {
        PlannerObservation::InitialInput => "initial_input".to_string(),
        PlannerObservation::ResumedInput {
            memory_present,
            active_event_count,
            prior_turns_completed,
            status_answer_count,
            resume_provenance_history,
            resume_confirmation_source_history,
            plan_control_kind_history,
            dominant_resume_stop_reason,
            ..
        } => format!(
            "resumed_input memory_present={} active_events={} prior_turns={} status_answers={} resume_history={} confirmation_history={} control_history={} dominant_resume_stop_reason={}",
            memory_present,
            active_event_count,
            prior_turns_completed,
            status_answer_count,
            resume_provenance_history.len(),
            resume_confirmation_source_history.len(),
            plan_control_kind_history.len(),
            preview_option(
                dominant_resume_stop_reason
                    .as_ref()
                    .map(|reason| format!("{reason:?}"))
                    .as_deref()
            )
        ),
        PlannerObservation::ExternalResult(result) => format!(
            "external_result kind={} tool={} request={} result={}",
            result.kind,
            preview_option(result.tool_name.as_deref()),
            preview_text(&result.originating_request),
            preview_text(&result.result_summary)
        ),
        PlannerObservation::ToolFailure(failure) => format!(
            "tool_failure kind={} recovery_class={} tool={} error_kind={} request={} error={}",
            failure.failure_kind,
            preview_option(
                failure
                    .recovery_class
                    .as_ref()
                    .map(|class| format!("{class:?}"))
                    .as_deref()
            ),
            preview_option(failure.tool_name.as_deref()),
            preview_option(
                failure
                    .error_kind
                    .as_ref()
                    .map(|kind| format!("{kind:?}"))
                    .as_deref()
            ),
            preview_text(&failure.originating_request),
            preview_text(&failure.error_message)
        ),
        PlannerObservation::ReviewRequest(review) => format!(
            "review_request request={} reason={}",
            preview_text(&review.originating_request),
            preview_text(&review.review_reason)
        ),
        PlannerObservation::CriticReview(review) => format!(
            "critic_review request={} critique={}",
            preview_text(&review.originating_request),
            preview_text(&review.critique)
        ),
        PlannerObservation::DelegationCompleted(observation) => format!(
            "delegation_completed request={} goal={} contract={:?} status={:?} summary={} payload={} merge={}",
            preview_text(&observation.originating_request),
            preview_text(&observation.goal),
            observation.result_contract.kind,
            observation.status,
            preview_text(&observation.summary),
            preview_option(
                observation
                    .result_payload
                    .as_ref()
                    .map(|payload| preview_json(&payload.content))
                    .as_deref()
            ),
            preview_option(
                observation
                    .merge_directive
                    .as_ref()
                    .and_then(|directive| directive.steps.first())
                    .map(|step| step.instruction.as_str())
            )
        ),
        PlannerObservation::PermissionDenied(denied) => format!(
            "permission_denied request={} tool={} reason={}",
            preview_text(&denied.originating_request),
            denied.tool_name,
            preview_text(&denied.denial_reason)
        ),
        PlannerObservation::Timeout(timeout) => format!(
            "timeout request={} kind={} recovery_class={} detail={}",
            preview_text(&timeout.originating_request),
            timeout.timeout_kind,
            preview_option(
                timeout
                    .recovery_class
                    .as_ref()
                    .map(|class| format!("{class:?}"))
                    .as_deref()
            ),
            preview_text(&timeout.detail)
        ),
    }
}

fn describe_control_plane_budget(budget: &ControlPlaneBudgetSnapshot) -> String {
    format!(
        "planner_left={} critic_left={} planner_timeout={} critic_timeout={}",
        budget.remaining_planner_rounds,
        budget.remaining_critic_reviews,
        budget.planner_timeout_secs,
        budget.critic_timeout_secs
    )
}

fn stop_aware_outcome_label(reason: Option<&ResumeStopReason>) -> Option<&'static str> {
    match reason {
        Some(ResumeStopReason::HistoryBasedConfirmation) => Some("history-based-clean-stop"),
        Some(ResumeStopReason::RepeatedContinuationPreservingConfirmation) => {
            Some("repeated-continuation-preserving-stop")
        }
        None => None,
    }
}

fn stop_aware_outcome_key(outcome: Option<&str>) -> Option<&str> {
    match outcome {
        Some("history-based-clean-stop") => Some("history-based-clean-stop"),
        Some("repeated-continuation-preserving-stop") => {
            Some("repeated-continuation-preserving-stop")
        }
        _ => None,
    }
}

fn stop_aware_outcome_sort_rank(outcome: Option<&str>) -> u8 {
    match stop_aware_outcome_key(outcome) {
        Some("repeated-continuation-preserving-stop") => 2,
        Some("history-based-clean-stop") => 1,
        _ => 0,
    }
}

fn preview_option(value: Option<&str>) -> String {
    value.map_or_else(|| "none".to_string(), preview_text)
}

fn preview_json(value: &serde_json::Value) -> String {
    let text = serde_json::to_string(value).unwrap_or_else(|_| "<invalid-json>".to_string());
    preview_text(&text)
}

fn preview_text(value: &str) -> String {
    const LIMIT: usize = 120;
    if value.chars().count() <= LIMIT {
        return value.replace('\n', "\\n");
    }

    let truncated = value
        .chars()
        .take(LIMIT)
        .collect::<String>()
        .replace('\n', "\\n");
    format!("{truncated}...")
}

fn planning_trace_id_for_event(event: &ExecutionEvent) -> Option<PlanningTraceId> {
    match event {
        ExecutionEvent::CoordinatorObservationRecorded { trace_id, .. }
        | ExecutionEvent::CoordinatorPlanned { trace_id, .. }
        | ExecutionEvent::TaskQueueRecorded { trace_id, .. }
        | ExecutionEvent::TaskStepStarted { trace_id, .. }
        | ExecutionEvent::TaskStepCompleted { trace_id, .. }
        | ExecutionEvent::TaskStepFailed { trace_id, .. }
        | ExecutionEvent::DelegationRequested { trace_id, .. }
        | ExecutionEvent::DelegationCompleted { trace_id, .. }
        | ExecutionEvent::ToolCallRequested { trace_id, .. }
        | ExecutionEvent::ToolCallApproved { trace_id, .. }
        | ExecutionEvent::ToolCallDenied { trace_id, .. }
        | ExecutionEvent::ToolCallStarted { trace_id, .. }
        | ExecutionEvent::ToolCallStdoutChunk { trace_id, .. }
        | ExecutionEvent::ToolCallCompleted { trace_id, .. }
        | ExecutionEvent::ToolCallFailed { trace_id, .. }
        | ExecutionEvent::StatusAnswerRecorded { trace_id, .. }
        | ExecutionEvent::MessageMerged { trace_id, .. } => trace_id.clone(),
        ExecutionEvent::PlannerDecisionRecorded { trace_id, .. } => Some(trace_id.clone()),
        _ => None,
    }
}

#[async_trait]
pub trait SessionStore: Send + Sync {
    async fn append(&self, session_id: &SessionId, event: &ExecutionEvent) -> Result<()>;
    async fn snapshot(&self, snapshot: &SessionSnapshot) -> Result<()>;
    async fn write_compaction(&self, compaction: &SessionCompaction) -> Result<()>;
    async fn resume(&self, session_id: &SessionId) -> Result<SessionRecord>;
}

#[derive(Clone, Debug)]
pub struct FileSessionStore {
    base_dir: PathBuf,
}

impl FileSessionStore {
    #[must_use]
    pub fn new(base_dir: impl Into<PathBuf>) -> Self {
        Self {
            base_dir: base_dir.into(),
        }
    }

    fn session_storage_key(session_id: &SessionId) -> Result<&str> {
        let key = session_id.0.as_str();
        if key.is_empty()
            || matches!(key, "." | "..")
            || !key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        {
            bail!(
                "invalid session id for file-backed storage: {}",
                session_id.0
            );
        }
        Ok(key)
    }

    fn events_path(&self, session_id: &SessionId) -> Result<PathBuf> {
        let key = Self::session_storage_key(session_id)?;
        Ok(self.base_dir.join("events").join(format!("{key}.jsonl")))
    }

    fn snapshots_dir(&self, session_id: &SessionId) -> Result<PathBuf> {
        let key = Self::session_storage_key(session_id)?;
        Ok(self.base_dir.join("snapshots").join(key))
    }

    fn compactions_dir(&self, session_id: &SessionId) -> Result<PathBuf> {
        let key = Self::session_storage_key(session_id)?;
        Ok(self.base_dir.join("compactions").join(key))
    }

    fn trace_summaries_path(&self, session_id: &SessionId) -> Result<PathBuf> {
        let key = Self::session_storage_key(session_id)?;
        Ok(self
            .base_dir
            .join("trace-summaries")
            .join(format!("{key}.json")))
    }

    fn session_id_from_storage_stem(stem: &str) -> Option<SessionId> {
        let session_id = SessionId(stem.to_string());
        Self::session_storage_key(&session_id).ok()?;
        Some(session_id)
    }

    fn is_numbered_state_file(path: &Path) -> bool {
        path.extension().and_then(|ext| ext.to_str()) == Some("json")
            && path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .is_some_and(|stem| {
                    stem.len() == 20 && stem.bytes().all(|byte| byte.is_ascii_digit())
                })
    }

    async fn latest_numbered_state_path(dir: &Path) -> Result<Option<PathBuf>> {
        if !Self::is_directory(dir).await? {
            return Ok(None);
        }

        let mut entries = fs::read_dir(dir).await?;
        let mut latest: Option<PathBuf> = None;
        while let Some(entry) = entries.next_entry().await? {
            if !entry.file_type().await?.is_file() {
                continue;
            }
            let path = entry.path();
            if !Self::is_numbered_state_file(&path) {
                continue;
            }
            if latest
                .as_ref()
                .is_none_or(|current| path.file_name() > current.file_name())
            {
                latest = Some(path);
            }
        }
        Ok(latest)
    }

    async fn is_directory(path: &Path) -> Result<bool> {
        match fs::symlink_metadata(path).await {
            Ok(metadata) => Ok(metadata.is_dir()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    async fn is_regular_file(path: &Path) -> Result<bool> {
        match fs::symlink_metadata(path).await {
            Ok(metadata) => Ok(metadata.is_file()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    async fn ensure_regular_file_or_missing(path: &Path) -> Result<()> {
        match fs::symlink_metadata(path).await {
            Ok(metadata) if metadata.is_file() => Ok(()),
            Ok(_) => bail!("state path is not a regular file: {}", path.display()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    #[cfg(unix)]
    async fn open_existing_append_regular_file(path: &Path) -> Result<File> {
        use std::os::unix::fs::MetadataExt;

        let metadata = fs::symlink_metadata(path).await?;
        if !metadata.is_file() {
            bail!("state path is not a regular file: {}", path.display());
        }
        let expected_dev = metadata.dev();
        let expected_ino = metadata.ino();
        let file = fs::OpenOptions::new().append(true).open(path).await?;
        let opened_metadata = file.metadata().await?;
        if opened_metadata.dev() != expected_dev || opened_metadata.ino() != expected_ino {
            bail!("state path changed while opening: {}", path.display());
        }
        Ok(file)
    }

    #[cfg(unix)]
    async fn open_append_regular_file(path: &Path) -> Result<File> {
        match fs::symlink_metadata(path).await {
            Ok(_) => Self::open_existing_append_regular_file(path).await,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                match fs::OpenOptions::new()
                    .create_new(true)
                    .append(true)
                    .open(path)
                    .await
                {
                    Ok(file) => Ok(file),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                        Self::open_existing_append_regular_file(path).await
                    }
                    Err(error) => Err(error.into()),
                }
            }
            Err(error) => Err(error.into()),
        }
    }

    #[cfg(not(unix))]
    async fn open_append_regular_file(path: &Path) -> Result<File> {
        Self::ensure_regular_file_or_missing(path).await?;
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .await
            .map_err(Into::into)
    }

    async fn write_regular_file_atomically(path: &Path, data: &[u8]) -> Result<()> {
        Self::ensure_parent(path).await?;
        Self::ensure_regular_file_or_missing(path).await?;
        let parent = path
            .parent()
            .context("state file path has no parent directory")?;
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .context("state file path has no valid file name")?;
        let temp_path = parent.join(format!(
            ".{file_name}.tmp-{}-{}",
            std::process::id(),
            current_timestamp_ns()?
        ));

        let write_result = async {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp_path)
                .await?;
            file.write_all(data).await?;
            file.flush().await?;
            drop(file);
            Self::ensure_regular_file_or_missing(&temp_path).await?;
            fs::rename(&temp_path, path).await?;
            Ok::<(), anyhow::Error>(())
        }
        .await;

        if write_result.is_err() {
            let _ = fs::remove_file(&temp_path).await;
        }
        write_result
    }

    async fn ensure_directory(path: &Path) -> Result<()> {
        fs::create_dir_all(path).await?;
        match fs::symlink_metadata(path).await {
            Ok(metadata) if metadata.is_dir() => Ok(()),
            Ok(_) => bail!("state path is not a directory: {}", path.display()),
            Err(error) => Err(error.into()),
        }
    }

    async fn ensure_base_dir_for_write(&self) -> Result<()> {
        Self::ensure_directory(&self.base_dir).await
    }

    async fn ensure_base_dir_for_read(&self) -> Result<bool> {
        match fs::symlink_metadata(&self.base_dir).await {
            Ok(metadata) if metadata.is_dir() => Ok(true),
            Ok(_) => bail!("state root is not a directory: {}", self.base_dir.display()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    async fn load_trace_summary_index(
        &self,
        session_id: &SessionId,
    ) -> Result<Option<Vec<PlanningTraceSummary>>> {
        let path = self.trace_summaries_path(session_id)?;
        if !Self::is_regular_file(&path).await? {
            return Ok(None);
        }

        let data = fs::read_to_string(&path).await?;
        let summaries = match serde_json::from_str(&data) {
            Ok(summaries) => summaries,
            Err(_) => return Ok(None),
        };
        Ok(Some(summaries))
    }

    async fn update_trace_summary_index(
        &self,
        session_id: &SessionId,
        event: &ExecutionEvent,
    ) -> Result<()> {
        let Some(trace_id) = planning_trace_id_for_event(event) else {
            return Ok(());
        };

        let path = self.trace_summaries_path(session_id)?;
        let mut summaries = self
            .load_trace_summary_index(session_id)
            .await?
            .unwrap_or_default();
        let updated_at_ns = current_timestamp_ns()?;

        if let Some(index) = summaries
            .iter()
            .position(|summary| summary.trace_id == trace_id)
        {
            let mut summary = summaries.remove(index);
            summary.apply_event(event, updated_at_ns.max(summary.last_updated_at_ns + 1));
            summaries.push(summary);
        } else {
            let mut summary = PlanningTraceSummary {
                trace_id,
                request: None,
                path: None,
                plan_control_kind: None,
                instruction: None,
                outcome: None,
                observation_count: 0,
                resume_count: 0,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_pattern: None,
                planner_rounds_consumed: 0,
                non_consuming_resumed_count: 0,
                status_answer_count: 0,
                resumed_append_count: 0,
                event_count: 0,
                last_updated_at_ns: 0,
            };
            summary.apply_event(event, updated_at_ns);
            summaries.push(summary);
        }

        let data = serde_json::to_vec_pretty(&summaries)?;
        Self::write_regular_file_atomically(&path, &data).await?;
        Ok(())
    }

    async fn ensure_parent(path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            Self::ensure_directory(parent).await?;
        }
        Ok(())
    }

    pub async fn list_session_ids(&self) -> Result<Vec<SessionId>> {
        if !self.ensure_base_dir_for_read().await? {
            return Ok(Vec::new());
        }

        let mut session_ids = BTreeMap::<String, SessionId>::new();

        let events_dir = self.base_dir.join("events");
        if Self::is_directory(&events_dir).await? {
            let mut dir = fs::read_dir(&events_dir).await?;
            while let Some(entry) = dir.next_entry().await? {
                if !entry.file_type().await?.is_file() {
                    continue;
                }
                let path = entry.path();
                if path.extension().and_then(|ext| ext.to_str()) != Some("jsonl") {
                    continue;
                }
                if let Some(session_id) = path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .and_then(Self::session_id_from_storage_stem)
                {
                    session_ids.insert(session_id.0.clone(), session_id);
                }
            }
        }

        let summaries_dir = self.base_dir.join("trace-summaries");
        if Self::is_directory(&summaries_dir).await? {
            let mut dir = fs::read_dir(&summaries_dir).await?;
            while let Some(entry) = dir.next_entry().await? {
                if !entry.file_type().await?.is_file() {
                    continue;
                }
                let path = entry.path();
                if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                    continue;
                }
                if let Some(session_id) = path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .and_then(Self::session_id_from_storage_stem)
                {
                    session_ids.insert(session_id.0.clone(), session_id);
                }
            }
        }

        let mut session_ids: Vec<_> = session_ids.into_values().collect();
        session_ids.sort_by(|left, right| left.0.cmp(&right.0));
        Ok(session_ids)
    }

    pub async fn search_planning_trace_summaries(
        &self,
        query: &PlanningTraceQuery,
    ) -> Result<GlobalPlanningTraceQueryResult> {
        let session_ids = self.list_session_ids().await?;
        let total_sessions = session_ids.len();
        let mut traces = Vec::new();
        let mut matched_sessions = 0;
        let mut baseline_traces = Vec::new();

        for session_id in &session_ids {
            let record = self.resume(session_id).await?;
            let result = record.query_planning_trace_summaries(query);
            if !result.traces.is_empty() {
                matched_sessions += 1;
            }
            traces.extend(result.traces.into_iter().map(|trace| SessionTraceSummary {
                session_id: session_id.clone(),
                trace,
            }));

            if query.compare_updated_after_ns.is_some() || query.compare_updated_before_ns.is_some()
            {
                baseline_traces.extend(
                    record
                        .planning_trace_summaries()
                        .into_iter()
                        .filter(|trace| {
                            trace_matches_query(
                                trace,
                                query.compare_updated_after_ns,
                                query.compare_updated_before_ns,
                                query,
                            )
                        })
                        .map(|trace| SessionTraceSummary {
                            session_id: session_id.clone(),
                            trace,
                        }),
                );
            }
        }

        sort_global_trace_summaries(&mut traces, &query.sort);
        if !baseline_traces.is_empty() {
            sort_global_trace_summaries(&mut baseline_traces, &query.sort);
        }

        let total = traces.len();
        let stats = aggregate_trace_stats(&traces, query);
        let comparison = if query.compare_updated_after_ns.is_some()
            || query.compare_updated_before_ns.is_some()
        {
            let baseline_stats = aggregate_trace_stats(&baseline_traces, query);
            Some(PlanningTraceAggregateComparison {
                plan_control_kind_deltas: diff_count_maps(
                    &stats.plan_control_kind_counts,
                    &baseline_stats.plan_control_kind_counts,
                ),
                resume_stop_reason_deltas: diff_count_maps(
                    &stats.resume_stop_reason_counts,
                    &baseline_stats.resume_stop_reason_counts,
                ),
                dominant_resume_stop_reason_deltas: diff_count_maps(
                    &stats.dominant_resume_stop_reason_counts,
                    &baseline_stats.dominant_resume_stop_reason_counts,
                ),
                resumed_append_state_deltas: diff_count_maps(
                    &stats.resumed_append_state_counts,
                    &baseline_stats.resumed_append_state_counts,
                ),
                resume_provenance_deltas: diff_count_maps(
                    &stats.resume_provenance_counts,
                    &baseline_stats.resume_provenance_counts,
                ),
                resume_confirmation_source_deltas: diff_count_maps(
                    &stats.resume_confirmation_source_counts,
                    &baseline_stats.resume_confirmation_source_counts,
                ),
                dominant_resume_confirmation_pattern_deltas: diff_count_maps(
                    &stats.dominant_resume_confirmation_pattern_counts,
                    &baseline_stats.dominant_resume_confirmation_pattern_counts,
                ),
                stop_aware_outcome_deltas: diff_count_maps(
                    &stats.stop_aware_outcome_counts,
                    &baseline_stats.stop_aware_outcome_counts,
                ),
                path_deltas: diff_count_maps(&stats.path_counts, &baseline_stats.path_counts),
                outcome_deltas: diff_count_maps(
                    &stats.outcome_counts,
                    &baseline_stats.outcome_counts,
                ),
                grouped_deltas: diff_count_maps(
                    &stats.grouped_counts,
                    &baseline_stats.grouped_counts,
                ),
                time_bucket_deltas: diff_count_maps(
                    &stats.time_buckets,
                    &baseline_stats.time_buckets,
                ),
                baseline_stats,
            })
        } else {
            None
        };
        let traces = paginate(traces, query.offset, query.limit);
        let returned = traces.len();

        Ok(GlobalPlanningTraceQueryResult {
            total_sessions,
            matched_sessions,
            total,
            offset: query.offset,
            returned,
            stats,
            comparison,
            traces,
        })
    }
}

#[async_trait]
impl SessionStore for FileSessionStore {
    async fn append(&self, session_id: &SessionId, event: &ExecutionEvent) -> Result<()> {
        self.ensure_base_dir_for_write().await?;
        let path = self.events_path(session_id)?;
        Self::ensure_parent(&path).await?;
        let mut file = Self::open_append_regular_file(&path).await?;
        let line = serde_json::to_string(event)?;
        file.write_all(line.as_bytes()).await?;
        file.write_all(b"\n").await?;
        file.flush().await?;
        self.update_trace_summary_index(session_id, event).await?;
        Ok(())
    }

    async fn snapshot(&self, snapshot: &SessionSnapshot) -> Result<()> {
        self.ensure_base_dir_for_write().await?;
        let dir = self.snapshots_dir(&snapshot.session_id)?;
        Self::ensure_directory(&dir).await?;
        let path = dir.join(format!("{:020}.json", snapshot.seq));
        let data = serde_json::to_vec_pretty(snapshot)?;
        Self::write_regular_file_atomically(&path, &data).await?;
        Ok(())
    }

    async fn write_compaction(&self, compaction: &SessionCompaction) -> Result<()> {
        self.ensure_base_dir_for_write().await?;
        let dir = self.compactions_dir(&compaction.session_id)?;
        Self::ensure_directory(&dir).await?;
        let path = dir.join(format!("{:020}.json", compaction.seq));
        let data = serde_json::to_vec_pretty(compaction)?;
        Self::write_regular_file_atomically(&path, &data).await?;
        Ok(())
    }

    async fn resume(&self, session_id: &SessionId) -> Result<SessionRecord> {
        let base_dir_exists = self.ensure_base_dir_for_read().await?;
        let events_path = self.events_path(session_id)?;
        let mut events = Vec::new();
        if base_dir_exists && Self::is_regular_file(&events_path).await? {
            let content = fs::read_to_string(&events_path).await?;
            for line in content.lines().filter(|line| !line.trim().is_empty()) {
                events.push(serde_json::from_str::<ExecutionEvent>(line)?);
            }
        }

        let snapshot_dir = self.snapshots_dir(session_id)?;
        let latest_snapshot = match Self::latest_numbered_state_path(&snapshot_dir).await? {
            Some(path) => {
                let data = fs::read_to_string(path).await?;
                Some(serde_json::from_str(&data).context("invalid snapshot")?)
            }
            None => None,
        };

        let compaction_dir = self.compactions_dir(session_id)?;
        let latest_compaction = match Self::latest_numbered_state_path(&compaction_dir).await? {
            Some(path) => {
                let data = fs::read_to_string(path).await?;
                Some(
                    serde_json::from_str::<SessionCompaction>(&data)
                        .context("invalid compaction")?,
                )
            }
            None => None,
        };

        let active_events = if let Some(compaction) = &latest_compaction {
            let start = compaction.active_events_from_seq.saturating_sub(1) as usize;
            events.iter().skip(start).cloned().collect()
        } else {
            events.clone()
        };

        let planning_trace_summaries = if let Some(mut summaries) =
            self.load_trace_summary_index(session_id).await?
        {
            if summaries
                .iter()
                .any(|summary| summary.last_updated_at_ns == 0)
            {
                let base_updated_at_ns =
                    file_modified_at_ns(&events_path).await.unwrap_or_default();
                summaries = rebuild_trace_summaries_from_events(&events, base_updated_at_ns);
            }
            summaries
        } else {
            let base_updated_at_ns = file_modified_at_ns(&events_path).await.unwrap_or_default();
            rebuild_trace_summaries_from_events(&events, base_updated_at_ns)
        };

        Ok(SessionRecord {
            session_id: session_id.clone(),
            events,
            active_events,
            latest_snapshot,
            latest_compaction,
            planning_trace_summaries,
        })
    }
}

fn rebuild_trace_summaries_from_events(
    events: &[ExecutionEvent],
    base_updated_at_ns: u128,
) -> Vec<PlanningTraceSummary> {
    let mut summaries = Vec::new();

    for (event_index, event) in events.iter().enumerate() {
        let Some(trace_id) = planning_trace_id_for_event(event) else {
            continue;
        };
        let updated_at_ns = base_updated_at_ns + (event_index as u128) + 1;

        if let Some(index) = summaries
            .iter()
            .position(|summary: &PlanningTraceSummary| summary.trace_id == trace_id)
        {
            let mut summary = summaries.remove(index);
            summary.apply_event(event, updated_at_ns);
            summaries.push(summary);
        } else {
            let mut summary = PlanningTraceSummary {
                trace_id,
                request: None,
                path: None,
                plan_control_kind: None,
                instruction: None,
                outcome: None,
                observation_count: 0,
                resume_count: 0,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_pattern: None,
                planner_rounds_consumed: 0,
                non_consuming_resumed_count: 0,
                status_answer_count: 0,
                resumed_append_count: 0,
                event_count: 0,
                last_updated_at_ns: 0,
            };
            summary.apply_event(event, updated_at_ns);
            summaries.push(summary);
        }
    }

    summaries
}

fn query_trace_summaries(
    mut traces: Vec<PlanningTraceSummary>,
    query: &PlanningTraceQuery,
) -> PlanningTraceQueryResult {
    traces.retain(|trace| {
        trace_matches_query(
            trace,
            query.updated_after_ns,
            query.updated_before_ns,
            query,
        )
    });

    sort_trace_summaries(&mut traces, &query.sort);

    let total = traces.len();
    let traces = paginate(traces, query.offset, query.limit);
    let returned = traces.len();

    PlanningTraceQueryResult {
        total,
        offset: query.offset,
        returned,
        traces,
    }
}

fn trace_matches_query(
    trace: &PlanningTraceSummary,
    updated_after_ns: Option<u128>,
    updated_before_ns: Option<u128>,
    query: &PlanningTraceQuery,
) -> bool {
    let path_matches = query
        .path
        .as_ref()
        .is_none_or(|expected| trace.path.as_ref() == Some(expected));
    let plan_control_kind_matches = query
        .plan_control_kind
        .as_ref()
        .is_none_or(|expected| trace.plan_control_kind.as_ref() == Some(expected));
    let outcome_matches = query
        .outcome
        .as_deref()
        .is_none_or(|expected| trace.outcome.as_deref() == Some(expected));
    let resume_provenance_matches = query
        .resume_provenance
        .as_ref()
        .is_none_or(|expected| trace.resume_provenance.as_ref() == Some(expected));
    let resume_confirmation_source_matches = query
        .resume_confirmation_source
        .as_ref()
        .is_none_or(|expected| trace.resume_confirmation_source.as_ref() == Some(expected));
    let resume_stop_reason_matches = query
        .resume_stop_reason
        .as_ref()
        .is_none_or(|expected| trace.resume_stop_reason.as_ref() == Some(expected));
    let dominant_resume_stop_reason_matches = query
        .dominant_resume_stop_reason
        .as_ref()
        .is_none_or(|expected| trace.dominant_resume_stop_reason.as_ref() == Some(expected));
    let dominant_resume_confirmation_source_matches = query
        .dominant_resume_confirmation_source
        .as_ref()
        .is_none_or(|expected| {
            trace
                .dominant_resume_confirmation_pattern
                .as_ref()
                .is_some_and(|pattern| &pattern.source == expected)
        });
    let dominant_resume_confirmation_control_kind_matches = query
        .dominant_resume_confirmation_control_kind
        .as_ref()
        .is_none_or(|expected| {
            trace
                .dominant_resume_confirmation_pattern
                .as_ref()
                .is_some_and(|pattern| &pattern.control_kind == expected)
        });
    let planner_rounds_min_matches = query
        .planner_rounds_consumed_min
        .is_none_or(|expected| trace.planner_rounds_consumed >= expected);
    let planner_rounds_max_matches = query
        .planner_rounds_consumed_max
        .is_none_or(|expected| trace.planner_rounds_consumed <= expected);
    let non_consuming_resumed_min_matches = query
        .non_consuming_resumed_min
        .is_none_or(|expected| trace.non_consuming_resumed_count >= expected);
    let non_consuming_resumed_max_matches = query
        .non_consuming_resumed_max
        .is_none_or(|expected| trace.non_consuming_resumed_count <= expected);
    let status_answer_min_matches = query
        .status_answer_min
        .is_none_or(|expected| trace.status_answer_count >= expected);
    let status_answer_max_matches = query
        .status_answer_max
        .is_none_or(|expected| trace.status_answer_count <= expected);
    let resumed_append_min_matches = query
        .resumed_append_min
        .is_none_or(|expected| trace.resumed_append_count >= expected);
    let resumed_append_max_matches = query
        .resumed_append_max
        .is_none_or(|expected| trace.resumed_append_count <= expected);
    let updated_after_matches =
        updated_after_ns.is_none_or(|expected| trace.last_updated_at_ns >= expected);
    let updated_before_matches =
        updated_before_ns.is_none_or(|expected| trace.last_updated_at_ns <= expected);
    path_matches
        && plan_control_kind_matches
        && outcome_matches
        && resume_provenance_matches
        && resume_confirmation_source_matches
        && resume_stop_reason_matches
        && dominant_resume_stop_reason_matches
        && dominant_resume_confirmation_source_matches
        && dominant_resume_confirmation_control_kind_matches
        && planner_rounds_min_matches
        && planner_rounds_max_matches
        && non_consuming_resumed_min_matches
        && non_consuming_resumed_max_matches
        && status_answer_min_matches
        && status_answer_max_matches
        && resumed_append_min_matches
        && resumed_append_max_matches
        && updated_after_matches
        && updated_before_matches
}

fn sort_trace_summaries(traces: &mut [PlanningTraceSummary], sort: &PlanningTraceSort) {
    match sort {
        PlanningTraceSort::Recent => traces.sort_by(|left, right| {
            right
                .last_updated_at_ns
                .cmp(&left.last_updated_at_ns)
                .then_with(|| left.trace_id.0.cmp(&right.trace_id.0))
        }),
        PlanningTraceSort::Events => traces.sort_by(|left, right| {
            right
                .event_count
                .cmp(&left.event_count)
                .then_with(|| left.trace_id.0.cmp(&right.trace_id.0))
        }),
        PlanningTraceSort::PlanControlKind => traces.sort_by(|left, right| {
            let left_kind = left
                .plan_control_kind
                .as_ref()
                .map(|kind| format!("{kind:?}"))
                .unwrap_or_default();
            let right_kind = right
                .plan_control_kind
                .as_ref()
                .map(|kind| format!("{kind:?}"))
                .unwrap_or_default();
            right_kind
                .cmp(&left_kind)
                .then_with(|| right.last_updated_at_ns.cmp(&left.last_updated_at_ns))
                .then_with(|| left.trace_id.0.cmp(&right.trace_id.0))
        }),
        PlanningTraceSort::StopAwareOutcome => traces.sort_by(|left, right| {
            stop_aware_outcome_sort_rank(right.outcome.as_deref())
                .cmp(&stop_aware_outcome_sort_rank(left.outcome.as_deref()))
                .then_with(|| right.last_updated_at_ns.cmp(&left.last_updated_at_ns))
                .then_with(|| left.trace_id.0.cmp(&right.trace_id.0))
        }),
        PlanningTraceSort::PlannerRoundsConsumed => traces.sort_by(|left, right| {
            right
                .planner_rounds_consumed
                .cmp(&left.planner_rounds_consumed)
                .then_with(|| right.last_updated_at_ns.cmp(&left.last_updated_at_ns))
                .then_with(|| left.trace_id.0.cmp(&right.trace_id.0))
        }),
        PlanningTraceSort::NonConsumingResumed => traces.sort_by(|left, right| {
            right
                .non_consuming_resumed_count
                .cmp(&left.non_consuming_resumed_count)
                .then_with(|| right.last_updated_at_ns.cmp(&left.last_updated_at_ns))
                .then_with(|| left.trace_id.0.cmp(&right.trace_id.0))
        }),
        PlanningTraceSort::StatusAnswers => traces.sort_by(|left, right| {
            right
                .status_answer_count
                .cmp(&left.status_answer_count)
                .then_with(|| right.last_updated_at_ns.cmp(&left.last_updated_at_ns))
                .then_with(|| left.trace_id.0.cmp(&right.trace_id.0))
        }),
        PlanningTraceSort::ResumedAppendPlans => traces.sort_by(|left, right| {
            right
                .resumed_append_count
                .cmp(&left.resumed_append_count)
                .then_with(|| right.last_updated_at_ns.cmp(&left.last_updated_at_ns))
                .then_with(|| left.trace_id.0.cmp(&right.trace_id.0))
        }),
        PlanningTraceSort::TraceId => {
            traces.sort_by(|left, right| left.trace_id.0.cmp(&right.trace_id.0))
        }
    }
}

fn sort_global_trace_summaries(traces: &mut [SessionTraceSummary], sort: &PlanningTraceSort) {
    match sort {
        PlanningTraceSort::Recent => traces.sort_by(|left, right| {
            right
                .trace
                .last_updated_at_ns
                .cmp(&left.trace.last_updated_at_ns)
                .then_with(|| right.session_id.0.cmp(&left.session_id.0))
                .then_with(|| right.trace.trace_id.0.cmp(&left.trace.trace_id.0))
        }),
        PlanningTraceSort::Events => traces.sort_by(|left, right| {
            right
                .trace
                .event_count
                .cmp(&left.trace.event_count)
                .then_with(|| right.session_id.0.cmp(&left.session_id.0))
                .then_with(|| left.trace.trace_id.0.cmp(&right.trace.trace_id.0))
        }),
        PlanningTraceSort::PlanControlKind => traces.sort_by(|left, right| {
            let left_kind = left
                .trace
                .plan_control_kind
                .as_ref()
                .map(|kind| format!("{kind:?}"))
                .unwrap_or_default();
            let right_kind = right
                .trace
                .plan_control_kind
                .as_ref()
                .map(|kind| format!("{kind:?}"))
                .unwrap_or_default();
            right_kind
                .cmp(&left_kind)
                .then_with(|| {
                    right
                        .trace
                        .last_updated_at_ns
                        .cmp(&left.trace.last_updated_at_ns)
                })
                .then_with(|| right.session_id.0.cmp(&left.session_id.0))
                .then_with(|| left.trace.trace_id.0.cmp(&right.trace.trace_id.0))
        }),
        PlanningTraceSort::StopAwareOutcome => traces.sort_by(|left, right| {
            stop_aware_outcome_sort_rank(right.trace.outcome.as_deref())
                .cmp(&stop_aware_outcome_sort_rank(left.trace.outcome.as_deref()))
                .then_with(|| {
                    right
                        .trace
                        .last_updated_at_ns
                        .cmp(&left.trace.last_updated_at_ns)
                })
                .then_with(|| right.session_id.0.cmp(&left.session_id.0))
                .then_with(|| left.trace.trace_id.0.cmp(&right.trace.trace_id.0))
        }),
        PlanningTraceSort::PlannerRoundsConsumed => traces.sort_by(|left, right| {
            right
                .trace
                .planner_rounds_consumed
                .cmp(&left.trace.planner_rounds_consumed)
                .then_with(|| {
                    right
                        .trace
                        .last_updated_at_ns
                        .cmp(&left.trace.last_updated_at_ns)
                })
                .then_with(|| right.session_id.0.cmp(&left.session_id.0))
                .then_with(|| left.trace.trace_id.0.cmp(&right.trace.trace_id.0))
        }),
        PlanningTraceSort::NonConsumingResumed => traces.sort_by(|left, right| {
            right
                .trace
                .non_consuming_resumed_count
                .cmp(&left.trace.non_consuming_resumed_count)
                .then_with(|| {
                    right
                        .trace
                        .last_updated_at_ns
                        .cmp(&left.trace.last_updated_at_ns)
                })
                .then_with(|| right.session_id.0.cmp(&left.session_id.0))
                .then_with(|| left.trace.trace_id.0.cmp(&right.trace.trace_id.0))
        }),
        PlanningTraceSort::StatusAnswers => traces.sort_by(|left, right| {
            right
                .trace
                .status_answer_count
                .cmp(&left.trace.status_answer_count)
                .then_with(|| {
                    right
                        .trace
                        .last_updated_at_ns
                        .cmp(&left.trace.last_updated_at_ns)
                })
                .then_with(|| right.session_id.0.cmp(&left.session_id.0))
                .then_with(|| left.trace.trace_id.0.cmp(&right.trace.trace_id.0))
        }),
        PlanningTraceSort::ResumedAppendPlans => traces.sort_by(|left, right| {
            right
                .trace
                .resumed_append_count
                .cmp(&left.trace.resumed_append_count)
                .then_with(|| {
                    right
                        .trace
                        .last_updated_at_ns
                        .cmp(&left.trace.last_updated_at_ns)
                })
                .then_with(|| right.session_id.0.cmp(&left.session_id.0))
                .then_with(|| left.trace.trace_id.0.cmp(&right.trace.trace_id.0))
        }),
        PlanningTraceSort::TraceId => traces.sort_by(|left, right| {
            left.trace
                .trace_id
                .0
                .cmp(&right.trace.trace_id.0)
                .then_with(|| left.session_id.0.cmp(&right.session_id.0))
        }),
    }
}

fn paginate<T>(items: Vec<T>, offset: usize, limit: Option<usize>) -> Vec<T> {
    let iter = items.into_iter().skip(offset);
    match limit {
        Some(limit) => iter.take(limit).collect(),
        None => iter.collect(),
    }
}

fn aggregate_trace_stats(
    traces: &[SessionTraceSummary],
    query: &PlanningTraceQuery,
) -> PlanningTraceAggregateStats {
    let mut plan_control_kind_counts = BTreeMap::new();
    let mut resume_stop_reason_counts = BTreeMap::new();
    let mut dominant_resume_stop_reason_counts = BTreeMap::new();
    let mut resume_provenance_counts = BTreeMap::new();
    let mut resume_confirmation_source_counts = BTreeMap::new();
    let mut dominant_resume_confirmation_pattern_counts = BTreeMap::new();
    let mut stop_aware_outcome_counts = BTreeMap::new();
    let mut path_counts = BTreeMap::new();
    let mut outcome_counts = BTreeMap::new();
    let mut grouped_counts = BTreeMap::new();
    let mut time_buckets = BTreeMap::new();
    let mut planner_rounds_consumed_total = 0;
    let mut consuming_traces = 0;
    let mut non_consuming_resumed_total = 0;
    let mut non_consuming_resumed_traces = 0;
    let mut status_answer_total = 0;
    let mut status_answer_traces = 0;
    let mut resumed_append_total = 0;
    let mut resumed_append_traces = 0;
    let mut resumed_append_state_counts = BTreeMap::new();

    for trace in traces {
        planner_rounds_consumed_total += trace.trace.planner_rounds_consumed;
        if trace.trace.planner_rounds_consumed > 0 {
            consuming_traces += 1;
        }
        non_consuming_resumed_total += trace.trace.non_consuming_resumed_count;
        if trace.trace.non_consuming_resumed_count > 0 {
            non_consuming_resumed_traces += 1;
        }
        status_answer_total += trace.trace.status_answer_count;
        if trace.trace.status_answer_count > 0 {
            status_answer_traces += 1;
        }
        resumed_append_total += trace.trace.resumed_append_count;
        if trace.trace.resumed_append_count > 0 {
            resumed_append_traces += 1;
        }
        let resumed_append_state = resumed_append_state_key(trace.trace.resumed_append_count);
        *resumed_append_state_counts
            .entry(resumed_append_state.to_string())
            .or_insert(0) += 1;
        if let Some(resume_provenance) = &trace.trace.resume_provenance {
            let key = format!("{resume_provenance:?}");
            *resume_provenance_counts.entry(key).or_insert(0) += 1;
        }
        if let Some(plan_control_kind) = &trace.trace.plan_control_kind {
            let key = format!("{plan_control_kind:?}");
            *plan_control_kind_counts.entry(key).or_insert(0) += 1;
        }
        if let Some(resume_stop_reason) = &trace.trace.resume_stop_reason {
            let key = format!("{resume_stop_reason:?}");
            *resume_stop_reason_counts.entry(key).or_insert(0) += 1;
        }
        if let Some(dominant_resume_stop_reason) = &trace.trace.dominant_resume_stop_reason {
            let key = format!("{dominant_resume_stop_reason:?}");
            *dominant_resume_stop_reason_counts.entry(key).or_insert(0) += 1;
        }
        if let Some(resume_confirmation_source) = &trace.trace.resume_confirmation_source {
            let key = format!("{resume_confirmation_source:?}");
            *resume_confirmation_source_counts.entry(key).or_insert(0) += 1;
        }
        if let Some(pattern) = &trace.trace.dominant_resume_confirmation_pattern {
            let key = format!(
                "source:{:?}|control_kind:{:?}",
                pattern.source, pattern.control_kind
            );
            *dominant_resume_confirmation_pattern_counts
                .entry(key)
                .or_insert(0) += 1;
        }
        let path_key = trace.trace.path.as_ref().map_or_else(
            || "unknown".to_string(),
            |path| format!("{path:?}").to_lowercase(),
        );
        *path_counts.entry(path_key.clone()).or_insert(0) += 1;

        let outcome_key = trace
            .trace
            .outcome
            .clone()
            .unwrap_or_else(|| "unknown".to_string());
        *outcome_counts.entry(outcome_key.clone()).or_insert(0) += 1;
        if let Some(stop_aware_outcome) = stop_aware_outcome_key(trace.trace.outcome.as_deref()) {
            *stop_aware_outcome_counts
                .entry(stop_aware_outcome.to_string())
                .or_insert(0) += 1;
        }

        for group in &query.group_by {
            let plan_control_kind_key = trace
                .trace
                .plan_control_kind
                .as_ref()
                .map(|kind| format!("{kind:?}"))
                .unwrap_or_else(|| "unknown".to_string());
            let resume_stop_reason_key = trace
                .trace
                .resume_stop_reason
                .as_ref()
                .map(|reason| format!("{reason:?}"))
                .unwrap_or_else(|| "unknown".to_string());
            let resume_confirmation_source_key = trace
                .trace
                .resume_confirmation_source
                .as_ref()
                .map(|source| format!("{source:?}"))
                .unwrap_or_else(|| "unknown".to_string());
            let dominant_resume_stop_reason_key = trace
                .trace
                .dominant_resume_stop_reason
                .as_ref()
                .map(|reason| format!("{reason:?}"))
                .unwrap_or_else(|| "unknown".to_string());
            let dominant_resume_confirmation_pattern_key = trace
                .trace
                .dominant_resume_confirmation_pattern
                .as_ref()
                .map(|pattern| {
                    format!(
                        "source:{:?}|control_kind:{:?}",
                        pattern.source, pattern.control_kind
                    )
                })
                .unwrap_or_else(|| "unknown".to_string());
            let stop_aware_outcome_key =
                stop_aware_outcome_key(trace.trace.outcome.as_deref()).unwrap_or("unknown");
            let resumed_append_state_key =
                resumed_append_state_key(trace.trace.resumed_append_count);
            let key = match group {
                PlanningTraceGroupBy::Path => format!("path:{path_key}"),
                PlanningTraceGroupBy::Outcome => format!("outcome:{outcome_key}"),
                PlanningTraceGroupBy::StopAwareOutcome => {
                    format!("stop_aware_outcome:{stop_aware_outcome_key}")
                }
                PlanningTraceGroupBy::PlanControlKind => {
                    format!("plan_control_kind:{plan_control_kind_key}")
                }
                PlanningTraceGroupBy::ResumeStopReason => {
                    format!("resume_stop_reason:{resume_stop_reason_key}")
                }
                PlanningTraceGroupBy::DominantResumeStopReason => {
                    format!("dominant_resume_stop_reason:{dominant_resume_stop_reason_key}")
                }
                PlanningTraceGroupBy::ResumedAppendState => {
                    format!("resumed_append_state:{resumed_append_state_key}")
                }
                PlanningTraceGroupBy::ResumeStopReasonResumedAppendState => {
                    format!(
                        "resume_stop_reason:{resume_stop_reason_key}|resumed_append_state:{resumed_append_state_key}"
                    )
                }
                PlanningTraceGroupBy::PathResumeStopReasonResumedAppendState => {
                    format!(
                        "path:{path_key}|resume_stop_reason:{resume_stop_reason_key}|resumed_append_state:{resumed_append_state_key}"
                    )
                }
                PlanningTraceGroupBy::OutcomeResumeStopReasonResumedAppendState => {
                    format!(
                        "outcome:{outcome_key}|resume_stop_reason:{resume_stop_reason_key}|resumed_append_state:{resumed_append_state_key}"
                    )
                }
                PlanningTraceGroupBy::ResumeStopReasonDominantResumeConfirmationPattern => {
                    format!(
                        "resume_stop_reason:{resume_stop_reason_key}|dominant_resume_confirmation_pattern:{dominant_resume_confirmation_pattern_key}"
                    )
                }
                PlanningTraceGroupBy::OutcomeResumeStopReasonDominantResumeConfirmationPattern => {
                    format!(
                        "outcome:{outcome_key}|resume_stop_reason:{resume_stop_reason_key}|dominant_resume_confirmation_pattern:{dominant_resume_confirmation_pattern_key}"
                    )
                }
                PlanningTraceGroupBy::PathOutcomeResumeStopReasonDominantResumeConfirmationPattern => {
                    format!(
                        "path:{path_key}|outcome:{outcome_key}|resume_stop_reason:{resume_stop_reason_key}|dominant_resume_confirmation_pattern:{dominant_resume_confirmation_pattern_key}"
                    )
                }
                PlanningTraceGroupBy::DominantResumeConfirmationPattern => {
                    format!(
                        "dominant_resume_confirmation_pattern:{dominant_resume_confirmation_pattern_key}"
                    )
                }
                PlanningTraceGroupBy::PathDominantResumeConfirmationPattern => {
                    format!(
                        "path:{path_key}|dominant_resume_confirmation_pattern:{dominant_resume_confirmation_pattern_key}"
                    )
                }
                PlanningTraceGroupBy::OutcomeDominantResumeConfirmationPattern => {
                    format!(
                        "outcome:{outcome_key}|dominant_resume_confirmation_pattern:{dominant_resume_confirmation_pattern_key}"
                    )
                }
                PlanningTraceGroupBy::PathResumedAppendState => {
                    format!("path:{path_key}|resumed_append_state:{resumed_append_state_key}")
                }
                PlanningTraceGroupBy::OutcomeResumedAppendState => {
                    format!("outcome:{outcome_key}|resumed_append_state:{resumed_append_state_key}")
                }
                PlanningTraceGroupBy::ResumeConfirmationSourceResumedAppendState => {
                    format!(
                        "resume_confirmation_source:{resume_confirmation_source_key}|resumed_append_state:{resumed_append_state_key}"
                    )
                }
                PlanningTraceGroupBy::PathResumeConfirmationSourceResumedAppendState => {
                    format!(
                        "path:{path_key}|resume_confirmation_source:{resume_confirmation_source_key}|resumed_append_state:{resumed_append_state_key}"
                    )
                }
                PlanningTraceGroupBy::OutcomeResumeConfirmationSourceResumedAppendState => {
                    format!(
                        "outcome:{outcome_key}|resume_confirmation_source:{resume_confirmation_source_key}|resumed_append_state:{resumed_append_state_key}"
                    )
                }
                PlanningTraceGroupBy::ResumeConfirmationSourcePlanControlKind => {
                    format!(
                        "resume_confirmation_source:{resume_confirmation_source_key}|plan_control_kind:{plan_control_kind_key}"
                    )
                }
                PlanningTraceGroupBy::OutcomeResumeConfirmationSourcePlanControlKind => {
                    format!(
                        "outcome:{outcome_key}|resume_confirmation_source:{resume_confirmation_source_key}|plan_control_kind:{plan_control_kind_key}"
                    )
                }
                PlanningTraceGroupBy::PathOutcome => {
                    format!("path:{path_key}|outcome:{outcome_key}")
                }
                PlanningTraceGroupBy::PathOutcomeDominantResumeConfirmationPattern => {
                    format!(
                        "path:{path_key}|outcome:{outcome_key}|dominant_resume_confirmation_pattern:{dominant_resume_confirmation_pattern_key}"
                    )
                }
                PlanningTraceGroupBy::PathOutcomeResumedAppendState => {
                    format!(
                        "path:{path_key}|outcome:{outcome_key}|resumed_append_state:{resumed_append_state_key}"
                    )
                }
                PlanningTraceGroupBy::PathPlanControlKind => {
                    format!("path:{path_key}|plan_control_kind:{plan_control_kind_key}")
                }
                PlanningTraceGroupBy::OutcomePlanControlKind => {
                    format!("outcome:{outcome_key}|plan_control_kind:{plan_control_kind_key}")
                }
                PlanningTraceGroupBy::PathOutcomePlanControlKind => {
                    format!(
                        "path:{path_key}|outcome:{outcome_key}|plan_control_kind:{plan_control_kind_key}"
                    )
                }
                PlanningTraceGroupBy::PathResumeConfirmationSourcePlanControlKind => {
                    format!(
                        "path:{path_key}|resume_confirmation_source:{resume_confirmation_source_key}|plan_control_kind:{plan_control_kind_key}"
                    )
                }
            };
            *grouped_counts.entry(key).or_insert(0) += 1;
        }

        if let Some(bucket_size_ns) = query
            .bucket_size_ns
            .filter(|bucket_size_ns| *bucket_size_ns > 0)
        {
            let bucket_start = (trace.trace.last_updated_at_ns / bucket_size_ns) * bucket_size_ns;
            let bucket_end = bucket_start + bucket_size_ns;
            let bucket_key = format!("{bucket_start}-{bucket_end}");
            *time_buckets.entry(bucket_key).or_insert(0) += 1;
        }
    }

    let plan_control_kind_counts =
        maybe_limit_count_map(plan_control_kind_counts, query.top_groups_limit);
    let resume_stop_reason_counts =
        maybe_limit_count_map(resume_stop_reason_counts, query.top_groups_limit);
    let dominant_resume_stop_reason_counts =
        maybe_limit_count_map(dominant_resume_stop_reason_counts, query.top_groups_limit);
    let resumed_append_state_counts =
        maybe_limit_count_map(resumed_append_state_counts, query.top_groups_limit);
    let resume_provenance_counts =
        maybe_limit_count_map(resume_provenance_counts, query.top_groups_limit);
    let resume_confirmation_source_counts =
        maybe_limit_count_map(resume_confirmation_source_counts, query.top_groups_limit);
    let dominant_resume_confirmation_pattern_counts = maybe_limit_count_map(
        dominant_resume_confirmation_pattern_counts,
        query.top_groups_limit,
    );
    let stop_aware_outcome_counts =
        maybe_limit_count_map(stop_aware_outcome_counts, query.top_groups_limit);
    let path_counts = maybe_limit_count_map(path_counts, query.top_groups_limit);
    let outcome_counts = maybe_limit_count_map(outcome_counts, query.top_groups_limit);
    let grouped_counts = maybe_limit_count_map(grouped_counts, query.top_groups_limit);
    let time_buckets = maybe_limit_count_map(time_buckets, query.top_groups_limit);

    PlanningTraceAggregateStats {
        plan_control_kind_counts,
        resume_stop_reason_counts,
        dominant_resume_stop_reason_counts,
        grouped_by: query.group_by.clone(),
        bucket_size_ns: query.bucket_size_ns,
        top_groups_limit: query.top_groups_limit,
        planner_rounds_consumed_total,
        consuming_traces,
        non_consuming_resumed_total,
        non_consuming_resumed_traces,
        status_answer_total,
        status_answer_traces,
        resumed_append_total,
        resumed_append_traces,
        resumed_append_state_counts,
        resume_provenance_counts,
        resume_confirmation_source_counts,
        dominant_resume_confirmation_pattern_counts,
        stop_aware_outcome_counts,
        path_counts,
        outcome_counts,
        grouped_counts,
        time_buckets,
    }
}

fn maybe_limit_count_map(
    counts: BTreeMap<String, usize>,
    limit: Option<usize>,
) -> BTreeMap<String, usize> {
    let Some(limit) = limit else {
        return counts;
    };

    let mut entries: Vec<_> = counts.into_iter().collect();
    entries.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    entries.truncate(limit);
    entries.into_iter().collect()
}

fn diff_count_maps(
    current: &BTreeMap<String, usize>,
    baseline: &BTreeMap<String, usize>,
) -> BTreeMap<String, isize> {
    let mut deltas = BTreeMap::new();
    let mut keys = BTreeMap::<String, ()>::new();

    for key in current.keys() {
        keys.insert(key.clone(), ());
    }
    for key in baseline.keys() {
        keys.insert(key.clone(), ());
    }

    for key in keys.into_keys() {
        let current_value = current.get(&key).copied().unwrap_or(0) as isize;
        let baseline_value = baseline.get(&key).copied().unwrap_or(0) as isize;
        deltas.insert(key, current_value - baseline_value);
    }

    deltas
}

fn resumed_append_state_key(count: usize) -> &'static str {
    match count {
        0 => "none",
        1 => "single",
        _ => "multiple",
    }
}

fn current_timestamp_ns() -> Result<u128> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("system clock before unix epoch")?
        .as_nanos())
}

async fn file_modified_at_ns(path: &Path) -> Result<u128> {
    let metadata = fs::symlink_metadata(path).await?;
    Ok(metadata
        .modified()
        .context("missing modified timestamp")?
        .duration_since(UNIX_EPOCH)
        .context("modified timestamp before unix epoch")?
        .as_nanos())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    use xagents_core::{
        AgentId, AgentRole, ControlRequestKind, ControlRequestResolutionSummary,
        ControlRequestState, ExecutionState, PendingToolApprovalId, PlanControlMetadata,
        PlanDecision, PlannerObservation, QueueUpdateAction, ResumeProvenance, ResumedAppendState,
        TaskId, TaskQueue, TaskStep, TaskStepId, TaskStepKind, TaskStepStatus, ToolCall,
        ToolCallId, ToolError, ToolErrorKind, ToolFailureObservation, ToolResult,
    };

    fn test_planning_artifact(decision: &PlanDecision) -> xagents_core::PlanningArtifact {
        let steps = decision
            .instruction
            .clone()
            .map(|instruction| {
                vec![TaskStep {
                    id: TaskStepId::new(),
                    kind: match decision.path {
                        PlannedExecutionPath::Tool => TaskStepKind::Tool,
                        PlannedExecutionPath::Model => TaskStepKind::Model,
                        PlannedExecutionPath::Knowledge => TaskStepKind::Knowledge,
                        PlannedExecutionPath::Action => TaskStepKind::Action,
                    },
                    instruction,
                    status: TaskStepStatus::Planned,
                    delegatable: false,
                }]
            })
            .unwrap_or_default();
        xagents_core::PlanningArtifact {
            goal: decision
                .instruction
                .clone()
                .unwrap_or_else(|| "test goal".to_string()),
            queue: TaskQueue { steps },
            queue_update_action: Some(xagents_core::QueueUpdateAction::Replace),
            decision: decision.clone(),
            done_condition: "queue exhausted".to_string(),
            replan_reason: "test".to_string(),
        }
    }

    #[test]
    fn planner_observation_description_includes_typed_tool_failure_fields() {
        let description = describe_planner_observation(&PlannerObservation::ToolFailure(
            ToolFailureObservation {
                originating_request: "shell:false".to_string(),
                failure_kind: "tool".to_string(),
                recovery_class: Some(xagents_core::RecoveryClass::ToolExecution),
                tool_name: Some("shell".to_string()),
                error_kind: Some(ToolErrorKind::ExecutionFailed),
                error_message: "tool execution failed: shell command failed".to_string(),
            },
        ));

        assert!(description.contains("tool_failure kind=tool"));
        assert!(description.contains("recovery_class=ToolExecution"));
        assert!(description.contains("tool=shell"));
        assert!(description.contains("error_kind=ExecutionFailed"));
        assert!(description.contains("request=shell:false"));
    }

    #[test]
    fn trace_event_description_includes_typed_tool_lifecycle_fields() {
        let trace_id = PlanningTraceId::new();
        let completed_call_id = ToolCallId::new();
        let failed_call_id = ToolCallId::new();
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: vec![
                ExecutionEvent::ToolCallCompleted {
                    trace_id: Some(trace_id.clone()),
                    task_step_id: None,
                    call_id: completed_call_id,
                    result: ToolResult {
                        success: true,
                        output: serde_json::json!({ "stdout": "hello" }),
                        error: None,
                    },
                },
                ExecutionEvent::ToolCallFailed {
                    trace_id: Some(trace_id.clone()),
                    task_step_id: None,
                    call_id: failed_call_id,
                    error: ToolError {
                        kind: ToolErrorKind::ExecutionFailed,
                        message: "boom".to_string(),
                    },
                },
            ],
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: Vec::new(),
        };

        let trace = record
            .planning_trace(&trace_id)
            .expect("trace should exist");
        let nodes = trace.nodes();
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0].kind, PlanningTraceNodeKind::Execute);
        assert_eq!(nodes[0].event_name, "ToolCallCompleted");
        assert!(nodes[0].summary.contains("success=true"));
        assert!(nodes[0].summary.contains("stdout"));
        assert_eq!(nodes[1].kind, PlanningTraceNodeKind::Execute);
        assert_eq!(nodes[1].event_name, "ToolCallFailed");
        assert!(nodes[1].summary.contains("error_kind=ExecutionFailed"));
        assert!(nodes[1].summary.contains("boom"));
    }

    fn test_control_plane_budget() -> ControlPlaneBudgetSnapshot {
        ControlPlaneBudgetSnapshot {
            remaining_planner_rounds: 5,
            remaining_critic_reviews: 1,
            planner_timeout_secs: 5,
            critic_timeout_secs: 3,
        }
    }

    #[test]
    fn trace_preview_text_truncates_utf8_safely() {
        let preview = preview_text(&format!("{}\nnext line", "界".repeat(121)));

        assert_eq!(preview, format!("{}...", "界".repeat(120)));
    }

    #[test]
    fn storage_stem_accepts_only_valid_session_ids() {
        assert_eq!(
            FileSessionStore::session_id_from_storage_stem("session-123"),
            Some(SessionId("session-123".to_string()))
        );
        assert_eq!(
            FileSessionStore::session_id_from_storage_stem("session.v1"),
            Some(SessionId("session.v1".to_string()))
        );
        assert!(FileSessionStore::session_id_from_storage_stem("../escape").is_none());
        assert!(FileSessionStore::session_id_from_storage_stem("nested/path").is_none());
        assert!(FileSessionStore::session_id_from_storage_stem("session?bad").is_none());
        assert!(FileSessionStore::session_id_from_storage_stem(".").is_none());
        assert!(FileSessionStore::session_id_from_storage_stem("..").is_none());
        assert!(FileSessionStore::session_id_from_storage_stem("").is_none());
    }

    #[test]
    fn numbered_state_files_require_20_digit_json_names() {
        assert!(FileSessionStore::is_numbered_state_file(Path::new(
            "00000000000000000042.json"
        )));
        assert!(FileSessionStore::is_numbered_state_file(Path::new(
            "/tmp/snapshots/99999999999999999999.json"
        )));

        assert!(!FileSessionStore::is_numbered_state_file(Path::new(
            "42.json"
        )));
        assert!(!FileSessionStore::is_numbered_state_file(Path::new(
            "00000000000000000042.tmp"
        )));
        assert!(!FileSessionStore::is_numbered_state_file(Path::new(
            "0000000000000000004x.json"
        )));
        assert!(!FileSessionStore::is_numbered_state_file(Path::new(
            "000000000000000000042.json"
        )));
        assert!(!FileSessionStore::is_numbered_state_file(Path::new(
            ".json"
        )));
    }

    #[tokio::test]
    async fn append_and_resume_round_trip() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let event = ExecutionEvent::SessionStarted {
            session_id: session_id.clone(),
            task_id: TaskId::new(),
            input: "shell:printf test".to_string(),
        };
        store.append(&session_id, &event).await.expect("append");
        store
            .snapshot(&SessionSnapshot {
                session_id: session_id.clone(),
                task_id: TaskId::new(),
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
        store
            .write_compaction(&SessionCompaction {
                session_id: session_id.clone(),
                seq: 1,
                source_event_count: 1,
                active_events_from_seq: 1,
                turns_compacted: 1,
                summary: "summary".to_string(),
                memory_packet: None,
            })
            .await
            .expect("compaction");

        let resumed = store.resume(&session_id).await.expect("resume");
        let context = resumed.resumed_context();
        assert_eq!(resumed.events.len(), 1);
        assert_eq!(resumed.active_events.len(), 1);
        assert_eq!(
            resumed.latest_snapshot.expect("snapshot").turns_completed,
            1
        );
        assert_eq!(
            resumed.latest_compaction.expect("compaction").summary,
            "summary"
        );
        assert_eq!(context.active_window_start_seq, 1);
        assert_eq!(context.active_events.len(), 1);
        assert_eq!(context.turns_completed, 1);
        assert_eq!(context.summary.as_deref(), Some("summary"));
        assert!(resumed.planning_trace_summaries.is_empty());
        assert!(
            context
                .planner_prompt_for("next step")
                .contains("new request: next step")
        );
    }

    fn pending_approval_call() -> ToolCall {
        ToolCall {
            id: ToolCallId::new(),
            tool_name: "shell".to_string(),
            arguments: serde_json::json!({ "command": "printf pending" }),
            requested_by: AgentId::new(),
        }
    }

    #[tokio::test]
    async fn resume_context_recovers_pending_tool_approval_from_event_log() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let trace_id = PlanningTraceId::new();
        let task_step_id = TaskStepId::new();
        let call = pending_approval_call();

        store
            .append(
                &session_id,
                &ExecutionEvent::ToolCallRequested {
                    trace_id: Some(trace_id.clone()),
                    task_step_id: Some(task_step_id.clone()),
                    call: call.clone(),
                },
            )
            .await
            .expect("append request");

        let context = store
            .resume(&session_id)
            .await
            .expect("resume")
            .resumed_context();
        let pending = context
            .pending_tool_approval
            .expect("pending tool approval");

        assert_eq!(pending.request_id, None);
        assert_eq!(pending.trace_id, Some(trace_id));
        assert_eq!(pending.task_step_id, Some(task_step_id));
        assert_eq!(pending.call, call);
    }

    #[tokio::test]
    async fn resume_context_drops_resolved_tool_approval() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let call = pending_approval_call();

        store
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
        store
            .append(
                &session_id,
                &ExecutionEvent::ToolCallDenied {
                    trace_id: None,
                    task_step_id: None,
                    call_id: call.id.clone(),
                    reason: "user denied".to_string(),
                },
            )
            .await
            .expect("append denial");

        let context = store
            .resume(&session_id)
            .await
            .expect("resume")
            .resumed_context();

        assert_eq!(context.pending_tool_approval, None);
    }

    #[tokio::test]
    async fn resume_context_drops_approved_tool_approval() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let call = pending_approval_call();

        store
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
        store
            .append(
                &session_id,
                &ExecutionEvent::ToolCallApproved {
                    trace_id: None,
                    task_step_id: None,
                    call_id: call.id,
                },
            )
            .await
            .expect("append approval");

        let context = store
            .resume(&session_id)
            .await
            .expect("resume")
            .resumed_context();

        assert_eq!(context.pending_tool_approval, None);
    }

    #[tokio::test]
    async fn resume_context_recovers_snapshot_pending_tool_approval_without_request_event() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let call = pending_approval_call();
        let pending = PendingToolApproval {
            request_id: Some(PendingToolApprovalId::new()),
            trace_id: Some(PlanningTraceId::new()),
            task_step_id: Some(TaskStepId::new()),
            turn_index: Some(7),
            worker_prompt: Some("shell:printf pending".to_string()),
            worker_source_request: Some("run pending command".to_string()),
            call: call.clone(),
        };

        store
            .append(
                &session_id,
                &ExecutionEvent::SessionStarted {
                    session_id: session_id.clone(),
                    task_id: task_id.clone(),
                    input: "run pending command".to_string(),
                },
            )
            .await
            .expect("append start");
        store
            .snapshot(&SessionSnapshot {
                session_id: session_id.clone(),
                task_id,
                seq: 1,
                turns_completed: 6,
                last_compaction_seq: Some(1),
                state: ExecutionState::WaitingForApproval,
                final_output: Some("waiting for approval".to_string()),
                pending_approval: Some(pending.clone()),
                events_written: 1,
            })
            .await
            .expect("snapshot");
        store
            .write_compaction(&SessionCompaction {
                session_id: session_id.clone(),
                seq: 1,
                source_event_count: 1,
                active_events_from_seq: 2,
                turns_compacted: 6,
                summary: "compacted before pending request event".to_string(),
                memory_packet: None,
            })
            .await
            .expect("compaction");

        let context = store
            .resume(&session_id)
            .await
            .expect("resume")
            .resumed_context();

        assert!(context.active_events.is_empty());
        assert_eq!(context.pending_tool_approval, Some(pending));
    }

    #[tokio::test]
    async fn resume_context_recovers_snapshot_pending_tool_approval_without_request_id() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let call = pending_approval_call();
        let pending = PendingToolApproval {
            request_id: None,
            trace_id: Some(PlanningTraceId::new()),
            task_step_id: Some(TaskStepId::new()),
            turn_index: Some(2),
            worker_prompt: Some("shell:printf legacy pending".to_string()),
            worker_source_request: Some("run legacy pending command".to_string()),
            call: call.clone(),
        };

        store
            .append(
                &session_id,
                &ExecutionEvent::SessionStarted {
                    session_id: session_id.clone(),
                    task_id: task_id.clone(),
                    input: "run legacy pending command".to_string(),
                },
            )
            .await
            .expect("append start");
        store
            .snapshot(&SessionSnapshot {
                session_id: session_id.clone(),
                task_id,
                seq: 1,
                turns_completed: 1,
                last_compaction_seq: None,
                state: ExecutionState::WaitingForApproval,
                final_output: Some("waiting for approval".to_string()),
                pending_approval: Some(pending.clone()),
                events_written: 1,
            })
            .await
            .expect("snapshot");

        let snapshot_path = store
            .snapshots_dir(&session_id)
            .expect("snapshot dir")
            .join(format!("{:020}.json", 1));
        let snapshot_json = fs::read_to_string(&snapshot_path)
            .await
            .expect("read snapshot json");
        let legacy_snapshot_json = snapshot_json.replace("\"request_id\":null,", "");
        fs::write(&snapshot_path, legacy_snapshot_json)
            .await
            .expect("rewrite legacy snapshot json");

        let context = store
            .resume(&session_id)
            .await
            .expect("resume")
            .resumed_context();
        let recovered = context
            .pending_tool_approval
            .expect("pending approval from legacy snapshot");

        assert_eq!(recovered.request_id, None);
        assert_eq!(recovered.trace_id, pending.trace_id);
        assert_eq!(recovered.task_step_id, pending.task_step_id);
        assert_eq!(recovered.call, call);
    }

    #[tokio::test]
    async fn inspect_control_request_falls_back_for_legacy_pending_snapshot_without_request_id() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId("session-legacy".to_string());
        let task_id = TaskId("task-legacy".to_string());
        let call = ToolCall {
            id: ToolCallId("call-legacy".to_string()),
            tool_name: "shell".to_string(),
            arguments: serde_json::json!({ "command": "printf legacy" }),
            requested_by: AgentId::new(),
        };
        let pending = PendingToolApproval {
            request_id: None,
            trace_id: None,
            task_step_id: None,
            turn_index: Some(1),
            worker_prompt: Some("shell:printf legacy".to_string()),
            worker_source_request: Some("run legacy".to_string()),
            call: call.clone(),
        };

        store
            .append(
                &session_id,
                &ExecutionEvent::SessionStarted {
                    session_id: session_id.clone(),
                    task_id: task_id.clone(),
                    input: "run legacy".to_string(),
                },
            )
            .await
            .expect("append start");
        store
            .snapshot(&SessionSnapshot {
                session_id: session_id.clone(),
                task_id: task_id.clone(),
                seq: 1,
                turns_completed: 0,
                last_compaction_seq: None,
                state: ExecutionState::WaitingForApproval,
                final_output: Some("waiting for approval".to_string()),
                pending_approval: Some(pending),
                events_written: 1,
            })
            .await
            .expect("snapshot");

        let record = store.resume(&session_id).await.expect("resume");
        let control_request = record.inspect_control_request().expect("control request");

        assert_eq!(
            control_request.request_id.0,
            "legacy-pending-approval:session-legacy:call-legacy"
        );
        assert_eq!(control_request.kind, ControlRequestKind::ToolApproval);
        assert_eq!(control_request.state, ControlRequestState::Open);
        assert_eq!(control_request.target.task_id, Some(task_id));
        assert_eq!(control_request.target.tool_call_id, Some(call.id));
        assert_eq!(control_request.summary, None);
    }

    #[tokio::test]
    async fn inspect_control_request_projects_cancelled_snapshot_into_resolved_summary() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId("session-cancelled".to_string());
        let task_id = TaskId("task-cancelled".to_string());

        store
            .append(
                &session_id,
                &ExecutionEvent::SessionStarted {
                    session_id: session_id.clone(),
                    task_id: task_id.clone(),
                    input: "run cancel".to_string(),
                },
            )
            .await
            .expect("append start");
        store
            .append(
                &session_id,
                &ExecutionEvent::SessionCancelled {
                    reason: "user interrupt".to_string(),
                },
            )
            .await
            .expect("append cancelled");
        store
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
            .expect("snapshot");

        let record = store.resume(&session_id).await.expect("resume");
        let control_request = record.inspect_control_request().expect("control request");

        assert_eq!(
            control_request.request_id.0,
            "legacy-session-cancel:session-cancelled:2"
        );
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
    async fn inspect_control_request_projects_snapshot_backed_approved_pending_resolution() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let pending = PendingToolApproval {
            request_id: Some(PendingToolApprovalId::new()),
            trace_id: Some(PlanningTraceId::new()),
            task_step_id: Some(TaskStepId::new()),
            turn_index: Some(2),
            worker_prompt: Some("shell:printf approved".to_string()),
            worker_source_request: Some("run approved command".to_string()),
            call: pending_approval_call(),
        };

        store
            .append(
                &session_id,
                &ExecutionEvent::SessionStarted {
                    session_id: session_id.clone(),
                    task_id: task_id.clone(),
                    input: "run approved command".to_string(),
                },
            )
            .await
            .expect("append start");
        store
            .snapshot(&SessionSnapshot {
                session_id: session_id.clone(),
                task_id: task_id.clone(),
                seq: 1,
                turns_completed: 1,
                last_compaction_seq: None,
                state: ExecutionState::WaitingForApproval,
                final_output: Some("waiting for approval".to_string()),
                pending_approval: Some(pending.clone()),
                events_written: 1,
            })
            .await
            .expect("snapshot");
        store
            .append(
                &session_id,
                &ExecutionEvent::ToolCallApproved {
                    trace_id: pending.trace_id.clone(),
                    task_step_id: pending.task_step_id.clone(),
                    call_id: pending.call.id.clone(),
                },
            )
            .await
            .expect("append approval");

        let record = store.resume(&session_id).await.expect("resume");
        let control_request = record.inspect_control_request().expect("control request");

        assert_eq!(control_request.kind, ControlRequestKind::ToolApproval);
        assert_eq!(control_request.state, ControlRequestState::Resolved);
        assert_eq!(
            control_request.request_id,
            pending.request_id.clone().unwrap().into()
        );
        assert_eq!(control_request.target.session_id, session_id);
        assert_eq!(control_request.target.task_id, Some(task_id));
        assert_eq!(control_request.target.tool_call_id, Some(pending.call.id));
        assert_eq!(
            control_request.summary,
            Some(ControlRequestResolutionSummary::Approved)
        );
    }

    #[tokio::test]
    async fn inspect_control_request_projects_denied_pending_resolution() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let call = pending_approval_call();

        store
            .append(
                &session_id,
                &ExecutionEvent::SessionStarted {
                    session_id: session_id.clone(),
                    task_id: task_id.clone(),
                    input: "run denied command".to_string(),
                },
            )
            .await
            .expect("append start");
        store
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
        store
            .append(
                &session_id,
                &ExecutionEvent::ToolCallDenied {
                    trace_id: None,
                    task_step_id: None,
                    call_id: call.id.clone(),
                    reason: "user denied".to_string(),
                },
            )
            .await
            .expect("append denial");
        store
            .snapshot(&SessionSnapshot {
                session_id: session_id.clone(),
                task_id: task_id.clone(),
                seq: 3,
                turns_completed: 1,
                last_compaction_seq: None,
                state: ExecutionState::Completed,
                final_output: Some("denied".to_string()),
                pending_approval: None,
                events_written: 3,
            })
            .await
            .expect("snapshot");

        let record = store.resume(&session_id).await.expect("resume");
        let control_request = record.inspect_control_request().expect("control request");

        assert_eq!(control_request.kind, ControlRequestKind::ToolApproval);
        assert_eq!(control_request.state, ControlRequestState::Resolved);
        assert_eq!(control_request.target.session_id, session_id);
        assert_eq!(control_request.target.task_id, Some(task_id));
        assert_eq!(control_request.target.tool_call_id, Some(call.id));
        assert_eq!(
            control_request.summary,
            Some(ControlRequestResolutionSummary::Denied {
                reason: "user denied".to_string(),
            })
        );
    }

    #[tokio::test]
    async fn inspect_control_request_naturally_projects_cancelled_pending_overlap() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let pending = PendingToolApproval {
            request_id: Some(PendingToolApprovalId::new()),
            trace_id: Some(PlanningTraceId::new()),
            task_step_id: Some(TaskStepId::new()),
            turn_index: Some(3),
            worker_prompt: Some("shell:printf cancelled".to_string()),
            worker_source_request: Some("run cancelled command".to_string()),
            call: pending_approval_call(),
        };

        store
            .append(
                &session_id,
                &ExecutionEvent::SessionStarted {
                    session_id: session_id.clone(),
                    task_id: task_id.clone(),
                    input: "run cancelled command".to_string(),
                },
            )
            .await
            .expect("append start");
        store
            .append(
                &session_id,
                &ExecutionEvent::ToolCallRequested {
                    trace_id: pending.trace_id.clone(),
                    task_step_id: pending.task_step_id.clone(),
                    call: pending.call.clone(),
                },
            )
            .await
            .expect("append request");
        store
            .snapshot(&SessionSnapshot {
                session_id: session_id.clone(),
                task_id: task_id.clone(),
                seq: 2,
                turns_completed: 2,
                last_compaction_seq: None,
                state: ExecutionState::WaitingForApproval,
                final_output: Some("waiting for approval".to_string()),
                pending_approval: Some(pending.clone()),
                events_written: 2,
            })
            .await
            .expect("snapshot");
        store
            .append(
                &session_id,
                &ExecutionEvent::SessionCancelled {
                    reason: "user interrupt".to_string(),
                },
            )
            .await
            .expect("append cancelled");
        store
            .snapshot(&SessionSnapshot {
                session_id: session_id.clone(),
                task_id: task_id.clone(),
                seq: 3,
                turns_completed: 2,
                last_compaction_seq: None,
                state: ExecutionState::Cancelled,
                final_output: Some("session cancelled: user interrupt".to_string()),
                pending_approval: None,
                events_written: 3,
            })
            .await
            .expect("cancelled snapshot");

        let record = store.resume(&session_id).await.expect("resume");
        let control_request = record.inspect_control_request().expect("control request");

        assert_eq!(control_request.kind, ControlRequestKind::ToolApproval);
        assert_eq!(control_request.state, ControlRequestState::Resolved);
        assert_eq!(
            control_request.request_id,
            ControlRequestId::fallback_pending_tool_approval(&session_id, &pending.call.id)
        );
        assert_eq!(control_request.target.session_id, session_id);
        assert_eq!(control_request.target.task_id, Some(task_id));
        assert_eq!(control_request.target.tool_call_id, Some(pending.call.id));
        assert_eq!(
            control_request.summary,
            Some(ControlRequestResolutionSummary::Cancelled {
                reason: Some("user interrupt".to_string()),
            })
        );
    }

    #[tokio::test]
    async fn resume_context_does_not_restore_snapshot_pending_after_later_approval() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let call = pending_approval_call();
        let pending = PendingToolApproval {
            request_id: Some(PendingToolApprovalId::new()),
            trace_id: None,
            task_step_id: None,
            turn_index: Some(1),
            worker_prompt: Some("shell:printf pending".to_string()),
            worker_source_request: Some("run pending command".to_string()),
            call: call.clone(),
        };

        store
            .append(
                &session_id,
                &ExecutionEvent::SessionStarted {
                    session_id: session_id.clone(),
                    task_id: task_id.clone(),
                    input: "run pending command".to_string(),
                },
            )
            .await
            .expect("append start");
        store
            .snapshot(&SessionSnapshot {
                session_id: session_id.clone(),
                task_id,
                seq: 1,
                turns_completed: 0,
                last_compaction_seq: None,
                state: ExecutionState::WaitingForApproval,
                final_output: Some("waiting for approval".to_string()),
                pending_approval: Some(pending),
                events_written: 1,
            })
            .await
            .expect("snapshot");
        store
            .append(
                &session_id,
                &ExecutionEvent::ToolCallApproved {
                    trace_id: None,
                    task_step_id: None,
                    call_id: call.id,
                },
            )
            .await
            .expect("append approval");

        let context = store
            .resume(&session_id)
            .await
            .expect("resume")
            .resumed_context();

        assert_eq!(context.pending_tool_approval, None);
    }

    #[tokio::test]
    async fn pending_tool_approval_survives_compaction_active_window() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let call = pending_approval_call();

        store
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
        store
            .write_compaction(&SessionCompaction {
                session_id: session_id.clone(),
                seq: 1,
                source_event_count: 1,
                active_events_from_seq: 2,
                turns_compacted: 1,
                summary: "summary after request".to_string(),
                memory_packet: None,
            })
            .await
            .expect("compaction");

        let context = store
            .resume(&session_id)
            .await
            .expect("resume")
            .resumed_context();

        assert!(context.active_events.is_empty());
        assert_eq!(
            context.pending_tool_approval.map(|pending| pending.call),
            Some(call)
        );
    }

    #[tokio::test]
    async fn resume_accepts_legacy_compaction_without_memory_packet() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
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

        let compaction_dir = store.compactions_dir(&session_id).expect("compaction dir");
        FileSessionStore::ensure_directory(&compaction_dir)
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
                "summary": "legacy summary"
            }))
            .expect("legacy compaction json"),
        )
        .await
        .expect("write legacy compaction");

        let resumed = store.resume(&session_id).await.expect("resume");
        let compaction = resumed.latest_compaction.as_ref().expect("compaction");
        assert_eq!(compaction.summary, "legacy summary");
        assert_eq!(compaction.memory_packet, None);
        assert_eq!(
            resumed.resumed_context().summary.as_deref(),
            Some("legacy summary")
        );
    }

    #[tokio::test]
    async fn resume_accepts_legacy_compaction_with_nested_legacy_memory_packet() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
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

        let compaction_dir = store.compactions_dir(&session_id).expect("compaction dir");
        FileSessionStore::ensure_directory(&compaction_dir)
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

        let resumed = store.resume(&session_id).await.expect("resume");
        let compaction = resumed.latest_compaction.as_ref().expect("compaction");
        let packet = compaction.memory_packet.as_ref().expect("memory packet");
        assert_eq!(compaction.summary, "legacy summary");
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

        let resumed_context = resumed.resumed_context();
        assert_eq!(resumed_context.summary.as_deref(), Some("legacy summary"));
        assert_eq!(
            resumed_context
                .memory_packet
                .as_ref()
                .and_then(|memory| memory.session_goal.as_deref()),
            Some("inspect workspace")
        );
        assert!(
            resumed_context
                .planner_prompt_for("next step")
                .contains("\"session_goal\":\"inspect workspace\"")
        );
    }

    #[tokio::test]
    async fn resume_accepts_legacy_delegation_result_without_critic_notes() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let task_step_id = TaskStepId("step-legacy".to_string());
        let events_path = store.events_path(&session_id).expect("events path");
        FileSessionStore::ensure_parent(&events_path)
            .await
            .expect("events parent");
        fs::write(
            &events_path,
            format!(
                "{}\n",
                serde_json::to_string(&serde_json::json!({
                    "DelegationCompleted": {
                        "trace_id": null,
                        "task_step_id": task_step_id,
                        "result": {
                            "status": "Completed",
                            "summary": "legacy delegated result",
                            "produced_output": "legacy delegated result",
                            "result_payload": {
                                "kind": "SummaryText",
                                "content": "legacy delegated result"
                            },
                            "merge_directive": null
                        }
                    }
                }))
                .expect("legacy delegation event json")
            ),
        )
        .await
        .expect("write legacy event");

        let resumed = store.resume(&session_id).await.expect("resume");
        assert_eq!(resumed.events.len(), 1);
        let ExecutionEvent::DelegationCompleted { result, .. } = &resumed.events[0] else {
            panic!("expected delegation completion event");
        };
        assert_eq!(result.summary, "legacy delegated result");
        assert!(result.critic_notes.is_empty());

        let (_, event_name, summary) = describe_trace_event(&resumed.events[0]);
        assert_eq!(event_name, "DelegationCompleted");
        assert!(summary.contains("summary=legacy delegated result"));
    }

    #[tokio::test]
    async fn resume_accepts_legacy_tool_failure_observation_without_typed_fields() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let events_path = store.events_path(&session_id).expect("events path");
        FileSessionStore::ensure_parent(&events_path)
            .await
            .expect("events parent");
        fs::write(
            &events_path,
            format!(
                "{}\n",
                serde_json::to_string(&serde_json::json!({
                    "CoordinatorObservationRecorded": {
                        "trace_id": null,
                        "task_step_id": null,
                        "turn_index": 1,
                        "preplanned": false,
                        "observation": {
                            "ToolFailure": {
                                "originating_request": "shell:false",
                                "failure_kind": "tool",
                                "error_message": "legacy shell failure"
                            }
                        },
                        "control_plane_budget": {
                            "remaining_planner_rounds": 5,
                            "remaining_critic_reviews": 1,
                            "planner_timeout_secs": 5,
                            "critic_timeout_secs": 3
                        }
                    }
                }))
                .expect("legacy tool failure event json")
            ),
        )
        .await
        .expect("write legacy event");

        let resumed = store.resume(&session_id).await.expect("resume");
        assert_eq!(resumed.events.len(), 1);
        let ExecutionEvent::CoordinatorObservationRecorded { observation, .. } = &resumed.events[0]
        else {
            panic!("expected coordinator observation event");
        };
        let PlannerObservation::ToolFailure(failure) = observation else {
            panic!("expected tool failure observation");
        };
        assert_eq!(failure.tool_name, None);
        assert_eq!(failure.error_kind, None);

        let description = describe_planner_observation(observation);
        assert!(description.contains("tool_failure kind=tool"));
        assert!(description.contains("tool=none"));
        assert!(description.contains("error_kind=none"));
        assert!(description.contains("request=shell:false"));
    }

    #[tokio::test]
    async fn resume_accepts_legacy_coordinator_planned_without_non_consuming_resumed() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let events_path = store.events_path(&session_id).expect("events path");
        FileSessionStore::ensure_parent(&events_path)
            .await
            .expect("events parent");
        fs::write(
            &events_path,
            format!(
                "{}\n",
                serde_json::to_string(&serde_json::json!({
                    "CoordinatorPlanned": {
                        "trace_id": null,
                        "task_step_id": null,
                        "turn_index": 3,
                        "preplanned": true,
                        "next_actor": "Worker",
                        "instruction": "resume work",
                        "reason": "legacy event"
                    }
                }))
                .expect("legacy coordinator planned json")
            ),
        )
        .await
        .expect("write legacy event");

        let resumed = store.resume(&session_id).await.expect("resume");
        assert_eq!(resumed.events.len(), 1);
        let ExecutionEvent::CoordinatorPlanned {
            non_consuming_resumed,
            ..
        } = &resumed.events[0]
        else {
            panic!("expected coordinator planned event");
        };
        assert!(!non_consuming_resumed);

        let (_, event_name, summary) = describe_trace_event(&resumed.events[0]);
        assert_eq!(event_name, "CoordinatorPlanned");
        assert!(summary.contains("non_consuming_resumed=false"));
        assert!(summary.contains("instruction=resume work"));
    }

    #[tokio::test]
    async fn resume_accepts_legacy_resumed_input_observation_without_typed_fields() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let trace_id = PlanningTraceId("trace-legacy".to_string());
        let events_path = store.events_path(&session_id).expect("events path");
        FileSessionStore::ensure_parent(&events_path)
            .await
            .expect("events parent");
        fs::write(
            &events_path,
            format!(
                "{}\n",
                serde_json::to_string(&serde_json::json!({
                    "CoordinatorObservationRecorded": {
                        "trace_id": trace_id,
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
                }))
                .expect("legacy resumed input event json")
            ),
        )
        .await
        .expect("write legacy event");

        let resumed = store.resume(&session_id).await.expect("resume");
        assert_eq!(resumed.events.len(), 1);
        let ExecutionEvent::CoordinatorObservationRecorded {
            observation,
            non_consuming_resumed,
            ..
        } = &resumed.events[0]
        else {
            panic!("expected coordinator observation event");
        };
        assert!(!non_consuming_resumed);
        let PlannerObservation::ResumedInput {
            status_answer_count,
            resume_provenance_history,
            resume_confirmation_source_history,
            plan_control_kind_history,
            dominant_resume_confirmation_pattern,
            dominant_resume_stop_reason,
            resumed_append_state,
            ..
        } = observation
        else {
            panic!("expected resumed input observation");
        };
        assert_eq!(*status_answer_count, 0);
        assert!(resume_provenance_history.is_empty());
        assert!(resume_confirmation_source_history.is_empty());
        assert!(plan_control_kind_history.is_empty());
        assert_eq!(*dominant_resume_confirmation_pattern, None);
        assert_eq!(*dominant_resume_stop_reason, None);
        assert_eq!(
            *resumed_append_state,
            xagents_core::ResumedAppendState::None
        );

        let description = describe_planner_observation(observation);
        assert!(description.contains("status_answers=0"));
        assert!(description.contains("resume_history=0"));
        assert!(description.contains("confirmation_history=0"));
        assert!(description.contains("control_history=0"));
        assert!(description.contains("dominant_resume_stop_reason=none"));

        let trace = resumed.planning_trace(&trace_id).expect("trace");
        let summary = PlanningTraceSummary::from_trace(&trace);
        assert_eq!(summary.non_consuming_resumed_count, 0);
        assert_eq!(summary.status_answer_count, 0);
        assert_eq!(summary.dominant_resume_stop_reason, None);
    }

    #[tokio::test]
    async fn resume_accepts_legacy_planner_decision_without_control_metadata() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let trace_id = PlanningTraceId("trace-legacy-plan".to_string());
        let events_path = store.events_path(&session_id).expect("events path");
        FileSessionStore::ensure_parent(&events_path)
            .await
            .expect("events parent");
        fs::write(
            &events_path,
            format!(
                "{}\n",
                serde_json::to_string(&serde_json::json!({
                    "PlannerDecisionRecorded": {
                        "trace_id": trace_id,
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
                }))
                .expect("legacy planner decision event json")
            ),
        )
        .await
        .expect("write legacy event");

        let resumed = store.resume(&session_id).await.expect("resume");
        assert_eq!(resumed.events.len(), 1);
        let ExecutionEvent::PlannerDecisionRecorded {
            non_consuming_resumed,
            decision,
            planning_artifact,
            ..
        } = &resumed.events[0]
        else {
            panic!("expected planner decision event");
        };
        assert!(!non_consuming_resumed);
        assert_eq!(decision.control, None);
        assert_eq!(planning_artifact.queue_update_action, None);

        let (_, event_name, summary) = describe_trace_event(&resumed.events[0]);
        assert_eq!(event_name, "PlannerDecisionRecorded");
        assert!(summary.contains("control=none"));
        assert!(summary.contains("non_consuming_resumed=false"));

        let trace = resumed.planning_trace(&trace_id).expect("trace");
        let summary = PlanningTraceSummary::from_trace(&trace);
        assert_eq!(summary.path, Some(PlannedExecutionPath::Knowledge));
        assert_eq!(summary.plan_control_kind, None);
        assert_eq!(summary.non_consuming_resumed_count, 0);
        assert_eq!(summary.planner_rounds_consumed, 1);
    }

    #[tokio::test]
    async fn resume_accepts_legacy_task_queue_without_resume_metadata() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let trace_id = PlanningTraceId("trace-legacy-queue".to_string());
        let events_path = store.events_path(&session_id).expect("events path");
        FileSessionStore::ensure_parent(&events_path)
            .await
            .expect("events parent");
        fs::write(
            &events_path,
            format!(
                "{}\n",
                serde_json::to_string(&serde_json::json!({
                    "TaskQueueRecorded": {
                        "trace_id": trace_id,
                        "turn_index": 3,
                        "preplanned": false,
                        "queue_update_action": "Append",
                        "queue": {
                            "steps": [{
                                "id": "step-legacy-queue",
                                "kind": "Model",
                                "instruction": "finish resumed work",
                                "status": "Planned",
                                "delegatable": false
                            }]
                        },
                        "goal": "finish resumed work",
                        "done_condition": "queue exhausted",
                        "replan_reason": "legacy queue artifact"
                    }
                }))
                .expect("legacy task queue event json")
            ),
        )
        .await
        .expect("write legacy event");

        let resumed = store.resume(&session_id).await.expect("resume");
        assert_eq!(resumed.events.len(), 1);
        let ExecutionEvent::TaskQueueRecorded {
            queue_update_action,
            resume_provenance,
            resume_confirmation_source,
            plan_control_kind,
            resume_stop_reason,
            ..
        } = &resumed.events[0]
        else {
            panic!("expected task queue event");
        };
        assert_eq!(*queue_update_action, QueueUpdateAction::Append);
        assert_eq!(*resume_provenance, None);
        assert_eq!(*resume_confirmation_source, None);
        assert_eq!(*plan_control_kind, None);
        assert_eq!(*resume_stop_reason, None);

        let trace = resumed.planning_trace(&trace_id).expect("trace");
        let nodes = trace.nodes();
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].kind, PlanningTraceNodeKind::Plan);
        assert!(nodes[0].summary.contains("provenance=None"));
        assert!(nodes[0].summary.contains("confirmation_source=None"));
        assert!(nodes[0].summary.contains("plan_control_kind=None"));
        assert!(nodes[0].summary.contains("resume_stop_reason=None"));

        let summary = PlanningTraceSummary::from_trace(&trace);
        assert_eq!(summary.resume_provenance, None);
        assert_eq!(summary.resume_confirmation_source, None);
        assert_eq!(summary.plan_control_kind, None);
        assert_eq!(summary.resume_stop_reason, None);
        assert_eq!(summary.resumed_append_count, 0);
        assert_eq!(summary.event_count, 1);
    }

    #[tokio::test]
    async fn resume_accepts_legacy_stop_task_queue_without_stop_reason() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let trace_id = PlanningTraceId("trace-legacy-stop-queue".to_string());
        let events_path = store.events_path(&session_id).expect("events path");
        FileSessionStore::ensure_parent(&events_path)
            .await
            .expect("events parent");
        fs::write(
            &events_path,
            format!(
                "{}\n",
                serde_json::to_string(&serde_json::json!({
                    "TaskQueueRecorded": {
                        "trace_id": trace_id,
                        "turn_index": 4,
                        "preplanned": false,
                        "queue_update_action": "Stop",
                        "queue": { "steps": [] },
                        "goal": "finish resumed flow",
                        "done_condition": "stop immediately",
                        "replan_reason": "legacy stop queue artifact"
                    }
                }))
                .expect("legacy stop task queue event json")
            ),
        )
        .await
        .expect("write legacy event");

        let resumed = store.resume(&session_id).await.expect("resume");
        assert_eq!(resumed.events.len(), 1);
        let ExecutionEvent::TaskQueueRecorded {
            queue_update_action,
            resume_provenance,
            resume_confirmation_source,
            plan_control_kind,
            resume_stop_reason,
            ..
        } = &resumed.events[0]
        else {
            panic!("expected task queue event");
        };
        assert_eq!(*queue_update_action, QueueUpdateAction::Stop);
        assert_eq!(*resume_provenance, None);
        assert_eq!(*resume_confirmation_source, None);
        assert_eq!(*plan_control_kind, None);
        assert_eq!(*resume_stop_reason, None);

        let trace = resumed.planning_trace(&trace_id).expect("trace");
        let nodes = trace.nodes();
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].kind, PlanningTraceNodeKind::Plan);
        assert!(nodes[0].summary.contains("resume_stop_reason=None"));
        assert!(nodes[0].summary.contains("stop_outcome=none"));

        let summary = PlanningTraceSummary::from_trace(&trace);
        assert_eq!(summary.resume_provenance, None);
        assert_eq!(summary.resume_confirmation_source, None);
        assert_eq!(summary.plan_control_kind, None);
        assert_eq!(summary.resume_stop_reason, None);
        assert_eq!(summary.outcome, None);
        assert_eq!(summary.event_count, 1);
    }

    #[tokio::test]
    async fn resume_accepts_legacy_resume_task_queue_without_resume_provenance() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let trace_id = PlanningTraceId("trace-legacy-resume-queue".to_string());
        let events_path = store.events_path(&session_id).expect("events path");
        FileSessionStore::ensure_parent(&events_path)
            .await
            .expect("events parent");
        fs::write(
            &events_path,
            format!(
                "{}\n",
                serde_json::to_string(&serde_json::json!({
                    "TaskQueueRecorded": {
                        "trace_id": trace_id,
                        "turn_index": 5,
                        "preplanned": false,
                        "queue_update_action": "Resume",
                        "queue": {
                            "steps": [{
                                "id": "step-legacy-resume-queue",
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
                }))
                .expect("legacy resume task queue event json")
            ),
        )
        .await
        .expect("write legacy event");

        let resumed = store.resume(&session_id).await.expect("resume");
        assert_eq!(resumed.events.len(), 1);
        let ExecutionEvent::TaskQueueRecorded {
            queue_update_action,
            resume_provenance,
            resume_confirmation_source,
            plan_control_kind,
            resume_stop_reason,
            ..
        } = &resumed.events[0]
        else {
            panic!("expected task queue event");
        };
        assert_eq!(*queue_update_action, QueueUpdateAction::Resume);
        assert_eq!(*resume_provenance, None);
        assert_eq!(*resume_confirmation_source, None);
        assert_eq!(*plan_control_kind, None);
        assert_eq!(*resume_stop_reason, None);

        let trace = resumed.planning_trace(&trace_id).expect("trace");
        let nodes = trace.nodes();
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].kind, PlanningTraceNodeKind::ResumePlan);
        assert!(nodes[0].summary.contains("action=Resume"));
        assert!(nodes[0].summary.contains("provenance=None"));
        assert!(nodes[0].summary.contains("confirmation_source=None"));

        let summary = PlanningTraceSummary::from_trace(&trace);
        assert_eq!(summary.resume_count, 1);
        assert_eq!(summary.resume_provenance, None);
        assert_eq!(summary.resume_confirmation_source, None);
        assert_eq!(summary.plan_control_kind, None);
        assert_eq!(summary.resume_stop_reason, None);
        assert_eq!(summary.event_count, 1);
    }

    #[tokio::test]
    async fn file_session_store_rejects_path_traversal_session_ids() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let malicious_session_id = SessionId("../escape".to_string());
        let event = ExecutionEvent::SessionStarted {
            session_id: malicious_session_id.clone(),
            task_id: TaskId::new(),
            input: "test".to_string(),
        };

        assert!(store.append(&malicious_session_id, &event).await.is_err());
        assert!(store.resume(&malicious_session_id).await.is_err());
        assert!(
            store
                .snapshot(&SessionSnapshot {
                    session_id: malicious_session_id.clone(),
                    task_id: TaskId::new(),
                    seq: 1,
                    turns_completed: 0,
                    last_compaction_seq: None,
                    state: ExecutionState::Idle,
                    final_output: None,
                    pending_approval: None,
                    events_written: 0,
                })
                .await
                .is_err()
        );
        assert!(
            store
                .write_compaction(&SessionCompaction {
                    session_id: malicious_session_id,
                    seq: 1,
                    source_event_count: 0,
                    active_events_from_seq: 1,
                    turns_compacted: 0,
                    summary: String::new(),
                    memory_packet: None,
                })
                .await
                .is_err()
        );
        assert!(!dir.path().join("escape.jsonl").exists());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn file_session_store_rejects_symlink_state_files() {
        let dir = tempdir().expect("tempdir");
        let outside = tempdir().expect("outside tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId("safe-session".to_string());
        let outside_file = outside.path().join("outside.txt");
        fs::write(&outside_file, "outside")
            .await
            .expect("outside file");

        let events_path = store.events_path(&session_id).expect("events path");
        FileSessionStore::ensure_parent(&events_path)
            .await
            .expect("events parent");
        std::os::unix::fs::symlink(&outside_file, &events_path).expect("events symlink");
        let event = ExecutionEvent::SessionStarted {
            session_id: session_id.clone(),
            task_id: TaskId::new(),
            input: "test".to_string(),
        };
        assert!(store.append(&session_id, &event).await.is_err());
        assert!(
            store
                .resume(&session_id)
                .await
                .expect("resume")
                .events
                .is_empty()
        );

        let snapshot_dir = store.snapshots_dir(&session_id).expect("snapshot dir");
        FileSessionStore::ensure_directory(&snapshot_dir)
            .await
            .expect("snapshot dir");
        std::os::unix::fs::symlink(
            &outside_file,
            snapshot_dir.join("00000000000000000001.json"),
        )
        .expect("snapshot symlink");
        assert!(
            store
                .snapshot(&SessionSnapshot {
                    session_id: session_id.clone(),
                    task_id: TaskId::new(),
                    seq: 1,
                    turns_completed: 0,
                    last_compaction_seq: None,
                    state: ExecutionState::Idle,
                    final_output: None,
                    pending_approval: None,
                    events_written: 0,
                })
                .await
                .is_err()
        );

        let compaction_dir = store.compactions_dir(&session_id).expect("compaction dir");
        FileSessionStore::ensure_directory(&compaction_dir)
            .await
            .expect("compaction dir");
        std::os::unix::fs::symlink(
            &outside_file,
            compaction_dir.join("00000000000000000001.json"),
        )
        .expect("compaction symlink");
        assert!(
            store
                .write_compaction(&SessionCompaction {
                    session_id: session_id.clone(),
                    seq: 1,
                    source_event_count: 0,
                    active_events_from_seq: 1,
                    turns_compacted: 0,
                    summary: String::new(),
                    memory_packet: None,
                })
                .await
                .is_err()
        );

        let trace_summaries_path = store
            .trace_summaries_path(&session_id)
            .expect("trace summaries path");
        FileSessionStore::ensure_parent(&trace_summaries_path)
            .await
            .expect("trace summaries parent");
        std::os::unix::fs::symlink(&outside_file, &trace_summaries_path)
            .expect("trace summaries symlink");
        assert!(
            store
                .update_trace_summary_index(
                    &session_id,
                    &ExecutionEvent::MessageMerged {
                        trace_id: Some(PlanningTraceId::new()),
                        task_step_id: None,
                        content: "merged".to_string(),
                    },
                )
                .await
                .is_err()
        );
        assert_eq!(
            fs::read_to_string(outside_file)
                .await
                .expect("outside file"),
            "outside"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn file_session_store_rejects_symlink_state_root() {
        let dir = tempdir().expect("tempdir");
        let outside = tempdir().expect("outside tempdir");
        let state_link = dir.path().join("state-link");
        std::os::unix::fs::symlink(outside.path(), &state_link).expect("state root symlink");
        let store = FileSessionStore::new(&state_link);
        let session_id = SessionId("safe-session".to_string());
        let event = ExecutionEvent::SessionStarted {
            session_id: session_id.clone(),
            task_id: TaskId::new(),
            input: "test".to_string(),
        };

        assert!(store.append(&session_id, &event).await.is_err());
        assert!(store.resume(&session_id).await.is_err());
        assert!(store.list_session_ids().await.is_err());
    }

    #[tokio::test]
    async fn file_session_store_rejects_file_state_root() {
        let dir = tempdir().expect("tempdir");
        let state_file = dir.path().join("state-file");
        fs::write(&state_file, "not a directory")
            .await
            .expect("state file");
        let store = FileSessionStore::new(&state_file);
        let session_id = SessionId("safe-session".to_string());
        let event = ExecutionEvent::SessionStarted {
            session_id: session_id.clone(),
            task_id: TaskId::new(),
            input: "test".to_string(),
        };

        assert!(store.append(&session_id, &event).await.is_err());
        assert!(store.resume(&session_id).await.is_err());
        assert!(store.list_session_ids().await.is_err());
    }

    #[tokio::test]
    async fn file_session_store_treats_missing_state_root_as_empty_on_read() {
        let dir = tempdir().expect("tempdir");
        let state_dir = dir.path().join("missing-state");
        let store = FileSessionStore::new(&state_dir);
        let session_id = SessionId("empty-session".to_string());

        let resumed = store.resume(&session_id).await.expect("resume");

        assert!(!state_dir.exists());
        assert!(resumed.events.is_empty());
        assert!(resumed.active_events.is_empty());
        assert!(resumed.latest_snapshot.is_none());
        assert!(resumed.latest_compaction.is_none());
        assert!(
            store
                .list_session_ids()
                .await
                .expect("session ids")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn file_session_store_creates_missing_state_root_on_write() {
        let dir = tempdir().expect("tempdir");
        let state_dir = dir.path().join("missing-state");
        let store = FileSessionStore::new(&state_dir);
        let session_id = SessionId("new-session".to_string());
        let event = ExecutionEvent::SessionStarted {
            session_id: session_id.clone(),
            task_id: TaskId::new(),
            input: "test".to_string(),
        };

        store.append(&session_id, &event).await.expect("append");

        assert!(
            FileSessionStore::is_directory(&state_dir)
                .await
                .expect("state dir metadata")
        );
        assert_eq!(
            store.list_session_ids().await.expect("session ids"),
            vec![session_id]
        );
    }

    #[tokio::test]
    async fn file_session_store_rewrites_snapshot_without_temp_sidecar() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId("rewrite-session".to_string());
        let task_id = TaskId::new();
        let mut snapshot = SessionSnapshot {
            session_id: session_id.clone(),
            task_id,
            seq: 1,
            turns_completed: 1,
            last_compaction_seq: None,
            state: ExecutionState::Running,
            final_output: None,
            pending_approval: None,
            events_written: 1,
        };

        store.snapshot(&snapshot).await.expect("initial snapshot");
        snapshot.turns_completed = 2;
        snapshot.state = ExecutionState::Completed;
        snapshot.final_output = Some("done".to_string());
        store.snapshot(&snapshot).await.expect("rewrite snapshot");

        let resumed = store.resume(&session_id).await.expect("resume");
        assert_eq!(
            resumed
                .latest_snapshot
                .expect("latest snapshot")
                .turns_completed,
            2
        );

        let snapshot_dir = store.snapshots_dir(&session_id).expect("snapshot dir");
        let mut entries = fs::read_dir(snapshot_dir).await.expect("snapshot dir");
        let mut file_names = Vec::new();
        while let Some(entry) = entries.next_entry().await.expect("snapshot entry") {
            file_names.push(entry.file_name().to_string_lossy().to_string());
        }
        file_names.sort();
        assert_eq!(file_names, vec!["00000000000000000001.json"]);
    }

    #[tokio::test]
    async fn file_session_store_appends_existing_event_log() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId("append-session".to_string());
        let first = ExecutionEvent::SessionStarted {
            session_id: session_id.clone(),
            task_id: TaskId::new(),
            input: "first".to_string(),
        };
        let second = ExecutionEvent::MessageMerged {
            trace_id: None,
            task_step_id: None,
            content: "second".to_string(),
        };

        store
            .append(&session_id, &first)
            .await
            .expect("first append");
        store
            .append(&session_id, &second)
            .await
            .expect("second append");

        let resumed = store.resume(&session_id).await.expect("resume");
        assert_eq!(resumed.events, vec![first, second]);
    }

    #[tokio::test]
    async fn file_session_store_ignores_invalid_session_ids_from_indexes() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let valid_session_id = SessionId("valid-session".to_string());

        let events_dir = dir.path().join("events");
        let summaries_dir = dir.path().join("trace-summaries");
        fs::create_dir_all(&events_dir).await.expect("events dir");
        fs::create_dir_all(&summaries_dir)
            .await
            .expect("summaries dir");
        fs::write(events_dir.join("valid-session.jsonl"), "")
            .await
            .expect("valid events");
        fs::write(events_dir.join("bad$name.jsonl"), "")
            .await
            .expect("invalid events");
        fs::create_dir(events_dir.join("directory-session.jsonl"))
            .await
            .expect("events sidecar dir");
        fs::write(summaries_dir.join("also$bad.json"), "[]")
            .await
            .expect("invalid summaries");
        fs::create_dir(summaries_dir.join("another-directory-session.json"))
            .await
            .expect("summaries sidecar dir");

        assert_eq!(
            store.list_session_ids().await.expect("session ids"),
            vec![valid_session_id]
        );
    }

    #[tokio::test]
    async fn file_session_store_treats_index_file_placeholders_as_empty() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        fs::write(dir.path().join("events"), "not a directory")
            .await
            .expect("events placeholder");
        fs::write(dir.path().join("trace-summaries"), "not a directory")
            .await
            .expect("trace summaries placeholder");

        assert!(
            store
                .list_session_ids()
                .await
                .expect("session ids")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn resume_treats_event_file_placeholder_as_empty() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let events_path = store.events_path(&session_id).expect("events path");

        FileSessionStore::ensure_parent(&events_path)
            .await
            .expect("events parent");
        fs::create_dir(&events_path)
            .await
            .expect("events sidecar dir");

        let resumed = store.resume(&session_id).await.expect("resume");
        assert!(resumed.events.is_empty());
        assert!(resumed.active_events.is_empty());
        assert!(resumed.latest_snapshot.is_none());
        assert!(resumed.latest_compaction.is_none());
    }

    #[tokio::test]
    async fn resume_ignores_non_state_snapshot_and_compaction_files() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let task_id = TaskId::new();
        let snapshot = SessionSnapshot {
            session_id: session_id.clone(),
            task_id: task_id.clone(),
            seq: 1,
            turns_completed: 2,
            last_compaction_seq: Some(1),
            state: ExecutionState::Completed,
            final_output: Some("done".to_string()),
            pending_approval: None,
            events_written: 3,
        };
        let compaction = SessionCompaction {
            session_id: session_id.clone(),
            seq: 1,
            source_event_count: 3,
            active_events_from_seq: 2,
            turns_compacted: 1,
            summary: "summary".to_string(),
            memory_packet: None,
        };

        store.snapshot(&snapshot).await.expect("snapshot");
        store
            .write_compaction(&compaction)
            .await
            .expect("compaction");
        fs::write(
            store
                .snapshots_dir(&session_id)
                .expect("snapshot dir")
                .join("99999999999999999999.tmp"),
            "not json",
        )
        .await
        .expect("write snapshot tmp");
        fs::write(
            store
                .snapshots_dir(&session_id)
                .expect("snapshot dir")
                .join("latest.json"),
            "not a numbered snapshot",
        )
        .await
        .expect("write snapshot sidecar");
        fs::create_dir(
            store
                .snapshots_dir(&session_id)
                .expect("snapshot dir")
                .join("99999999999999999998.json"),
        )
        .await
        .expect("snapshot sidecar dir");
        fs::write(
            store
                .compactions_dir(&session_id)
                .expect("compaction dir")
                .join("99999999999999999999.tmp"),
            "not json",
        )
        .await
        .expect("write compaction tmp");
        fs::write(
            store
                .compactions_dir(&session_id)
                .expect("compaction dir")
                .join("latest.json"),
            "not a numbered compaction",
        )
        .await
        .expect("write compaction sidecar");
        fs::create_dir(
            store
                .compactions_dir(&session_id)
                .expect("compaction dir")
                .join("99999999999999999998.json"),
        )
        .await
        .expect("compaction sidecar dir");

        let resumed = store.resume(&session_id).await.expect("resume");
        assert_eq!(
            resumed
                .latest_snapshot
                .as_ref()
                .expect("snapshot")
                .turns_completed,
            2
        );
        assert_eq!(
            resumed
                .latest_compaction
                .as_ref()
                .expect("compaction")
                .summary,
            "summary"
        );
    }

    #[tokio::test]
    async fn resume_treats_state_file_placeholders_as_absent() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();

        let snapshots_dir = store.snapshots_dir(&session_id).expect("snapshot dir");
        let compactions_dir = store.compactions_dir(&session_id).expect("compaction dir");
        FileSessionStore::ensure_parent(&snapshots_dir)
            .await
            .expect("snapshot parent");
        FileSessionStore::ensure_parent(&compactions_dir)
            .await
            .expect("compaction parent");
        fs::write(snapshots_dir, "not a directory")
            .await
            .expect("snapshot placeholder");
        fs::write(compactions_dir, "not a directory")
            .await
            .expect("compaction placeholder");

        let resumed = store.resume(&session_id).await.expect("resume");
        assert!(resumed.latest_snapshot.is_none());
        assert!(resumed.latest_compaction.is_none());
    }

    #[test]
    fn session_record_groups_events_by_planning_trace() {
        let trace_id = PlanningTraceId::new();
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: vec![
                ExecutionEvent::CoordinatorObservationRecorded {
                    trace_id: Some(trace_id.clone()),
                    task_step_id: None,
                    turn_index: 1,
                    preplanned: false,
                    non_consuming_resumed: false,
                    observation: xagents_core::PlannerObservation::ExternalResult(
                        xagents_core::ExternalObservationRequest {
                            kind: "knowledge".to_string(),
                            originating_request: "look up docs".to_string(),
                            tool_name: None,
                            result_summary: "knowledge placeholder".to_string(),
                        },
                    ),
                    control_plane_budget: test_control_plane_budget(),
                },
                ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: trace_id.clone(),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "look up docs".to_string(),
                    decision: xagents_core::PlanDecision {
                        path: xagents_core::PlannedExecutionPath::Knowledge,
                        instruction: Some("knowledge:docs".to_string()),
                        reason: "test".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    },
                    planning_artifact: test_planning_artifact(&xagents_core::PlanDecision {
                        path: xagents_core::PlannedExecutionPath::Knowledge,
                        instruction: Some("knowledge:docs".to_string()),
                        reason: "test".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    }),
                    control_plane_budget: test_control_plane_budget(),
                },
                ExecutionEvent::CoordinatorPlanned {
                    trace_id: Some(trace_id.clone()),
                    task_step_id: None,
                    turn_index: 1,
                    preplanned: false,
                    non_consuming_resumed: false,
                    next_actor: xagents_core::AgentRole::Worker,
                    instruction: "knowledge:docs".to_string(),
                    reason: "test".to_string(),
                },
                ExecutionEvent::MessageMerged {
                    trace_id: Some(trace_id.clone()),
                    task_step_id: None,
                    content: "knowledge placeholder".to_string(),
                },
            ],
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: Vec::new(),
        };

        let trace = record
            .planning_trace(&trace_id)
            .expect("trace should exist");
        assert_eq!(trace.events.len(), 4);
        let summaries = record.planning_trace_summaries();
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].trace_id, trace_id);
        assert_eq!(summaries[0].request.as_deref(), Some("look up docs"));
        assert_eq!(
            summaries[0].path,
            Some(xagents_core::PlannedExecutionPath::Knowledge)
        );
        assert_eq!(summaries[0].instruction.as_deref(), Some("knowledge:docs"));
        assert_eq!(summaries[0].outcome.as_deref(), Some("message_merged"));
        assert_eq!(summaries[0].observation_count, 1);
        assert_eq!(summaries[0].planner_rounds_consumed, 1);
        assert!(summaries[0].last_updated_at_ns > 0);
    }

    #[test]
    fn planning_trace_nodes_expose_observe_plan_execute_merge_sequence() {
        let trace_id = PlanningTraceId::new();
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: vec![
                ExecutionEvent::CoordinatorObservationRecorded {
                    trace_id: Some(trace_id.clone()),
                    task_step_id: None,
                    turn_index: 1,
                    preplanned: false,
                    non_consuming_resumed: false,
                    observation: PlannerObservation::ExternalResult(
                        xagents_core::ExternalObservationRequest {
                            kind: "knowledge".to_string(),
                            originating_request: "look up docs".to_string(),
                            tool_name: Some("search".to_string()),
                            result_summary: "found docs/index.md".to_string(),
                        },
                    ),
                    control_plane_budget: test_control_plane_budget(),
                },
                ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: trace_id.clone(),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "look up docs".to_string(),
                    decision: PlanDecision {
                        path: PlannedExecutionPath::Knowledge,
                        instruction: Some("knowledge:docs".to_string()),
                        reason: "need a knowledge lookup".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    },
                    planning_artifact: test_planning_artifact(&PlanDecision {
                        path: PlannedExecutionPath::Knowledge,
                        instruction: Some("knowledge:docs".to_string()),
                        reason: "need a knowledge lookup".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    }),
                    control_plane_budget: test_control_plane_budget(),
                },
                ExecutionEvent::CoordinatorPlanned {
                    trace_id: Some(trace_id.clone()),
                    task_step_id: None,
                    turn_index: 1,
                    preplanned: false,
                    non_consuming_resumed: false,
                    next_actor: AgentRole::Worker,
                    instruction: "knowledge:docs".to_string(),
                    reason: "continue".to_string(),
                },
                ExecutionEvent::TaskQueueRecorded {
                    trace_id: Some(trace_id.clone()),
                    turn_index: 1,
                    preplanned: false,
                    queue_update_action: QueueUpdateAction::Replace,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    plan_control_kind: None,
                    resume_stop_reason: None,
                    queue: TaskQueue {
                        steps: vec![TaskStep {
                            id: TaskStepId::new(),
                            kind: TaskStepKind::Knowledge,
                            instruction: "knowledge:docs".to_string(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        }],
                    },
                    goal: "look up docs".to_string(),
                    done_condition: "queue exhausted".to_string(),
                    replan_reason: "test".to_string(),
                },
                ExecutionEvent::ToolCallRequested {
                    trace_id: Some(trace_id.clone()),
                    task_step_id: None,
                    call: ToolCall {
                        id: ToolCallId::new(),
                        tool_name: "search".to_string(),
                        arguments: serde_json::json!({ "query": "docs" }),
                        requested_by: AgentId::new(),
                    },
                },
                ExecutionEvent::MessageMerged {
                    trace_id: Some(trace_id.clone()),
                    task_step_id: None,
                    content: "docs merged".to_string(),
                },
            ],
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: Vec::new(),
        };

        let trace = record
            .planning_trace(&trace_id)
            .expect("trace should exist");
        let nodes = trace.nodes();

        assert_eq!(nodes.len(), 6);
        assert_eq!(nodes[0].kind, PlanningTraceNodeKind::Observe);
        assert_eq!(nodes[0].event_name, "CoordinatorObservationRecorded");
        assert!(nodes[0].summary.contains("external_result"));
        assert_eq!(nodes[1].kind, PlanningTraceNodeKind::Plan);
        assert_eq!(nodes[2].kind, PlanningTraceNodeKind::Plan);
        assert_eq!(nodes[3].kind, PlanningTraceNodeKind::Plan);
        assert!(nodes[3].summary.contains("action=Replace"));
        assert_eq!(nodes[4].kind, PlanningTraceNodeKind::Execute);
        assert_eq!(nodes[5].kind, PlanningTraceNodeKind::Merge);
        assert_eq!(nodes[5].summary, "docs merged");
    }

    #[test]
    fn planning_trace_nodes_expose_preplanned_coordinator_nodes() {
        let trace_id = PlanningTraceId::new();
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: vec![
                ExecutionEvent::CoordinatorObservationRecorded {
                    trace_id: Some(trace_id.clone()),
                    task_step_id: None,
                    turn_index: 2,
                    preplanned: true,
                    non_consuming_resumed: false,
                    observation: PlannerObservation::PermissionDenied(
                        xagents_core::PermissionDeniedObservation {
                            originating_request: "shell:printf 'deny recovery\\n'".to_string(),
                            tool_name: "shell".to_string(),
                            denial_reason: "tool shell is not auto-approved".to_string(),
                        },
                    ),
                    control_plane_budget: test_control_plane_budget(),
                },
                ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: trace_id.clone(),
                    turn_index: 2,
                    preplanned: true,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "deny".to_string(),
                    decision: PlanDecision {
                        path: PlannedExecutionPath::Model,
                        instruction: Some("{\"kind\":\"PermissionDenied\"}".to_string()),
                        reason: "planner front-loaded a control-path follow-up due to low planner budget"
                            .to_string(),
                        confidence: 0.79,
                        control: None,
                        payload: serde_json::json!({ "frontloaded": true }),
                    },
                    planning_artifact: test_planning_artifact(&PlanDecision {
                        path: PlannedExecutionPath::Model,
                        instruction: Some("{\"kind\":\"PermissionDenied\"}".to_string()),
                        reason: "planner front-loaded a control-path follow-up due to low planner budget"
                            .to_string(),
                        confidence: 0.79,
                        control: None,
                        payload: serde_json::json!({ "frontloaded": true }),
                    }),
                    control_plane_budget: test_control_plane_budget(),
                },
                ExecutionEvent::CoordinatorPlanned {
                    trace_id: Some(trace_id.clone()),
                    task_step_id: None,
                    turn_index: 2,
                    preplanned: true,
                    non_consuming_resumed: false,
                    next_actor: AgentRole::Worker,
                    instruction: "{\"kind\":\"PermissionDenied\"}".to_string(),
                    reason: "replan after permission denial".to_string(),
                },
            ],
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: Vec::new(),
        };

        let trace = record
            .planning_trace(&trace_id)
            .expect("trace should exist");
        let nodes = trace.nodes();

        assert_eq!(nodes[0].kind, PlanningTraceNodeKind::PreparedObserve);
        assert_eq!(nodes[1].kind, PlanningTraceNodeKind::PreparedPlan);
        assert_eq!(nodes[2].kind, PlanningTraceNodeKind::PreparedPlan);
    }

    #[test]
    fn planning_trace_nodes_expose_resume_queue_nodes() {
        let trace_id = PlanningTraceId::new();
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: vec![
                ExecutionEvent::CoordinatorObservationRecorded {
                    trace_id: Some(trace_id.clone()),
                    task_step_id: None,
                    turn_index: 3,
                    preplanned: true,
                    non_consuming_resumed: true,
                    observation: PlannerObservation::ResumedInput {
                        memory_present: true,
                        active_event_count: 4,
                        prior_turns_completed: 2,
                        status_answer_count: 1,
                        resume_provenance_history: vec![],
                        resume_confirmation_source_history: vec![],
                        plan_control_kind_history: vec![],
                        dominant_resume_confirmation_pattern: None,
                        dominant_resume_stop_reason: None,
                        resumed_append_state: xagents_core::ResumedAppendState::None,
                    },
                    control_plane_budget: test_control_plane_budget(),
                },
                ExecutionEvent::TaskQueueRecorded {
                    trace_id: Some(trace_id.clone()),
                    turn_index: 3,
                    preplanned: true,
                    queue_update_action: QueueUpdateAction::Resume,
                    resume_provenance: Some(ResumeProvenance::ExplicitContinue),
                    resume_confirmation_source: None,
                    plan_control_kind: None,
                    resume_stop_reason: None,
                    queue: TaskQueue {
                        steps: vec![TaskStep {
                            id: TaskStepId("step-1".to_string()),
                            kind: TaskStepKind::Model,
                            instruction: "finish resumed queue".to_string(),
                            status: TaskStepStatus::Planned,
                            delegatable: false,
                        }],
                    },
                    goal: "resume unfinished work".to_string(),
                    done_condition: "queue exhausted".to_string(),
                    replan_reason: "resume active queue from session memory".to_string(),
                },
                ExecutionEvent::CoordinatorPlanned {
                    trace_id: Some(trace_id.clone()),
                    task_step_id: None,
                    turn_index: 3,
                    preplanned: true,
                    non_consuming_resumed: true,
                    next_actor: AgentRole::Worker,
                    instruction: "finish resumed queue".to_string(),
                    reason: "resume unfinished queue directly from session memory".to_string(),
                },
            ],
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: Vec::new(),
        };

        let trace = record
            .planning_trace(&trace_id)
            .expect("trace should exist");
        let nodes = trace.nodes();

        assert_eq!(nodes[0].kind, PlanningTraceNodeKind::PreparedResumeObserve);
        assert_eq!(nodes[1].kind, PlanningTraceNodeKind::PreparedResumePlan);
        assert!(nodes[1].summary.contains("action=Resume"));
        assert!(
            nodes[1]
                .summary
                .contains("provenance=Some(ExplicitContinue)")
        );

        let summary = PlanningTraceSummary::from_trace(&trace);
        assert_eq!(summary.resume_count, 1);
        assert_eq!(summary.planner_rounds_consumed, 0);
    }

    #[test]
    fn planning_trace_nodes_expose_resumed_append_queue_nodes() {
        let trace_id = PlanningTraceId::new();
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: vec![ExecutionEvent::TaskQueueRecorded {
                trace_id: Some(trace_id.clone()),
                turn_index: 4,
                preplanned: false,
                queue_update_action: QueueUpdateAction::Append,
                resume_provenance: None,
                resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                resume_stop_reason: Some(
                    xagents_core::ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                ),
                queue: TaskQueue {
                    steps: vec![TaskStep {
                        id: TaskStepId("step-1".to_string()),
                        kind: TaskStepKind::Model,
                        instruction: "finish resumed queue while preserving continuation context"
                            .to_string(),
                        status: TaskStepStatus::Planned,
                        delegatable: false,
                    }],
                },
                goal: "resume unfinished work".to_string(),
                done_condition: "queue exhausted".to_string(),
                replan_reason: "append resumed confirmation follow-up".to_string(),
            }],
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: Vec::new(),
        };

        let trace = record
            .planning_trace(&trace_id)
            .expect("trace should exist");
        let nodes = trace.nodes();

        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].kind, PlanningTraceNodeKind::ResumeAppendPlan);
        assert!(
            nodes[0]
                .summary
                .contains("plan_control_kind=Some(ResumedResumeConfirmationFollowUp)")
        );
        assert!(
            nodes[0]
                .summary
                .contains("resume_stop_reason=Some(RepeatedContinuationPreservingConfirmation)")
        );
        assert!(
            nodes[0]
                .summary
                .contains("stop_outcome=repeated-continuation-preserving-stop")
        );
    }

    #[test]
    fn planning_trace_nodes_expose_stop_aware_queue_outcomes() {
        let trace_id = PlanningTraceId::new();
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: vec![
                ExecutionEvent::TaskQueueRecorded {
                    trace_id: Some(trace_id.clone()),
                    turn_index: 5,
                    preplanned: false,
                    queue_update_action: QueueUpdateAction::Stop,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                    plan_control_kind: Some(PlanControlKind::ResumedHistoryConfirmationFollowUp),
                    resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                    queue: TaskQueue { steps: vec![] },
                    goal: "finish resumed confirmation flow".to_string(),
                    done_condition:
                        "history-based confirmation flow acknowledged and stopped".to_string(),
                    replan_reason:
                        "history-based confirmation front-loaded a clean stop follow-up"
                            .to_string(),
                },
                ExecutionEvent::TaskQueueRecorded {
                    trace_id: Some(trace_id.clone()),
                    turn_index: 6,
                    preplanned: false,
                    queue_update_action: QueueUpdateAction::Stop,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    queue: TaskQueue { steps: vec![] },
                    goal: "finish resumed confirmation flow".to_string(),
                    done_condition: "repeated continuation-preserving confirmation flow stopped without extending the queue".to_string(),
                    replan_reason: "repeated continuation-preserving confirmation front-loaded a stop follow-up".to_string(),
                },
            ],
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: Vec::new(),
        };

        let trace = record
            .planning_trace(&trace_id)
            .expect("trace should exist");
        let nodes = trace.nodes();

        assert_eq!(nodes.len(), 2);
        assert!(
            nodes[0]
                .summary
                .contains("stop_outcome=history-based-clean-stop")
        );
        assert!(
            nodes[1]
                .summary
                .contains("stop_outcome=repeated-continuation-preserving-stop")
        );
    }

    #[test]
    fn planning_trace_nodes_expose_non_consuming_resumed_status_checks() {
        let trace_id = PlanningTraceId::new();
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: vec![
                ExecutionEvent::CoordinatorObservationRecorded {
                    trace_id: Some(trace_id.clone()),
                    task_step_id: None,
                    turn_index: 4,
                    preplanned: false,
                    non_consuming_resumed: true,
                    observation: PlannerObservation::ResumedInput {
                        memory_present: true,
                        active_event_count: 6,
                        prior_turns_completed: 3,
                        status_answer_count: 2,
                        resume_provenance_history: vec![],
                        resume_confirmation_source_history: vec![],
                        plan_control_kind_history: vec![],
                        dominant_resume_confirmation_pattern: None,
                        dominant_resume_stop_reason: None,
                        resumed_append_state: xagents_core::ResumedAppendState::None,
                    },
                    control_plane_budget: test_control_plane_budget(),
                },
                ExecutionEvent::CoordinatorPlanned {
                    trace_id: Some(trace_id.clone()),
                    task_step_id: None,
                    turn_index: 4,
                    preplanned: false,
                    non_consuming_resumed: true,
                    next_actor: AgentRole::Worker,
                    instruction: "what next".to_string(),
                    reason: "dispatch resumed status-check worker turn from session context"
                        .to_string(),
                },
                ExecutionEvent::StatusAnswerRecorded {
                    trace_id: Some(trace_id.clone()),
                    task_step_id: None,
                    source: xagents_core::StatusAnswerSource::Memory,
                    content: "status-check answer from session memory".to_string(),
                },
            ],
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: Vec::new(),
        };

        let trace = record
            .planning_trace(&trace_id)
            .expect("trace should exist");
        let nodes = trace.nodes();

        assert_eq!(nodes.len(), 3);
        assert_eq!(nodes[0].kind, PlanningTraceNodeKind::ResumeObserve);
        assert!(nodes[0].summary.contains("non_consuming_resumed=true"));
        assert_eq!(nodes[1].kind, PlanningTraceNodeKind::ResumePlan);
        assert!(nodes[1].summary.contains("non_consuming_resumed=true"));
        assert_eq!(nodes[2].kind, PlanningTraceNodeKind::Merge);
        assert_eq!(nodes[2].event_name, "StatusAnswerRecorded");
        assert!(nodes[2].summary.contains("source=Memory"));

        let summary = PlanningTraceSummary::from_trace(&trace);
        assert_eq!(summary.outcome.as_deref(), Some("status_answered"));
    }

    #[test]
    fn planning_trace_summary_captures_dominant_resume_stop_reason_from_resumed_observation() {
        let trace_id = PlanningTraceId::new();
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: vec![ExecutionEvent::CoordinatorObservationRecorded {
                trace_id: Some(trace_id.clone()),
                task_step_id: None,
                turn_index: 4,
                preplanned: false,
                non_consuming_resumed: true,
                observation: PlannerObservation::ResumedInput {
                    memory_present: true,
                    active_event_count: 6,
                    prior_turns_completed: 3,
                    status_answer_count: 2,
                    resume_provenance_history: vec![],
                    resume_confirmation_source_history: vec![],
                    plan_control_kind_history: vec![],
                    dominant_resume_confirmation_pattern: None,
                    dominant_resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    resumed_append_state: xagents_core::ResumedAppendState::Multiple,
                },
                control_plane_budget: test_control_plane_budget(),
            }],
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: Vec::new(),
        };

        let trace = record
            .planning_trace(&trace_id)
            .expect("trace should exist");
        let summary = PlanningTraceSummary::from_trace(&trace);

        assert_eq!(
            summary.dominant_resume_stop_reason,
            Some(ResumeStopReason::RepeatedContinuationPreservingConfirmation)
        );
    }

    #[test]
    fn planning_trace_summary_uses_frontloaded_confirmation_control_metadata() {
        let trace_id = PlanningTraceId::new();
        let decision = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("ok".to_string()),
            reason: "planner front-loaded a control-path follow-up due to low planner budget"
                .to_string(),
            confidence: 0.79,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                frontloaded: true,
                follow_up_goal: Some(
                    "finish the resumed confirmation flow and stop cleanly".to_string(),
                ),
                delegation_result_kind: None,
                confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                status_answer_count: Some(2),
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({
                "kind": "resumed-history-confirmation-follow-up",
                "frontloaded": true,
                "confirmation_source": "history-based",
                "status_answer_count": 2
            }),
        };
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: vec![ExecutionEvent::PlannerDecisionRecorded {
                trace_id: trace_id.clone(),
                turn_index: 4,
                preplanned: false,
                consumed_planner_round: true,
                non_consuming_resumed: false,
                request: "ok".to_string(),
                planning_artifact: test_planning_artifact(&decision),
                decision,
                control_plane_budget: test_control_plane_budget(),
            }],
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: Vec::new(),
        };

        let trace = record
            .planning_trace(&trace_id)
            .expect("trace should exist");
        let summary = PlanningTraceSummary::from_trace(&trace);

        assert_eq!(
            summary.plan_control_kind,
            Some(PlanControlKind::ResumedHistoryConfirmationFollowUp)
        );
        assert_eq!(
            summary.resume_confirmation_source,
            Some(ResumeConfirmationSource::HistoryBased)
        );
        assert_eq!(summary.status_answer_count, 2);
        assert_eq!(summary.planner_rounds_consumed, 1);
    }

    #[test]
    fn planning_trace_summary_captures_stop_aware_outcome_from_queue_stop() {
        let trace_id = PlanningTraceId::new();
        let decision = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("wrap up".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                frontloaded: true,
                follow_up_goal: Some(
                    "finish the resumed confirmation flow and stop cleanly".to_string(),
                ),
                delegation_result_kind: None,
                confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                status_answer_count: Some(2),
                resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
            }),
            payload: serde_json::json!({}),
        };
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: vec![
                ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: trace_id.clone(),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "wrap up".to_string(),
                    planning_artifact: test_planning_artifact(&decision),
                    decision,
                    control_plane_budget: test_control_plane_budget(),
                },
                ExecutionEvent::TaskQueueRecorded {
                    trace_id: Some(trace_id.clone()),
                    turn_index: 1,
                    preplanned: false,
                    queue_update_action: QueueUpdateAction::Stop,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                    plan_control_kind: Some(PlanControlKind::ResumedHistoryConfirmationFollowUp),
                    resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                    queue: TaskQueue { steps: vec![] },
                    goal: "finish resumed confirmation flow".to_string(),
                    done_condition: "history-based confirmation flow acknowledged and stopped"
                        .to_string(),
                    replan_reason: "history-based confirmation front-loaded a clean stop follow-up"
                        .to_string(),
                },
            ],
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: Vec::new(),
        };

        let trace = record
            .planning_trace(&trace_id)
            .expect("trace should exist");
        let summary = PlanningTraceSummary::from_trace(&trace);

        assert_eq!(summary.outcome.as_deref(), Some("history-based-clean-stop"));
        assert_eq!(
            summary.resume_stop_reason,
            Some(ResumeStopReason::HistoryBasedConfirmation)
        );
    }

    #[tokio::test]
    async fn append_persists_trace_summary_index() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let trace_id = PlanningTraceId::new();

        let events = [
            ExecutionEvent::CoordinatorObservationRecorded {
                trace_id: Some(trace_id.clone()),
                task_step_id: None,
                turn_index: 1,
                preplanned: false,
                non_consuming_resumed: false,
                observation: xagents_core::PlannerObservation::ExternalResult(
                    xagents_core::ExternalObservationRequest {
                        kind: "knowledge".to_string(),
                        originating_request: "look up docs".to_string(),
                        tool_name: None,
                        result_summary: "knowledge placeholder".to_string(),
                    },
                ),
                control_plane_budget: test_control_plane_budget(),
            },
            ExecutionEvent::PlannerDecisionRecorded {
                trace_id: trace_id.clone(),
                turn_index: 1,
                preplanned: false,
                consumed_planner_round: true,
                non_consuming_resumed: false,
                request: "look up docs".to_string(),
                decision: PlanDecision {
                    path: PlannedExecutionPath::Knowledge,
                    instruction: Some("knowledge:docs".to_string()),
                    reason: "test".to_string(),
                    confidence: 0.9,
                    control: None,
                    payload: serde_json::json!({}),
                },
                planning_artifact: test_planning_artifact(&PlanDecision {
                    path: PlannedExecutionPath::Knowledge,
                    instruction: Some("knowledge:docs".to_string()),
                    reason: "test".to_string(),
                    confidence: 0.9,
                    control: None,
                    payload: serde_json::json!({}),
                }),
                control_plane_budget: test_control_plane_budget(),
            },
            ExecutionEvent::CoordinatorPlanned {
                trace_id: Some(trace_id.clone()),
                task_step_id: None,
                turn_index: 1,
                preplanned: false,
                non_consuming_resumed: false,
                next_actor: AgentRole::Worker,
                instruction: "knowledge:docs".to_string(),
                reason: "test".to_string(),
            },
            ExecutionEvent::MessageMerged {
                trace_id: Some(trace_id.clone()),
                task_step_id: None,
                content: "knowledge placeholder".to_string(),
            },
        ];

        for event in &events {
            store.append(&session_id, event).await.expect("append");
        }

        let resumed = store.resume(&session_id).await.expect("resume");
        assert_eq!(resumed.planning_trace_summaries.len(), 1);
        let summary = &resumed.planning_trace_summaries[0];
        assert_eq!(summary.trace_id, trace_id);
        assert_eq!(summary.request.as_deref(), Some("look up docs"));
        assert_eq!(summary.path, Some(PlannedExecutionPath::Knowledge));
        assert_eq!(summary.instruction.as_deref(), Some("knowledge:docs"));
        assert_eq!(summary.outcome.as_deref(), Some("message_merged"));
        assert_eq!(summary.observation_count, 1);
        assert_eq!(summary.planner_rounds_consumed, 1);
        assert_eq!(summary.event_count, 4);
        assert!(summary.last_updated_at_ns > 0);
    }

    #[tokio::test]
    async fn resume_falls_back_when_trace_summary_index_is_missing() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let trace_id = PlanningTraceId::new();
        let record = SessionRecord {
            session_id: session_id.clone(),
            events: vec![
                ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: trace_id.clone(),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "look up docs".to_string(),
                    decision: PlanDecision {
                        path: PlannedExecutionPath::Knowledge,
                        instruction: Some("knowledge:docs".to_string()),
                        reason: "test".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    },
                    planning_artifact: test_planning_artifact(&PlanDecision {
                        path: PlannedExecutionPath::Knowledge,
                        instruction: Some("knowledge:docs".to_string()),
                        reason: "test".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    }),
                    control_plane_budget: test_control_plane_budget(),
                },
                ExecutionEvent::MessageMerged {
                    trace_id: Some(trace_id.clone()),
                    task_step_id: None,
                    content: "knowledge placeholder".to_string(),
                },
            ],
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: Vec::new(),
        };

        let events_path = store.events_path(&session_id).expect("events path");
        FileSessionStore::ensure_parent(&events_path)
            .await
            .expect("ensure parent");
        let lines = record
            .events
            .iter()
            .map(serde_json::to_string)
            .collect::<std::result::Result<Vec<_>, _>>()
            .expect("serialize events")
            .join("\n");
        fs::write(&events_path, format!("{lines}\n"))
            .await
            .expect("write events");

        let resumed = store.resume(&session_id).await.expect("resume");
        let summaries = resumed.planning_trace_summaries();
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].trace_id, trace_id);
        assert_eq!(summaries[0].event_count, 2);
        assert_eq!(summaries[0].outcome.as_deref(), Some("message_merged"));
        assert!(summaries[0].last_updated_at_ns > 0);
    }

    #[tokio::test]
    async fn resume_falls_back_when_trace_summary_index_is_invalid() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let trace_id = PlanningTraceId::new();
        let record = SessionRecord {
            session_id: session_id.clone(),
            events: vec![
                ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: trace_id.clone(),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "look up docs".to_string(),
                    decision: PlanDecision {
                        path: PlannedExecutionPath::Knowledge,
                        instruction: Some("knowledge:docs".to_string()),
                        reason: "test".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    },
                    planning_artifact: test_planning_artifact(&PlanDecision {
                        path: PlannedExecutionPath::Knowledge,
                        instruction: Some("knowledge:docs".to_string()),
                        reason: "test".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    }),
                    control_plane_budget: test_control_plane_budget(),
                },
                ExecutionEvent::MessageMerged {
                    trace_id: Some(trace_id.clone()),
                    task_step_id: None,
                    content: "knowledge placeholder".to_string(),
                },
            ],
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: Vec::new(),
        };

        let events_path = store.events_path(&session_id).expect("events path");
        FileSessionStore::ensure_parent(&events_path)
            .await
            .expect("ensure parent");
        let lines = record
            .events
            .iter()
            .map(serde_json::to_string)
            .collect::<std::result::Result<Vec<_>, _>>()
            .expect("serialize events")
            .join("\n");
        fs::write(&events_path, format!("{lines}\n"))
            .await
            .expect("write events");
        let summaries_path = store
            .trace_summaries_path(&session_id)
            .expect("trace summaries path");
        FileSessionStore::ensure_parent(&summaries_path)
            .await
            .expect("ensure summaries parent");
        fs::write(&summaries_path, b"not json")
            .await
            .expect("write invalid summaries");

        let resumed = store.resume(&session_id).await.expect("resume");
        let summaries = resumed.planning_trace_summaries();
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].trace_id, trace_id);
        assert_eq!(summaries[0].event_count, 2);
        assert_eq!(summaries[0].outcome.as_deref(), Some("message_merged"));
        assert!(summaries[0].last_updated_at_ns > 0);
    }

    #[tokio::test]
    async fn resume_falls_back_when_trace_summary_index_is_not_file() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let session_id = SessionId::new();
        let trace_id = PlanningTraceId::new();
        let record = SessionRecord {
            session_id: session_id.clone(),
            events: vec![
                ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: trace_id.clone(),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "look up docs".to_string(),
                    decision: PlanDecision {
                        path: PlannedExecutionPath::Knowledge,
                        instruction: Some("knowledge:docs".to_string()),
                        reason: "test".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    },
                    planning_artifact: test_planning_artifact(&PlanDecision {
                        path: PlannedExecutionPath::Knowledge,
                        instruction: Some("knowledge:docs".to_string()),
                        reason: "test".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    }),
                    control_plane_budget: test_control_plane_budget(),
                },
                ExecutionEvent::MessageMerged {
                    trace_id: Some(trace_id.clone()),
                    task_step_id: None,
                    content: "knowledge placeholder".to_string(),
                },
            ],
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: Vec::new(),
        };

        let events_path = store.events_path(&session_id).expect("events path");
        FileSessionStore::ensure_parent(&events_path)
            .await
            .expect("ensure parent");
        let lines = record
            .events
            .iter()
            .map(serde_json::to_string)
            .collect::<std::result::Result<Vec<_>, _>>()
            .expect("serialize events")
            .join("\n");
        fs::write(&events_path, format!("{lines}\n"))
            .await
            .expect("write events");
        let summaries_path = store
            .trace_summaries_path(&session_id)
            .expect("trace summaries path");
        fs::create_dir_all(&summaries_path)
            .await
            .expect("create summaries sidecar dir");

        let resumed = store.resume(&session_id).await.expect("resume");
        let summaries = resumed.planning_trace_summaries();
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].trace_id, trace_id);
        assert_eq!(summaries[0].event_count, 2);
        assert_eq!(summaries[0].outcome.as_deref(), Some("message_merged"));
        assert!(summaries[0].last_updated_at_ns > 0);
    }

    #[test]
    fn planning_trace_summaries_follow_recent_activity_order() {
        let first_trace = PlanningTraceId::new();
        let second_trace = PlanningTraceId::new();
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: vec![
                ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: first_trace.clone(),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "first".to_string(),
                    decision: PlanDecision {
                        path: PlannedExecutionPath::Knowledge,
                        instruction: Some("knowledge:first".to_string()),
                        reason: "test".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    },
                    planning_artifact: test_planning_artifact(&PlanDecision {
                        path: PlannedExecutionPath::Knowledge,
                        instruction: Some("knowledge:first".to_string()),
                        reason: "test".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    }),
                    control_plane_budget: test_control_plane_budget(),
                },
                ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: second_trace.clone(),
                    turn_index: 2,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "second".to_string(),
                    decision: PlanDecision {
                        path: PlannedExecutionPath::Action,
                        instruction: Some("action:second:{}".to_string()),
                        reason: "test".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    },
                    planning_artifact: test_planning_artifact(&PlanDecision {
                        path: PlannedExecutionPath::Action,
                        instruction: Some("action:second:{}".to_string()),
                        reason: "test".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    }),
                    control_plane_budget: test_control_plane_budget(),
                },
                ExecutionEvent::MessageMerged {
                    trace_id: Some(first_trace.clone()),
                    task_step_id: None,
                    content: "first result".to_string(),
                },
            ],
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: Vec::new(),
        };

        let summaries = record.planning_trace_summaries();
        assert_eq!(summaries.len(), 2);
        assert_eq!(summaries[0].trace_id, second_trace);
        assert_eq!(summaries[1].trace_id, first_trace);
    }

    #[test]
    fn session_trace_query_filters_and_paginates() {
        let first_trace = PlanningTraceId("trace-001".to_string());
        let second_trace = PlanningTraceId("trace-002".to_string());
        let third_trace = PlanningTraceId("trace-003".to_string());
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: Vec::new(),
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: vec![
                PlanningTraceSummary {
                    trace_id: first_trace,
                    request: Some("first".to_string()),
                    path: Some(PlannedExecutionPath::Knowledge),
                    plan_control_kind: Some(PlanControlKind::FrontloadedFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 0,
                    resume_count: 0,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 0,
                    status_answer_count: 0,
                    resumed_append_count: 0,
                    event_count: 2,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: second_trace,
                    request: Some("second".to_string()),
                    path: Some(PlannedExecutionPath::Action),
                    plan_control_kind: Some(PlanControlKind::ControlFollowUp),
                    instruction: None,
                    outcome: Some("tool_failed".to_string()),
                    observation_count: 0,
                    resume_count: 0,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 0,
                    status_answer_count: 0,
                    resumed_append_count: 0,
                    event_count: 5,
                    last_updated_at_ns: 20,
                },
                PlanningTraceSummary {
                    trace_id: third_trace,
                    request: Some("third".to_string()),
                    path: Some(PlannedExecutionPath::Knowledge),
                    plan_control_kind: Some(PlanControlKind::FrontloadedFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 0,
                    resume_count: 0,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 0,
                    status_answer_count: 0,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 30,
                },
            ],
        };

        let result = record.query_planning_trace_summaries(&PlanningTraceQuery {
            path: Some(PlannedExecutionPath::Knowledge),
            plan_control_kind: Some(PlanControlKind::FrontloadedFollowUp),
            outcome: Some("message_merged".to_string()),
            resume_provenance: None,
            resume_confirmation_source: None,
            resume_stop_reason: None,
            dominant_resume_stop_reason: None,
            dominant_resume_confirmation_source: None,
            dominant_resume_confirmation_control_kind: None,
            planner_rounds_consumed_min: None,
            planner_rounds_consumed_max: None,
            non_consuming_resumed_min: None,
            non_consuming_resumed_max: None,
            status_answer_min: None,
            status_answer_max: None,
            resumed_append_min: None,
            resumed_append_max: None,
            updated_after_ns: None,
            updated_before_ns: None,
            compare_updated_after_ns: None,
            compare_updated_before_ns: None,
            group_by: Vec::new(),
            bucket_size_ns: None,
            top_groups_limit: None,
            sort: PlanningTraceSort::Events,
            offset: 0,
            limit: Some(1),
        });

        assert_eq!(result.total, 2);
        assert_eq!(result.returned, 1);
        assert_eq!(result.traces[0].trace_id.0, "trace-003");
    }

    #[test]
    fn session_trace_query_filters_and_sorts_by_planner_rounds_consumed() {
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: Vec::new(),
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-001".to_string()),
                    request: Some("light".to_string()),
                    path: Some(PlannedExecutionPath::Knowledge),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 0,
                    resume_count: 0,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 0,
                    status_answer_count: 0,
                    resumed_append_count: 0,
                    event_count: 2,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-002".to_string()),
                    request: Some("medium".to_string()),
                    path: Some(PlannedExecutionPath::Knowledge),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 0,
                    resume_count: 0,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 1,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 0,
                    resumed_append_count: 0,
                    event_count: 4,
                    last_updated_at_ns: 20,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-003".to_string()),
                    request: Some("heavy".to_string()),
                    path: Some(PlannedExecutionPath::Action),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("tool_failed".to_string()),
                    observation_count: 0,
                    resume_count: 0,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 3,
                    non_consuming_resumed_count: 0,
                    status_answer_count: 0,
                    resumed_append_count: 0,
                    event_count: 6,
                    last_updated_at_ns: 30,
                },
            ],
        };

        let result = record.query_planning_trace_summaries(&PlanningTraceQuery {
            path: None,
            plan_control_kind: None,
            outcome: None,
            resume_provenance: None,
            resume_confirmation_source: None,
            resume_stop_reason: None,
            dominant_resume_stop_reason: None,
            dominant_resume_confirmation_source: None,
            dominant_resume_confirmation_control_kind: None,
            planner_rounds_consumed_min: Some(1),
            planner_rounds_consumed_max: Some(3),
            non_consuming_resumed_min: None,
            non_consuming_resumed_max: None,
            status_answer_min: None,
            status_answer_max: None,
            resumed_append_min: None,
            resumed_append_max: None,
            updated_after_ns: None,
            updated_before_ns: None,
            compare_updated_after_ns: None,
            compare_updated_before_ns: None,
            group_by: Vec::new(),
            bucket_size_ns: None,
            top_groups_limit: None,
            sort: PlanningTraceSort::PlannerRoundsConsumed,
            offset: 0,
            limit: Some(10),
        });

        assert_eq!(result.total, 2);
        assert_eq!(result.returned, 2);
        assert_eq!(result.traces[0].trace_id.0, "trace-003");
        assert_eq!(result.traces[1].trace_id.0, "trace-002");
    }

    #[test]
    fn session_trace_query_filters_and_sorts_by_non_consuming_resumed_count() {
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: Vec::new(),
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-001".to_string()),
                    request: Some("normal".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 0,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 1,
                    non_consuming_resumed_count: 0,
                    status_answer_count: 0,
                    resumed_append_count: 0,
                    event_count: 2,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-002".to_string()),
                    request: Some("status".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 0,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 2,
                    last_updated_at_ns: 20,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-003".to_string()),
                    request: Some("resume".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 2,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 2,
                    status_answer_count: 2,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 30,
                },
            ],
        };

        let result = record.query_planning_trace_summaries(&PlanningTraceQuery {
            path: None,
            plan_control_kind: None,
            outcome: None,
            resume_provenance: None,
            resume_confirmation_source: None,
            resume_stop_reason: None,
            dominant_resume_stop_reason: None,
            dominant_resume_confirmation_source: None,
            dominant_resume_confirmation_control_kind: None,
            planner_rounds_consumed_min: None,
            planner_rounds_consumed_max: None,
            non_consuming_resumed_min: Some(1),
            non_consuming_resumed_max: Some(2),
            status_answer_min: None,
            status_answer_max: None,
            resumed_append_min: None,
            resumed_append_max: None,
            updated_after_ns: None,
            updated_before_ns: None,
            compare_updated_after_ns: None,
            compare_updated_before_ns: None,
            group_by: Vec::new(),
            bucket_size_ns: None,
            top_groups_limit: None,
            sort: PlanningTraceSort::NonConsumingResumed,
            offset: 0,
            limit: Some(10),
        });

        assert_eq!(result.total, 2);
        assert_eq!(result.returned, 2);
        assert_eq!(result.traces[0].trace_id.0, "trace-003");
        assert_eq!(result.traces[1].trace_id.0, "trace-002");
    }

    #[test]
    fn session_trace_query_filters_and_sorts_by_status_answer_count() {
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: Vec::new(),
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-001".to_string()),
                    request: Some("normal".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 0,
                    resume_count: 0,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 1,
                    non_consuming_resumed_count: 0,
                    status_answer_count: 0,
                    resumed_append_count: 0,
                    event_count: 2,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-002".to_string()),
                    request: Some("status".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("status_answered".to_string()),
                    observation_count: 1,
                    resume_count: 0,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 2,
                    last_updated_at_ns: 20,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-003".to_string()),
                    request: Some("status-heavy".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("status_answered".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 2,
                    status_answer_count: 3,
                    resumed_append_count: 0,
                    event_count: 4,
                    last_updated_at_ns: 30,
                },
            ],
        };

        let result = record.query_planning_trace_summaries(&PlanningTraceQuery {
            path: None,
            plan_control_kind: None,
            outcome: None,
            resume_provenance: None,
            resume_confirmation_source: None,
            resume_stop_reason: None,
            dominant_resume_stop_reason: None,
            dominant_resume_confirmation_source: None,
            dominant_resume_confirmation_control_kind: None,
            planner_rounds_consumed_min: None,
            planner_rounds_consumed_max: None,
            non_consuming_resumed_min: None,
            non_consuming_resumed_max: None,
            status_answer_min: Some(1),
            status_answer_max: Some(3),
            resumed_append_min: None,
            resumed_append_max: None,
            updated_after_ns: None,
            updated_before_ns: None,
            compare_updated_after_ns: None,
            compare_updated_before_ns: None,
            group_by: Vec::new(),
            bucket_size_ns: None,
            top_groups_limit: None,
            sort: PlanningTraceSort::StatusAnswers,
            offset: 0,
            limit: Some(10),
        });

        assert_eq!(result.total, 2);
        assert_eq!(result.returned, 2);
        assert_eq!(result.traces[0].trace_id.0, "trace-003");
        assert_eq!(result.traces[1].trace_id.0, "trace-002");
    }

    #[test]
    fn session_trace_query_filters_and_sorts_by_resumed_append_count() {
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: Vec::new(),
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-001".to_string()),
                    request: Some("plain".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 0,
                    resume_count: 0,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 1,
                    non_consuming_resumed_count: 0,
                    status_answer_count: 0,
                    resumed_append_count: 0,
                    event_count: 2,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-002".to_string()),
                    request: Some("single append".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 1,
                    event_count: 3,
                    last_updated_at_ns: 20,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-003".to_string()),
                    request: Some("double append".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 2,
                    event_count: 4,
                    last_updated_at_ns: 30,
                },
            ],
        };

        let result = record.query_planning_trace_summaries(&PlanningTraceQuery {
            path: None,
            plan_control_kind: None,
            outcome: None,
            resume_provenance: None,
            resume_confirmation_source: None,
            resume_stop_reason: None,
            dominant_resume_stop_reason: None,
            dominant_resume_confirmation_source: None,
            dominant_resume_confirmation_control_kind: None,
            planner_rounds_consumed_min: None,
            planner_rounds_consumed_max: None,
            non_consuming_resumed_min: None,
            non_consuming_resumed_max: None,
            status_answer_min: None,
            status_answer_max: None,
            resumed_append_min: Some(1),
            resumed_append_max: Some(2),
            updated_after_ns: None,
            updated_before_ns: None,
            compare_updated_after_ns: None,
            compare_updated_before_ns: None,
            group_by: Vec::new(),
            bucket_size_ns: None,
            top_groups_limit: None,
            sort: PlanningTraceSort::ResumedAppendPlans,
            offset: 0,
            limit: Some(10),
        });

        assert_eq!(result.total, 2);
        assert_eq!(result.returned, 2);
        assert_eq!(result.traces[0].trace_id.0, "trace-003");
        assert_eq!(result.traces[0].resumed_append_count, 2);
        assert_eq!(result.traces[1].trace_id.0, "trace-002");
        assert_eq!(result.traces[1].resumed_append_count, 1);
    }

    #[test]
    fn session_trace_query_filters_and_sorts_by_plan_control_kind() {
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: Vec::new(),
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-001".to_string()),
                    request: Some("delegation".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::DelegationStep),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 0,
                    resume_count: 0,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 1,
                    non_consuming_resumed_count: 0,
                    status_answer_count: 0,
                    resumed_append_count: 0,
                    event_count: 2,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-002".to_string()),
                    request: Some("frontloaded".to_string()),
                    path: Some(PlannedExecutionPath::Knowledge),
                    plan_control_kind: Some(PlanControlKind::FrontloadedFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 0,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 1,
                    non_consuming_resumed_count: 0,
                    status_answer_count: 0,
                    resumed_append_count: 0,
                    event_count: 4,
                    last_updated_at_ns: 20,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-003".to_string()),
                    request: Some("frontloaded newer".to_string()),
                    path: Some(PlannedExecutionPath::Action),
                    plan_control_kind: Some(PlanControlKind::FrontloadedFollowUp),
                    instruction: None,
                    outcome: Some("tool_failed".to_string()),
                    observation_count: 1,
                    resume_count: 0,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 2,
                    non_consuming_resumed_count: 0,
                    status_answer_count: 0,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 30,
                },
            ],
        };

        let result = record.query_planning_trace_summaries(&PlanningTraceQuery {
            path: None,
            plan_control_kind: Some(PlanControlKind::FrontloadedFollowUp),
            outcome: None,
            resume_provenance: None,
            resume_confirmation_source: None,
            resume_stop_reason: None,
            dominant_resume_stop_reason: None,
            dominant_resume_confirmation_source: None,
            dominant_resume_confirmation_control_kind: None,
            planner_rounds_consumed_min: None,
            planner_rounds_consumed_max: None,
            non_consuming_resumed_min: None,
            non_consuming_resumed_max: None,
            status_answer_min: None,
            status_answer_max: None,
            resumed_append_min: None,
            resumed_append_max: None,
            updated_after_ns: None,
            updated_before_ns: None,
            compare_updated_after_ns: None,
            compare_updated_before_ns: None,
            group_by: Vec::new(),
            bucket_size_ns: None,
            top_groups_limit: None,
            sort: PlanningTraceSort::PlanControlKind,
            offset: 0,
            limit: Some(10),
        });

        assert_eq!(result.total, 2);
        assert_eq!(result.returned, 2);
        assert_eq!(result.traces[0].trace_id.0, "trace-003");
        assert_eq!(result.traces[1].trace_id.0, "trace-002");
        assert_eq!(
            result.traces[0].plan_control_kind,
            Some(PlanControlKind::FrontloadedFollowUp)
        );
    }

    #[test]
    fn session_trace_query_sorts_by_stop_aware_outcome() {
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: Vec::new(),
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-001".to_string()),
                    request: Some("plain".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 0,
                    resume_count: 0,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 1,
                    non_consuming_resumed_count: 0,
                    status_answer_count: 0,
                    resumed_append_count: 0,
                    event_count: 2,
                    last_updated_at_ns: 40,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-002".to_string()),
                    request: Some("history stop".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedHistoryConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("history-based-clean-stop".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                    resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                    dominant_resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 20,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-003".to_string()),
                    request: Some("repeated stop older".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("repeated-continuation-preserving-stop".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    dominant_resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 2,
                    event_count: 4,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-004".to_string()),
                    request: Some("repeated stop newer".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("repeated-continuation-preserving-stop".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    dominant_resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 2,
                    event_count: 4,
                    last_updated_at_ns: 30,
                },
            ],
        };

        let result = record.query_planning_trace_summaries(&PlanningTraceQuery {
            path: None,
            plan_control_kind: None,
            outcome: None,
            resume_provenance: None,
            resume_confirmation_source: None,
            resume_stop_reason: None,
            dominant_resume_stop_reason: None,
            dominant_resume_confirmation_source: None,
            dominant_resume_confirmation_control_kind: None,
            planner_rounds_consumed_min: None,
            planner_rounds_consumed_max: None,
            non_consuming_resumed_min: None,
            non_consuming_resumed_max: None,
            status_answer_min: None,
            status_answer_max: None,
            resumed_append_min: None,
            resumed_append_max: None,
            updated_after_ns: None,
            updated_before_ns: None,
            compare_updated_after_ns: None,
            compare_updated_before_ns: None,
            group_by: Vec::new(),
            bucket_size_ns: None,
            top_groups_limit: None,
            sort: PlanningTraceSort::StopAwareOutcome,
            offset: 0,
            limit: Some(10),
        });

        assert_eq!(result.total, 4);
        assert_eq!(result.traces[0].trace_id.0, "trace-004");
        assert_eq!(result.traces[1].trace_id.0, "trace-003");
        assert_eq!(result.traces[2].trace_id.0, "trace-002");
        assert_eq!(result.traces[3].trace_id.0, "trace-001");
    }

    #[test]
    fn session_trace_query_filters_by_resume_provenance() {
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: Vec::new(),
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-001".to_string()),
                    request: Some("continue".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: Some(ResumeProvenance::ExplicitContinue),
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 0,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-002".to_string()),
                    request: Some("go ahead".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: Some(ResumeProvenance::LowBudgetStatusFollowUpConfirmation),
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 20,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-003".to_string()),
                    request: Some("ok".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: Some(
                        ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                    ),
                    resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 30,
                },
            ],
        };

        let result = record.query_planning_trace_summaries(&PlanningTraceQuery {
            path: None,
            plan_control_kind: None,
            outcome: None,
            resume_provenance: Some(ResumeProvenance::LowBudgetStatusFollowUpConfirmation),
            resume_confirmation_source: None,
            resume_stop_reason: None,
            dominant_resume_stop_reason: None,
            dominant_resume_confirmation_source: None,
            dominant_resume_confirmation_control_kind: None,
            planner_rounds_consumed_min: None,
            planner_rounds_consumed_max: None,
            non_consuming_resumed_min: None,
            non_consuming_resumed_max: None,
            status_answer_min: None,
            status_answer_max: None,
            resumed_append_min: None,
            resumed_append_max: None,
            updated_after_ns: None,
            updated_before_ns: None,
            compare_updated_after_ns: None,
            compare_updated_before_ns: None,
            group_by: Vec::new(),
            bucket_size_ns: None,
            top_groups_limit: None,
            sort: PlanningTraceSort::Recent,
            offset: 0,
            limit: Some(10),
        });

        assert_eq!(result.total, 1);
        assert_eq!(result.returned, 1);
        assert_eq!(result.traces[0].trace_id.0, "trace-002");
        assert_eq!(
            result.traces[0].resume_provenance,
            Some(ResumeProvenance::LowBudgetStatusFollowUpConfirmation)
        );

        let history_based = record.query_planning_trace_summaries(&PlanningTraceQuery {
            path: None,
            plan_control_kind: None,
            outcome: None,
            resume_provenance: Some(ResumeProvenance::HistoryBasedStatusFollowUpConfirmation),
            resume_confirmation_source: None,
            resume_stop_reason: None,
            dominant_resume_stop_reason: None,
            dominant_resume_confirmation_source: None,
            dominant_resume_confirmation_control_kind: None,
            planner_rounds_consumed_min: None,
            planner_rounds_consumed_max: None,
            non_consuming_resumed_min: None,
            non_consuming_resumed_max: None,
            status_answer_min: None,
            status_answer_max: None,
            resumed_append_min: None,
            resumed_append_max: None,
            updated_after_ns: None,
            updated_before_ns: None,
            compare_updated_after_ns: None,
            compare_updated_before_ns: None,
            group_by: Vec::new(),
            bucket_size_ns: None,
            top_groups_limit: None,
            sort: PlanningTraceSort::Recent,
            offset: 0,
            limit: Some(10),
        });

        assert_eq!(history_based.total, 1);
        assert_eq!(history_based.returned, 1);
        assert_eq!(history_based.traces[0].trace_id.0, "trace-003");
        assert_eq!(
            history_based.traces[0].resume_provenance,
            Some(ResumeProvenance::HistoryBasedStatusFollowUpConfirmation)
        );
    }

    #[test]
    fn session_trace_query_filters_by_resume_confirmation_source() {
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: Vec::new(),
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-001".to_string()),
                    request: Some("continue".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: Some(ResumeProvenance::ExplicitContinue),
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 0,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-002".to_string()),
                    request: Some("go ahead".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: Some(ResumeProvenance::LowBudgetStatusFollowUpConfirmation),
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 20,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-003".to_string()),
                    request: Some("ok".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: Some(
                        ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                    ),
                    resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 30,
                },
            ],
        };

        let result = record.query_planning_trace_summaries(&PlanningTraceQuery {
            path: None,
            plan_control_kind: None,
            outcome: None,
            resume_provenance: None,
            resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
            resume_stop_reason: None,
            dominant_resume_stop_reason: None,
            dominant_resume_confirmation_source: None,
            dominant_resume_confirmation_control_kind: None,
            planner_rounds_consumed_min: None,
            planner_rounds_consumed_max: None,
            non_consuming_resumed_min: None,
            non_consuming_resumed_max: None,
            status_answer_min: None,
            status_answer_max: None,
            resumed_append_min: None,
            resumed_append_max: None,
            updated_after_ns: None,
            updated_before_ns: None,
            compare_updated_after_ns: None,
            compare_updated_before_ns: None,
            group_by: Vec::new(),
            bucket_size_ns: None,
            top_groups_limit: None,
            sort: PlanningTraceSort::Recent,
            offset: 0,
            limit: Some(10),
        });

        assert_eq!(result.total, 1);
        assert_eq!(result.returned, 1);
        assert_eq!(result.traces[0].trace_id.0, "trace-003");
        assert_eq!(
            result.traces[0].resume_confirmation_source,
            Some(ResumeConfirmationSource::HistoryBased)
        );
    }

    #[test]
    fn session_trace_query_filters_by_resume_stop_reason() {
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: Vec::new(),
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-001".to_string()),
                    request: Some("history stop".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedHistoryConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: Some(
                        ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                    ),
                    resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                    resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::HistoryBased,
                        control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    }),
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-002".to_string()),
                    request: Some("append stop".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: Some(ResumeProvenance::LowBudgetStatusFollowUpConfirmation),
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::LowBudget,
                        control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    }),
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 2,
                    event_count: 4,
                    last_updated_at_ns: 20,
                },
            ],
        };

        let result = record.query_planning_trace_summaries(&PlanningTraceQuery {
            path: None,
            plan_control_kind: None,
            outcome: None,
            resume_provenance: None,
            resume_confirmation_source: None,
            resume_stop_reason: Some(ResumeStopReason::RepeatedContinuationPreservingConfirmation),
            dominant_resume_stop_reason: None,
            dominant_resume_confirmation_source: None,
            dominant_resume_confirmation_control_kind: None,
            planner_rounds_consumed_min: None,
            planner_rounds_consumed_max: None,
            non_consuming_resumed_min: None,
            non_consuming_resumed_max: None,
            status_answer_min: None,
            status_answer_max: None,
            resumed_append_min: None,
            resumed_append_max: None,
            updated_after_ns: None,
            updated_before_ns: None,
            compare_updated_after_ns: None,
            compare_updated_before_ns: None,
            group_by: Vec::new(),
            bucket_size_ns: None,
            top_groups_limit: None,
            sort: PlanningTraceSort::Recent,
            offset: 0,
            limit: Some(10),
        });

        assert_eq!(result.total, 1);
        assert_eq!(result.returned, 1);
        assert_eq!(result.traces[0].trace_id.0, "trace-002");
        assert_eq!(
            result.traces[0].resume_stop_reason,
            Some(ResumeStopReason::RepeatedContinuationPreservingConfirmation)
        );
    }

    #[test]
    fn session_trace_query_filters_by_dominant_resume_stop_reason() {
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: Vec::new(),
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-001".to_string()),
                    request: Some("history stop".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedHistoryConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: Some(
                        ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                    ),
                    resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                    resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                    dominant_resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::HistoryBased,
                        control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    }),
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-002".to_string()),
                    request: Some("append stop".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: Some(ResumeProvenance::LowBudgetStatusFollowUpConfirmation),
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    dominant_resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::LowBudget,
                        control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    }),
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 2,
                    event_count: 4,
                    last_updated_at_ns: 20,
                },
            ],
        };

        let result = record.query_planning_trace_summaries(&PlanningTraceQuery {
            path: None,
            plan_control_kind: None,
            outcome: None,
            resume_provenance: None,
            resume_confirmation_source: None,
            resume_stop_reason: None,
            dominant_resume_stop_reason: Some(
                ResumeStopReason::RepeatedContinuationPreservingConfirmation,
            ),
            dominant_resume_confirmation_source: None,
            dominant_resume_confirmation_control_kind: None,
            planner_rounds_consumed_min: None,
            planner_rounds_consumed_max: None,
            non_consuming_resumed_min: None,
            non_consuming_resumed_max: None,
            status_answer_min: None,
            status_answer_max: None,
            resumed_append_min: None,
            resumed_append_max: None,
            updated_after_ns: None,
            updated_before_ns: None,
            compare_updated_after_ns: None,
            compare_updated_before_ns: None,
            group_by: Vec::new(),
            bucket_size_ns: None,
            top_groups_limit: None,
            sort: PlanningTraceSort::Recent,
            offset: 0,
            limit: Some(10),
        });

        assert_eq!(result.total, 1);
        assert_eq!(result.returned, 1);
        assert_eq!(result.traces[0].trace_id.0, "trace-002");
        assert_eq!(
            result.traces[0].dominant_resume_stop_reason,
            Some(ResumeStopReason::RepeatedContinuationPreservingConfirmation)
        );
    }

    #[test]
    fn session_trace_query_filters_by_dominant_resume_confirmation_pattern() {
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: Vec::new(),
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-001".to_string()),
                    request: Some("none".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: Some(ResumeProvenance::ExplicitContinue),
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 0,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-002".to_string()),
                    request: Some("low-budget".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedLowBudgetConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: Some(ResumeProvenance::LowBudgetStatusFollowUpConfirmation),
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::LowBudget,
                        control_kind: PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                    }),
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 20,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-003".to_string()),
                    request: Some("history".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedHistoryConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: Some(
                        ResumeProvenance::HistoryBasedStatusFollowUpConfirmation,
                    ),
                    resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::HistoryBased,
                        control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    }),
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 30,
                },
            ],
        };

        let result = record.query_planning_trace_summaries(&PlanningTraceQuery {
            path: None,
            plan_control_kind: None,
            outcome: None,
            resume_provenance: None,
            resume_confirmation_source: None,
            resume_stop_reason: None,
            dominant_resume_stop_reason: None,
            dominant_resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
            dominant_resume_confirmation_control_kind: Some(
                PlanControlKind::ResumedHistoryConfirmationFollowUp,
            ),
            planner_rounds_consumed_min: None,
            planner_rounds_consumed_max: None,
            non_consuming_resumed_min: None,
            non_consuming_resumed_max: None,
            status_answer_min: None,
            status_answer_max: None,
            resumed_append_min: None,
            resumed_append_max: None,
            updated_after_ns: None,
            updated_before_ns: None,
            compare_updated_after_ns: None,
            compare_updated_before_ns: None,
            group_by: Vec::new(),
            bucket_size_ns: None,
            top_groups_limit: None,
            sort: PlanningTraceSort::Recent,
            offset: 0,
            limit: Some(10),
        });

        assert_eq!(result.total, 1);
        assert_eq!(result.returned, 1);
        assert_eq!(result.traces[0].trace_id.0, "trace-003");
        assert_eq!(
            result.traces[0].dominant_resume_confirmation_pattern,
            Some(ResumeConfirmationPattern {
                source: ResumeConfirmationSource::HistoryBased,
                control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
            })
        );
    }

    #[tokio::test]
    async fn file_session_store_can_search_across_sessions() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let first_session = SessionId("session-a".to_string());
        let second_session = SessionId("session-b".to_string());
        let first_trace = PlanningTraceId("trace-a".to_string());
        let second_trace = PlanningTraceId("trace-b".to_string());

        for event in [
            ExecutionEvent::PlannerDecisionRecorded {
                trace_id: first_trace.clone(),
                turn_index: 1,
                preplanned: false,
                consumed_planner_round: true,
                non_consuming_resumed: false,
                request: "look up docs".to_string(),
                decision: PlanDecision {
                    path: PlannedExecutionPath::Knowledge,
                    instruction: Some("knowledge:docs".to_string()),
                    reason: "test".to_string(),
                    confidence: 0.9,
                    control: None,
                    payload: serde_json::json!({}),
                },
                planning_artifact: test_planning_artifact(&PlanDecision {
                    path: PlannedExecutionPath::Knowledge,
                    instruction: Some("knowledge:docs".to_string()),
                    reason: "test".to_string(),
                    confidence: 0.9,
                    control: None,
                    payload: serde_json::json!({}),
                }),
                control_plane_budget: test_control_plane_budget(),
            },
            ExecutionEvent::MessageMerged {
                trace_id: Some(first_trace),
                task_step_id: None,
                content: "knowledge result".to_string(),
            },
        ] {
            store.append(&first_session, &event).await.expect("append");
        }

        for event in [
            ExecutionEvent::PlannerDecisionRecorded {
                trace_id: second_trace.clone(),
                turn_index: 1,
                preplanned: false,
                consumed_planner_round: true,
                non_consuming_resumed: false,
                request: "run action".to_string(),
                decision: PlanDecision {
                    path: PlannedExecutionPath::Action,
                    instruction: Some("action:run:{}".to_string()),
                    reason: "test".to_string(),
                    confidence: 0.9,
                    control: None,
                    payload: serde_json::json!({}),
                },
                planning_artifact: test_planning_artifact(&PlanDecision {
                    path: PlannedExecutionPath::Action,
                    instruction: Some("action:run:{}".to_string()),
                    reason: "test".to_string(),
                    confidence: 0.9,
                    control: None,
                    payload: serde_json::json!({}),
                }),
                control_plane_budget: test_control_plane_budget(),
            },
            ExecutionEvent::MessageMerged {
                trace_id: Some(second_trace),
                task_step_id: None,
                content: "action result".to_string(),
            },
        ] {
            store.append(&second_session, &event).await.expect("append");
        }

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: Some(PlannedExecutionPath::Knowledge),
                plan_control_kind: None,
                outcome: Some("message_merged".to_string()),
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![PlanningTraceGroupBy::Path, PlanningTraceGroupBy::Outcome],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(result.total_sessions, 2);
        assert_eq!(result.matched_sessions, 1);
        assert_eq!(result.total, 1);
        assert_eq!(result.returned, 1);
        assert_eq!(result.traces[0].session_id, first_session);
        assert_eq!(
            result.traces[0].trace.path,
            Some(PlannedExecutionPath::Knowledge)
        );
        assert_eq!(result.stats.grouped_by.len(), 2);
        assert_eq!(result.stats.path_counts.get("knowledge"), Some(&1));
        assert_eq!(result.stats.outcome_counts.get("message_merged"), Some(&1));
        assert_eq!(result.stats.grouped_counts.get("path:knowledge"), Some(&1));
        assert_eq!(
            result.stats.grouped_counts.get("outcome:message_merged"),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn cross_session_recent_sort_prefers_newer_trace_timestamp() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());
        let older_session = SessionId("session-old".to_string());
        let newer_session = SessionId("session-new".to_string());
        let older_trace = PlanningTraceId("trace-old".to_string());
        let newer_trace = PlanningTraceId("trace-new".to_string());

        store
            .append(
                &older_session,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: older_trace,
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "old".to_string(),
                    decision: PlanDecision {
                        path: PlannedExecutionPath::Knowledge,
                        instruction: Some("knowledge:old".to_string()),
                        reason: "test".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    },
                    planning_artifact: test_planning_artifact(&PlanDecision {
                        path: PlannedExecutionPath::Knowledge,
                        instruction: Some("knowledge:old".to_string()),
                        reason: "test".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    }),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append old");

        tokio::time::sleep(std::time::Duration::from_millis(1)).await;

        store
            .append(
                &newer_session,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: newer_trace,
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "new".to_string(),
                    decision: PlanDecision {
                        path: PlannedExecutionPath::Knowledge,
                        instruction: Some("knowledge:new".to_string()),
                        reason: "test".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    },
                    planning_artifact: test_planning_artifact(&PlanDecision {
                        path: PlannedExecutionPath::Knowledge,
                        instruction: Some("knowledge:new".to_string()),
                        reason: "test".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    }),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append new");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: Some(PlannedExecutionPath::Knowledge),
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: Vec::new(),
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(result.traces.len(), 2);
        assert_eq!(result.traces[0].session_id, newer_session);
        assert!(
            result.traces[0].trace.last_updated_at_ns >= result.traces[1].trace.last_updated_at_ns
        );
    }

    #[test]
    fn session_trace_query_respects_update_window() {
        let record = SessionRecord {
            session_id: SessionId::new(),
            events: Vec::new(),
            active_events: Vec::new(),
            latest_snapshot: None,
            latest_compaction: None,
            planning_trace_summaries: vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-early".to_string()),
                    request: Some("early".to_string()),
                    path: Some(PlannedExecutionPath::Knowledge),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 0,
                    resume_count: 0,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 0,
                    status_answer_count: 0,
                    resumed_append_count: 0,
                    event_count: 1,
                    last_updated_at_ns: 100,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-late".to_string()),
                    request: Some("late".to_string()),
                    path: Some(PlannedExecutionPath::Knowledge),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 0,
                    resume_count: 0,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 1,
                    last_updated_at_ns: 300,
                },
            ],
        };

        let result = record.query_planning_trace_summaries(&PlanningTraceQuery {
            path: None,
            plan_control_kind: None,
            outcome: None,
            resume_provenance: None,
            resume_confirmation_source: None,
            resume_stop_reason: None,
            dominant_resume_stop_reason: None,
            dominant_resume_confirmation_source: None,
            dominant_resume_confirmation_control_kind: None,
            planner_rounds_consumed_min: None,
            planner_rounds_consumed_max: None,
            non_consuming_resumed_min: None,
            non_consuming_resumed_max: None,
            status_answer_min: None,
            status_answer_max: None,
            resumed_append_min: None,
            resumed_append_max: None,
            updated_after_ns: Some(200),
            updated_before_ns: Some(400),
            compare_updated_after_ns: None,
            compare_updated_before_ns: None,
            group_by: Vec::new(),
            bucket_size_ns: None,
            top_groups_limit: None,
            sort: PlanningTraceSort::Recent,
            offset: 0,
            limit: Some(10),
        });

        assert_eq!(result.total, 1);
        assert_eq!(result.traces[0].trace_id.0, "trace-late");
    }

    #[tokio::test]
    async fn aggregate_stats_support_time_buckets_and_top_n() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let specs = [
            (
                "session-a",
                "trace-a",
                PlannedExecutionPath::Knowledge,
                "message_merged",
                0u64,
            ),
            (
                "session-b",
                "trace-b",
                PlannedExecutionPath::Knowledge,
                "message_merged",
                1u64,
            ),
            (
                "session-c",
                "trace-c",
                PlannedExecutionPath::Action,
                "tool_failed",
                2u64,
            ),
        ];

        for (session_name, trace_name, path, outcome, delay_ms) in specs {
            if delay_ms > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
            }
            let session_id = SessionId(session_name.to_string());
            let trace_id = PlanningTraceId(trace_name.to_string());
            store
                .append(
                    &session_id,
                    &ExecutionEvent::PlannerDecisionRecorded {
                        trace_id: trace_id.clone(),
                        turn_index: 1,
                        preplanned: false,
                        consumed_planner_round: true,
                        non_consuming_resumed: false,
                        request: trace_name.to_string(),
                        decision: PlanDecision {
                            path: path.clone(),
                            instruction: Some("test".to_string()),
                            reason: "test".to_string(),
                            confidence: 0.9,
                            control: None,
                            payload: serde_json::json!({}),
                        },
                        planning_artifact: test_planning_artifact(&PlanDecision {
                            path: path.clone(),
                            instruction: Some("test".to_string()),
                            reason: "test".to_string(),
                            confidence: 0.9,
                            control: None,
                            payload: serde_json::json!({}),
                        }),
                        control_plane_budget: test_control_plane_budget(),
                    },
                )
                .await
                .expect("append planner decision");

            let follow_up = if outcome == "tool_failed" {
                ExecutionEvent::ToolCallFailed {
                    trace_id: Some(trace_id),
                    task_step_id: None,
                    call_id: xagents_core::ToolCallId::new(),
                    error: xagents_core::ToolError {
                        kind: xagents_core::ToolErrorKind::ExecutionFailed,
                        message: "boom".to_string(),
                    },
                }
            } else {
                ExecutionEvent::MessageMerged {
                    trace_id: Some(trace_id),
                    task_step_id: None,
                    content: "merged".to_string(),
                }
            };

            store
                .append(&session_id, &follow_up)
                .await
                .expect("append follow up");
        }

        let aggregate_query = PlanningTraceQuery {
            path: None,
            plan_control_kind: None,
            outcome: None,
            resume_provenance: None,
            resume_confirmation_source: None,
            resume_stop_reason: None,
            dominant_resume_stop_reason: None,
            dominant_resume_confirmation_source: None,
            dominant_resume_confirmation_control_kind: None,
            planner_rounds_consumed_min: None,
            planner_rounds_consumed_max: None,
            non_consuming_resumed_min: None,
            non_consuming_resumed_max: None,
            status_answer_min: None,
            status_answer_max: None,
            resumed_append_min: None,
            resumed_append_max: None,
            updated_after_ns: None,
            updated_before_ns: None,
            compare_updated_after_ns: None,
            compare_updated_before_ns: None,
            group_by: vec![PlanningTraceGroupBy::PathOutcome],
            bucket_size_ns: Some(5_000_000),
            top_groups_limit: Some(1),
            sort: PlanningTraceSort::Recent,
            offset: 0,
            limit: Some(10),
        };
        let result = store
            .search_planning_trace_summaries(&aggregate_query)
            .await
            .expect("search");

        assert_eq!(result.stats.top_groups_limit, Some(1));
        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::PathOutcome]
        );
        assert_eq!(result.stats.path_counts.len(), 1);
        assert_eq!(result.stats.path_counts.get("knowledge"), Some(&2));
        assert_eq!(result.stats.outcome_counts.len(), 1);
        assert_eq!(result.stats.outcome_counts.get("message_merged"), Some(&2));
        assert_eq!(result.stats.grouped_counts.len(), 1);
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("path:knowledge|outcome:message_merged"),
            Some(&2)
        );
        assert_eq!(result.stats.planner_rounds_consumed_total, 3);
        assert_eq!(result.stats.consuming_traces, 3);
        assert_eq!(result.stats.non_consuming_resumed_total, 0);
        assert_eq!(result.stats.non_consuming_resumed_traces, 0);
        assert_eq!(result.stats.status_answer_total, 0);
        assert_eq!(result.stats.status_answer_traces, 0);
        assert!(!result.stats.time_buckets.is_empty());

        let mut zero_bucket_query = aggregate_query;
        zero_bucket_query.bucket_size_ns = Some(0);
        let zero_bucket_result = store
            .search_planning_trace_summaries(&zero_bucket_query)
            .await
            .expect("zero bucket search should not panic");
        assert!(zero_bucket_result.stats.time_buckets.is_empty());
    }

    #[tokio::test]
    async fn search_supports_compare_window_deltas() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let baseline_session = SessionId("session-baseline".to_string());
        let current_session = SessionId("session-current".to_string());

        store
            .append(
                &baseline_session,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-baseline".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "baseline".to_string(),
                    decision: PlanDecision {
                        path: PlannedExecutionPath::Knowledge,
                        instruction: Some("knowledge:baseline".to_string()),
                        reason: "test".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    },
                    planning_artifact: test_planning_artifact(&PlanDecision {
                        path: PlannedExecutionPath::Knowledge,
                        instruction: Some("knowledge:baseline".to_string()),
                        reason: "test".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    }),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append baseline");
        store
            .append(
                &baseline_session,
                &ExecutionEvent::TaskQueueRecorded {
                    trace_id: Some(PlanningTraceId("trace-baseline".to_string())),
                    turn_index: 1,
                    preplanned: false,
                    queue_update_action: QueueUpdateAction::Resume,
                    resume_provenance: Some(ResumeProvenance::ExplicitContinue),
                    resume_confirmation_source: None,
                    plan_control_kind: None,
                    resume_stop_reason: None,
                    queue: TaskQueue { steps: vec![] },
                    goal: "resume baseline".to_string(),
                    done_condition: "done".to_string(),
                    replan_reason: "test".to_string(),
                },
            )
            .await
            .expect("append baseline resume");

        let baseline_ns = store
            .resume(&baseline_session)
            .await
            .expect("resume baseline")
            .planning_trace_summaries[0]
            .last_updated_at_ns;

        tokio::time::sleep(std::time::Duration::from_millis(2)).await;

        store
            .append(
                &current_session,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-current".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "current".to_string(),
                    decision: PlanDecision {
                        path: PlannedExecutionPath::Action,
                        instruction: Some("action:current:{}".to_string()),
                        reason: "test".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    },
                    planning_artifact: test_planning_artifact(&PlanDecision {
                        path: PlannedExecutionPath::Action,
                        instruction: Some("action:current:{}".to_string()),
                        reason: "test".to_string(),
                        confidence: 0.9,
                        control: None,
                        payload: serde_json::json!({}),
                    }),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append current");
        store
            .append(
                &current_session,
                &ExecutionEvent::TaskQueueRecorded {
                    trace_id: Some(PlanningTraceId("trace-current".to_string())),
                    turn_index: 1,
                    preplanned: false,
                    queue_update_action: QueueUpdateAction::Resume,
                    resume_provenance: Some(ResumeProvenance::LowBudgetStatusFollowUpConfirmation),
                    resume_confirmation_source: None,
                    plan_control_kind: None,
                    resume_stop_reason: None,
                    queue: TaskQueue { steps: vec![] },
                    goal: "resume current".to_string(),
                    done_condition: "done".to_string(),
                    replan_reason: "test".to_string(),
                },
            )
            .await
            .expect("append current resume");

        let current_ns = store
            .resume(&current_session)
            .await
            .expect("resume current")
            .planning_trace_summaries[0]
            .last_updated_at_ns;

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: Some(current_ns.saturating_sub(1)),
                updated_before_ns: Some(current_ns + 1),
                compare_updated_after_ns: Some(baseline_ns.saturating_sub(1)),
                compare_updated_before_ns: Some(baseline_ns + 1),
                group_by: vec![PlanningTraceGroupBy::Path],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        let comparison = result.comparison.expect("comparison should exist");
        assert_eq!(
            comparison.baseline_stats.path_counts.get("knowledge"),
            Some(&1)
        );
        assert_eq!(
            comparison
                .baseline_stats
                .resume_provenance_counts
                .get("ExplicitContinue"),
            Some(&1)
        );
        assert_eq!(
            comparison
                .baseline_stats
                .resume_confirmation_source_counts
                .get("LowBudget"),
            None
        );
        assert_eq!(
            result
                .stats
                .resume_provenance_counts
                .get("LowBudgetStatusFollowUpConfirmation"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .resume_confirmation_source_counts
                .get("LowBudget"),
            Some(&1)
        );
        assert_eq!(
            comparison.resume_provenance_deltas.get("ExplicitContinue"),
            Some(&-1)
        );
        assert_eq!(
            comparison
                .resume_provenance_deltas
                .get("LowBudgetStatusFollowUpConfirmation"),
            Some(&1)
        );
        assert_eq!(
            comparison
                .resume_confirmation_source_deltas
                .get("LowBudget"),
            Some(&1)
        );
        assert_eq!(
            comparison
                .baseline_stats
                .resumed_append_state_counts
                .get("none"),
            Some(&1)
        );
        assert_eq!(comparison.resumed_append_state_deltas.get("none"), Some(&0));
        assert_eq!(comparison.resumed_append_state_deltas.get("single"), None);
        assert_eq!(comparison.path_deltas.get("action"), Some(&1));
        assert_eq!(comparison.path_deltas.get("knowledge"), Some(&-1));
        assert_eq!(comparison.grouped_deltas.get("path:action"), Some(&1));
        assert_eq!(comparison.grouped_deltas.get("path:knowledge"), Some(&-1));
    }

    #[tokio::test]
    async fn search_supports_plan_control_kind_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_one = SessionId("session-one".to_string());
        let session_two = SessionId("session-two".to_string());

        let frontloaded_decision = PlanDecision {
            path: PlannedExecutionPath::Knowledge,
            instruction: Some("knowledge:one".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::FrontloadedFollowUp,
                frontloaded: true,
                follow_up_goal: Some("wrap up".to_string()),
                delegation_result_kind: None,
                confirmation_source: None,
                status_answer_count: None,
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({}),
        };
        let delegation_decision = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("delegate".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::DelegationStep,
                frontloaded: false,
                follow_up_goal: None,
                delegation_result_kind: None,
                confirmation_source: None,
                status_answer_count: None,
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({}),
        };

        store
            .append(
                &session_one,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-one".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "frontloaded".to_string(),
                    decision: frontloaded_decision.clone(),
                    planning_artifact: test_planning_artifact(&frontloaded_decision),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append one");

        store
            .append(
                &session_two,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-two".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "delegation".to_string(),
                    decision: delegation_decision.clone(),
                    planning_artifact: test_planning_artifact(&delegation_decision),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append two");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![PlanningTraceGroupBy::PlanControlKind],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::PlanControlKind]
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("plan_control_kind:FrontloadedFollowUp"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("plan_control_kind:DelegationStep"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .plan_control_kind_counts
                .get("FrontloadedFollowUp"),
            Some(&1)
        );
        assert_eq!(
            result.stats.plan_control_kind_counts.get("DelegationStep"),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_resume_stop_reason_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_one = SessionId("session-one".to_string());
        let session_two = SessionId("session-two".to_string());

        let history_stop = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("history-stop".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                frontloaded: true,
                follow_up_goal: Some("wrap up".to_string()),
                delegation_result_kind: None,
                confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                status_answer_count: Some(1),
                resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
            }),
            payload: serde_json::json!({}),
        };
        let repeated_append_stop = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("append-stop".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                frontloaded: true,
                follow_up_goal: Some("finish".to_string()),
                delegation_result_kind: None,
                confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                status_answer_count: Some(1),
                resume_stop_reason: Some(
                    ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                ),
            }),
            payload: serde_json::json!({}),
        };

        store
            .append(
                &session_one,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-one".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "history stop".to_string(),
                    decision: history_stop.clone(),
                    planning_artifact: test_planning_artifact(&history_stop),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append one");

        store
            .append(
                &session_two,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-two".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "append stop".to_string(),
                    decision: repeated_append_stop.clone(),
                    planning_artifact: test_planning_artifact(&repeated_append_stop),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append two");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![PlanningTraceGroupBy::ResumeStopReason],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::ResumeStopReason]
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("resume_stop_reason:HistoryBasedConfirmation"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("resume_stop_reason:RepeatedContinuationPreservingConfirmation",),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .resume_stop_reason_counts
                .get("HistoryBasedConfirmation"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .resume_stop_reason_counts
                .get("RepeatedContinuationPreservingConfirmation"),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_dominant_resume_stop_reason_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_one = SessionId("session-one".to_string());
        let session_two = SessionId("session-two".to_string());

        store
            .append(
                &session_one,
                &ExecutionEvent::CoordinatorObservationRecorded {
                    trace_id: Some(PlanningTraceId("trace-one".to_string())),
                    task_step_id: None,
                    turn_index: 1,
                    preplanned: false,
                    non_consuming_resumed: true,
                    observation: PlannerObservation::ResumedInput {
                        memory_present: true,
                        active_event_count: 4,
                        prior_turns_completed: 2,
                        status_answer_count: 1,
                        resume_provenance_history: vec![],
                        resume_confirmation_source_history: vec![],
                        plan_control_kind_history: vec![],
                        dominant_resume_confirmation_pattern: None,
                        dominant_resume_stop_reason: Some(
                            ResumeStopReason::HistoryBasedConfirmation,
                        ),
                        resumed_append_state: xagents_core::ResumedAppendState::None,
                    },
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append one");

        store
            .append(
                &session_two,
                &ExecutionEvent::CoordinatorObservationRecorded {
                    trace_id: Some(PlanningTraceId("trace-two".to_string())),
                    task_step_id: None,
                    turn_index: 1,
                    preplanned: false,
                    non_consuming_resumed: true,
                    observation: PlannerObservation::ResumedInput {
                        memory_present: true,
                        active_event_count: 5,
                        prior_turns_completed: 3,
                        status_answer_count: 2,
                        resume_provenance_history: vec![],
                        resume_confirmation_source_history: vec![],
                        plan_control_kind_history: vec![],
                        dominant_resume_confirmation_pattern: None,
                        dominant_resume_stop_reason: Some(
                            ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                        ),
                        resumed_append_state: xagents_core::ResumedAppendState::Multiple,
                    },
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append two");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![PlanningTraceGroupBy::DominantResumeStopReason],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::DominantResumeStopReason]
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("dominant_resume_stop_reason:HistoryBasedConfirmation"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("dominant_resume_stop_reason:RepeatedContinuationPreservingConfirmation",),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .dominant_resume_stop_reason_counts
                .get("HistoryBasedConfirmation"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .dominant_resume_stop_reason_counts
                .get("RepeatedContinuationPreservingConfirmation"),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_composite_plan_control_kind_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_one = SessionId("session-one".to_string());
        let session_two = SessionId("session-two".to_string());

        let frontloaded_knowledge = PlanDecision {
            path: PlannedExecutionPath::Knowledge,
            instruction: Some("knowledge:one".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::FrontloadedFollowUp,
                frontloaded: true,
                follow_up_goal: Some("wrap up".to_string()),
                delegation_result_kind: None,
                confirmation_source: None,
                status_answer_count: None,
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({}),
        };
        let delegation_failed = PlanDecision {
            path: PlannedExecutionPath::Action,
            instruction: Some("delegate".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::DelegationStep,
                frontloaded: false,
                follow_up_goal: None,
                delegation_result_kind: None,
                confirmation_source: None,
                status_answer_count: None,
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({}),
        };

        store
            .append(
                &session_one,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-one".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "frontloaded".to_string(),
                    decision: frontloaded_knowledge.clone(),
                    planning_artifact: test_planning_artifact(&frontloaded_knowledge),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append one");
        store
            .append(
                &session_one,
                &ExecutionEvent::MessageMerged {
                    trace_id: Some(PlanningTraceId("trace-one".to_string())),
                    task_step_id: None,
                    content: "ok".to_string(),
                },
            )
            .await
            .expect("append one merge");

        store
            .append(
                &session_two,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-two".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "delegation".to_string(),
                    decision: delegation_failed.clone(),
                    planning_artifact: test_planning_artifact(&delegation_failed),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append two");
        store
            .append(
                &session_two,
                &ExecutionEvent::ToolCallFailed {
                    trace_id: Some(PlanningTraceId("trace-two".to_string())),
                    task_step_id: None,
                    call_id: ToolCallId("call-1".to_string()),
                    error: xagents_core::ToolError {
                        kind: xagents_core::ToolErrorKind::ExecutionFailed,
                        message: "failed".to_string(),
                    },
                },
            )
            .await
            .expect("append two failure");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![
                    PlanningTraceGroupBy::PathPlanControlKind,
                    PlanningTraceGroupBy::OutcomePlanControlKind,
                ],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![
                PlanningTraceGroupBy::PathPlanControlKind,
                PlanningTraceGroupBy::OutcomePlanControlKind,
            ]
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("path:knowledge|plan_control_kind:FrontloadedFollowUp"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("path:action|plan_control_kind:DelegationStep"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("outcome:message_merged|plan_control_kind:FrontloadedFollowUp"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("outcome:tool_failed|plan_control_kind:DelegationStep"),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_three_way_plan_control_kind_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_one = SessionId("session-one".to_string());
        let session_two = SessionId("session-two".to_string());

        let frontloaded_knowledge = PlanDecision {
            path: PlannedExecutionPath::Knowledge,
            instruction: Some("knowledge:one".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::FrontloadedFollowUp,
                frontloaded: true,
                follow_up_goal: Some("wrap up".to_string()),
                delegation_result_kind: None,
                confirmation_source: None,
                status_answer_count: None,
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({}),
        };
        let delegation_failed = PlanDecision {
            path: PlannedExecutionPath::Action,
            instruction: Some("delegate".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::DelegationStep,
                frontloaded: false,
                follow_up_goal: None,
                delegation_result_kind: None,
                confirmation_source: None,
                status_answer_count: None,
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({}),
        };

        store
            .append(
                &session_one,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-one".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "frontloaded".to_string(),
                    decision: frontloaded_knowledge.clone(),
                    planning_artifact: test_planning_artifact(&frontloaded_knowledge),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append one");
        store
            .append(
                &session_one,
                &ExecutionEvent::MessageMerged {
                    trace_id: Some(PlanningTraceId("trace-one".to_string())),
                    task_step_id: None,
                    content: "ok".to_string(),
                },
            )
            .await
            .expect("append one merge");

        store
            .append(
                &session_two,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-two".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "delegation".to_string(),
                    decision: delegation_failed.clone(),
                    planning_artifact: test_planning_artifact(&delegation_failed),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append two");
        store
            .append(
                &session_two,
                &ExecutionEvent::ToolCallFailed {
                    trace_id: Some(PlanningTraceId("trace-two".to_string())),
                    task_step_id: None,
                    call_id: ToolCallId("call-1".to_string()),
                    error: xagents_core::ToolError {
                        kind: xagents_core::ToolErrorKind::ExecutionFailed,
                        message: "failed".to_string(),
                    },
                },
            )
            .await
            .expect("append two failure");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![PlanningTraceGroupBy::PathOutcomePlanControlKind],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::PathOutcomePlanControlKind]
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("path:knowledge|outcome:message_merged|plan_control_kind:FrontloadedFollowUp"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("path:action|outcome:tool_failed|plan_control_kind:DelegationStep"),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_resume_confirmation_source_plan_control_kind_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_one = SessionId("session-one".to_string());
        let session_two = SessionId("session-two".to_string());

        let history_frontloaded = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("ok".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                frontloaded: true,
                follow_up_goal: Some(
                    "finish the resumed confirmation flow and stop cleanly".to_string(),
                ),
                delegation_result_kind: None,
                confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                status_answer_count: Some(2),
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({}),
        };
        let low_budget_frontloaded = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("ok".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                frontloaded: true,
                follow_up_goal: Some("finish the resumed confirmation flow".to_string()),
                delegation_result_kind: None,
                confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                status_answer_count: Some(2),
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({}),
        };

        store
            .append(
                &session_one,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-one".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "history".to_string(),
                    decision: history_frontloaded.clone(),
                    planning_artifact: test_planning_artifact(&history_frontloaded),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append one");

        store
            .append(
                &session_two,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-two".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "low-budget".to_string(),
                    decision: low_budget_frontloaded.clone(),
                    planning_artifact: test_planning_artifact(&low_budget_frontloaded),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append two");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![PlanningTraceGroupBy::ResumeConfirmationSourcePlanControlKind],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::ResumeConfirmationSourcePlanControlKind]
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get(
                    "resume_confirmation_source:HistoryBased|plan_control_kind:ResumedHistoryConfirmationFollowUp"
                ),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get(
                    "resume_confirmation_source:LowBudget|plan_control_kind:ResumedLowBudgetConfirmationFollowUp"
                ),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_dominant_resume_confirmation_pattern_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_one = SessionId("session-one".to_string());
        let session_two = SessionId("session-two".to_string());

        let history_frontloaded = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("ok".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                frontloaded: true,
                follow_up_goal: Some(
                    "finish the resumed confirmation flow and stop cleanly".to_string(),
                ),
                delegation_result_kind: None,
                confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                status_answer_count: Some(2),
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({}),
        };
        let low_budget_frontloaded = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("ok".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                frontloaded: true,
                follow_up_goal: Some("finish the resumed confirmation flow".to_string()),
                delegation_result_kind: None,
                confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                status_answer_count: Some(2),
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({}),
        };

        store
            .append(
                &session_one,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-one".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "history".to_string(),
                    decision: history_frontloaded.clone(),
                    planning_artifact: test_planning_artifact(&history_frontloaded),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append one");

        store
            .append(
                &session_two,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-two".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "low-budget".to_string(),
                    decision: low_budget_frontloaded.clone(),
                    planning_artifact: test_planning_artifact(&low_budget_frontloaded),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append two");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![PlanningTraceGroupBy::DominantResumeConfirmationPattern],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::DominantResumeConfirmationPattern]
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get(
                    "dominant_resume_confirmation_pattern:source:HistoryBased|control_kind:ResumedHistoryConfirmationFollowUp"
                ),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get(
                    "dominant_resume_confirmation_pattern:source:LowBudget|control_kind:ResumedLowBudgetConfirmationFollowUp"
                ),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_resume_stop_reason_dominant_pattern_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_id = SessionId("session-stop-reason-dominant-pattern".to_string());
        fs::create_dir_all(dir.path().join("trace-summaries"))
            .await
            .expect("trace summaries dir");

        fs::write(
            store
                .trace_summaries_path(&session_id)
                .expect("trace summaries path"),
            serde_json::to_vec_pretty(&vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-history".to_string()),
                    request: Some("history".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedHistoryConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                    resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::HistoryBased,
                        control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    }),
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-repeated".to_string()),
                    request: Some("repeated".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::LowBudget,
                        control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    }),
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 2,
                    event_count: 5,
                    last_updated_at_ns: 20,
                },
            ])
            .expect("serialize summaries"),
        )
        .await
        .expect("write summaries");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![
                    PlanningTraceGroupBy::ResumeStopReasonDominantResumeConfirmationPattern,
                ],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::ResumeStopReasonDominantResumeConfirmationPattern]
        );
        assert_eq!(
            result.stats.grouped_counts.get(
                "resume_stop_reason:HistoryBasedConfirmation|dominant_resume_confirmation_pattern:source:HistoryBased|control_kind:ResumedHistoryConfirmationFollowUp"
            ),
            Some(&1)
        );
        assert_eq!(
            result.stats.grouped_counts.get(
                "resume_stop_reason:RepeatedContinuationPreservingConfirmation|dominant_resume_confirmation_pattern:source:LowBudget|control_kind:ResumedResumeConfirmationFollowUp"
            ),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_outcome_resume_stop_reason_dominant_pattern_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_id = SessionId("session-outcome-stop-reason-dominant-pattern".to_string());
        fs::create_dir_all(dir.path().join("trace-summaries"))
            .await
            .expect("trace summaries dir");

        fs::write(
            store
                .trace_summaries_path(&session_id)
                .expect("trace summaries path"),
            serde_json::to_vec_pretty(&vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-history".to_string()),
                    request: Some("history".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedHistoryConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                    resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::HistoryBased,
                        control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    }),
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-repeated".to_string()),
                    request: Some("repeated".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("status_answered".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::LowBudget,
                        control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    }),
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 2,
                    event_count: 5,
                    last_updated_at_ns: 20,
                },
            ])
            .expect("serialize summaries"),
        )
        .await
        .expect("write summaries");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![
                    PlanningTraceGroupBy::OutcomeResumeStopReasonDominantResumeConfirmationPattern,
                ],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::OutcomeResumeStopReasonDominantResumeConfirmationPattern]
        );
        assert_eq!(
            result.stats.grouped_counts.get(
                "outcome:message_merged|resume_stop_reason:HistoryBasedConfirmation|dominant_resume_confirmation_pattern:source:HistoryBased|control_kind:ResumedHistoryConfirmationFollowUp"
            ),
            Some(&1)
        );
        assert_eq!(
            result.stats.grouped_counts.get(
                "outcome:status_answered|resume_stop_reason:RepeatedContinuationPreservingConfirmation|dominant_resume_confirmation_pattern:source:LowBudget|control_kind:ResumedResumeConfirmationFollowUp"
            ),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_path_dominant_resume_confirmation_pattern_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_one = SessionId("session-one".to_string());
        let session_two = SessionId("session-two".to_string());

        let history_frontloaded = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("ok".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                frontloaded: true,
                follow_up_goal: Some(
                    "finish the resumed confirmation flow and stop cleanly".to_string(),
                ),
                delegation_result_kind: None,
                confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                status_answer_count: Some(2),
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({}),
        };
        let low_budget_frontloaded = PlanDecision {
            path: PlannedExecutionPath::Knowledge,
            instruction: Some("ok".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                frontloaded: true,
                follow_up_goal: Some("finish the resumed confirmation flow".to_string()),
                delegation_result_kind: None,
                confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                status_answer_count: Some(2),
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({}),
        };

        store
            .append(
                &session_one,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-one".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "history".to_string(),
                    decision: history_frontloaded.clone(),
                    planning_artifact: test_planning_artifact(&history_frontloaded),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append one");

        store
            .append(
                &session_two,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-two".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "low-budget".to_string(),
                    decision: low_budget_frontloaded.clone(),
                    planning_artifact: test_planning_artifact(&low_budget_frontloaded),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append two");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![PlanningTraceGroupBy::PathDominantResumeConfirmationPattern],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::PathDominantResumeConfirmationPattern]
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get(
                    "path:model|dominant_resume_confirmation_pattern:source:HistoryBased|control_kind:ResumedHistoryConfirmationFollowUp"
                ),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get(
                    "path:knowledge|dominant_resume_confirmation_pattern:source:LowBudget|control_kind:ResumedLowBudgetConfirmationFollowUp"
                ),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_outcome_dominant_resume_confirmation_pattern_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_one = SessionId("session-one".to_string());
        let session_two = SessionId("session-two".to_string());

        let history_frontloaded = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("ok".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                frontloaded: true,
                follow_up_goal: Some(
                    "finish the resumed confirmation flow and stop cleanly".to_string(),
                ),
                delegation_result_kind: None,
                confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                status_answer_count: Some(2),
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({}),
        };
        let low_budget_frontloaded = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("ok".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                frontloaded: true,
                follow_up_goal: Some("finish the resumed confirmation flow".to_string()),
                delegation_result_kind: None,
                confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                status_answer_count: Some(2),
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({}),
        };

        store
            .append(
                &session_one,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-one".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "history".to_string(),
                    decision: history_frontloaded.clone(),
                    planning_artifact: test_planning_artifact(&history_frontloaded),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append one");
        store
            .append(
                &session_one,
                &ExecutionEvent::MessageMerged {
                    trace_id: Some(PlanningTraceId("trace-one".to_string())),
                    task_step_id: None,
                    content: "history merged".to_string(),
                },
            )
            .await
            .expect("append one merge");

        store
            .append(
                &session_two,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-two".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "low-budget".to_string(),
                    decision: low_budget_frontloaded.clone(),
                    planning_artifact: test_planning_artifact(&low_budget_frontloaded),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append two");
        store
            .append(
                &session_two,
                &ExecutionEvent::StatusAnswerRecorded {
                    trace_id: Some(PlanningTraceId("trace-two".to_string())),
                    task_step_id: None,
                    content: "still active".to_string(),
                    source: xagents_core::StatusAnswerSource::Memory,
                },
            )
            .await
            .expect("append two status");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![PlanningTraceGroupBy::OutcomeDominantResumeConfirmationPattern],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::OutcomeDominantResumeConfirmationPattern]
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get(
                    "outcome:message_merged|dominant_resume_confirmation_pattern:source:HistoryBased|control_kind:ResumedHistoryConfirmationFollowUp"
                ),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get(
                    "outcome:status_answered|dominant_resume_confirmation_pattern:source:LowBudget|control_kind:ResumedLowBudgetConfirmationFollowUp"
                ),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_path_outcome_dominant_resume_confirmation_pattern_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_one = SessionId("session-one".to_string());
        let session_two = SessionId("session-two".to_string());

        let history_frontloaded = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("ok".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                frontloaded: true,
                follow_up_goal: Some(
                    "finish the resumed confirmation flow and stop cleanly".to_string(),
                ),
                delegation_result_kind: None,
                confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                status_answer_count: Some(2),
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({}),
        };
        let low_budget_frontloaded = PlanDecision {
            path: PlannedExecutionPath::Knowledge,
            instruction: Some("ok".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                frontloaded: true,
                follow_up_goal: Some("finish the resumed confirmation flow".to_string()),
                delegation_result_kind: None,
                confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                status_answer_count: Some(2),
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({}),
        };

        store
            .append(
                &session_one,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-one".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "history".to_string(),
                    decision: history_frontloaded.clone(),
                    planning_artifact: test_planning_artifact(&history_frontloaded),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append one");
        store
            .append(
                &session_one,
                &ExecutionEvent::MessageMerged {
                    trace_id: Some(PlanningTraceId("trace-one".to_string())),
                    task_step_id: None,
                    content: "history merged".to_string(),
                },
            )
            .await
            .expect("append one merge");

        store
            .append(
                &session_two,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-two".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "low-budget".to_string(),
                    decision: low_budget_frontloaded.clone(),
                    planning_artifact: test_planning_artifact(&low_budget_frontloaded),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append two");
        store
            .append(
                &session_two,
                &ExecutionEvent::StatusAnswerRecorded {
                    trace_id: Some(PlanningTraceId("trace-two".to_string())),
                    task_step_id: None,
                    content: "still active".to_string(),
                    source: xagents_core::StatusAnswerSource::Memory,
                },
            )
            .await
            .expect("append two status");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![PlanningTraceGroupBy::PathOutcomeDominantResumeConfirmationPattern],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::PathOutcomeDominantResumeConfirmationPattern]
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get(
                    "path:model|outcome:message_merged|dominant_resume_confirmation_pattern:source:HistoryBased|control_kind:ResumedHistoryConfirmationFollowUp"
                ),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get(
                    "path:knowledge|outcome:status_answered|dominant_resume_confirmation_pattern:source:LowBudget|control_kind:ResumedLowBudgetConfirmationFollowUp"
                ),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_path_outcome_resume_stop_reason_dominant_pattern_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_id = SessionId("session-path-outcome-stop-reason-dominant-pattern".to_string());
        fs::create_dir_all(dir.path().join("trace-summaries"))
            .await
            .expect("trace summaries dir");

        fs::write(
            store
                .trace_summaries_path(&session_id)
                .expect("trace summaries path"),
            serde_json::to_vec_pretty(&vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-history".to_string()),
                    request: Some("history".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedHistoryConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                    resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::HistoryBased,
                        control_kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                    }),
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-repeated".to_string()),
                    request: Some("repeated".to_string()),
                    path: Some(PlannedExecutionPath::Knowledge),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("status_answered".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                        source: ResumeConfirmationSource::LowBudget,
                        control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
                    }),
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 2,
                    event_count: 5,
                    last_updated_at_ns: 20,
                },
            ])
            .expect("serialize summaries"),
        )
        .await
        .expect("write summaries");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![
                    PlanningTraceGroupBy::PathOutcomeResumeStopReasonDominantResumeConfirmationPattern,
                ],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![
                PlanningTraceGroupBy::PathOutcomeResumeStopReasonDominantResumeConfirmationPattern
            ]
        );
        assert_eq!(
            result.stats.grouped_counts.get(
                "path:model|outcome:message_merged|resume_stop_reason:HistoryBasedConfirmation|dominant_resume_confirmation_pattern:source:HistoryBased|control_kind:ResumedHistoryConfirmationFollowUp"
            ),
            Some(&1)
        );
        assert_eq!(
            result.stats.grouped_counts.get(
                "path:knowledge|outcome:status_answered|resume_stop_reason:RepeatedContinuationPreservingConfirmation|dominant_resume_confirmation_pattern:source:LowBudget|control_kind:ResumedResumeConfirmationFollowUp"
            ),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_path_resume_confirmation_source_plan_control_kind_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_one = SessionId("session-one".to_string());
        let session_two = SessionId("session-two".to_string());

        let history_frontloaded = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("ok".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                frontloaded: true,
                follow_up_goal: Some(
                    "finish the resumed confirmation flow and stop cleanly".to_string(),
                ),
                delegation_result_kind: None,
                confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                status_answer_count: Some(2),
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({}),
        };
        let low_budget_frontloaded = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("ok".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                frontloaded: true,
                follow_up_goal: Some("finish the resumed confirmation flow".to_string()),
                delegation_result_kind: None,
                confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                status_answer_count: Some(2),
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({}),
        };

        store
            .append(
                &session_one,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-one".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "history".to_string(),
                    decision: history_frontloaded.clone(),
                    planning_artifact: test_planning_artifact(&history_frontloaded),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append one");

        store
            .append(
                &session_two,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-two".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "low-budget".to_string(),
                    decision: low_budget_frontloaded.clone(),
                    planning_artifact: test_planning_artifact(&low_budget_frontloaded),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append two");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![PlanningTraceGroupBy::PathResumeConfirmationSourcePlanControlKind],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::PathResumeConfirmationSourcePlanControlKind]
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get(
                    "path:model|resume_confirmation_source:HistoryBased|plan_control_kind:ResumedHistoryConfirmationFollowUp"
                ),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get(
                    "path:model|resume_confirmation_source:LowBudget|plan_control_kind:ResumedLowBudgetConfirmationFollowUp"
                ),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_outcome_resume_confirmation_source_plan_control_kind_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_one = SessionId("session-one".to_string());
        let session_two = SessionId("session-two".to_string());

        let history_frontloaded = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("ok".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::ResumedHistoryConfirmationFollowUp,
                frontloaded: true,
                follow_up_goal: Some(
                    "finish the resumed confirmation flow and stop cleanly".to_string(),
                ),
                delegation_result_kind: None,
                confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                status_answer_count: Some(2),
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({}),
        };
        let low_budget_frontloaded = PlanDecision {
            path: PlannedExecutionPath::Model,
            instruction: Some("ok".to_string()),
            reason: "test".to_string(),
            confidence: 0.9,
            control: Some(PlanControlMetadata {
                kind: PlanControlKind::ResumedLowBudgetConfirmationFollowUp,
                frontloaded: true,
                follow_up_goal: Some("finish the resumed confirmation flow".to_string()),
                delegation_result_kind: None,
                confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                status_answer_count: Some(2),
                resume_stop_reason: None,
            }),
            payload: serde_json::json!({}),
        };

        store
            .append(
                &session_one,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-one".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "history".to_string(),
                    decision: history_frontloaded.clone(),
                    planning_artifact: test_planning_artifact(&history_frontloaded),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append one");
        store
            .append(
                &session_one,
                &ExecutionEvent::MessageMerged {
                    trace_id: Some(PlanningTraceId("trace-one".to_string())),
                    task_step_id: None,
                    content: "history merged".to_string(),
                },
            )
            .await
            .expect("append one merge");

        store
            .append(
                &session_two,
                &ExecutionEvent::PlannerDecisionRecorded {
                    trace_id: PlanningTraceId("trace-two".to_string()),
                    turn_index: 1,
                    preplanned: false,
                    consumed_planner_round: true,
                    non_consuming_resumed: false,
                    request: "low-budget".to_string(),
                    decision: low_budget_frontloaded.clone(),
                    planning_artifact: test_planning_artifact(&low_budget_frontloaded),
                    control_plane_budget: test_control_plane_budget(),
                },
            )
            .await
            .expect("append two");
        store
            .append(
                &session_two,
                &ExecutionEvent::MessageMerged {
                    trace_id: Some(PlanningTraceId("trace-two".to_string())),
                    task_step_id: None,
                    content: "low budget merged".to_string(),
                },
            )
            .await
            .expect("append two merge");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![
                    PlanningTraceGroupBy::OutcomeResumeConfirmationSourcePlanControlKind,
                ],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::OutcomeResumeConfirmationSourcePlanControlKind]
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get(
                    "outcome:message_merged|resume_confirmation_source:HistoryBased|plan_control_kind:ResumedHistoryConfirmationFollowUp"
                ),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get(
                    "outcome:message_merged|resume_confirmation_source:LowBudget|plan_control_kind:ResumedLowBudgetConfirmationFollowUp"
            ),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_reports_resumed_append_aggregate_stats() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let low = SessionId("session-low-append".to_string());
        let high = SessionId("session-high-append".to_string());

        fs::create_dir_all(dir.path().join("trace-summaries"))
            .await
            .expect("trace summaries dir");

        fs::write(
            store
                .trace_summaries_path(&low)
                .expect("trace summaries path"),
            serde_json::to_vec_pretty(&vec![PlanningTraceSummary {
                trace_id: PlanningTraceId("trace-low".to_string()),
                request: Some("low".to_string()),
                path: Some(PlannedExecutionPath::Model),
                plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                instruction: None,
                outcome: Some("message_merged".to_string()),
                observation_count: 1,
                resume_count: 1,
                resume_provenance: None,
                resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_pattern: None,
                planner_rounds_consumed: 0,
                non_consuming_resumed_count: 1,
                status_answer_count: 1,
                resumed_append_count: 1,
                event_count: 3,
                last_updated_at_ns: 10,
            }])
            .expect("serialize low summary"),
        )
        .await
        .expect("write low summary");

        fs::write(
            store
                .trace_summaries_path(&high)
                .expect("trace summaries path"),
            serde_json::to_vec_pretty(&vec![PlanningTraceSummary {
                trace_id: PlanningTraceId("trace-high".to_string()),
                request: Some("high".to_string()),
                path: Some(PlannedExecutionPath::Model),
                plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                instruction: None,
                outcome: Some("message_merged".to_string()),
                observation_count: 1,
                resume_count: 1,
                resume_provenance: None,
                resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_pattern: None,
                planner_rounds_consumed: 0,
                non_consuming_resumed_count: 1,
                status_answer_count: 1,
                resumed_append_count: 2,
                event_count: 4,
                last_updated_at_ns: 20,
            }])
            .expect("serialize high summary"),
        )
        .await
        .expect("write high summary");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: Some(1),
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: Vec::new(),
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::ResumedAppendPlans,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(result.total, 2);
        assert_eq!(result.stats.resumed_append_total, 3);
        assert_eq!(result.stats.resumed_append_traces, 2);
        assert_eq!(
            result.stats.resumed_append_state_counts.get("single"),
            Some(&1)
        );
        assert_eq!(
            result.stats.resumed_append_state_counts.get("multiple"),
            Some(&1)
        );
        assert_eq!(result.traces[0].trace.trace_id.0, "trace-high");
        assert_eq!(result.traces[0].trace.resumed_append_count, 2);
        assert_eq!(result.traces[1].trace.trace_id.0, "trace-low");
        assert_eq!(result.traces[1].trace.resumed_append_count, 1);
    }

    #[tokio::test]
    async fn search_reports_stop_aware_outcome_aggregate_stats() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let baseline = SessionId("session-stop-baseline".to_string());
        let current = SessionId("session-stop-current".to_string());

        fs::create_dir_all(dir.path().join("trace-summaries"))
            .await
            .expect("trace summaries dir");

        fs::write(
            store
                .trace_summaries_path(&baseline)
                .expect("trace summaries path"),
            serde_json::to_vec_pretty(&vec![PlanningTraceSummary {
                trace_id: PlanningTraceId("trace-stop-baseline".to_string()),
                request: Some("baseline".to_string()),
                path: Some(PlannedExecutionPath::Model),
                plan_control_kind: Some(PlanControlKind::ResumedHistoryConfirmationFollowUp),
                instruction: None,
                outcome: Some("history-based-clean-stop".to_string()),
                observation_count: 1,
                resume_count: 1,
                resume_provenance: None,
                resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                dominant_resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                dominant_resume_confirmation_pattern: None,
                planner_rounds_consumed: 0,
                non_consuming_resumed_count: 1,
                status_answer_count: 1,
                resumed_append_count: 0,
                event_count: 3,
                last_updated_at_ns: 10,
            }])
            .expect("serialize baseline summary"),
        )
        .await
        .expect("write baseline summary");

        fs::write(
            store
                .trace_summaries_path(&current)
                .expect("trace summaries path"),
            serde_json::to_vec_pretty(&vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-stop-history".to_string()),
                    request: Some("history".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedHistoryConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("history-based-clean-stop".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                    resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                    dominant_resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 20,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-stop-repeated".to_string()),
                    request: Some("repeated".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("repeated-continuation-preserving-stop".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    dominant_resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 2,
                    event_count: 4,
                    last_updated_at_ns: 30,
                },
            ])
            .expect("serialize current summary"),
        )
        .await
        .expect("write current summary");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: Some(15),
                updated_before_ns: Some(35),
                compare_updated_after_ns: Some(5),
                compare_updated_before_ns: Some(15),
                group_by: Vec::new(),
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result
                .stats
                .stop_aware_outcome_counts
                .get("history-based-clean-stop"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .stop_aware_outcome_counts
                .get("repeated-continuation-preserving-stop"),
            Some(&1)
        );

        let comparison = result.comparison.expect("comparison should exist");
        assert_eq!(
            comparison
                .baseline_stats
                .stop_aware_outcome_counts
                .get("history-based-clean-stop"),
            Some(&1)
        );
        assert_eq!(
            comparison
                .stop_aware_outcome_deltas
                .get("history-based-clean-stop"),
            Some(&0)
        );
        assert_eq!(
            comparison
                .stop_aware_outcome_deltas
                .get("repeated-continuation-preserving-stop"),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_stop_aware_outcome_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_id = SessionId("session-stop-aware-outcome-grouping".to_string());
        fs::create_dir_all(dir.path().join("trace-summaries"))
            .await
            .expect("trace summaries dir");

        fs::write(
            store
                .trace_summaries_path(&session_id)
                .expect("trace summaries path"),
            serde_json::to_vec_pretty(&vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-history-stop".to_string()),
                    request: Some("history stop".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedHistoryConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("history-based-clean-stop".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                    resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                    dominant_resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-repeated-stop".to_string()),
                    request: Some("repeated stop".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("repeated-continuation-preserving-stop".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    dominant_resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 2,
                    event_count: 4,
                    last_updated_at_ns: 20,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-non-stop-aware".to_string()),
                    request: Some("merged".to_string()),
                    path: Some(PlannedExecutionPath::Knowledge),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 0,
                    resume_count: 0,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 1,
                    non_consuming_resumed_count: 0,
                    status_answer_count: 0,
                    resumed_append_count: 0,
                    event_count: 2,
                    last_updated_at_ns: 30,
                },
            ])
            .expect("serialize summaries"),
        )
        .await
        .expect("write summaries");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![PlanningTraceGroupBy::StopAwareOutcome],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::StopAwareOutcome]
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("stop_aware_outcome:history-based-clean-stop"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("stop_aware_outcome:repeated-continuation-preserving-stop"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("stop_aware_outcome:unknown"),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_resumed_append_state_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_id = SessionId("session-resumed-append-state".to_string());
        fs::create_dir_all(dir.path().join("trace-summaries"))
            .await
            .expect("trace summaries dir");

        fs::write(
            store
                .trace_summaries_path(&session_id)
                .expect("trace summaries path"),
            serde_json::to_vec_pretty(&vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-none".to_string()),
                    request: Some("none".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 0,
                    resume_count: 0,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 1,
                    non_consuming_resumed_count: 0,
                    status_answer_count: 0,
                    resumed_append_count: 0,
                    event_count: 2,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-single".to_string()),
                    request: Some("single".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 1,
                    event_count: 3,
                    last_updated_at_ns: 20,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-multiple".to_string()),
                    request: Some("multiple".to_string()),
                    path: Some(PlannedExecutionPath::Knowledge),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 2,
                    event_count: 4,
                    last_updated_at_ns: 30,
                },
            ])
            .expect("serialize summaries"),
        )
        .await
        .expect("write summaries");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![PlanningTraceGroupBy::ResumedAppendState],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::ResumedAppendState]
        );
        assert_eq!(
            result.stats.grouped_counts.get("resumed_append_state:none"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("resumed_append_state:single"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("resumed_append_state:multiple"),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_resume_confirmation_source_resumed_append_state_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_id = SessionId("session-source-resumed-append-state".to_string());
        fs::create_dir_all(dir.path().join("trace-summaries"))
            .await
            .expect("trace summaries dir");

        fs::write(
            store
                .trace_summaries_path(&session_id)
                .expect("trace summaries path"),
            serde_json::to_vec_pretty(&vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-history-none".to_string()),
                    request: Some("history none".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedHistoryConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-lowbudget-single".to_string()),
                    request: Some("lowbudget single".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 1,
                    event_count: 4,
                    last_updated_at_ns: 20,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-lowbudget-multiple".to_string()),
                    request: Some("lowbudget multiple".to_string()),
                    path: Some(PlannedExecutionPath::Knowledge),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 2,
                    event_count: 5,
                    last_updated_at_ns: 30,
                },
            ])
            .expect("serialize summaries"),
        )
        .await
        .expect("write summaries");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![PlanningTraceGroupBy::ResumeConfirmationSourceResumedAppendState],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::ResumeConfirmationSourceResumedAppendState]
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("resume_confirmation_source:HistoryBased|resumed_append_state:none"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("resume_confirmation_source:LowBudget|resumed_append_state:single"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("resume_confirmation_source:LowBudget|resumed_append_state:multiple"),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_resume_stop_reason_resumed_append_state_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_id = SessionId("session-stop-reason-resumed-append-state".to_string());
        fs::create_dir_all(dir.path().join("trace-summaries"))
            .await
            .expect("trace summaries dir");

        fs::write(
            store
                .trace_summaries_path(&session_id)
                .expect("trace summaries path"),
            serde_json::to_vec_pretty(&vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-history-none".to_string()),
                    request: Some("history none".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedHistoryConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                    resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-repeated-single".to_string()),
                    request: Some("repeated single".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 1,
                    event_count: 4,
                    last_updated_at_ns: 20,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-repeated-multiple".to_string()),
                    request: Some("repeated multiple".to_string()),
                    path: Some(PlannedExecutionPath::Knowledge),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 2,
                    event_count: 5,
                    last_updated_at_ns: 30,
                },
            ])
            .expect("serialize summaries"),
        )
        .await
        .expect("write summaries");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![PlanningTraceGroupBy::ResumeStopReasonResumedAppendState],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::ResumeStopReasonResumedAppendState]
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("resume_stop_reason:HistoryBasedConfirmation|resumed_append_state:none"),
            Some(&1)
        );
        assert_eq!(
            result.stats.grouped_counts.get(
                "resume_stop_reason:RepeatedContinuationPreservingConfirmation|resumed_append_state:single",
            ),
            Some(&1)
        );
        assert_eq!(
            result.stats.grouped_counts.get(
                "resume_stop_reason:RepeatedContinuationPreservingConfirmation|resumed_append_state:multiple",
            ),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_path_resume_stop_reason_resumed_append_state_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_id = SessionId("session-path-stop-reason-resumed-append-state".to_string());
        fs::create_dir_all(dir.path().join("trace-summaries"))
            .await
            .expect("trace summaries dir");

        fs::write(
            store
                .trace_summaries_path(&session_id)
                .expect("trace summaries path"),
            serde_json::to_vec_pretty(&vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-history-none".to_string()),
                    request: Some("history none".to_string()),
                    path: Some(PlannedExecutionPath::Knowledge),
                    plan_control_kind: Some(PlanControlKind::ResumedHistoryConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                    resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-repeated-single".to_string()),
                    request: Some("repeated single".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 1,
                    event_count: 4,
                    last_updated_at_ns: 20,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-repeated-multiple".to_string()),
                    request: Some("repeated multiple".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 2,
                    event_count: 5,
                    last_updated_at_ns: 30,
                },
            ])
            .expect("serialize summaries"),
        )
        .await
        .expect("write summaries");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![PlanningTraceGroupBy::PathResumeStopReasonResumedAppendState],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::PathResumeStopReasonResumedAppendState]
        );
        assert_eq!(
            result.stats.grouped_counts.get(
                "path:knowledge|resume_stop_reason:HistoryBasedConfirmation|resumed_append_state:none"
            ),
            Some(&1)
        );
        assert_eq!(
            result.stats.grouped_counts.get(
                "path:model|resume_stop_reason:RepeatedContinuationPreservingConfirmation|resumed_append_state:single"
            ),
            Some(&1)
        );
        assert_eq!(
            result.stats.grouped_counts.get(
                "path:model|resume_stop_reason:RepeatedContinuationPreservingConfirmation|resumed_append_state:multiple"
            ),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_outcome_resume_stop_reason_resumed_append_state_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_id = SessionId("session-outcome-stop-reason-resumed-append-state".to_string());
        fs::create_dir_all(dir.path().join("trace-summaries"))
            .await
            .expect("trace summaries dir");

        fs::write(
            store
                .trace_summaries_path(&session_id)
                .expect("trace summaries path"),
            serde_json::to_vec_pretty(&vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-history-none".to_string()),
                    request: Some("history none".to_string()),
                    path: Some(PlannedExecutionPath::Knowledge),
                    plan_control_kind: Some(PlanControlKind::ResumedHistoryConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                    resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-repeated-single".to_string()),
                    request: Some("repeated single".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 1,
                    event_count: 4,
                    last_updated_at_ns: 20,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-repeated-multiple".to_string()),
                    request: Some("repeated multiple".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("status_answered".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: Some(
                        ResumeStopReason::RepeatedContinuationPreservingConfirmation,
                    ),
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 2,
                    event_count: 5,
                    last_updated_at_ns: 30,
                },
            ])
            .expect("serialize summaries"),
        )
        .await
        .expect("write summaries");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![PlanningTraceGroupBy::OutcomeResumeStopReasonResumedAppendState],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::OutcomeResumeStopReasonResumedAppendState]
        );
        assert_eq!(
            result.stats.grouped_counts.get(
                "outcome:message_merged|resume_stop_reason:HistoryBasedConfirmation|resumed_append_state:none"
            ),
            Some(&1)
        );
        assert_eq!(
            result.stats.grouped_counts.get(
                "outcome:message_merged|resume_stop_reason:RepeatedContinuationPreservingConfirmation|resumed_append_state:single"
            ),
            Some(&1)
        );
        assert_eq!(
            result.stats.grouped_counts.get(
                "outcome:status_answered|resume_stop_reason:RepeatedContinuationPreservingConfirmation|resumed_append_state:multiple"
            ),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_path_outcome_resumed_append_state_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_id = SessionId("session-path-outcome-resumed-append".to_string());
        fs::create_dir_all(dir.path().join("trace-summaries"))
            .await
            .expect("trace summaries dir");

        fs::write(
            store
                .trace_summaries_path(&session_id)
                .expect("trace summaries path"),
            serde_json::to_vec_pretty(&vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-model-single".to_string()),
                    request: Some("model single".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 1,
                    event_count: 3,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-model-multiple".to_string()),
                    request: Some("model multiple".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 2,
                    event_count: 4,
                    last_updated_at_ns: 20,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-knowledge-none".to_string()),
                    request: Some("knowledge none".to_string()),
                    path: Some(PlannedExecutionPath::Knowledge),
                    plan_control_kind: None,
                    instruction: None,
                    outcome: Some("tool_failed".to_string()),
                    observation_count: 0,
                    resume_count: 0,
                    resume_provenance: None,
                    resume_confirmation_source: None,
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 1,
                    non_consuming_resumed_count: 0,
                    status_answer_count: 0,
                    resumed_append_count: 0,
                    event_count: 2,
                    last_updated_at_ns: 30,
                },
            ])
            .expect("serialize summaries"),
        )
        .await
        .expect("write summaries");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![PlanningTraceGroupBy::PathOutcomeResumedAppendState],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::PathOutcomeResumedAppendState]
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("path:model|outcome:message_merged|resumed_append_state:single"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("path:model|outcome:message_merged|resumed_append_state:multiple"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("path:knowledge|outcome:tool_failed|resumed_append_state:none"),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_path_resume_confirmation_source_resumed_append_state_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_id = SessionId("session-path-source-resumed-append-state".to_string());
        fs::create_dir_all(dir.path().join("trace-summaries"))
            .await
            .expect("trace summaries dir");

        fs::write(
            store
                .trace_summaries_path(&session_id)
                .expect("trace summaries path"),
            serde_json::to_vec_pretty(&vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-model-single".to_string()),
                    request: Some("model single".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 1,
                    event_count: 3,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-model-multiple".to_string()),
                    request: Some("model multiple".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 2,
                    event_count: 4,
                    last_updated_at_ns: 20,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-knowledge-none".to_string()),
                    request: Some("knowledge none".to_string()),
                    path: Some(PlannedExecutionPath::Knowledge),
                    plan_control_kind: Some(PlanControlKind::ResumedHistoryConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("tool_failed".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 30,
                },
            ])
            .expect("serialize summaries"),
        )
        .await
        .expect("write summaries");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![
                    PlanningTraceGroupBy::PathResumeConfirmationSourceResumedAppendState,
                ],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::PathResumeConfirmationSourceResumedAppendState]
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("path:model|resume_confirmation_source:LowBudget|resumed_append_state:single"),
            Some(&1)
        );
        assert_eq!(
            result.stats.grouped_counts.get(
                "path:model|resume_confirmation_source:LowBudget|resumed_append_state:multiple"
            ),
            Some(&1)
        );
        assert_eq!(
            result.stats.grouped_counts.get(
                "path:knowledge|resume_confirmation_source:HistoryBased|resumed_append_state:none"
            ),
            Some(&1)
        );
    }

    #[tokio::test]
    async fn search_supports_outcome_resume_confirmation_source_resumed_append_state_grouping() {
        let dir = tempdir().expect("tempdir");
        let store = FileSessionStore::new(dir.path());

        let session_id = SessionId("session-outcome-source-resumed-append-state".to_string());
        fs::create_dir_all(dir.path().join("trace-summaries"))
            .await
            .expect("trace summaries dir");

        fs::write(
            store
                .trace_summaries_path(&session_id)
                .expect("trace summaries path"),
            serde_json::to_vec_pretty(&vec![
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-message-single".to_string()),
                    request: Some("message single".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 1,
                    event_count: 3,
                    last_updated_at_ns: 10,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-message-none".to_string()),
                    request: Some("message none".to_string()),
                    path: Some(PlannedExecutionPath::Model),
                    plan_control_kind: Some(PlanControlKind::ResumedHistoryConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("message_merged".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 0,
                    event_count: 3,
                    last_updated_at_ns: 20,
                },
                PlanningTraceSummary {
                    trace_id: PlanningTraceId("trace-tool-multiple".to_string()),
                    request: Some("tool multiple".to_string()),
                    path: Some(PlannedExecutionPath::Action),
                    plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
                    instruction: None,
                    outcome: Some("tool_failed".to_string()),
                    observation_count: 1,
                    resume_count: 1,
                    resume_provenance: None,
                    resume_confirmation_source: Some(ResumeConfirmationSource::LowBudget),
                    resume_stop_reason: None,
                    dominant_resume_stop_reason: None,
                    dominant_resume_confirmation_pattern: None,
                    planner_rounds_consumed: 0,
                    non_consuming_resumed_count: 1,
                    status_answer_count: 1,
                    resumed_append_count: 2,
                    event_count: 4,
                    last_updated_at_ns: 30,
                },
            ])
            .expect("serialize summaries"),
        )
        .await
        .expect("write summaries");

        let result = store
            .search_planning_trace_summaries(&PlanningTraceQuery {
                path: None,
                plan_control_kind: None,
                outcome: None,
                resume_provenance: None,
                resume_confirmation_source: None,
                resume_stop_reason: None,
                dominant_resume_stop_reason: None,
                dominant_resume_confirmation_source: None,
                dominant_resume_confirmation_control_kind: None,
                planner_rounds_consumed_min: None,
                planner_rounds_consumed_max: None,
                non_consuming_resumed_min: None,
                non_consuming_resumed_max: None,
                status_answer_min: None,
                status_answer_max: None,
                resumed_append_min: None,
                resumed_append_max: None,
                updated_after_ns: None,
                updated_before_ns: None,
                compare_updated_after_ns: None,
                compare_updated_before_ns: None,
                group_by: vec![
                    PlanningTraceGroupBy::OutcomeResumeConfirmationSourceResumedAppendState,
                ],
                bucket_size_ns: None,
                top_groups_limit: None,
                sort: PlanningTraceSort::Recent,
                offset: 0,
                limit: Some(10),
            })
            .await
            .expect("search");

        assert_eq!(
            result.stats.grouped_by,
            vec![PlanningTraceGroupBy::OutcomeResumeConfirmationSourceResumedAppendState]
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("outcome:message_merged|resume_confirmation_source:LowBudget|resumed_append_state:single"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("outcome:message_merged|resume_confirmation_source:HistoryBased|resumed_append_state:none"),
            Some(&1)
        );
        assert_eq!(
            result
                .stats
                .grouped_counts
                .get("outcome:tool_failed|resume_confirmation_source:LowBudget|resumed_append_state:multiple"),
            Some(&1)
        );
    }
}
