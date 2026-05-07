use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use xagents_core::{
    AgentProfile, ExecutionState, PendingToolApprovalCommandSelector,
    PendingToolApprovalCommandTarget, PendingToolApprovalId, PlanControlKind, PlannedExecutionPath,
    PlanningTraceId, ResumeProvenance, ResumeStopReason, RuntimeCommand, RuntimeCommandOutput,
    RuntimeCommandResult, SessionId, ToolCallId,
};
use xagents_protocol::{SchemaBundle, export_schema_bundle};
use xagents_runtime::{
    AgentRuntime, CapabilityRegistry, HistoryWindowCompactionHook, StaticPermissionGate,
};
use xagents_session::{
    FileSessionStore, GlobalPlanningTraceQueryResult, PlanningTraceAggregateComparison,
    PlanningTraceAggregateStats, PlanningTraceGroupBy, PlanningTraceNodeKind, PlanningTraceQuery,
    PlanningTraceQueryResult, PlanningTraceRecord, PlanningTraceSort, PlanningTraceSummary,
    ResumeConfirmationSource, ResumedContext, SessionRecord, SessionTraceSummary,
};
use xagents_tools::BasicToolExecutor;

#[derive(Parser)]
#[command(name = "xagents-cli")]
#[command(about = "Rust multi-agent runtime CLI")]
struct Cli {
    #[arg(long, default_value = ".xagents-state")]
    state_dir: PathBuf,
    #[arg(long, default_value = "profiles")]
    profiles_dir: PathBuf,
    #[arg(long)]
    trace: bool,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Run a new task.
    Run {
        #[arg(long)]
        session_id: Option<String>,
        #[arg(long, default_value = "coding-default")]
        profile: String,
        input: String,
    },
    /// Continue an existing session by appending new input and re-entering the runtime loop.
    Continue {
        session_id: String,
        #[arg(long, default_value = "coding-default")]
        profile: String,
        input: String,
    },
    /// Read-only replay of a session; print reconstructed resume context without continuing execution.
    Resume { session_id: String },
    /// Cancel a persisted session or an in-flight live session by session id.
    Cancel {
        session_id: String,
        #[arg(long, default_value = "user cancel")]
        reason: String,
    },
    /// Approve a pending tool call and continue the same session.
    Approve {
        session_id: String,
        call_id: String,
        #[arg(long)]
        request_id: Option<String>,
        #[arg(long, default_value = "coding-default")]
        profile: String,
    },
    /// Deny a pending tool call and finalize the same session with an explicit reason.
    Deny {
        session_id: String,
        call_id: String,
        #[arg(long)]
        request_id: Option<String>,
        #[arg(long)]
        reason: String,
        #[arg(long, default_value = "coding-default")]
        profile: String,
    },
    /// Print the transport-neutral remote control session snapshot as pretty JSON.
    RemoteSnapshot { session_id: String },
    /// Print one registered remote control request record as pretty JSON.
    RemoteRequest { request_id: String },
    /// Forward one transport-neutral remote control request envelope from a JSON file.
    RemoteForward { request_path: PathBuf },
    /// List trace summaries for a session, or print one trace detail when TRACE_ID is present.
    #[command(
        after_help = "Modes:\n  xagents-cli trace <session-id>             List/query trace summaries.\n  xagents-cli trace <session-id> <trace-id>  Print one trace detail.\n\nTRACE_ID detail mode rejects query filters, grouping, sorting, pagination, and time-window options."
    )]
    Trace {
        session_id: String,
        trace_id: Option<String>,
        /// Keep traces whose execution path matches this value.
        #[arg(long)]
        path: Option<TracePathFilter>,
        /// Keep traces whose planner control kind matches this value.
        #[arg(long, value_enum)]
        plan_control_kind: Option<CliPlanControlKind>,
        /// Keep traces whose final outcome string matches this value.
        #[arg(long)]
        outcome: Option<String>,
        /// Keep resumed traces with this resume provenance.
        #[arg(long, value_enum)]
        resume_provenance: Option<CliResumeProvenance>,
        /// Keep resumed confirmation traces from this source.
        #[arg(long, value_enum)]
        resume_confirmation_source: Option<CliResumeConfirmationSource>,
        /// Keep traces with this per-event resume stop reason.
        #[arg(long, value_enum)]
        resume_stop_reason: Option<CliResumeStopReason>,
        /// Keep traces whose dominant resume stop reason matches this value.
        #[arg(long, value_enum)]
        dominant_resume_stop_reason: Option<CliResumeStopReason>,
        /// Keep traces whose dominant resumed-confirmation source matches this value.
        #[arg(long, value_enum)]
        dominant_resume_confirmation_source: Option<CliResumeConfirmationSource>,
        /// Keep traces whose dominant resumed-confirmation control kind matches this value.
        #[arg(long, value_enum)]
        dominant_resume_confirmation_control_kind: Option<CliPlanControlKind>,
        /// Keep traces that consumed at least this many planner rounds.
        #[arg(long)]
        planner_rounds_consumed_min: Option<usize>,
        /// Keep traces that consumed at most this many planner rounds.
        #[arg(long)]
        planner_rounds_consumed_max: Option<usize>,
        /// Keep traces with at least this many non-consuming resumed turns.
        #[arg(long)]
        non_consuming_resumed_min: Option<usize>,
        /// Keep traces with at most this many non-consuming resumed turns.
        #[arg(long)]
        non_consuming_resumed_max: Option<usize>,
        /// Keep traces with at least this many status-answer events.
        #[arg(long)]
        status_answer_min: Option<usize>,
        /// Keep traces with at most this many status-answer events.
        #[arg(long)]
        status_answer_max: Option<usize>,
        /// Keep traces with at least this many resumed append plans.
        #[arg(long)]
        resumed_append_min: Option<usize>,
        /// Keep traces with at most this many resumed append plans.
        #[arg(long)]
        resumed_append_max: Option<usize>,
        /// Keep traces last updated at or after this nanosecond timestamp.
        #[arg(long)]
        updated_after_ns: Option<u128>,
        /// Keep traces last updated at or before this nanosecond timestamp.
        #[arg(long)]
        updated_before_ns: Option<u128>,
        /// Add an aggregate grouping dimension to the summary query.
        #[arg(long, value_enum)]
        group_by: Vec<CliTraceGroupBy>,
        /// Bucket grouped time-series output by this many nanoseconds.
        #[arg(long)]
        bucket_size_ns: Option<u128>,
        /// Limit how many aggregate groups are printed.
        #[arg(long)]
        top_groups_limit: Option<usize>,
        /// Sort trace summaries before pagination.
        #[arg(long, value_enum, default_value_t = CliTraceSort::Recent)]
        sort: CliTraceSort,
        /// Skip this many trace summaries after filtering and sorting.
        #[arg(long, default_value_t = 0)]
        offset: usize,
        /// Return at most this many trace summaries.
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Search trace summaries across all known sessions.
    #[command(
        after_help = "Searches the configured state directory, not a single session. Use --compare-updated-after-ns/--compare-updated-before-ns to add baseline comparison stats."
    )]
    TraceSearch {
        /// Keep traces whose execution path matches this value.
        #[arg(long)]
        path: Option<TracePathFilter>,
        /// Keep traces whose planner control kind matches this value.
        #[arg(long, value_enum)]
        plan_control_kind: Option<CliPlanControlKind>,
        /// Keep traces whose final outcome string matches this value.
        #[arg(long)]
        outcome: Option<String>,
        /// Keep resumed traces with this resume provenance.
        #[arg(long, value_enum)]
        resume_provenance: Option<CliResumeProvenance>,
        /// Keep resumed confirmation traces from this source.
        #[arg(long, value_enum)]
        resume_confirmation_source: Option<CliResumeConfirmationSource>,
        /// Keep traces with this per-event resume stop reason.
        #[arg(long, value_enum)]
        resume_stop_reason: Option<CliResumeStopReason>,
        /// Keep traces whose dominant resume stop reason matches this value.
        #[arg(long, value_enum)]
        dominant_resume_stop_reason: Option<CliResumeStopReason>,
        /// Keep traces whose dominant resumed-confirmation source matches this value.
        #[arg(long, value_enum)]
        dominant_resume_confirmation_source: Option<CliResumeConfirmationSource>,
        /// Keep traces whose dominant resumed-confirmation control kind matches this value.
        #[arg(long, value_enum)]
        dominant_resume_confirmation_control_kind: Option<CliPlanControlKind>,
        /// Keep traces that consumed at least this many planner rounds.
        #[arg(long)]
        planner_rounds_consumed_min: Option<usize>,
        /// Keep traces that consumed at most this many planner rounds.
        #[arg(long)]
        planner_rounds_consumed_max: Option<usize>,
        /// Keep traces with at least this many non-consuming resumed turns.
        #[arg(long)]
        non_consuming_resumed_min: Option<usize>,
        /// Keep traces with at most this many non-consuming resumed turns.
        #[arg(long)]
        non_consuming_resumed_max: Option<usize>,
        /// Keep traces with at least this many status-answer events.
        #[arg(long)]
        status_answer_min: Option<usize>,
        /// Keep traces with at most this many status-answer events.
        #[arg(long)]
        status_answer_max: Option<usize>,
        /// Keep traces with at least this many resumed append plans.
        #[arg(long)]
        resumed_append_min: Option<usize>,
        /// Keep traces with at most this many resumed append plans.
        #[arg(long)]
        resumed_append_max: Option<usize>,
        /// Keep traces last updated at or after this nanosecond timestamp.
        #[arg(long)]
        updated_after_ns: Option<u128>,
        /// Keep traces last updated at or before this nanosecond timestamp.
        #[arg(long)]
        updated_before_ns: Option<u128>,
        /// Compare against baseline traces last updated at or after this timestamp.
        #[arg(long)]
        compare_updated_after_ns: Option<u128>,
        /// Compare against baseline traces last updated at or before this timestamp.
        #[arg(long)]
        compare_updated_before_ns: Option<u128>,
        /// Add an aggregate grouping dimension to the global query.
        #[arg(long, value_enum)]
        group_by: Vec<CliTraceGroupBy>,
        /// Bucket grouped time-series output by this many nanoseconds.
        #[arg(long)]
        bucket_size_ns: Option<u128>,
        /// Limit how many aggregate groups are printed.
        #[arg(long)]
        top_groups_limit: Option<usize>,
        /// Sort trace summaries before pagination.
        #[arg(long, value_enum, default_value_t = CliTraceSort::Recent)]
        sort: CliTraceSort,
        /// Skip this many trace summaries after filtering and sorting.
        #[arg(long, default_value_t = 0)]
        offset: usize,
        /// Return at most this many trace summaries.
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Print the pretty JSON schema bundle with execution, planner, tool, session, and remote-control schemas.
    Schema,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
enum TracePathFilter {
    Tool,
    Model,
    Knowledge,
    Action,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
enum CliTraceSort {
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

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
enum CliTraceGroupBy {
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

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
enum CliResumeProvenance {
    ExplicitContinue,
    LowBudgetPreplannedWrapUp,
    LowBudgetStatusFollowUpConfirmation,
    HistoryBasedStatusFollowUpConfirmation,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
enum CliResumeConfirmationSource {
    LowBudget,
    HistoryBased,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
enum CliResumeStopReason {
    HistoryBasedConfirmation,
    RepeatedContinuationPreservingConfirmation,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
enum CliPlanControlKind {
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

#[allow(clippy::too_many_arguments)]
fn trace_detail_query_options_present(
    path: &Option<TracePathFilter>,
    plan_control_kind: &Option<CliPlanControlKind>,
    outcome: &Option<String>,
    resume_provenance: &Option<CliResumeProvenance>,
    resume_confirmation_source: &Option<CliResumeConfirmationSource>,
    resume_stop_reason: &Option<CliResumeStopReason>,
    dominant_resume_stop_reason: &Option<CliResumeStopReason>,
    dominant_resume_confirmation_source: &Option<CliResumeConfirmationSource>,
    dominant_resume_confirmation_control_kind: &Option<CliPlanControlKind>,
    planner_rounds_consumed_min: &Option<usize>,
    planner_rounds_consumed_max: &Option<usize>,
    non_consuming_resumed_min: &Option<usize>,
    non_consuming_resumed_max: &Option<usize>,
    status_answer_min: &Option<usize>,
    status_answer_max: &Option<usize>,
    resumed_append_min: &Option<usize>,
    resumed_append_max: &Option<usize>,
    updated_after_ns: &Option<u128>,
    updated_before_ns: &Option<u128>,
    group_by: &[CliTraceGroupBy],
    bucket_size_ns: &Option<u128>,
    top_groups_limit: &Option<usize>,
    sort: CliTraceSort,
    offset: usize,
    limit: &Option<usize>,
) -> bool {
    path.is_some()
        || plan_control_kind.is_some()
        || outcome.is_some()
        || resume_provenance.is_some()
        || resume_confirmation_source.is_some()
        || resume_stop_reason.is_some()
        || dominant_resume_stop_reason.is_some()
        || dominant_resume_confirmation_source.is_some()
        || dominant_resume_confirmation_control_kind.is_some()
        || planner_rounds_consumed_min.is_some()
        || planner_rounds_consumed_max.is_some()
        || non_consuming_resumed_min.is_some()
        || non_consuming_resumed_max.is_some()
        || status_answer_min.is_some()
        || status_answer_max.is_some()
        || resumed_append_min.is_some()
        || resumed_append_max.is_some()
        || updated_after_ns.is_some()
        || updated_before_ns.is_some()
        || !group_by.is_empty()
        || bucket_size_ns.is_some()
        || top_groups_limit.is_some()
        || sort != CliTraceSort::Recent
        || offset != 0
        || limit.is_some()
}

fn validate_bucket_size_ns(bucket_size_ns: Option<u128>) -> Result<Option<u128>> {
    if matches!(bucket_size_ns, Some(0)) {
        anyhow::bail!("--bucket-size-ns must be greater than 0");
    }
    Ok(bucket_size_ns)
}

fn validate_usize_range(name: &str, min: Option<usize>, max: Option<usize>) -> Result<()> {
    if let (Some(min), Some(max)) = (min, max)
        && min > max
    {
        anyhow::bail!("--{name}-min must be less than or equal to --{name}-max");
    }
    Ok(())
}

fn validate_u128_window(name: &str, after: Option<u128>, before: Option<u128>) -> Result<()> {
    if let (Some(after), Some(before)) = (after, before)
        && after > before
    {
        anyhow::bail!("--{name}-after-ns must be less than or equal to --{name}-before-ns");
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn validate_trace_query_bounds(
    planner_rounds_consumed_min: Option<usize>,
    planner_rounds_consumed_max: Option<usize>,
    non_consuming_resumed_min: Option<usize>,
    non_consuming_resumed_max: Option<usize>,
    status_answer_min: Option<usize>,
    status_answer_max: Option<usize>,
    resumed_append_min: Option<usize>,
    resumed_append_max: Option<usize>,
    updated_after_ns: Option<u128>,
    updated_before_ns: Option<u128>,
    compare_updated_after_ns: Option<u128>,
    compare_updated_before_ns: Option<u128>,
) -> Result<()> {
    validate_usize_range(
        "planner-rounds-consumed",
        planner_rounds_consumed_min,
        planner_rounds_consumed_max,
    )?;
    validate_usize_range(
        "non-consuming-resumed",
        non_consuming_resumed_min,
        non_consuming_resumed_max,
    )?;
    validate_usize_range("status-answer", status_answer_min, status_answer_max)?;
    validate_usize_range("resumed-append", resumed_append_min, resumed_append_max)?;
    validate_u128_window("updated", updated_after_ns, updated_before_ns)?;
    validate_u128_window(
        "compare-updated",
        compare_updated_after_ns,
        compare_updated_before_ns,
    )?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    if cli.trace {
        tracing_subscriber::fmt()
            .with_env_filter("info")
            .without_time()
            .init();
    }

    match cli.command {
        Commands::Run {
            session_id,
            profile,
            input,
        } => {
            let profile = load_profile(&cli.profiles_dir, &profile)?;
            let runtime = build_runtime_for_profile(&cli.state_dir, &profile)?;
            let handle = match session_id {
                Some(session_id) => {
                    runtime
                        .start_task_with_session_id(SessionId(session_id), input, profile)
                        .await?
                }
                None => runtime.start_task(input, profile).await?,
            };
            for line in
                session_handle_lines(&handle.session_id, &handle.state, &handle.final_output)
            {
                println!("{line}");
            }
        }
        Commands::Continue {
            session_id,
            profile,
            input,
        } => {
            let profile = load_profile(&cli.profiles_dir, &profile)?;
            let runtime = build_runtime_for_profile(&cli.state_dir, &profile)?;
            let handle = runtime
                .continue_session(SessionId(session_id), input, profile)
                .await?;
            for line in
                session_handle_lines(&handle.session_id, &handle.state, &handle.final_output)
            {
                println!("{line}");
            }
        }
        Commands::Resume { session_id } => {
            let runtime = build_runtime(&cli.state_dir)?;
            let session_id = SessionId(session_id);
            let record = runtime.resume_session(&session_id).await?;
            let context = runtime.resume_context(&session_id).await?;
            for line in resumed_session_lines(&record, &context) {
                println!("{line}");
            }
        }
        Commands::Cancel { session_id, reason } => {
            let runtime = build_runtime(&cli.state_dir)?;
            for line in cancel_command_lines(&runtime, session_id, reason).await? {
                println!("{line}");
            }
        }
        Commands::Approve {
            session_id,
            call_id,
            request_id,
            profile,
        } => {
            let profile = load_profile(&cli.profiles_dir, &profile)?;
            let runtime = build_runtime_for_profile(&cli.state_dir, &profile)?;
            for line in
                approve_command_lines(&runtime, session_id, call_id, request_id, profile).await?
            {
                println!("{line}");
            }
        }
        Commands::Deny {
            session_id,
            call_id,
            request_id,
            reason,
            profile,
        } => {
            let profile = load_profile(&cli.profiles_dir, &profile)?;
            let runtime = build_runtime_for_profile(&cli.state_dir, &profile)?;
            for line in
                deny_command_lines(&runtime, session_id, call_id, request_id, reason, profile)
                    .await?
            {
                println!("{line}");
            }
        }
        Commands::RemoteSnapshot { session_id } => {
            let runtime = build_runtime(&cli.state_dir)?;
            println!(
                "{}",
                remote_snapshot_command_output(&runtime, SessionId(session_id)).await?
            );
        }
        Commands::RemoteRequest { request_id } => {
            let runtime = build_runtime(&cli.state_dir)?;
            println!(
                "{}",
                remote_request_command_output(
                    &runtime,
                    xagents_core::RemoteControlRequestId(request_id),
                )?
            );
        }
        Commands::RemoteForward { request_path } => {
            println!(
                "{}",
                remote_forward_command_output(&cli.state_dir, &request_path).await?
            );
        }
        Commands::Trace {
            session_id,
            trace_id,
            path,
            plan_control_kind,
            outcome,
            resume_provenance,
            resume_confirmation_source,
            resume_stop_reason,
            dominant_resume_stop_reason,
            dominant_resume_confirmation_source,
            dominant_resume_confirmation_control_kind,
            planner_rounds_consumed_min,
            planner_rounds_consumed_max,
            non_consuming_resumed_min,
            non_consuming_resumed_max,
            status_answer_min,
            status_answer_max,
            resumed_append_min,
            resumed_append_max,
            updated_after_ns,
            updated_before_ns,
            group_by,
            bucket_size_ns,
            top_groups_limit,
            sort,
            offset,
            limit,
        } => {
            let runtime = build_runtime(&cli.state_dir)?;
            let session_id = SessionId(session_id);
            let record = runtime.resume_session(&session_id).await?;
            let validated_bucket_size_ns = validate_bucket_size_ns(bucket_size_ns)?;
            validate_trace_query_bounds(
                planner_rounds_consumed_min,
                planner_rounds_consumed_max,
                non_consuming_resumed_min,
                non_consuming_resumed_max,
                status_answer_min,
                status_answer_max,
                resumed_append_min,
                resumed_append_max,
                updated_after_ns,
                updated_before_ns,
                None,
                None,
            )?;
            if let Some(trace_id) = trace_id {
                if trace_detail_query_options_present(
                    &path,
                    &plan_control_kind,
                    &outcome,
                    &resume_provenance,
                    &resume_confirmation_source,
                    &resume_stop_reason,
                    &dominant_resume_stop_reason,
                    &dominant_resume_confirmation_source,
                    &dominant_resume_confirmation_control_kind,
                    &planner_rounds_consumed_min,
                    &planner_rounds_consumed_max,
                    &non_consuming_resumed_min,
                    &non_consuming_resumed_max,
                    &status_answer_min,
                    &status_answer_max,
                    &resumed_append_min,
                    &resumed_append_max,
                    &updated_after_ns,
                    &updated_before_ns,
                    &group_by,
                    &validated_bucket_size_ns,
                    &top_groups_limit,
                    sort,
                    offset,
                    &limit,
                ) {
                    anyhow::bail!(
                        "trace detail mode accepts only <session-id> <trace-id>; remove query filters, grouping, sorting, pagination, and time-window options"
                    );
                }
                let trace_id = PlanningTraceId(trace_id);
                let trace = record
                    .planning_trace(&trace_id)
                    .ok_or_else(|| anyhow::anyhow!("trace {} not found", trace_id.0))?;
                print_trace(&trace)?;
            } else {
                let result = record.query_planning_trace_summaries(&PlanningTraceQuery {
                    path: path.map(Into::into),
                    plan_control_kind: plan_control_kind.map(Into::into),
                    outcome,
                    resume_provenance: resume_provenance.map(Into::into),
                    resume_confirmation_source: resume_confirmation_source.map(Into::into),
                    resume_stop_reason: resume_stop_reason.map(Into::into),
                    dominant_resume_stop_reason: dominant_resume_stop_reason.map(Into::into),
                    dominant_resume_confirmation_source: dominant_resume_confirmation_source
                        .map(Into::into),
                    dominant_resume_confirmation_control_kind:
                        dominant_resume_confirmation_control_kind.map(Into::into),
                    planner_rounds_consumed_min,
                    planner_rounds_consumed_max,
                    non_consuming_resumed_min,
                    non_consuming_resumed_max,
                    status_answer_min,
                    status_answer_max,
                    resumed_append_min,
                    resumed_append_max,
                    updated_after_ns,
                    updated_before_ns,
                    compare_updated_after_ns: None,
                    compare_updated_before_ns: None,
                    group_by: group_by.into_iter().map(Into::into).collect(),
                    bucket_size_ns: validated_bucket_size_ns,
                    top_groups_limit,
                    sort: sort.into(),
                    offset,
                    limit,
                });
                for line in trace_list_session_header_lines(&record.session_id) {
                    println!("{line}");
                }
                print_trace_query_result(&result);
                for trace in result.traces {
                    print_trace_summary(&trace);
                }
            }
        }
        Commands::TraceSearch {
            path,
            plan_control_kind,
            outcome,
            resume_provenance,
            resume_confirmation_source,
            resume_stop_reason,
            dominant_resume_stop_reason,
            dominant_resume_confirmation_source,
            dominant_resume_confirmation_control_kind,
            planner_rounds_consumed_min,
            planner_rounds_consumed_max,
            non_consuming_resumed_min,
            non_consuming_resumed_max,
            status_answer_min,
            status_answer_max,
            resumed_append_min,
            resumed_append_max,
            updated_after_ns,
            updated_before_ns,
            compare_updated_after_ns,
            compare_updated_before_ns,
            group_by,
            bucket_size_ns,
            top_groups_limit,
            sort,
            offset,
            limit,
        } => {
            let validated_bucket_size_ns = validate_bucket_size_ns(bucket_size_ns)?;
            validate_trace_query_bounds(
                planner_rounds_consumed_min,
                planner_rounds_consumed_max,
                non_consuming_resumed_min,
                non_consuming_resumed_max,
                status_answer_min,
                status_answer_max,
                resumed_append_min,
                resumed_append_max,
                updated_after_ns,
                updated_before_ns,
                compare_updated_after_ns,
                compare_updated_before_ns,
            )?;
            let store = FileSessionStore::new(&cli.state_dir);
            let result = store
                .search_planning_trace_summaries(&PlanningTraceQuery {
                    path: path.map(Into::into),
                    plan_control_kind: plan_control_kind.map(Into::into),
                    outcome,
                    resume_provenance: resume_provenance.map(Into::into),
                    resume_confirmation_source: resume_confirmation_source.map(Into::into),
                    resume_stop_reason: resume_stop_reason.map(Into::into),
                    dominant_resume_stop_reason: dominant_resume_stop_reason.map(Into::into),
                    dominant_resume_confirmation_source: dominant_resume_confirmation_source
                        .map(Into::into),
                    dominant_resume_confirmation_control_kind:
                        dominant_resume_confirmation_control_kind.map(Into::into),
                    planner_rounds_consumed_min,
                    planner_rounds_consumed_max,
                    non_consuming_resumed_min,
                    non_consuming_resumed_max,
                    status_answer_min,
                    status_answer_max,
                    resumed_append_min,
                    resumed_append_max,
                    updated_after_ns,
                    updated_before_ns,
                    compare_updated_after_ns,
                    compare_updated_before_ns,
                    group_by: group_by.into_iter().map(Into::into).collect(),
                    bucket_size_ns: validated_bucket_size_ns,
                    top_groups_limit,
                    sort: sort.into(),
                    offset,
                    limit,
                })
                .await?;
            print_global_trace_query_result(&result);
            for trace in result.traces {
                print_session_trace_summary(&trace);
            }
        }
        Commands::Schema => {
            println!("{}", schema_command_output()?);
        }
    }

    Ok(())
}

fn build_runtime(state_dir: &PathBuf) -> Result<AgentRuntime> {
    let working_dir = std::env::current_dir()?;
    Ok(AgentRuntime::new(
        Arc::new(FileSessionStore::new(state_dir)),
        Arc::new(BasicToolExecutor),
        Arc::new(StaticPermissionGate),
        working_dir,
    )
    .with_compaction_hook(Arc::new(HistoryWindowCompactionHook::new(4, 6))))
}

fn build_runtime_for_profile(state_dir: &PathBuf, profile: &AgentProfile) -> Result<AgentRuntime> {
    let registry = CapabilityRegistry::with_builtins();
    registry.validate_profile(profile)?;
    Ok(build_runtime(state_dir)?.with_planner_router(registry.resolve_planner_router(profile)?))
}

fn cancel_runtime_command(session_id: String, reason: String) -> RuntimeCommand {
    RuntimeCommand::cancel_session(SessionId(session_id), reason)
}

fn approve_runtime_command(
    session_id: String,
    call_id: String,
    request_id: Option<String>,
    profile: AgentProfile,
) -> RuntimeCommand {
    RuntimeCommand::approve_pending_tool_approval(
        PendingToolApprovalCommandTarget {
            session_id: SessionId(session_id),
            selector: PendingToolApprovalCommandSelector {
                call_id: ToolCallId(call_id),
                request_id: request_id.map(PendingToolApprovalId),
            },
        },
        profile,
    )
}

fn deny_runtime_command(
    session_id: String,
    call_id: String,
    request_id: Option<String>,
    reason: String,
    profile: AgentProfile,
) -> RuntimeCommand {
    RuntimeCommand::deny_pending_tool_approval(
        PendingToolApprovalCommandTarget {
            session_id: SessionId(session_id),
            selector: PendingToolApprovalCommandSelector {
                call_id: ToolCallId(call_id),
                request_id: request_id.map(PendingToolApprovalId),
            },
        },
        reason,
        profile,
    )
}

fn runtime_command_output_lines(result: RuntimeCommandResult) -> Vec<String> {
    match result.output {
        RuntimeCommandOutput::CancelSession(output) => {
            session_handle_lines(&output.session_id, &output.state, &output.final_output).to_vec()
        }
        RuntimeCommandOutput::ApprovePendingToolApproval(output)
        | RuntimeCommandOutput::DenyPendingToolApproval(output) => {
            session_handle_lines(&output.session_id, &output.state, &output.final_output).to_vec()
        }
        RuntimeCommandOutput::InterruptAttachedReconnect(output) => {
            session_handle_lines(&output.session_id, &output.state, &output.final_output).to_vec()
        }
        RuntimeCommandOutput::ReleaseAttachedReconnect(_)
        | RuntimeCommandOutput::DeferredCancelAttachedReconnect(_) => {
            unreachable!("lease-only runtime command output does not map to session handle lines")
        }
    }
}

async fn cancel_command_lines(
    runtime: &AgentRuntime,
    session_id: String,
    reason: String,
) -> Result<Vec<String>> {
    let result = runtime
        .dispatch_command(cancel_runtime_command(session_id, reason))
        .await?;
    Ok(runtime_command_output_lines(result))
}

async fn approve_command_lines(
    runtime: &AgentRuntime,
    session_id: String,
    call_id: String,
    request_id: Option<String>,
    profile: AgentProfile,
) -> Result<Vec<String>> {
    let result = runtime
        .dispatch_command(approve_runtime_command(
            session_id, call_id, request_id, profile,
        ))
        .await?;
    Ok(runtime_command_output_lines(result))
}

async fn deny_command_lines(
    runtime: &AgentRuntime,
    session_id: String,
    call_id: String,
    request_id: Option<String>,
    reason: String,
    profile: AgentProfile,
) -> Result<Vec<String>> {
    let result = runtime
        .dispatch_command(deny_runtime_command(
            session_id, call_id, request_id, reason, profile,
        ))
        .await?;
    Ok(runtime_command_output_lines(result))
}

fn load_profile(profiles_dir: &PathBuf, profile_name: &str) -> Result<AgentProfile> {
    validate_profile_name(profile_name)?;
    let path = AgentProfile::path_in(profiles_dir, profile_name);
    AgentProfile::load_from_path(path)
}

fn validate_profile_name(profile_name: &str) -> Result<()> {
    if profile_name.is_empty() || matches!(profile_name, "." | "..") {
        bail!("profile name must be a simple profile id: {profile_name}");
    }
    if !profile_name
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        bail!("profile name must be a simple profile id: {profile_name}");
    }
    Ok(())
}

fn schema_bundle_pretty_json(bundle: &SchemaBundle) -> Result<String> {
    Ok(serde_json::to_string_pretty(bundle)?)
}

fn schema_command_output() -> Result<String> {
    let bundle = export_schema_bundle();
    schema_bundle_pretty_json(&bundle)
}

fn remote_control_session_snapshot_pretty_json(
    snapshot: &xagents_core::RemoteControlSessionSnapshot,
) -> Result<String> {
    Ok(serde_json::to_string_pretty(snapshot)?)
}

async fn remote_snapshot_command_output(
    runtime: &AgentRuntime,
    session_id: SessionId,
) -> Result<String> {
    let snapshot = runtime
        .inspect_remote_control_session_snapshot(&session_id)
        .await?;
    remote_control_session_snapshot_pretty_json(&snapshot)
}

fn remote_control_request_record_pretty_json(
    record: &xagents_core::RemoteControlRequestRecord,
) -> Result<String> {
    Ok(serde_json::to_string_pretty(record)?)
}

fn remote_control_response_envelope_pretty_json(
    response: &xagents_core::RemoteControlResponseEnvelope,
) -> Result<String> {
    Ok(serde_json::to_string_pretty(response)?)
}

fn load_remote_control_request_envelope(
    request_path: &Path,
) -> Result<xagents_core::RemoteControlRequestEnvelope> {
    let raw = std::fs::read_to_string(request_path).with_context(|| {
        format!(
            "failed to read remote control request envelope from {}",
            request_path.display()
        )
    })?;
    serde_json::from_str(&raw).with_context(|| {
        format!(
            "failed to deserialize remote control request envelope from {}",
            request_path.display()
        )
    })
}

fn validate_remote_forward_request(
    request: &xagents_core::RemoteControlRequestEnvelope,
) -> Result<()> {
    match request.kind {
        xagents_core::RemoteControlRequestKind::CancelSession
        | xagents_core::RemoteControlRequestKind::ApprovePendingToolApproval
        | xagents_core::RemoteControlRequestKind::DenyPendingToolApproval => Ok(()),
        xagents_core::RemoteControlRequestKind::AttachController
        | xagents_core::RemoteControlRequestKind::AttachViewer
        | xagents_core::RemoteControlRequestKind::ReconnectController
        | xagents_core::RemoteControlRequestKind::ReleaseAttachedReconnect
        | xagents_core::RemoteControlRequestKind::InterruptAttachedReconnect
        | xagents_core::RemoteControlRequestKind::DeferredCancelAttachedReconnect => bail!(
            "remote-forward only supports standalone-safe persisted control requests; {:?} requires process-local live runtime state or reconnect ownership",
            request.kind
        ),
    }
}

fn remote_request_command_output(
    runtime: &AgentRuntime,
    request_id: xagents_core::RemoteControlRequestId,
) -> Result<String> {
    let record = runtime
        .inspect_registered_remote_control_request(&request_id)
        .ok_or_else(|| anyhow::anyhow!("remote control request {} not found", request_id.0))?;
    remote_control_request_record_pretty_json(&record)
}

async fn remote_forward_command_output(state_dir: &PathBuf, request_path: &Path) -> Result<String> {
    let request = load_remote_control_request_envelope(request_path)?;
    validate_remote_forward_request(&request)?;
    let runtime = build_runtime(state_dir)?;
    let response = runtime.forward_remote_control_request(&request).await?;
    remote_control_response_envelope_pretty_json(&response)
}

fn session_handle_lines(
    session_id: &SessionId,
    state: &ExecutionState,
    final_output: &str,
) -> [String; 3] {
    [
        format!("session_id={}", session_id.0),
        format!("state={state:?}"),
        final_output.to_string(),
    ]
}

fn trace_list_session_header_lines(session_id: &SessionId) -> [String; 1] {
    [format!("session_id={}", session_id.0)]
}

fn resumed_session_lines(record: &SessionRecord, context: &ResumedContext) -> Vec<String> {
    let mut lines = vec![
        format!("session_id={}", record.session_id.0),
        format!("events={}", record.events.len()),
        format!("active_events={}", record.active_events.len()),
    ];
    if let Some(snapshot) = &record.latest_snapshot {
        lines.push(format!("snapshot_state={:?}", snapshot.state));
        lines.push(format!("turns_completed={}", snapshot.turns_completed));
        if let Some(seq) = snapshot.last_compaction_seq {
            lines.push(format!("last_compaction_seq={seq}"));
        }
        if let Some(output) = &snapshot.final_output {
            lines.push(output.clone());
        }
    }
    if let Some(compaction) = &record.latest_compaction {
        lines.push(format!(
            "active_events_from_seq={}",
            compaction.active_events_from_seq
        ));
        lines.push(format!("compaction_summary={}", compaction.summary));
    }
    lines.push(format!(
        "context_turns_completed={}",
        context.turns_completed
    ));
    lines.push(format!(
        "context_active_window_start_seq={}",
        context.active_window_start_seq
    ));
    lines.push(format!(
        "context_active_events={}",
        context.active_events.len()
    ));
    if let Some(summary) = &context.summary {
        lines.push(format!("context_summary={summary}"));
    }
    if let Some(pending) = &context.pending_tool_approval {
        lines.push("pending_approval=true".to_string());
        lines.push(format!("pending_call_id={}", pending.call.id.0));
        if let Some(request_id) = &pending.request_id {
            lines.push(format!("pending_request_id={}", request_id.0));
        }
        lines.push(format!("pending_tool_name={}", pending.call.tool_name));
        if let Some(turn_index) = pending.turn_index {
            lines.push(format!("pending_turn_index={turn_index}"));
        }
        if let Some(trace_id) = &pending.trace_id {
            lines.push(format!("pending_trace_id={}", trace_id.0));
        }
        if let Some(task_step_id) = &pending.task_step_id {
            lines.push(format!("pending_task_step_id={}", task_step_id.0));
        }
    }
    lines
}

fn print_trace(trace: &PlanningTraceRecord) -> Result<()> {
    for line in raw_trace_lines(trace) {
        println!("{line}");
    }
    Ok(())
}

fn print_trace_summary(trace: &PlanningTraceSummary) {
    for line in trace_summary_lines(trace) {
        println!("{line}");
    }
}

fn print_trace_query_result(result: &PlanningTraceQueryResult) {
    for line in trace_query_result_lines(result) {
        println!("{line}");
    }
}

fn print_global_trace_query_result(result: &GlobalPlanningTraceQueryResult) {
    for line in global_trace_query_result_lines(result) {
        println!("{line}");
    }
}

fn trace_query_result_lines(result: &PlanningTraceQueryResult) -> [String; 3] {
    [
        format!("total={}", result.total),
        format!("offset={}", result.offset),
        format!("returned={}", result.returned),
    ]
}

fn global_trace_query_result_lines(result: &GlobalPlanningTraceQueryResult) -> Vec<String> {
    let mut lines = vec![
        format!("sessions={}", result.total_sessions),
        format!("matched_sessions={}", result.matched_sessions),
        format!("total={}", result.total),
        format!("offset={}", result.offset),
        format!("returned={}", result.returned),
    ];
    lines.extend(aggregate_stats_lines(&result.stats));
    if let Some(comparison) = &result.comparison {
        lines.push("comparison=true".to_string());
        lines.extend(aggregate_comparison_lines(comparison));
    }
    lines
}

fn aggregate_stats_lines(stats: &PlanningTraceAggregateStats) -> Vec<String> {
    let mut lines = Vec::new();
    lines.extend(planner_consumption_lines(stats));
    lines.extend(non_consuming_resumed_lines(stats));
    lines.extend(status_answer_lines(stats));
    lines.extend(resumed_append_lines(stats));
    lines.extend(resumed_append_state_count_lines(
        &stats.resumed_append_state_counts,
    ));
    lines.extend(resume_provenance_count_lines(
        &stats.resume_provenance_counts,
    ));
    lines.extend(plan_control_kind_count_lines(
        &stats.plan_control_kind_counts,
    ));
    lines.extend(resume_stop_reason_count_lines(
        &stats.resume_stop_reason_counts,
    ));
    lines.extend(dominant_resume_stop_reason_count_lines(
        &stats.dominant_resume_stop_reason_counts,
    ));
    lines.extend(resume_confirmation_source_count_lines(
        &stats.resume_confirmation_source_counts,
    ));
    lines.extend(dominant_resume_confirmation_pattern_count_lines(
        &stats.dominant_resume_confirmation_pattern_counts,
    ));
    lines.extend(stop_aware_outcome_count_lines(
        &stats.stop_aware_outcome_counts,
    ));
    lines.extend(aggregate_option_lines(stats));
    lines.extend(path_count_lines(&stats.path_counts));
    lines.extend(outcome_count_lines(&stats.outcome_counts));
    lines.extend(grouped_count_lines(&stats.grouped_counts));
    lines.extend(time_bucket_count_lines(&stats.time_buckets));
    lines
}

fn aggregate_comparison_lines(comparison: &PlanningTraceAggregateComparison) -> Vec<String> {
    let mut lines = Vec::new();
    lines.extend(baseline_planner_consumption_lines(comparison));
    lines.extend(baseline_non_consuming_resumed_lines(comparison));
    lines.extend(baseline_status_answer_lines(comparison));
    lines.extend(baseline_resumed_append_lines(comparison));
    lines.extend(baseline_resumed_append_state_count_lines(
        &comparison.baseline_stats.resumed_append_state_counts,
    ));
    lines.extend(baseline_resume_provenance_count_lines(
        &comparison.baseline_stats.resume_provenance_counts,
    ));
    lines.extend(baseline_plan_control_kind_count_lines(
        &comparison.baseline_stats.plan_control_kind_counts,
    ));
    lines.extend(baseline_resume_stop_reason_count_lines(
        &comparison.baseline_stats.resume_stop_reason_counts,
    ));
    lines.extend(dominant_resume_stop_reason_baseline_count_lines(
        &comparison.baseline_stats.dominant_resume_stop_reason_counts,
    ));
    lines.extend(resume_confirmation_source_baseline_count_lines(
        &comparison.baseline_stats.resume_confirmation_source_counts,
    ));
    lines.extend(dominant_resume_confirmation_pattern_baseline_count_lines(
        &comparison
            .baseline_stats
            .dominant_resume_confirmation_pattern_counts,
    ));
    lines.extend(stop_aware_outcome_baseline_count_lines(
        &comparison.baseline_stats.stop_aware_outcome_counts,
    ));
    lines.extend(path_baseline_count_lines(
        &comparison.baseline_stats.path_counts,
    ));
    lines.extend(outcome_baseline_count_lines(
        &comparison.baseline_stats.outcome_counts,
    ));
    lines.extend(grouped_baseline_count_lines(
        &comparison.baseline_stats.grouped_counts,
    ));
    lines.extend(time_bucket_baseline_count_lines(
        &comparison.baseline_stats.time_buckets,
    ));
    lines.extend(resume_provenance_delta_lines(
        &comparison.resume_provenance_deltas,
    ));
    lines.extend(plan_control_kind_delta_lines(
        &comparison.plan_control_kind_deltas,
    ));
    lines.extend(resume_stop_reason_delta_lines(
        &comparison.resume_stop_reason_deltas,
    ));
    lines.extend(dominant_resume_stop_reason_delta_lines(
        &comparison.dominant_resume_stop_reason_deltas,
    ));
    lines.extend(resumed_append_state_delta_lines(
        &comparison.resumed_append_state_deltas,
    ));
    lines.extend(resume_confirmation_source_delta_lines(
        &comparison.resume_confirmation_source_deltas,
    ));
    lines.extend(dominant_resume_confirmation_pattern_delta_lines(
        &comparison.dominant_resume_confirmation_pattern_deltas,
    ));
    lines.extend(stop_aware_outcome_delta_lines(
        &comparison.stop_aware_outcome_deltas,
    ));
    lines.extend(path_delta_lines(&comparison.path_deltas));
    lines.extend(outcome_delta_lines(&comparison.outcome_deltas));
    lines.extend(grouped_delta_lines(&comparison.grouped_deltas));
    lines.extend(time_bucket_delta_lines(&comparison.time_bucket_deltas));
    lines
}

fn baseline_status_answer_lines(comparison: &PlanningTraceAggregateComparison) -> [String; 2] {
    [
        format!(
            "baseline_stats_status_answer_total={}",
            comparison.baseline_stats.status_answer_total
        ),
        format!(
            "baseline_stats_status_answer_traces={}",
            comparison.baseline_stats.status_answer_traces
        ),
    ]
}

fn baseline_planner_consumption_lines(
    comparison: &PlanningTraceAggregateComparison,
) -> [String; 2] {
    [
        format!(
            "baseline_stats_planner_rounds_consumed_total={}",
            comparison.baseline_stats.planner_rounds_consumed_total
        ),
        format!(
            "baseline_stats_consuming_traces={}",
            comparison.baseline_stats.consuming_traces
        ),
    ]
}

fn baseline_non_consuming_resumed_lines(
    comparison: &PlanningTraceAggregateComparison,
) -> [String; 2] {
    [
        format!(
            "baseline_stats_non_consuming_resumed_total={}",
            comparison.baseline_stats.non_consuming_resumed_total
        ),
        format!(
            "baseline_stats_non_consuming_resumed_traces={}",
            comparison.baseline_stats.non_consuming_resumed_traces
        ),
    ]
}

fn baseline_resumed_append_lines(comparison: &PlanningTraceAggregateComparison) -> [String; 2] {
    [
        format!(
            "baseline_stats_resumed_append_total={}",
            comparison.baseline_stats.resumed_append_total
        ),
        format!(
            "baseline_stats_resumed_append_traces={}",
            comparison.baseline_stats.resumed_append_traces
        ),
    ]
}

fn status_answer_lines(stats: &PlanningTraceAggregateStats) -> [String; 2] {
    [
        format!("stats_status_answer_total={}", stats.status_answer_total),
        format!("stats_status_answer_traces={}", stats.status_answer_traces),
    ]
}

fn planner_consumption_lines(stats: &PlanningTraceAggregateStats) -> [String; 2] {
    [
        format!(
            "stats_planner_rounds_consumed_total={}",
            stats.planner_rounds_consumed_total
        ),
        format!("stats_consuming_traces={}", stats.consuming_traces),
    ]
}

fn non_consuming_resumed_lines(stats: &PlanningTraceAggregateStats) -> [String; 2] {
    [
        format!(
            "stats_non_consuming_resumed_total={}",
            stats.non_consuming_resumed_total
        ),
        format!(
            "stats_non_consuming_resumed_traces={}",
            stats.non_consuming_resumed_traces
        ),
    ]
}

fn resumed_append_lines(stats: &PlanningTraceAggregateStats) -> [String; 2] {
    [
        format!("stats_resumed_append_total={}", stats.resumed_append_total),
        format!(
            "stats_resumed_append_traces={}",
            stats.resumed_append_traces
        ),
    ]
}

fn resumed_append_state_count_lines(counts: &BTreeMap<String, usize>) -> Vec<String> {
    counts
        .iter()
        .map(|(state, count)| format!("stats_resumed_append_state_{state}={count}"))
        .collect()
}

fn baseline_resumed_append_state_count_lines(counts: &BTreeMap<String, usize>) -> Vec<String> {
    counts
        .iter()
        .map(|(state, count)| format!("baseline_stats_resumed_append_state_{state}={count}"))
        .collect()
}

fn resumed_append_state_delta_lines(deltas: &BTreeMap<String, isize>) -> Vec<String> {
    deltas
        .iter()
        .map(|(state, delta)| format!("delta_resumed_append_state_{state}={delta}"))
        .collect()
}

fn resume_provenance_count_lines(counts: &BTreeMap<String, usize>) -> Vec<String> {
    counts
        .iter()
        .map(|(provenance, count)| format!("stats_resume_provenance_{provenance}={count}"))
        .collect()
}

fn baseline_resume_provenance_count_lines(counts: &BTreeMap<String, usize>) -> Vec<String> {
    counts
        .iter()
        .map(|(provenance, count)| format!("baseline_stats_resume_provenance_{provenance}={count}"))
        .collect()
}

fn resume_provenance_delta_lines(deltas: &BTreeMap<String, isize>) -> Vec<String> {
    deltas
        .iter()
        .map(|(provenance, delta)| format!("delta_resume_provenance_{provenance}={delta}"))
        .collect()
}

fn plan_control_kind_count_lines(counts: &BTreeMap<String, usize>) -> Vec<String> {
    counts
        .iter()
        .map(|(kind, count)| format!("stats_plan_control_kind_{kind}={count}"))
        .collect()
}

fn baseline_plan_control_kind_count_lines(counts: &BTreeMap<String, usize>) -> Vec<String> {
    counts
        .iter()
        .map(|(kind, count)| format!("baseline_stats_plan_control_kind_{kind}={count}"))
        .collect()
}

fn plan_control_kind_delta_lines(deltas: &BTreeMap<String, isize>) -> Vec<String> {
    deltas
        .iter()
        .map(|(kind, delta)| format!("delta_plan_control_kind_{kind}={delta}"))
        .collect()
}

fn resume_stop_reason_count_lines(counts: &BTreeMap<String, usize>) -> Vec<String> {
    counts
        .iter()
        .map(|(reason, count)| format!("stats_resume_stop_reason_{reason}={count}"))
        .collect()
}

fn baseline_resume_stop_reason_count_lines(counts: &BTreeMap<String, usize>) -> Vec<String> {
    counts
        .iter()
        .map(|(reason, count)| format!("baseline_stats_resume_stop_reason_{reason}={count}"))
        .collect()
}

fn resume_stop_reason_delta_lines(deltas: &BTreeMap<String, isize>) -> Vec<String> {
    deltas
        .iter()
        .map(|(reason, delta)| format!("delta_resume_stop_reason_{reason}={delta}"))
        .collect()
}

fn dominant_resume_stop_reason_count_lines(counts: &BTreeMap<String, usize>) -> Vec<String> {
    counts
        .iter()
        .map(|(reason, count)| format!("stats_dominant_resume_stop_reason_{reason}={count}"))
        .collect()
}

fn dominant_resume_stop_reason_baseline_count_lines(
    counts: &BTreeMap<String, usize>,
) -> Vec<String> {
    counts
        .iter()
        .map(|(reason, count)| {
            format!("baseline_stats_dominant_resume_stop_reason_{reason}={count}")
        })
        .collect()
}

fn dominant_resume_stop_reason_delta_lines(deltas: &BTreeMap<String, isize>) -> Vec<String> {
    deltas
        .iter()
        .map(|(reason, delta)| format!("delta_dominant_resume_stop_reason_{reason}={delta}"))
        .collect()
}

fn resume_confirmation_source_count_lines(counts: &BTreeMap<String, usize>) -> Vec<String> {
    counts
        .iter()
        .map(|(source, count)| format!("stats_resume_confirmation_source_{source}={count}"))
        .collect()
}

fn resume_confirmation_source_baseline_count_lines(
    counts: &BTreeMap<String, usize>,
) -> Vec<String> {
    counts
        .iter()
        .map(|(source, count)| {
            format!("baseline_stats_resume_confirmation_source_{source}={count}")
        })
        .collect()
}

fn resume_confirmation_source_delta_lines(deltas: &BTreeMap<String, isize>) -> Vec<String> {
    deltas
        .iter()
        .map(|(source, delta)| format!("delta_resume_confirmation_source_{source}={delta}"))
        .collect()
}

fn dominant_resume_confirmation_pattern_count_lines(
    counts: &BTreeMap<String, usize>,
) -> Vec<String> {
    counts
        .iter()
        .map(|(pattern, count)| {
            format!("stats_dominant_resume_confirmation_pattern_{pattern}={count}")
        })
        .collect()
}

fn dominant_resume_confirmation_pattern_baseline_count_lines(
    counts: &BTreeMap<String, usize>,
) -> Vec<String> {
    counts
        .iter()
        .map(|(pattern, count)| {
            format!("baseline_stats_dominant_resume_confirmation_pattern_{pattern}={count}")
        })
        .collect()
}

fn dominant_resume_confirmation_pattern_delta_lines(
    deltas: &BTreeMap<String, isize>,
) -> Vec<String> {
    deltas
        .iter()
        .map(|(pattern, delta)| {
            format!("delta_dominant_resume_confirmation_pattern_{pattern}={delta}")
        })
        .collect()
}

fn stop_aware_outcome_count_lines(counts: &BTreeMap<String, usize>) -> Vec<String> {
    counts
        .iter()
        .map(|(outcome, count)| format!("stats_stop_aware_outcome_{outcome}={count}"))
        .collect()
}

fn stop_aware_outcome_baseline_count_lines(counts: &BTreeMap<String, usize>) -> Vec<String> {
    counts
        .iter()
        .map(|(outcome, count)| format!("baseline_stats_stop_aware_outcome_{outcome}={count}"))
        .collect()
}

fn stop_aware_outcome_delta_lines(deltas: &BTreeMap<String, isize>) -> Vec<String> {
    deltas
        .iter()
        .map(|(outcome, delta)| format!("delta_stop_aware_outcome_{outcome}={delta}"))
        .collect()
}

fn path_count_lines(counts: &BTreeMap<String, usize>) -> Vec<String> {
    counts
        .iter()
        .map(|(path, count)| format!("stats_path_{path}={count}"))
        .collect()
}

fn path_baseline_count_lines(counts: &BTreeMap<String, usize>) -> Vec<String> {
    counts
        .iter()
        .map(|(path, count)| format!("baseline_stats_path_{path}={count}"))
        .collect()
}

fn path_delta_lines(deltas: &BTreeMap<String, isize>) -> Vec<String> {
    deltas
        .iter()
        .map(|(path, delta)| format!("delta_path_{path}={delta}"))
        .collect()
}

fn outcome_count_lines(counts: &BTreeMap<String, usize>) -> Vec<String> {
    counts
        .iter()
        .map(|(outcome, count)| format!("stats_outcome_{outcome}={count}"))
        .collect()
}

fn outcome_baseline_count_lines(counts: &BTreeMap<String, usize>) -> Vec<String> {
    counts
        .iter()
        .map(|(outcome, count)| format!("baseline_stats_outcome_{outcome}={count}"))
        .collect()
}

fn outcome_delta_lines(deltas: &BTreeMap<String, isize>) -> Vec<String> {
    deltas
        .iter()
        .map(|(outcome, delta)| format!("delta_outcome_{outcome}={delta}"))
        .collect()
}

fn grouped_count_lines(counts: &BTreeMap<String, usize>) -> Vec<String> {
    counts
        .iter()
        .map(|(group, count)| format!("stats_group_{group}={count}"))
        .collect()
}

fn grouped_baseline_count_lines(counts: &BTreeMap<String, usize>) -> Vec<String> {
    counts
        .iter()
        .map(|(group, count)| format!("baseline_stats_group_{group}={count}"))
        .collect()
}

fn grouped_delta_lines(deltas: &BTreeMap<String, isize>) -> Vec<String> {
    deltas
        .iter()
        .map(|(group, delta)| format!("delta_group_{group}={delta}"))
        .collect()
}

fn time_bucket_count_lines(counts: &BTreeMap<String, usize>) -> Vec<String> {
    counts
        .iter()
        .map(|(bucket, count)| format!("stats_bucket_{bucket}={count}"))
        .collect()
}

fn time_bucket_baseline_count_lines(counts: &BTreeMap<String, usize>) -> Vec<String> {
    counts
        .iter()
        .map(|(bucket, count)| format!("baseline_stats_bucket_{bucket}={count}"))
        .collect()
}

fn time_bucket_delta_lines(deltas: &BTreeMap<String, isize>) -> Vec<String> {
    deltas
        .iter()
        .map(|(bucket, delta)| format!("delta_bucket_{bucket}={delta}"))
        .collect()
}

fn aggregate_option_lines(stats: &PlanningTraceAggregateStats) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(bucket_size_ns) = stats.bucket_size_ns {
        lines.push(format!("stats_bucket_size_ns={bucket_size_ns}"));
    }
    if let Some(top_groups_limit) = stats.top_groups_limit {
        lines.push(format!("stats_top_groups_limit={top_groups_limit}"));
    }
    lines
}

fn trace_identity_lines(trace: &PlanningTraceSummary) -> Vec<String> {
    let mut lines = vec![format!("trace_id={}", trace.trace_id.0)];
    if let Some(request) = &trace.request {
        lines.push(format!("trace_request={request}"));
    }
    lines
}

fn trace_context_lines(trace: &PlanningTraceSummary) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(path) = &trace.path {
        lines.push(format!("trace_path={path:?}"));
    }
    if let Some(plan_control_kind) = &trace.plan_control_kind {
        lines.push(format!("trace_plan_control_kind={plan_control_kind:?}"));
    }
    if let Some(instruction) = &trace.instruction {
        lines.push(format!("trace_instruction={instruction}"));
    }
    if let Some(outcome) = &trace.outcome {
        lines.push(format!("trace_outcome={outcome}"));
        if matches!(
            outcome.as_str(),
            "history-based-clean-stop" | "repeated-continuation-preserving-stop"
        ) {
            lines.push(format!("trace_stop_aware_outcome={outcome}"));
        }
    }
    lines
}

fn trace_resume_signal_lines(trace: &PlanningTraceSummary) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(resume_provenance) = &trace.resume_provenance {
        lines.push(format!("trace_resume_provenance={resume_provenance:?}"));
    }
    if let Some(resume_confirmation_source) = &trace.resume_confirmation_source {
        lines.push(format!(
            "trace_resume_confirmation_source={resume_confirmation_source:?}"
        ));
    }
    if let Some(resume_stop_reason) = &trace.resume_stop_reason {
        lines.push(format!("trace_resume_stop_reason={resume_stop_reason:?}"));
    }
    if let Some(dominant_resume_stop_reason) = &trace.dominant_resume_stop_reason {
        lines.push(format!(
            "trace_dominant_resume_stop_reason={dominant_resume_stop_reason:?}"
        ));
    }
    if let Some(dominant_resume_confirmation_pattern) = &trace.dominant_resume_confirmation_pattern
    {
        lines.push(format!(
            "trace_dominant_resume_confirmation_source={:?}",
            dominant_resume_confirmation_pattern.source
        ));
        lines.push(format!(
            "trace_dominant_resume_confirmation_control_kind={:?}",
            dominant_resume_confirmation_pattern.control_kind
        ));
    }
    lines
}

fn trace_counter_lines(trace: &PlanningTraceSummary) -> [String; 6] {
    [
        format!(
            "trace_planner_rounds_consumed={}",
            trace.planner_rounds_consumed
        ),
        format!(
            "trace_non_consuming_resumed={}",
            trace.non_consuming_resumed_count
        ),
        format!("trace_status_answers={}", trace.status_answer_count),
        format!("trace_resumed_appends={}", trace.resumed_append_count),
        format!("trace_events={}", trace.event_count),
        format!("trace_last_updated_at_ns={}", trace.last_updated_at_ns),
    ]
}

fn trace_summary_lines(trace: &PlanningTraceSummary) -> Vec<String> {
    let mut lines = trace_identity_lines(trace);
    lines.extend(trace_context_lines(trace));
    lines.push(format!("trace_observations={}", trace.observation_count));
    lines.push(format!("trace_resumes={}", trace.resume_count));
    lines.extend(trace_resume_signal_lines(trace));
    lines.extend(trace_counter_lines(trace));
    lines
}

fn raw_trace_header_lines(trace: &PlanningTraceRecord, node_count: usize) -> [String; 3] {
    [
        format!("trace_id={}", trace.trace_id.0),
        format!("events={}", trace.events.len()),
        format!("nodes={node_count}"),
    ]
}

fn raw_trace_node_lines(
    index: usize,
    kind: PlanningTraceNodeKind,
    event_name: &str,
    summary: &str,
) -> [String; 3] {
    [
        format!("node[{index}].kind={}", format_trace_node_kind(kind)),
        format!("node[{index}].event={event_name}"),
        format!("node[{index}].summary={summary}"),
    ]
}

fn raw_trace_lines(trace: &PlanningTraceRecord) -> Vec<String> {
    let nodes = trace.nodes();
    let mut lines = Vec::from(raw_trace_header_lines(trace, nodes.len()));
    for node in nodes {
        lines.extend(raw_trace_node_lines(
            node.index,
            node.kind,
            node.event_name,
            &node.summary,
        ));
    }
    lines
}

fn print_session_trace_summary(trace: &SessionTraceSummary) {
    for line in session_trace_summary_lines(trace) {
        println!("{line}");
    }
}

fn session_trace_summary_lines(trace: &SessionTraceSummary) -> Vec<String> {
    let mut lines = vec![format!("session_id={}", trace.session_id.0)];
    lines.extend(trace_summary_lines(&trace.trace));
    lines
}

fn format_trace_node_kind(kind: PlanningTraceNodeKind) -> &'static str {
    match kind {
        PlanningTraceNodeKind::Observe => "observe",
        PlanningTraceNodeKind::ResumeObserve => "resume-observe",
        PlanningTraceNodeKind::PreparedObserve => "prepared-observe",
        PlanningTraceNodeKind::PreparedResumeObserve => "prepared-resume-observe",
        PlanningTraceNodeKind::Plan => "plan",
        PlanningTraceNodeKind::ResumePlan => "resume-plan",
        PlanningTraceNodeKind::ResumeAppendPlan => "resume-append-plan",
        PlanningTraceNodeKind::PreparedPlan => "prepared-plan",
        PlanningTraceNodeKind::PreparedResumePlan => "prepared-resume-plan",
        PlanningTraceNodeKind::StepStart => "step-start",
        PlanningTraceNodeKind::StepComplete => "step-complete",
        PlanningTraceNodeKind::Execute => "execute",
        PlanningTraceNodeKind::Merge => "merge",
    }
}

impl From<TracePathFilter> for PlannedExecutionPath {
    fn from(value: TracePathFilter) -> Self {
        match value {
            TracePathFilter::Tool => PlannedExecutionPath::Tool,
            TracePathFilter::Model => PlannedExecutionPath::Model,
            TracePathFilter::Knowledge => PlannedExecutionPath::Knowledge,
            TracePathFilter::Action => PlannedExecutionPath::Action,
        }
    }
}

impl From<CliTraceSort> for PlanningTraceSort {
    fn from(value: CliTraceSort) -> Self {
        match value {
            CliTraceSort::Recent => PlanningTraceSort::Recent,
            CliTraceSort::Events => PlanningTraceSort::Events,
            CliTraceSort::PlanControlKind => PlanningTraceSort::PlanControlKind,
            CliTraceSort::StopAwareOutcome => PlanningTraceSort::StopAwareOutcome,
            CliTraceSort::PlannerRoundsConsumed => PlanningTraceSort::PlannerRoundsConsumed,
            CliTraceSort::NonConsumingResumed => PlanningTraceSort::NonConsumingResumed,
            CliTraceSort::StatusAnswers => PlanningTraceSort::StatusAnswers,
            CliTraceSort::ResumedAppendPlans => PlanningTraceSort::ResumedAppendPlans,
            CliTraceSort::TraceId => PlanningTraceSort::TraceId,
        }
    }
}

impl From<CliTraceGroupBy> for PlanningTraceGroupBy {
    fn from(value: CliTraceGroupBy) -> Self {
        match value {
            CliTraceGroupBy::Path => PlanningTraceGroupBy::Path,
            CliTraceGroupBy::Outcome => PlanningTraceGroupBy::Outcome,
            CliTraceGroupBy::StopAwareOutcome => PlanningTraceGroupBy::StopAwareOutcome,
            CliTraceGroupBy::PlanControlKind => PlanningTraceGroupBy::PlanControlKind,
            CliTraceGroupBy::ResumeStopReason => PlanningTraceGroupBy::ResumeStopReason,
            CliTraceGroupBy::DominantResumeStopReason => {
                PlanningTraceGroupBy::DominantResumeStopReason
            }
            CliTraceGroupBy::ResumedAppendState => PlanningTraceGroupBy::ResumedAppendState,
            CliTraceGroupBy::ResumeStopReasonResumedAppendState => {
                PlanningTraceGroupBy::ResumeStopReasonResumedAppendState
            }
            CliTraceGroupBy::PathResumeStopReasonResumedAppendState => {
                PlanningTraceGroupBy::PathResumeStopReasonResumedAppendState
            }
            CliTraceGroupBy::OutcomeResumeStopReasonResumedAppendState => {
                PlanningTraceGroupBy::OutcomeResumeStopReasonResumedAppendState
            }
            CliTraceGroupBy::ResumeStopReasonDominantResumeConfirmationPattern => {
                PlanningTraceGroupBy::ResumeStopReasonDominantResumeConfirmationPattern
            }
            CliTraceGroupBy::OutcomeResumeStopReasonDominantResumeConfirmationPattern => {
                PlanningTraceGroupBy::OutcomeResumeStopReasonDominantResumeConfirmationPattern
            }
            CliTraceGroupBy::PathOutcomeResumeStopReasonDominantResumeConfirmationPattern => {
                PlanningTraceGroupBy::PathOutcomeResumeStopReasonDominantResumeConfirmationPattern
            }
            CliTraceGroupBy::DominantResumeConfirmationPattern => {
                PlanningTraceGroupBy::DominantResumeConfirmationPattern
            }
            CliTraceGroupBy::PathDominantResumeConfirmationPattern => {
                PlanningTraceGroupBy::PathDominantResumeConfirmationPattern
            }
            CliTraceGroupBy::OutcomeDominantResumeConfirmationPattern => {
                PlanningTraceGroupBy::OutcomeDominantResumeConfirmationPattern
            }
            CliTraceGroupBy::PathResumedAppendState => PlanningTraceGroupBy::PathResumedAppendState,
            CliTraceGroupBy::OutcomeResumedAppendState => {
                PlanningTraceGroupBy::OutcomeResumedAppendState
            }
            CliTraceGroupBy::ResumeConfirmationSourceResumedAppendState => {
                PlanningTraceGroupBy::ResumeConfirmationSourceResumedAppendState
            }
            CliTraceGroupBy::PathResumeConfirmationSourceResumedAppendState => {
                PlanningTraceGroupBy::PathResumeConfirmationSourceResumedAppendState
            }
            CliTraceGroupBy::OutcomeResumeConfirmationSourceResumedAppendState => {
                PlanningTraceGroupBy::OutcomeResumeConfirmationSourceResumedAppendState
            }
            CliTraceGroupBy::ResumeConfirmationSourcePlanControlKind => {
                PlanningTraceGroupBy::ResumeConfirmationSourcePlanControlKind
            }
            CliTraceGroupBy::OutcomeResumeConfirmationSourcePlanControlKind => {
                PlanningTraceGroupBy::OutcomeResumeConfirmationSourcePlanControlKind
            }
            CliTraceGroupBy::PathOutcome => PlanningTraceGroupBy::PathOutcome,
            CliTraceGroupBy::PathOutcomeDominantResumeConfirmationPattern => {
                PlanningTraceGroupBy::PathOutcomeDominantResumeConfirmationPattern
            }
            CliTraceGroupBy::PathOutcomeResumedAppendState => {
                PlanningTraceGroupBy::PathOutcomeResumedAppendState
            }
            CliTraceGroupBy::PathPlanControlKind => PlanningTraceGroupBy::PathPlanControlKind,
            CliTraceGroupBy::OutcomePlanControlKind => PlanningTraceGroupBy::OutcomePlanControlKind,
            CliTraceGroupBy::PathOutcomePlanControlKind => {
                PlanningTraceGroupBy::PathOutcomePlanControlKind
            }
            CliTraceGroupBy::PathResumeConfirmationSourcePlanControlKind => {
                PlanningTraceGroupBy::PathResumeConfirmationSourcePlanControlKind
            }
        }
    }
}

impl From<CliResumeProvenance> for ResumeProvenance {
    fn from(value: CliResumeProvenance) -> Self {
        match value {
            CliResumeProvenance::ExplicitContinue => ResumeProvenance::ExplicitContinue,
            CliResumeProvenance::LowBudgetPreplannedWrapUp => {
                ResumeProvenance::LowBudgetPreplannedWrapUp
            }
            CliResumeProvenance::LowBudgetStatusFollowUpConfirmation => {
                ResumeProvenance::LowBudgetStatusFollowUpConfirmation
            }
            CliResumeProvenance::HistoryBasedStatusFollowUpConfirmation => {
                ResumeProvenance::HistoryBasedStatusFollowUpConfirmation
            }
        }
    }
}

impl From<CliResumeConfirmationSource> for ResumeConfirmationSource {
    fn from(value: CliResumeConfirmationSource) -> Self {
        match value {
            CliResumeConfirmationSource::LowBudget => ResumeConfirmationSource::LowBudget,
            CliResumeConfirmationSource::HistoryBased => ResumeConfirmationSource::HistoryBased,
        }
    }
}

impl From<CliResumeStopReason> for ResumeStopReason {
    fn from(value: CliResumeStopReason) -> Self {
        match value {
            CliResumeStopReason::HistoryBasedConfirmation => {
                ResumeStopReason::HistoryBasedConfirmation
            }
            CliResumeStopReason::RepeatedContinuationPreservingConfirmation => {
                ResumeStopReason::RepeatedContinuationPreservingConfirmation
            }
        }
    }
}

impl From<CliPlanControlKind> for PlanControlKind {
    fn from(value: CliPlanControlKind) -> Self {
        match value {
            CliPlanControlKind::DelegationStep => PlanControlKind::DelegationStep,
            CliPlanControlKind::DelegationMergeDirective => {
                PlanControlKind::DelegationMergeDirective
            }
            CliPlanControlKind::DelegationResultMerge => PlanControlKind::DelegationResultMerge,
            CliPlanControlKind::FrontloadedFollowUp => PlanControlKind::FrontloadedFollowUp,
            CliPlanControlKind::ControlFollowUp => PlanControlKind::ControlFollowUp,
            CliPlanControlKind::ExternalResultFollowUp => PlanControlKind::ExternalResultFollowUp,
            CliPlanControlKind::ExplicitFollowUp => PlanControlKind::ExplicitFollowUp,
            CliPlanControlKind::ResumedStatusFollowUp => PlanControlKind::ResumedStatusFollowUp,
            CliPlanControlKind::ResumedResumeConfirmationFollowUp => {
                PlanControlKind::ResumedResumeConfirmationFollowUp
            }
            CliPlanControlKind::ResumedHistoryConfirmationFollowUp => {
                PlanControlKind::ResumedHistoryConfirmationFollowUp
            }
            CliPlanControlKind::ResumedLowBudgetConfirmationFollowUp => {
                PlanControlKind::ResumedLowBudgetConfirmationFollowUp
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;
    use xagents_core::{
        ExecutionEvent, RemoteControlBoundarySummary, ResumeConfirmationPattern, RuntimeCommandId,
        SessionCompaction, SessionSnapshot, TaskId,
    };
    use xagents_protocol::SCHEMA_BUNDLE_CONTRACT;
    use xagents_session::PlanningTraceAggregateStats;

    fn schema_bundle_contract_entry(key: &str) -> xagents_protocol::SchemaBundleContractEntry {
        SCHEMA_BUNDLE_CONTRACT
            .iter()
            .copied()
            .find(|entry| entry.key_str() == key)
            .expect("schema bundle contract entry")
    }

    fn empty_aggregate_stats() -> PlanningTraceAggregateStats {
        PlanningTraceAggregateStats {
            plan_control_kind_counts: BTreeMap::new(),
            grouped_by: Vec::new(),
            bucket_size_ns: None,
            top_groups_limit: None,
            planner_rounds_consumed_total: 0,
            consuming_traces: 0,
            non_consuming_resumed_total: 0,
            non_consuming_resumed_traces: 0,
            status_answer_total: 0,
            status_answer_traces: 0,
            resumed_append_total: 0,
            resumed_append_traces: 0,
            resumed_append_state_counts: BTreeMap::new(),
            resume_provenance_counts: BTreeMap::new(),
            resume_confirmation_source_counts: BTreeMap::new(),
            resume_stop_reason_counts: BTreeMap::new(),
            dominant_resume_stop_reason_counts: BTreeMap::new(),
            dominant_resume_confirmation_pattern_counts: BTreeMap::new(),
            stop_aware_outcome_counts: BTreeMap::new(),
            path_counts: BTreeMap::new(),
            outcome_counts: BTreeMap::new(),
            grouped_counts: BTreeMap::new(),
            time_buckets: BTreeMap::new(),
        }
    }

    fn empty_aggregate_comparison() -> PlanningTraceAggregateComparison {
        PlanningTraceAggregateComparison {
            plan_control_kind_deltas: BTreeMap::new(),
            baseline_stats: empty_aggregate_stats(),
            resumed_append_state_deltas: BTreeMap::new(),
            resume_provenance_deltas: BTreeMap::new(),
            resume_confirmation_source_deltas: BTreeMap::new(),
            resume_stop_reason_deltas: BTreeMap::new(),
            dominant_resume_stop_reason_deltas: BTreeMap::new(),
            dominant_resume_confirmation_pattern_deltas: BTreeMap::new(),
            stop_aware_outcome_deltas: BTreeMap::new(),
            path_deltas: BTreeMap::new(),
            outcome_deltas: BTreeMap::new(),
            grouped_deltas: BTreeMap::new(),
            time_bucket_deltas: BTreeMap::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn query_options_present_with(
        path: Option<TracePathFilter>,
        plan_control_kind: Option<CliPlanControlKind>,
        outcome: Option<String>,
        group_by: Vec<CliTraceGroupBy>,
        sort: CliTraceSort,
        offset: usize,
        limit: Option<usize>,
    ) -> bool {
        trace_detail_query_options_present(
            &path,
            &plan_control_kind,
            &outcome,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &group_by,
            &None,
            &None,
            sort,
            offset,
            &limit,
        )
    }

    #[test]
    fn profile_name_accepts_simple_ids() {
        for name in ["coding-default", "domain_blank", "profile.v1", "abc123"] {
            validate_profile_name(name).expect("profile name should be accepted");
        }
    }

    #[test]
    fn profile_name_rejects_path_like_ids() {
        for name in [
            "",
            ".",
            "..",
            "../escape",
            "nested/profile",
            "/absolute",
            "has space",
        ] {
            let error =
                validate_profile_name(name).expect_err("profile name should reject path syntax");
            assert!(error.to_string().contains("simple profile id"));
        }
    }

    #[test]
    fn cancel_subcommand_builds_runtime_cancel_command() {
        let command = cancel_runtime_command("session-1".to_string(), "user cancel".to_string());

        assert_eq!(command.id(), RuntimeCommandId::CancelSession);
        let RuntimeCommand::CancelSession(input) = command else {
            panic!("expected cancel session command");
        };
        assert_eq!(input.session_id, SessionId("session-1".to_string()));
        assert_eq!(input.reason, "user cancel");
    }

    #[test]
    fn approve_subcommand_builds_runtime_approval_command() {
        let command = approve_runtime_command(
            "session-1".to_string(),
            "call-1".to_string(),
            None,
            AgentProfile::coding_default(),
        );

        assert_eq!(command.id(), RuntimeCommandId::ApprovePendingToolApproval);
        let RuntimeCommand::ApprovePendingToolApproval(input) = command else {
            panic!("expected approve pending tool approval command");
        };
        assert_eq!(input.target.session_id, SessionId("session-1".to_string()));
        assert_eq!(
            input.target.selector.call_id,
            ToolCallId("call-1".to_string())
        );
        assert_eq!(input.target.selector.request_id, None);
        assert_eq!(input.profile, AgentProfile::coding_default());
    }

    #[test]
    fn deny_subcommand_builds_runtime_approval_command() {
        let command = deny_runtime_command(
            "session-1".to_string(),
            "call-1".to_string(),
            None,
            "denied by user".to_string(),
            AgentProfile::coding_default(),
        );

        assert_eq!(command.id(), RuntimeCommandId::DenyPendingToolApproval);
        let RuntimeCommand::DenyPendingToolApproval(input) = command else {
            panic!("expected deny pending tool approval command");
        };
        assert_eq!(input.target.session_id, SessionId("session-1".to_string()));
        assert_eq!(
            input.target.selector.call_id,
            ToolCallId("call-1".to_string())
        );
        assert_eq!(input.target.selector.request_id, None);
        assert_eq!(input.reason, "denied by user");
        assert_eq!(input.profile, AgentProfile::coding_default());
    }

    #[test]
    fn approve_subcommand_keeps_optional_request_id_in_selector() {
        let command = approve_runtime_command(
            "session-1".to_string(),
            "call-1".to_string(),
            Some("request-1".to_string()),
            AgentProfile::coding_default(),
        );

        let RuntimeCommand::ApprovePendingToolApproval(input) = command else {
            panic!("expected approve pending tool approval command");
        };
        assert_eq!(
            input.target.selector.request_id,
            Some(PendingToolApprovalId("request-1".to_string()))
        );
    }

    #[test]
    fn deny_subcommand_keeps_optional_request_id_in_selector() {
        let command = deny_runtime_command(
            "session-1".to_string(),
            "call-1".to_string(),
            Some("request-1".to_string()),
            "denied by user".to_string(),
            AgentProfile::coding_default(),
        );

        let RuntimeCommand::DenyPendingToolApproval(input) = command else {
            panic!("expected deny pending tool approval command");
        };
        assert_eq!(
            input.target.selector.request_id,
            Some(PendingToolApprovalId("request-1".to_string()))
        );
    }

    #[test]
    fn runtime_cancel_command_output_keeps_session_handle_format() {
        let result = RuntimeCommandResult {
            metadata: xagents_core::RuntimeCommandMetadata::builtin(
                RuntimeCommandId::CancelSession,
            ),
            output: RuntimeCommandOutput::CancelSession(xagents_core::CancelSessionCommandOutput {
                session_id: SessionId("session-1".to_string()),
                task_id: TaskId("task-1".to_string()),
                state: ExecutionState::Cancelled,
                final_output: "session cancelled: user cancel".to_string(),
            }),
        };

        assert_eq!(
            runtime_command_output_lines(result),
            session_handle_lines(
                &SessionId("session-1".to_string()),
                &ExecutionState::Cancelled,
                "session cancelled: user cancel",
            )
        );
    }

    #[test]
    fn runtime_approve_command_output_keeps_session_handle_format() {
        let result = RuntimeCommandResult {
            metadata: xagents_core::RuntimeCommandMetadata::builtin(
                RuntimeCommandId::ApprovePendingToolApproval,
            ),
            output: RuntimeCommandOutput::ApprovePendingToolApproval(
                xagents_core::PendingToolApprovalCommandOutput {
                    session_id: SessionId("session-1".to_string()),
                    task_id: TaskId("task-1".to_string()),
                    state: ExecutionState::Running,
                    final_output: "approval recorded".to_string(),
                },
            ),
        };

        assert_eq!(
            runtime_command_output_lines(result),
            session_handle_lines(
                &SessionId("session-1".to_string()),
                &ExecutionState::Running,
                "approval recorded",
            )
        );
    }

    #[test]
    fn runtime_deny_command_output_keeps_session_handle_format() {
        let result = RuntimeCommandResult {
            metadata: xagents_core::RuntimeCommandMetadata::builtin(
                RuntimeCommandId::DenyPendingToolApproval,
            ),
            output: RuntimeCommandOutput::DenyPendingToolApproval(
                xagents_core::PendingToolApprovalCommandOutput {
                    session_id: SessionId("session-1".to_string()),
                    task_id: TaskId("task-1".to_string()),
                    state: ExecutionState::Cancelled,
                    final_output: "denial recorded".to_string(),
                },
            ),
        };

        assert_eq!(
            runtime_command_output_lines(result),
            session_handle_lines(
                &SessionId("session-1".to_string()),
                &ExecutionState::Cancelled,
                "denial recorded",
            )
        );
    }

    #[test]
    fn remote_control_session_snapshot_pretty_json_output_is_stable_json_object() {
        let output = remote_control_session_snapshot_pretty_json(
            &xagents_core::RemoteControlSessionSnapshot {
                session_id: SessionId("session-1".to_string()),
                boundary: Some(xagents_core::RemoteControlBoundarySummary::Missing),
                control_request: None,
                requests: Vec::new(),
            },
        )
        .expect("snapshot json");

        let parsed = parse_remote_control_session_snapshot_output(&output);
        assert_eq!(parsed.session_id, SessionId("session-1".to_string()));
        assert_eq!(
            parsed.boundary,
            Some(xagents_core::RemoteControlBoundarySummary::Missing)
        );
        assert!(parsed.control_request.is_none());
        assert!(parsed.requests.is_empty());
    }

    #[tokio::test]
    async fn remote_snapshot_command_output_uses_runtime_snapshot_contract() {
        let state_dir = unique_test_state_dir("remote-snapshot");
        let runtime = build_runtime(&state_dir).expect("runtime");
        let session_id = SessionId("session-1".to_string());

        let output = remote_snapshot_command_output(&runtime, session_id.clone())
            .await
            .expect("remote snapshot output");
        let parsed = parse_remote_control_session_snapshot_output(&output);

        assert_eq!(parsed.session_id, session_id);
        assert_eq!(parsed.boundary, Some(RemoteControlBoundarySummary::Missing));
        assert!(parsed.control_request.is_none());
        assert!(parsed.requests.is_empty());

        std::fs::remove_dir_all(state_dir).ok();
    }

    #[test]
    fn remote_control_request_record_pretty_json_output_is_stable_json_object() {
        let output =
            remote_control_request_record_pretty_json(&xagents_core::RemoteControlRequestRecord {
                request_id: xagents_core::RemoteControlRequestId("remote-request-1".to_string()),
                session_id: SessionId("session-1".to_string()),
                actor_role: xagents_core::RemoteControlActorRole::Viewer,
                kind: xagents_core::RemoteControlRequestKind::AttachViewer,
                target: xagents_core::RemoteControlTarget::Session {
                    session_id: SessionId("session-1".to_string()),
                    generation: None,
                },
                payload: xagents_core::RemoteControlRequestPayload::None,
                state: xagents_core::RemoteControlRequestLifecycleState::Admitted,
                boundary: Some(xagents_core::RemoteControlBoundarySummary::Missing),
                control_request: None,
                resolution_summary: None,
                attach_payload: None,
                message: None,
                cancelled_by: None,
                cancel_reason: None,
            })
            .expect("request json");

        let parsed = parse_remote_control_request_record_output(&output);
        assert_eq!(
            parsed.request_id,
            xagents_core::RemoteControlRequestId("remote-request-1".to_string())
        );
        assert_eq!(
            parsed.state,
            xagents_core::RemoteControlRequestLifecycleState::Admitted
        );
    }

    #[test]
    fn remote_control_response_envelope_pretty_json_output_is_stable_json_object() {
        let output = remote_control_response_envelope_pretty_json(
            &xagents_core::RemoteControlResponseEnvelope {
                request_id: xagents_core::RemoteControlRequestId("remote-response-1".to_string()),
                session_id: SessionId("session-1".to_string()),
                outcome: xagents_core::RemoteControlResponseOutcome::Completed,
                boundary: Some(xagents_core::RemoteControlBoundarySummary::Missing),
                control_request: None,
                resolution_summary: None,
                attach_payload: None,
                message: Some("remote forwarded".to_string()),
            },
        )
        .expect("response json");

        let parsed = parse_remote_control_response_output(&output);
        assert_eq!(
            parsed.request_id,
            xagents_core::RemoteControlRequestId("remote-response-1".to_string())
        );
        assert_eq!(
            parsed.outcome,
            xagents_core::RemoteControlResponseOutcome::Completed
        );
        assert_eq!(parsed.message, Some("remote forwarded".to_string()));
    }

    #[tokio::test]
    async fn remote_request_command_output_uses_registered_runtime_request_record() {
        let state_dir = unique_test_state_dir("remote-request");
        let runtime = build_runtime(&state_dir).expect("runtime");
        let request = xagents_core::RemoteControlRequestEnvelope {
            request_id: xagents_core::RemoteControlRequestId("remote-request-1".to_string()),
            session_id: SessionId("session-1".to_string()),
            actor_role: xagents_core::RemoteControlActorRole::Viewer,
            kind: xagents_core::RemoteControlRequestKind::AttachViewer,
            target: xagents_core::RemoteControlTarget::Session {
                session_id: SessionId("session-1".to_string()),
                generation: None,
            },
            payload: xagents_core::RemoteControlRequestPayload::None,
        };
        runtime
            .register_remote_control_request(&request)
            .await
            .expect("register request");

        let output = remote_request_command_output(&runtime, request.request_id.clone())
            .expect("remote request output");
        let parsed = parse_remote_control_request_record_output(&output);

        assert_eq!(parsed.request_id, request.request_id);
        assert_eq!(parsed.session_id, request.session_id);
        assert_eq!(
            parsed.state,
            xagents_core::RemoteControlRequestLifecycleState::Blocked
        );
        assert_eq!(parsed.boundary, Some(RemoteControlBoundarySummary::Missing));

        std::fs::remove_dir_all(state_dir).ok();
    }

    #[test]
    fn remote_request_command_output_errors_for_unknown_request_id() {
        let state_dir = unique_test_state_dir("remote-request-missing");
        let runtime = build_runtime(&state_dir).expect("runtime");

        let error = remote_request_command_output(
            &runtime,
            xagents_core::RemoteControlRequestId("missing-request".to_string()),
        )
        .expect_err("missing remote request should error");
        assert!(
            error
                .to_string()
                .contains("remote control request missing-request not found")
        );

        std::fs::remove_dir_all(state_dir).ok();
    }

    #[tokio::test]
    async fn remote_forward_command_output_uses_transport_neutral_request_contract() {
        let state_dir = unique_test_state_dir("remote-forward");
        let profile = shell_pending_approval_profile();
        let runtime = build_runtime_for_profile(&state_dir, &profile).expect("runtime");
        let pending = runtime
            .start_task(
                "shell:printf 'remote forward approve\\n'".to_string(),
                profile.clone(),
            )
            .await
            .expect("start pending task");
        let inspection = runtime
            .inspect_pending_tool_approval(&pending.session_id)
            .await
            .expect("inspect pending approval");
        let xagents_runtime::PendingToolApprovalInspection::Waiting(handle) = inspection else {
            panic!("expected waiting pending approval");
        };
        let request = xagents_core::RemoteControlRequestEnvelope {
            request_id: xagents_core::RemoteControlRequestId(
                "remote-forward-approve-cli-1".to_string(),
            ),
            session_id: pending.session_id.clone(),
            actor_role: xagents_core::RemoteControlActorRole::Controller,
            kind: xagents_core::RemoteControlRequestKind::ApprovePendingToolApproval,
            target: xagents_core::RemoteControlTarget::PendingApproval {
                session_id: pending.session_id.clone(),
                call_id: handle.pending_approval.call.id.clone(),
                request_id: handle.pending_approval.request_id.clone(),
            },
            payload: xagents_core::RemoteControlRequestPayload::PendingApprovalResolution {
                reason: None,
                profile,
            },
        };
        let request_path = write_test_json_file(
            &state_dir,
            "remote-forward-request.json",
            &serde_json::to_string_pretty(&request).expect("serialize request"),
        );

        let output = remote_forward_command_output(&state_dir, &request_path)
            .await
            .expect("remote forward output");
        let parsed = parse_remote_control_response_output(&output);

        assert_eq!(parsed.request_id, request.request_id);
        assert_eq!(parsed.session_id, pending.session_id);
        assert_eq!(
            parsed.outcome,
            xagents_core::RemoteControlResponseOutcome::Completed
        );
        assert_eq!(
            parsed.resolution_summary,
            Some(xagents_core::ControlRequestResolutionSummary::Approved)
        );

        std::fs::remove_dir_all(state_dir).ok();
    }

    #[tokio::test]
    async fn remote_forward_command_output_rejects_live_only_attach_request_kinds() {
        let state_dir = unique_test_state_dir("remote-forward-live-only-attach");
        let session_id = SessionId("session-live-only".to_string());

        for kind in [
            xagents_core::RemoteControlRequestKind::AttachController,
            xagents_core::RemoteControlRequestKind::AttachViewer,
            xagents_core::RemoteControlRequestKind::ReconnectController,
        ] {
            let kind_label = format!("{kind:?}");
            let request = xagents_core::RemoteControlRequestEnvelope {
                request_id: xagents_core::RemoteControlRequestId(format!(
                    "remote-forward-live-only-{kind:?}"
                )),
                session_id: session_id.clone(),
                actor_role: xagents_core::RemoteControlActorRole::Controller,
                kind: kind.clone(),
                target: xagents_core::RemoteControlTarget::Session {
                    session_id: session_id.clone(),
                    generation: Some(7),
                },
                payload: xagents_core::RemoteControlRequestPayload::None,
            };
            let request_path = write_test_json_file(
                &state_dir,
                &format!("remote-forward-live-only-{kind_label}.json"),
                &serde_json::to_string_pretty(&request).expect("serialize request"),
            );

            let error = remote_forward_command_output(&state_dir, &request_path)
                .await
                .expect_err("live-only attach request should error");
            let message = error.to_string();

            assert!(message.contains(
                "remote-forward only supports standalone-safe persisted control requests"
            ));
            assert!(message.contains("process-local live runtime state"));
            assert!(message.contains(&kind_label));
        }

        std::fs::remove_dir_all(state_dir).ok();
    }

    #[tokio::test]
    async fn remote_forward_command_output_rejects_live_only_attached_lease_request_kinds() {
        let state_dir = unique_test_state_dir("remote-forward-live-only-lease");
        let session_id = SessionId("session-live-only".to_string());

        for kind in [
            xagents_core::RemoteControlRequestKind::ReleaseAttachedReconnect,
            xagents_core::RemoteControlRequestKind::InterruptAttachedReconnect,
            xagents_core::RemoteControlRequestKind::DeferredCancelAttachedReconnect,
        ] {
            let kind_label = format!("{kind:?}");
            let request = xagents_core::RemoteControlRequestEnvelope {
                request_id: xagents_core::RemoteControlRequestId(format!(
                    "remote-forward-live-only-{kind:?}"
                )),
                session_id: session_id.clone(),
                actor_role: xagents_core::RemoteControlActorRole::Controller,
                kind: kind.clone(),
                target: xagents_core::RemoteControlTarget::ReconnectLease {
                    session_id: session_id.clone(),
                    lease: xagents_core::AttachedReconnectLeaseToken {
                        session_id: session_id.clone(),
                        task_id: TaskId("task-live-only".to_string()),
                        generation: 7,
                        claim_id: 11,
                    },
                },
                payload: xagents_core::RemoteControlRequestPayload::None,
            };
            let request_path = write_test_json_file(
                &state_dir,
                &format!("remote-forward-live-only-{kind_label}.json"),
                &serde_json::to_string_pretty(&request).expect("serialize request"),
            );

            let error = remote_forward_command_output(&state_dir, &request_path)
                .await
                .expect_err("live-only attached lease request should error");
            let message = error.to_string();

            assert!(message.contains(
                "remote-forward only supports standalone-safe persisted control requests"
            ));
            assert!(message.contains("process-local live runtime state"));
            assert!(message.contains(&kind_label));
        }

        std::fs::remove_dir_all(state_dir).ok();
    }

    #[tokio::test]
    async fn remote_forward_command_output_errors_for_malformed_json() {
        let state_dir = unique_test_state_dir("remote-forward-malformed");
        let request_path = state_dir.join("invalid-request.json");
        std::fs::write(&request_path, "{ invalid json").expect("write malformed json");

        let error = remote_forward_command_output(&state_dir, &request_path)
            .await
            .expect_err("malformed remote request should error");
        assert!(
            error
                .to_string()
                .contains("failed to deserialize remote control request envelope")
        );
        assert!(error.to_string().contains("invalid-request.json"));

        std::fs::remove_dir_all(state_dir).ok();
    }

    #[tokio::test]
    async fn remote_forward_command_output_errors_for_missing_request_file() {
        let state_dir = unique_test_state_dir("remote-forward-missing");
        let request_path = state_dir.join("missing-request.json");

        let error = remote_forward_command_output(&state_dir, &request_path)
            .await
            .expect_err("missing remote request file should error");
        assert!(
            error
                .to_string()
                .contains("failed to read remote control request envelope")
        );
        assert!(error.to_string().contains("missing-request.json"));

        std::fs::remove_dir_all(state_dir).ok();
    }

    #[tokio::test]
    async fn remote_forward_command_output_rejects_live_runtime_only_request_kind() {
        let state_dir = unique_test_state_dir("remote-forward-attach-viewer");
        let request = xagents_core::RemoteControlRequestEnvelope {
            request_id: xagents_core::RemoteControlRequestId(
                "remote-forward-attach-viewer-1".to_string(),
            ),
            session_id: SessionId("session-1".to_string()),
            actor_role: xagents_core::RemoteControlActorRole::Viewer,
            kind: xagents_core::RemoteControlRequestKind::AttachViewer,
            target: xagents_core::RemoteControlTarget::Session {
                session_id: SessionId("session-1".to_string()),
                generation: None,
            },
            payload: xagents_core::RemoteControlRequestPayload::None,
        };
        let request_path = write_test_json_file(
            &state_dir,
            "remote-forward-attach-viewer.json",
            &serde_json::to_string_pretty(&request).expect("serialize request"),
        );

        let error = remote_forward_command_output(&state_dir, &request_path)
            .await
            .expect_err("attach-viewer request should be rejected");
        assert!(
            error
                .to_string()
                .contains("standalone-safe persisted control requests")
        );
        assert!(error.to_string().contains("AttachViewer"));

        std::fs::remove_dir_all(state_dir).ok();
    }

    fn parse_schema_bundle_output(output: &str) -> SchemaBundle {
        serde_json::from_str(output).expect("valid schema bundle json")
    }

    fn parse_remote_control_session_snapshot_output(
        output: &str,
    ) -> xagents_core::RemoteControlSessionSnapshot {
        serde_json::from_str(output).expect("valid remote control session snapshot json")
    }

    fn parse_remote_control_request_record_output(
        output: &str,
    ) -> xagents_core::RemoteControlRequestRecord {
        serde_json::from_str(output).expect("valid remote control request record json")
    }

    fn parse_remote_control_response_output(
        output: &str,
    ) -> xagents_core::RemoteControlResponseEnvelope {
        serde_json::from_str(output).expect("valid remote control response json")
    }

    fn shell_pending_approval_profile() -> AgentProfile {
        let mut profile = AgentProfile::coding_default();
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
        profile.permission_policy.auto_allow = false;
        profile
    }

    fn write_test_json_file(dir: &Path, name: &str, json: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, json).expect("write test json file");
        path
    }

    fn schema_bundle_output_keys(output: &str) -> Vec<String> {
        let mut keys = output
            .lines()
            .filter_map(|line| {
                if !line.starts_with("  \"") || line.starts_with("    \"") {
                    return None;
                }

                let key = line
                    .strip_prefix("  \"")?
                    .split_once("\":")
                    .map(|(key, _)| key)?;
                Some(key.to_string())
            })
            .collect::<Vec<_>>();
        keys.sort_unstable();
        keys
    }

    fn unique_test_state_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "xagents-cli-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("unix time")
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).expect("create temp state dir");
        dir
    }

    #[test]
    fn schema_bundle_pretty_json_output_is_stable_json_object() {
        let bundle = export_schema_bundle();
        let output = schema_bundle_pretty_json(&bundle).expect("schema json");

        assert!(output.starts_with("{\n  \"execution_event\":"));
        assert_eq!(schema_bundle_output_keys(&output), {
            let mut keys = SCHEMA_BUNDLE_CONTRACT
                .iter()
                .map(|entry| entry.key_str().to_string())
                .collect::<Vec<_>>();
            keys.sort_unstable();
            keys
        });
    }

    #[test]
    fn schema_bundle_pretty_json_exposes_all_top_level_schema_objects() {
        let bundle = export_schema_bundle();
        let output = schema_bundle_pretty_json(&bundle).expect("schema json");
        let parsed_bundle = parse_schema_bundle_output(&output);

        for entry in SCHEMA_BUNDLE_CONTRACT {
            let _ = entry
                .schema(&parsed_bundle)
                .as_object()
                .expect("schema bundle entry should serialize as object");
        }
    }

    #[test]
    fn schema_bundle_pretty_json_preserves_top_level_schema_shapes() {
        let bundle = export_schema_bundle();
        let output = schema_bundle_pretty_json(&bundle).expect("schema json");
        let parsed_bundle = parse_schema_bundle_output(&output);

        for entry in SCHEMA_BUNDLE_CONTRACT {
            if entry.is_variant() {
                let _ = entry
                    .schema(&parsed_bundle)
                    .as_object()
                    .expect("schema bundle entry should serialize as object");
                assert!(
                    entry.variant_schema_variants(&parsed_bundle).is_some(),
                    "expected oneOf schema shape for {}",
                    entry.key_str()
                );
            } else {
                assert_eq!(
                    entry.object_schema_type(&parsed_bundle),
                    Some("object"),
                    "expected object schema type for {}",
                    entry.key_str()
                );
            }
        }
    }

    #[test]
    fn schema_bundle_pretty_json_exposes_schema_object_properties() {
        let bundle = export_schema_bundle();
        let output = schema_bundle_pretty_json(&bundle).expect("schema json");
        let parsed_bundle = parse_schema_bundle_output(&output);
        let planner_context = schema_bundle_contract_entry("planner_context_packet");
        let session_compaction = schema_bundle_contract_entry("session_compaction");

        assert_eq!(
            planner_context.object_schema_type(&parsed_bundle),
            Some("object")
        );
        let planner_context_properties = planner_context
            .object_schema_properties(&parsed_bundle)
            .expect("planner_context_packet properties");
        assert!(planner_context_properties.contains_key("memory_packet"));
        assert!(planner_context_properties.contains_key("control_plane_budget"));
        assert!(planner_context_properties.contains_key("dominant_resume_stop_reason"));

        assert_eq!(
            session_compaction.object_schema_type(&parsed_bundle),
            Some("object")
        );
        let session_compaction_properties = session_compaction
            .object_schema_properties(&parsed_bundle)
            .expect("session_compaction properties");
        assert!(session_compaction_properties.contains_key("summary"));
        assert!(session_compaction_properties.contains_key("memory_packet"));
        assert!(session_compaction_properties.contains_key("active_events_from_seq"));
    }

    #[test]
    fn schema_bundle_pretty_json_exposes_additional_schema_object_properties() {
        let bundle = export_schema_bundle();
        let output = schema_bundle_pretty_json(&bundle).expect("schema json");
        let parsed_bundle = parse_schema_bundle_output(&output);
        let tool_call = schema_bundle_contract_entry("tool_call");
        let tool_result = schema_bundle_contract_entry("tool_result");

        assert_eq!(tool_call.object_schema_type(&parsed_bundle), Some("object"));
        let tool_call_properties = tool_call
            .object_schema_properties(&parsed_bundle)
            .expect("tool_call properties");
        assert!(tool_call_properties.contains_key("id"));
        assert!(tool_call_properties.contains_key("tool_name"));
        assert!(tool_call_properties.contains_key("arguments"));

        assert_eq!(
            tool_result.object_schema_type(&parsed_bundle),
            Some("object")
        );
        let tool_result_properties = tool_result
            .object_schema_properties(&parsed_bundle)
            .expect("tool_result properties");
        assert!(tool_result_properties.contains_key("success"));
        assert!(tool_result_properties.contains_key("output"));
        assert!(tool_result_properties.contains_key("error"));
    }

    #[test]
    fn schema_bundle_pretty_json_exposes_tool_result_error_definition() {
        let bundle = export_schema_bundle();
        let output = schema_bundle_pretty_json(&bundle).expect("schema json");
        let parsed_bundle = parse_schema_bundle_output(&output);
        let tool_result = schema_bundle_contract_entry("tool_result");

        let tool_error_properties = tool_result
            .object_schema_definition_properties(&parsed_bundle, "ToolError")
            .expect("ToolError properties");

        assert!(tool_error_properties.contains_key("kind"));
        assert!(tool_error_properties.contains_key("message"));
    }

    #[test]
    fn schema_bundle_pretty_json_exposes_tool_error_kind_enum_values() {
        let bundle = export_schema_bundle();
        let output = schema_bundle_pretty_json(&bundle).expect("schema json");
        let parsed_bundle = parse_schema_bundle_output(&output);
        let tool_result = schema_bundle_contract_entry("tool_result");

        let tool_error_kind_enum = tool_result
            .object_schema_definition_enum_values(&parsed_bundle, "ToolErrorKind")
            .expect("ToolErrorKind enum");
        let values: Vec<_> = tool_error_kind_enum
            .iter()
            .filter_map(serde_json::Value::as_str)
            .collect();

        assert_eq!(
            values,
            vec![
                "Validation",
                "PermissionDenied",
                "ExecutionFailed",
                "Timeout",
                "Cancelled",
                "NotImplemented",
            ]
        );
    }

    #[test]
    fn schema_bundle_pretty_json_exposes_session_snapshot_properties() {
        let bundle = export_schema_bundle();
        let output = schema_bundle_pretty_json(&bundle).expect("schema json");
        let parsed_bundle = parse_schema_bundle_output(&output);
        let session_snapshot = schema_bundle_contract_entry("session_snapshot");

        assert_eq!(
            session_snapshot.object_schema_type(&parsed_bundle),
            Some("object")
        );
        let session_snapshot_properties = session_snapshot
            .object_schema_properties(&parsed_bundle)
            .expect("session_snapshot properties");
        assert!(session_snapshot_properties.contains_key("task_id"));
        assert!(session_snapshot_properties.contains_key("turns_completed"));
        assert!(session_snapshot_properties.contains_key("last_compaction_seq"));
        assert!(session_snapshot_properties.contains_key("events_written"));
    }

    #[test]
    fn schema_bundle_pretty_json_exposes_execution_event_variants() {
        let bundle = export_schema_bundle();
        let output = schema_bundle_pretty_json(&bundle).expect("schema json");
        let parsed_bundle = parse_schema_bundle_output(&output);
        let execution_event = schema_bundle_contract_entry("execution_event");

        let _ = execution_event
            .schema(&parsed_bundle)
            .as_object()
            .expect("schema bundle entry should serialize as object");
        let variants = execution_event
            .variant_schema_variants(&parsed_bundle)
            .expect("execution_event oneOf variants");
        assert!(
            !variants.is_empty(),
            "execution_event should expose variants"
        );

        let coordinator_observation_properties = execution_event
            .variant_schema_properties(&parsed_bundle, "CoordinatorObservationRecorded")
            .expect("CoordinatorObservationRecorded properties");
        assert!(coordinator_observation_properties.contains_key("observation"));
        assert!(coordinator_observation_properties.contains_key("control_plane_budget"));
        assert!(coordinator_observation_properties.contains_key("non_consuming_resumed"));

        let task_queue_properties = execution_event
            .variant_schema_properties(&parsed_bundle, "TaskQueueRecorded")
            .expect("TaskQueueRecorded properties");
        assert!(task_queue_properties.contains_key("queue_update_action"));
        assert!(task_queue_properties.contains_key("resume_confirmation_source"));
        assert!(task_queue_properties.contains_key("resume_stop_reason"));

        let tool_call_completed_properties = execution_event
            .variant_schema_properties(&parsed_bundle, "ToolCallCompleted")
            .expect("ToolCallCompleted properties");
        assert!(tool_call_completed_properties.contains_key("call_id"));
        assert!(tool_call_completed_properties.contains_key("result"));
    }

    #[test]
    fn session_handle_output_lines_are_stable() {
        assert_eq!(
            session_handle_lines(
                &SessionId("session-1".to_string()),
                &ExecutionState::Completed,
                "final answer",
            ),
            [
                "session_id=session-1".to_string(),
                "state=Completed".to_string(),
                "final answer".to_string(),
            ]
        );
    }

    #[test]
    fn run_command_accepts_explicit_session_id() {
        let cli = Cli::try_parse_from([
            "xagents-cli",
            "run",
            "--session-id",
            "session-1",
            "--profile",
            "coding-default",
            "shell:printf 'hi\\n'",
        ])
        .expect("parse run command");

        match cli.command {
            Commands::Run {
                session_id,
                profile,
                input,
            } => {
                assert_eq!(session_id.as_deref(), Some("session-1"));
                assert_eq!(profile, "coding-default");
                assert_eq!(input, "shell:printf 'hi\\n'");
            }
            _ => panic!("expected run command"),
        }
    }

    #[test]
    fn trace_list_session_header_output_lines_are_stable() {
        assert_eq!(
            trace_list_session_header_lines(&SessionId("session-1".to_string())),
            ["session_id=session-1".to_string()]
        );
    }

    #[test]
    fn resumed_session_output_lines_are_stable() {
        let session_id = SessionId("session-1".to_string());
        let record = SessionRecord {
            session_id: session_id.clone(),
            events: vec![ExecutionEvent::SessionResumed {
                session_id: session_id.clone(),
            }],
            active_events: vec![ExecutionEvent::MessageMerged {
                trace_id: None,
                task_step_id: None,
                content: "active".to_string(),
            }],
            latest_snapshot: Some(SessionSnapshot {
                session_id: session_id.clone(),
                task_id: TaskId("task-1".to_string()),
                seq: 7,
                turns_completed: 3,
                last_compaction_seq: Some(5),
                state: ExecutionState::Completed,
                final_output: Some("final answer".to_string()),
                pending_approval: None,
                events_written: 11,
            }),
            latest_compaction: Some(SessionCompaction {
                session_id: session_id.clone(),
                seq: 5,
                source_event_count: 9,
                active_events_from_seq: 6,
                turns_compacted: 2,
                summary: "compact summary".to_string(),
                memory_packet: None,
            }),
            planning_trace_summaries: Vec::new(),
        };
        let context = ResumedContext {
            summary: Some("context summary".to_string()),
            memory_packet: None,
            active_window_start_seq: 6,
            active_events: vec![ExecutionEvent::SessionResumed {
                session_id: session_id.clone(),
            }],
            pending_tool_approval: None,
            turns_completed: 3,
            final_output: Some("final answer".to_string()),
        };

        assert_eq!(
            resumed_session_lines(&record, &context),
            [
                "session_id=session-1".to_string(),
                "events=1".to_string(),
                "active_events=1".to_string(),
                "snapshot_state=Completed".to_string(),
                "turns_completed=3".to_string(),
                "last_compaction_seq=5".to_string(),
                "final answer".to_string(),
                "active_events_from_seq=6".to_string(),
                "compaction_summary=compact summary".to_string(),
                "context_turns_completed=3".to_string(),
                "context_active_window_start_seq=6".to_string(),
                "context_active_events=1".to_string(),
                "context_summary=context summary".to_string(),
            ]
        );
    }

    #[test]
    fn resumed_session_output_lines_include_pending_approval_details() {
        let session_id = SessionId("session-1".to_string());
        let record = SessionRecord {
            session_id: session_id.clone(),
            events: Vec::new(),
            active_events: Vec::new(),
            latest_snapshot: Some(SessionSnapshot {
                session_id: session_id.clone(),
                task_id: TaskId("task-1".to_string()),
                seq: 4,
                turns_completed: 1,
                last_compaction_seq: None,
                state: ExecutionState::WaitingForApproval,
                final_output: Some("waiting for approval: shell".to_string()),
                pending_approval: None,
                events_written: 4,
            }),
            latest_compaction: None,
            planning_trace_summaries: Vec::new(),
        };
        let context = ResumedContext {
            summary: None,
            memory_packet: None,
            active_window_start_seq: 1,
            active_events: Vec::new(),
            pending_tool_approval: Some(xagents_core::PendingToolApproval {
                request_id: Some(PendingToolApprovalId("request-1".to_string())),
                trace_id: Some(PlanningTraceId("trace-1".to_string())),
                task_step_id: Some(xagents_core::TaskStepId("step-1".to_string())),
                turn_index: Some(2),
                worker_prompt: Some("shell:list".to_string()),
                worker_source_request: Some("list files".to_string()),
                call: xagents_core::ToolCall {
                    id: ToolCallId("call-1".to_string()),
                    tool_name: "shell".to_string(),
                    arguments: serde_json::json!({ "command": "ls" }),
                    requested_by: xagents_core::AgentId("worker-1".to_string()),
                },
            }),
            turns_completed: 1,
            final_output: Some("waiting for approval: shell".to_string()),
        };

        assert_eq!(
            resumed_session_lines(&record, &context),
            [
                "session_id=session-1".to_string(),
                "events=0".to_string(),
                "active_events=0".to_string(),
                "snapshot_state=WaitingForApproval".to_string(),
                "turns_completed=1".to_string(),
                "waiting for approval: shell".to_string(),
                "context_turns_completed=1".to_string(),
                "context_active_window_start_seq=1".to_string(),
                "context_active_events=0".to_string(),
                "pending_approval=true".to_string(),
                "pending_call_id=call-1".to_string(),
                "pending_request_id=request-1".to_string(),
                "pending_tool_name=shell".to_string(),
                "pending_turn_index=2".to_string(),
                "pending_trace_id=trace-1".to_string(),
                "pending_task_step_id=step-1".to_string(),
            ]
        );
    }

    #[test]
    fn trace_detail_default_options_are_not_query_options() {
        assert!(!query_options_present_with(
            None,
            None,
            None,
            Vec::new(),
            CliTraceSort::Recent,
            0,
            None,
        ));
    }

    #[test]
    fn trace_detail_rejects_query_filters() {
        assert!(query_options_present_with(
            Some(TracePathFilter::Model),
            None,
            None,
            Vec::new(),
            CliTraceSort::Recent,
            0,
            None,
        ));
        assert!(query_options_present_with(
            None,
            Some(CliPlanControlKind::FrontloadedFollowUp),
            None,
            Vec::new(),
            CliTraceSort::Recent,
            0,
            None,
        ));
        assert!(query_options_present_with(
            None,
            None,
            Some("message_merged".to_string()),
            Vec::new(),
            CliTraceSort::Recent,
            0,
            None,
        ));
    }

    #[test]
    fn trace_detail_rejects_query_presentation_options() {
        assert!(query_options_present_with(
            None,
            None,
            None,
            vec![CliTraceGroupBy::Path],
            CliTraceSort::Recent,
            0,
            None,
        ));
        assert!(query_options_present_with(
            None,
            None,
            None,
            Vec::new(),
            CliTraceSort::Events,
            0,
            None,
        ));
        assert!(query_options_present_with(
            None,
            None,
            None,
            Vec::new(),
            CliTraceSort::Recent,
            10,
            None,
        ));
        assert!(query_options_present_with(
            None,
            None,
            None,
            Vec::new(),
            CliTraceSort::Recent,
            0,
            Some(5),
        ));
    }

    #[test]
    fn bucket_size_validation_rejects_zero() {
        assert_eq!(validate_bucket_size_ns(None).unwrap(), None);
        assert_eq!(validate_bucket_size_ns(Some(60)).unwrap(), Some(60));
        let error = validate_bucket_size_ns(Some(0)).expect_err("zero bucket");
        assert!(error.to_string().contains("greater than 0"));
    }

    #[test]
    fn trace_query_bounds_accept_valid_ranges() {
        validate_trace_query_bounds(
            Some(1),
            Some(2),
            Some(0),
            Some(1),
            None,
            Some(3),
            Some(4),
            Some(4),
            Some(10),
            Some(20),
            Some(1),
            Some(1),
        )
        .unwrap();
    }

    #[test]
    fn trace_query_bounds_reject_inverted_count_range() {
        let error = validate_trace_query_bounds(
            Some(3),
            Some(1),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect_err("inverted planner range");
        assert!(error.to_string().contains("--planner-rounds-consumed-min"));
    }

    #[test]
    fn trace_query_bounds_reject_inverted_time_windows() {
        let current_error = validate_trace_query_bounds(
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Some(20),
            Some(10),
            None,
            None,
        )
        .expect_err("inverted current window");
        assert!(current_error.to_string().contains("--updated-after-ns"));

        let comparison_error = validate_trace_query_bounds(
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Some(20),
            Some(10),
        )
        .expect_err("inverted comparison window");
        assert!(
            comparison_error
                .to_string()
                .contains("--compare-updated-after-ns")
        );
    }

    #[test]
    fn cli_help_uses_real_binary_name() {
        let mut help = Vec::new();
        Cli::command().write_long_help(&mut help).unwrap();
        let help = String::from_utf8(help).unwrap();

        assert!(help.contains("Rust multi-agent runtime CLI"));
        assert!(!help.contains("Minimal Rust multi-agent runtime CLI"));
        assert!(help.contains("Usage: xagents-cli"));
        assert!(!help.contains("Usage: xagents "));
    }

    #[test]
    fn cli_help_describes_schema_bundle_command() {
        let mut help = Vec::new();
        Cli::command().write_long_help(&mut help).unwrap();
        let help = String::from_utf8(help).unwrap();

        assert!(help.contains("schema"));
        assert!(help.contains("Print the pretty JSON schema bundle"));
        assert!(help.contains("execution, planner, tool, session, and remote-control schemas"));
    }

    #[test]
    fn cli_help_describes_resume_continue_boundary() {
        let mut help = Vec::new();
        Cli::command().write_long_help(&mut help).unwrap();
        let help = String::from_utf8(help).unwrap();

        assert!(help.contains("re-entering the runtime loop"));
        assert!(help.contains("Read-only replay"));
        assert!(help.contains("without continuing execution"));
    }

    #[test]
    fn cli_help_describes_session_control_commands() {
        let mut help = Vec::new();
        Cli::command().write_long_help(&mut help).unwrap();
        let help = String::from_utf8(help).unwrap();

        assert!(help.contains("cancel"));
        assert!(help.contains("approve"));
        assert!(help.contains("deny"));
        assert!(help.contains("pending tool call"));
    }

    #[test]
    fn cli_help_describes_remote_snapshot_command() {
        let mut help = Vec::new();
        Cli::command().write_long_help(&mut help).unwrap();
        let help = String::from_utf8(help).unwrap();

        assert!(help.contains("remote-snapshot"));
        assert!(help.contains("transport-neutral remote control session snapshot"));
    }

    #[test]
    fn cli_help_describes_remote_request_command() {
        let mut help = Vec::new();
        Cli::command().write_long_help(&mut help).unwrap();
        let help = String::from_utf8(help).unwrap();

        assert!(help.contains("remote-request"));
        assert!(help.contains("registered remote control request record"));
    }

    #[test]
    fn cli_help_describes_remote_forward_command() {
        let mut help = Vec::new();
        Cli::command().write_long_help(&mut help).unwrap();
        let help = String::from_utf8(help).unwrap();

        assert!(help.contains("remote-forward"));
        assert!(help.contains("transport-neutral remote control request envelope"));
    }

    #[test]
    fn cli_help_describes_explicit_run_session_id() {
        let mut help = Vec::new();
        Commands::augment_subcommands(clap::Command::new("xagents-cli"))
            .find_subcommand_mut("run")
            .expect("run subcommand")
            .write_long_help(&mut help)
            .unwrap();
        let help = String::from_utf8(help).unwrap();

        assert!(help.contains("--session-id"));
        assert!(help.contains("Run a new task"));
    }

    #[test]
    fn deny_command_requires_reason_flag() {
        let error = match Cli::try_parse_from(["xagents-cli", "deny", "session-1", "call-1"]) {
            Ok(_) => panic!("deny without reason should fail"),
            Err(error) => error,
        };

        assert_eq!(
            error.kind(),
            clap::error::ErrorKind::MissingRequiredArgument
        );
    }

    #[test]
    fn readme_documents_current_schema_bundle_contract() {
        let readme_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("README.md");
        let readme = std::fs::read_to_string(readme_path).expect("readme");

        for needle in SCHEMA_BUNDLE_CONTRACT
            .iter()
            .map(|entry| format!("`{}`", entry.key_str()))
        {
            assert!(
                readme.contains(&needle),
                "README schema section missing {needle}"
            );
        }

        assert!(readme.contains("以下顶层 schema 暴露 `oneOf` variant schema："));
        for needle in SCHEMA_BUNDLE_CONTRACT
            .iter()
            .copied()
            .filter(|entry| entry.is_variant())
            .map(|entry| format!("`{}`", entry.key_str()))
        {
            assert!(
                readme.contains(&needle),
                "README variant-shape section missing {needle}"
            );
        }

        assert!(readme.contains("以下顶层 schema 都保持 `type = object`："));
        for needle in SCHEMA_BUNDLE_CONTRACT
            .iter()
            .copied()
            .filter(|entry| !entry.is_variant())
            .map(|entry| format!("`{}`", entry.key_str()))
        {
            assert!(
                readme.contains(&needle),
                "README object-shape section missing {needle}"
            );
        }
    }

    #[test]
    fn schema_command_output_preserves_schema_bundle_contract() {
        let output = schema_command_output().expect("schema command output");
        let parsed_bundle = parse_schema_bundle_output(&output);

        assert_eq!(schema_bundle_output_keys(&output), {
            let mut keys = SCHEMA_BUNDLE_CONTRACT
                .iter()
                .map(|entry| entry.key_str().to_string())
                .collect::<Vec<_>>();
            keys.sort_unstable();
            keys
        });

        let execution_event = schema_bundle_contract_entry("execution_event");
        let _ = execution_event
            .schema(&parsed_bundle)
            .as_object()
            .expect("schema bundle entry should serialize as object");
        assert!(
            execution_event
                .variant_schema_variants(&parsed_bundle)
                .is_some()
        );
    }

    #[test]
    fn schema_command_output_exposes_remote_manager_bridge_variant_schemas() {
        let output = schema_command_output().expect("schema command output");
        let parsed_bundle = parse_schema_bundle_output(&output);

        for key in [
            "remote_manager_bridge_inbound_message",
            "remote_manager_bridge_outbound_message",
        ] {
            let entry = schema_bundle_contract_entry(key);
            let _ = entry
                .schema(&parsed_bundle)
                .as_object()
                .expect("schema bundle entry should serialize as object");
            assert!(
                entry.variant_schema_variants(&parsed_bundle).is_some(),
                "expected variant schema shape for {key}"
            );
        }
    }

    #[test]
    fn schema_bundle_pretty_json_exposes_remote_control_contract_properties() {
        let bundle = export_schema_bundle();
        let output = schema_bundle_pretty_json(&bundle).expect("schema json");
        let parsed_bundle = parse_schema_bundle_output(&output);
        let request_envelope = schema_bundle_contract_entry("remote_control_request_envelope");
        let request_record = schema_bundle_contract_entry("remote_control_request_record");
        let session_snapshot = schema_bundle_contract_entry("remote_control_session_snapshot");

        let request_envelope_properties = request_envelope
            .object_schema_properties(&parsed_bundle)
            .expect("remote_control_request_envelope properties");
        for key in [
            "request_id",
            "session_id",
            "actor_role",
            "kind",
            "target",
            "payload",
        ] {
            assert!(
                request_envelope_properties.contains_key(key),
                "missing remote_control_request_envelope schema key: {key}"
            );
        }

        let request_record_properties = request_record
            .object_schema_properties(&parsed_bundle)
            .expect("remote_control_request_record properties");
        for key in [
            "request_id",
            "session_id",
            "state",
            "boundary",
            "control_request",
            "resolution_summary",
            "attach_payload",
            "cancelled_by",
            "cancel_reason",
        ] {
            assert!(
                request_record_properties.contains_key(key),
                "missing remote_control_request_record schema key: {key}"
            );
        }

        let session_snapshot_properties = session_snapshot
            .object_schema_properties(&parsed_bundle)
            .expect("remote_control_session_snapshot properties");
        for key in ["session_id", "boundary", "control_request", "requests"] {
            assert!(
                session_snapshot_properties.contains_key(key),
                "missing remote_control_session_snapshot schema key: {key}"
            );
        }
    }

    #[test]
    fn baseline_status_answer_output_lines_are_stable() {
        let mut baseline_stats = empty_aggregate_stats();
        baseline_stats.status_answer_total = 7;
        baseline_stats.status_answer_traces = 3;
        let comparison = PlanningTraceAggregateComparison {
            plan_control_kind_deltas: BTreeMap::new(),
            baseline_stats,
            resumed_append_state_deltas: BTreeMap::new(),
            resume_provenance_deltas: BTreeMap::new(),
            resume_confirmation_source_deltas: BTreeMap::new(),
            resume_stop_reason_deltas: BTreeMap::new(),
            dominant_resume_stop_reason_deltas: BTreeMap::new(),
            dominant_resume_confirmation_pattern_deltas: BTreeMap::new(),
            stop_aware_outcome_deltas: BTreeMap::new(),
            path_deltas: BTreeMap::new(),
            outcome_deltas: BTreeMap::new(),
            grouped_deltas: BTreeMap::new(),
            time_bucket_deltas: BTreeMap::new(),
        };

        assert_eq!(
            baseline_status_answer_lines(&comparison),
            [
                "baseline_stats_status_answer_total=7".to_string(),
                "baseline_stats_status_answer_traces=3".to_string(),
            ]
        );
    }

    #[test]
    fn current_status_answer_output_lines_are_stable() {
        let mut stats = empty_aggregate_stats();
        stats.status_answer_total = 11;
        stats.status_answer_traces = 5;

        assert_eq!(
            status_answer_lines(&stats),
            [
                "stats_status_answer_total=11".to_string(),
                "stats_status_answer_traces=5".to_string(),
            ]
        );
    }

    #[test]
    fn baseline_non_consuming_resumed_output_lines_are_stable() {
        let mut baseline_stats = empty_aggregate_stats();
        baseline_stats.non_consuming_resumed_total = 13;
        baseline_stats.non_consuming_resumed_traces = 6;
        let comparison = PlanningTraceAggregateComparison {
            plan_control_kind_deltas: BTreeMap::new(),
            baseline_stats,
            resumed_append_state_deltas: BTreeMap::new(),
            resume_provenance_deltas: BTreeMap::new(),
            resume_confirmation_source_deltas: BTreeMap::new(),
            resume_stop_reason_deltas: BTreeMap::new(),
            dominant_resume_stop_reason_deltas: BTreeMap::new(),
            dominant_resume_confirmation_pattern_deltas: BTreeMap::new(),
            stop_aware_outcome_deltas: BTreeMap::new(),
            path_deltas: BTreeMap::new(),
            outcome_deltas: BTreeMap::new(),
            grouped_deltas: BTreeMap::new(),
            time_bucket_deltas: BTreeMap::new(),
        };

        assert_eq!(
            baseline_non_consuming_resumed_lines(&comparison),
            [
                "baseline_stats_non_consuming_resumed_total=13".to_string(),
                "baseline_stats_non_consuming_resumed_traces=6".to_string(),
            ]
        );
    }

    #[test]
    fn current_non_consuming_resumed_output_lines_are_stable() {
        let mut stats = empty_aggregate_stats();
        stats.non_consuming_resumed_total = 17;
        stats.non_consuming_resumed_traces = 8;

        assert_eq!(
            non_consuming_resumed_lines(&stats),
            [
                "stats_non_consuming_resumed_total=17".to_string(),
                "stats_non_consuming_resumed_traces=8".to_string(),
            ]
        );
    }

    #[test]
    fn baseline_resumed_append_output_lines_are_stable() {
        let mut baseline_stats = empty_aggregate_stats();
        baseline_stats.resumed_append_total = 19;
        baseline_stats.resumed_append_traces = 9;
        let comparison = PlanningTraceAggregateComparison {
            plan_control_kind_deltas: BTreeMap::new(),
            baseline_stats,
            resumed_append_state_deltas: BTreeMap::new(),
            resume_provenance_deltas: BTreeMap::new(),
            resume_confirmation_source_deltas: BTreeMap::new(),
            resume_stop_reason_deltas: BTreeMap::new(),
            dominant_resume_stop_reason_deltas: BTreeMap::new(),
            dominant_resume_confirmation_pattern_deltas: BTreeMap::new(),
            stop_aware_outcome_deltas: BTreeMap::new(),
            path_deltas: BTreeMap::new(),
            outcome_deltas: BTreeMap::new(),
            grouped_deltas: BTreeMap::new(),
            time_bucket_deltas: BTreeMap::new(),
        };

        assert_eq!(
            baseline_resumed_append_lines(&comparison),
            [
                "baseline_stats_resumed_append_total=19".to_string(),
                "baseline_stats_resumed_append_traces=9".to_string(),
            ]
        );
    }

    #[test]
    fn current_resumed_append_output_lines_are_stable() {
        let mut stats = empty_aggregate_stats();
        stats.resumed_append_total = 23;
        stats.resumed_append_traces = 10;

        assert_eq!(
            resumed_append_lines(&stats),
            [
                "stats_resumed_append_total=23".to_string(),
                "stats_resumed_append_traces=10".to_string(),
            ]
        );
    }

    #[test]
    fn baseline_planner_consumption_output_lines_are_stable() {
        let mut baseline_stats = empty_aggregate_stats();
        baseline_stats.planner_rounds_consumed_total = 29;
        baseline_stats.consuming_traces = 12;
        let comparison = PlanningTraceAggregateComparison {
            plan_control_kind_deltas: BTreeMap::new(),
            baseline_stats,
            resumed_append_state_deltas: BTreeMap::new(),
            resume_provenance_deltas: BTreeMap::new(),
            resume_confirmation_source_deltas: BTreeMap::new(),
            resume_stop_reason_deltas: BTreeMap::new(),
            dominant_resume_stop_reason_deltas: BTreeMap::new(),
            dominant_resume_confirmation_pattern_deltas: BTreeMap::new(),
            stop_aware_outcome_deltas: BTreeMap::new(),
            path_deltas: BTreeMap::new(),
            outcome_deltas: BTreeMap::new(),
            grouped_deltas: BTreeMap::new(),
            time_bucket_deltas: BTreeMap::new(),
        };

        assert_eq!(
            baseline_planner_consumption_lines(&comparison),
            [
                "baseline_stats_planner_rounds_consumed_total=29".to_string(),
                "baseline_stats_consuming_traces=12".to_string(),
            ]
        );
    }

    #[test]
    fn current_planner_consumption_output_lines_are_stable() {
        let mut stats = empty_aggregate_stats();
        stats.planner_rounds_consumed_total = 31;
        stats.consuming_traces = 14;

        assert_eq!(
            planner_consumption_lines(&stats),
            [
                "stats_planner_rounds_consumed_total=31".to_string(),
                "stats_consuming_traces=14".to_string(),
            ]
        );
    }

    #[test]
    fn resumed_append_state_count_output_lines_are_stable() {
        let counts = BTreeMap::from([("multiple".to_string(), 3), ("single".to_string(), 5)]);

        assert_eq!(
            resumed_append_state_count_lines(&counts),
            [
                "stats_resumed_append_state_multiple=3".to_string(),
                "stats_resumed_append_state_single=5".to_string(),
            ]
        );
        assert_eq!(
            baseline_resumed_append_state_count_lines(&counts),
            [
                "baseline_stats_resumed_append_state_multiple=3".to_string(),
                "baseline_stats_resumed_append_state_single=5".to_string(),
            ]
        );
    }

    #[test]
    fn resumed_append_state_delta_output_lines_are_stable() {
        let deltas = BTreeMap::from([("multiple".to_string(), -2), ("single".to_string(), 4)]);

        assert_eq!(
            resumed_append_state_delta_lines(&deltas),
            [
                "delta_resumed_append_state_multiple=-2".to_string(),
                "delta_resumed_append_state_single=4".to_string(),
            ]
        );
    }

    #[test]
    fn resume_provenance_count_output_lines_are_stable() {
        let counts = BTreeMap::from([
            ("explicit_continue".to_string(), 2),
            ("low_budget_preplanned_wrap_up".to_string(), 7),
        ]);

        assert_eq!(
            resume_provenance_count_lines(&counts),
            [
                "stats_resume_provenance_explicit_continue=2".to_string(),
                "stats_resume_provenance_low_budget_preplanned_wrap_up=7".to_string(),
            ]
        );
        assert_eq!(
            baseline_resume_provenance_count_lines(&counts),
            [
                "baseline_stats_resume_provenance_explicit_continue=2".to_string(),
                "baseline_stats_resume_provenance_low_budget_preplanned_wrap_up=7".to_string(),
            ]
        );
    }

    #[test]
    fn resume_provenance_delta_output_lines_are_stable() {
        let deltas = BTreeMap::from([
            ("explicit_continue".to_string(), -1),
            ("low_budget_preplanned_wrap_up".to_string(), 4),
        ]);

        assert_eq!(
            resume_provenance_delta_lines(&deltas),
            [
                "delta_resume_provenance_explicit_continue=-1".to_string(),
                "delta_resume_provenance_low_budget_preplanned_wrap_up=4".to_string(),
            ]
        );
    }

    #[test]
    fn plan_control_kind_count_output_lines_are_stable() {
        let counts = BTreeMap::from([
            ("ResumedHistoryConfirmationFollowUp".to_string(), 3),
            ("ResumedResumeConfirmationFollowUp".to_string(), 8),
        ]);

        assert_eq!(
            plan_control_kind_count_lines(&counts),
            [
                "stats_plan_control_kind_ResumedHistoryConfirmationFollowUp=3".to_string(),
                "stats_plan_control_kind_ResumedResumeConfirmationFollowUp=8".to_string(),
            ]
        );
        assert_eq!(
            baseline_plan_control_kind_count_lines(&counts),
            [
                "baseline_stats_plan_control_kind_ResumedHistoryConfirmationFollowUp=3".to_string(),
                "baseline_stats_plan_control_kind_ResumedResumeConfirmationFollowUp=8".to_string(),
            ]
        );
    }

    #[test]
    fn plan_control_kind_delta_output_lines_are_stable() {
        let deltas = BTreeMap::from([
            ("ResumedHistoryConfirmationFollowUp".to_string(), -3),
            ("ResumedResumeConfirmationFollowUp".to_string(), 6),
        ]);

        assert_eq!(
            plan_control_kind_delta_lines(&deltas),
            [
                "delta_plan_control_kind_ResumedHistoryConfirmationFollowUp=-3".to_string(),
                "delta_plan_control_kind_ResumedResumeConfirmationFollowUp=6".to_string(),
            ]
        );
    }

    #[test]
    fn resume_stop_reason_count_output_lines_are_stable() {
        let counts = BTreeMap::from([
            ("HistoryBasedConfirmation".to_string(), 4),
            ("RepeatedContinuationPreservingConfirmation".to_string(), 9),
        ]);

        assert_eq!(
            resume_stop_reason_count_lines(&counts),
            [
                "stats_resume_stop_reason_HistoryBasedConfirmation=4".to_string(),
                "stats_resume_stop_reason_RepeatedContinuationPreservingConfirmation=9".to_string(),
            ]
        );
        assert_eq!(
            baseline_resume_stop_reason_count_lines(&counts),
            [
                "baseline_stats_resume_stop_reason_HistoryBasedConfirmation=4".to_string(),
                "baseline_stats_resume_stop_reason_RepeatedContinuationPreservingConfirmation=9"
                    .to_string(),
            ]
        );
    }

    #[test]
    fn resume_stop_reason_delta_output_lines_are_stable() {
        let deltas = BTreeMap::from([
            ("HistoryBasedConfirmation".to_string(), -4),
            ("RepeatedContinuationPreservingConfirmation".to_string(), 5),
        ]);

        assert_eq!(
            resume_stop_reason_delta_lines(&deltas),
            [
                "delta_resume_stop_reason_HistoryBasedConfirmation=-4".to_string(),
                "delta_resume_stop_reason_RepeatedContinuationPreservingConfirmation=5".to_string(),
            ]
        );
    }

    #[test]
    fn dominant_resume_stop_reason_count_output_lines_are_stable() {
        let counts = BTreeMap::from([
            ("HistoryBasedConfirmation".to_string(), 6),
            ("RepeatedContinuationPreservingConfirmation".to_string(), 11),
        ]);

        assert_eq!(
            dominant_resume_stop_reason_count_lines(&counts),
            [
                "stats_dominant_resume_stop_reason_HistoryBasedConfirmation=6".to_string(),
                "stats_dominant_resume_stop_reason_RepeatedContinuationPreservingConfirmation=11"
                    .to_string(),
            ]
        );
        assert_eq!(
            dominant_resume_stop_reason_baseline_count_lines(&counts),
            [
                "baseline_stats_dominant_resume_stop_reason_HistoryBasedConfirmation=6"
                    .to_string(),
                "baseline_stats_dominant_resume_stop_reason_RepeatedContinuationPreservingConfirmation=11"
                    .to_string(),
            ]
        );
    }

    #[test]
    fn dominant_resume_stop_reason_delta_output_lines_are_stable() {
        let deltas = BTreeMap::from([
            ("HistoryBasedConfirmation".to_string(), -6),
            ("RepeatedContinuationPreservingConfirmation".to_string(), 7),
        ]);

        assert_eq!(
            dominant_resume_stop_reason_delta_lines(&deltas),
            [
                "delta_dominant_resume_stop_reason_HistoryBasedConfirmation=-6".to_string(),
                "delta_dominant_resume_stop_reason_RepeatedContinuationPreservingConfirmation=7"
                    .to_string(),
            ]
        );
    }

    #[test]
    fn resume_confirmation_source_count_output_lines_are_stable() {
        let counts = BTreeMap::from([
            ("HistoryBased".to_string(), 5),
            ("LowBudget".to_string(), 12),
        ]);

        assert_eq!(
            resume_confirmation_source_count_lines(&counts),
            [
                "stats_resume_confirmation_source_HistoryBased=5".to_string(),
                "stats_resume_confirmation_source_LowBudget=12".to_string(),
            ]
        );
        assert_eq!(
            resume_confirmation_source_baseline_count_lines(&counts),
            [
                "baseline_stats_resume_confirmation_source_HistoryBased=5".to_string(),
                "baseline_stats_resume_confirmation_source_LowBudget=12".to_string(),
            ]
        );
    }

    #[test]
    fn resume_confirmation_source_delta_output_lines_are_stable() {
        let deltas = BTreeMap::from([
            ("HistoryBased".to_string(), -5),
            ("LowBudget".to_string(), 8),
        ]);

        assert_eq!(
            resume_confirmation_source_delta_lines(&deltas),
            [
                "delta_resume_confirmation_source_HistoryBased=-5".to_string(),
                "delta_resume_confirmation_source_LowBudget=8".to_string(),
            ]
        );
    }

    #[test]
    fn dominant_resume_confirmation_pattern_count_output_lines_are_stable() {
        let counts = BTreeMap::from([
            (
                "source:HistoryBased|control_kind:ResumedHistoryConfirmationFollowUp".to_string(),
                3,
            ),
            (
                "source:LowBudget|control_kind:ResumedResumeConfirmationFollowUp".to_string(),
                10,
            ),
        ]);

        assert_eq!(
            dominant_resume_confirmation_pattern_count_lines(&counts),
            [
                "stats_dominant_resume_confirmation_pattern_source:HistoryBased|control_kind:ResumedHistoryConfirmationFollowUp=3".to_string(),
                "stats_dominant_resume_confirmation_pattern_source:LowBudget|control_kind:ResumedResumeConfirmationFollowUp=10".to_string(),
            ]
        );
        assert_eq!(
            dominant_resume_confirmation_pattern_baseline_count_lines(&counts),
            [
                "baseline_stats_dominant_resume_confirmation_pattern_source:HistoryBased|control_kind:ResumedHistoryConfirmationFollowUp=3".to_string(),
                "baseline_stats_dominant_resume_confirmation_pattern_source:LowBudget|control_kind:ResumedResumeConfirmationFollowUp=10".to_string(),
            ]
        );
    }

    #[test]
    fn dominant_resume_confirmation_pattern_delta_output_lines_are_stable() {
        let deltas = BTreeMap::from([
            (
                "source:HistoryBased|control_kind:ResumedHistoryConfirmationFollowUp".to_string(),
                -3,
            ),
            (
                "source:LowBudget|control_kind:ResumedResumeConfirmationFollowUp".to_string(),
                6,
            ),
        ]);

        assert_eq!(
            dominant_resume_confirmation_pattern_delta_lines(&deltas),
            [
                "delta_dominant_resume_confirmation_pattern_source:HistoryBased|control_kind:ResumedHistoryConfirmationFollowUp=-3".to_string(),
                "delta_dominant_resume_confirmation_pattern_source:LowBudget|control_kind:ResumedResumeConfirmationFollowUp=6".to_string(),
            ]
        );
    }

    #[test]
    fn stop_aware_outcome_count_output_lines_are_stable() {
        let counts = BTreeMap::from([
            ("history-based-clean-stop".to_string(), 4),
            ("repeated-continuation-preserving-stop".to_string(), 9),
        ]);

        assert_eq!(
            stop_aware_outcome_count_lines(&counts),
            [
                "stats_stop_aware_outcome_history-based-clean-stop=4".to_string(),
                "stats_stop_aware_outcome_repeated-continuation-preserving-stop=9".to_string(),
            ]
        );
        assert_eq!(
            stop_aware_outcome_baseline_count_lines(&counts),
            [
                "baseline_stats_stop_aware_outcome_history-based-clean-stop=4".to_string(),
                "baseline_stats_stop_aware_outcome_repeated-continuation-preserving-stop=9"
                    .to_string(),
            ]
        );
    }

    #[test]
    fn stop_aware_outcome_delta_output_lines_are_stable() {
        let deltas = BTreeMap::from([
            ("history-based-clean-stop".to_string(), -4),
            ("repeated-continuation-preserving-stop".to_string(), 5),
        ]);

        assert_eq!(
            stop_aware_outcome_delta_lines(&deltas),
            [
                "delta_stop_aware_outcome_history-based-clean-stop=-4".to_string(),
                "delta_stop_aware_outcome_repeated-continuation-preserving-stop=5".to_string(),
            ]
        );
    }

    #[test]
    fn path_count_output_lines_are_stable() {
        let counts = BTreeMap::from([("model".to_string(), 7), ("tools".to_string(), 2)]);

        assert_eq!(
            path_count_lines(&counts),
            [
                "stats_path_model=7".to_string(),
                "stats_path_tools=2".to_string(),
            ]
        );
        assert_eq!(
            path_baseline_count_lines(&counts),
            [
                "baseline_stats_path_model=7".to_string(),
                "baseline_stats_path_tools=2".to_string(),
            ]
        );
    }

    #[test]
    fn path_delta_output_lines_are_stable() {
        let deltas = BTreeMap::from([("model".to_string(), -3), ("tools".to_string(), 4)]);

        assert_eq!(
            path_delta_lines(&deltas),
            [
                "delta_path_model=-3".to_string(),
                "delta_path_tools=4".to_string(),
            ]
        );
    }

    #[test]
    fn outcome_count_output_lines_are_stable() {
        let counts = BTreeMap::from([
            ("message_merged".to_string(), 6),
            ("status_answered".to_string(), 3),
        ]);

        assert_eq!(
            outcome_count_lines(&counts),
            [
                "stats_outcome_message_merged=6".to_string(),
                "stats_outcome_status_answered=3".to_string(),
            ]
        );
        assert_eq!(
            outcome_baseline_count_lines(&counts),
            [
                "baseline_stats_outcome_message_merged=6".to_string(),
                "baseline_stats_outcome_status_answered=3".to_string(),
            ]
        );
    }

    #[test]
    fn outcome_delta_output_lines_are_stable() {
        let deltas = BTreeMap::from([
            ("message_merged".to_string(), -2),
            ("status_answered".to_string(), 5),
        ]);

        assert_eq!(
            outcome_delta_lines(&deltas),
            [
                "delta_outcome_message_merged=-2".to_string(),
                "delta_outcome_status_answered=5".to_string(),
            ]
        );
    }

    #[test]
    fn grouped_count_output_lines_are_stable() {
        let counts = BTreeMap::from([
            ("path:model|outcome:message_merged".to_string(), 4),
            ("path:tools|outcome:status_answered".to_string(), 2),
        ]);

        assert_eq!(
            grouped_count_lines(&counts),
            [
                "stats_group_path:model|outcome:message_merged=4".to_string(),
                "stats_group_path:tools|outcome:status_answered=2".to_string(),
            ]
        );
        assert_eq!(
            grouped_baseline_count_lines(&counts),
            [
                "baseline_stats_group_path:model|outcome:message_merged=4".to_string(),
                "baseline_stats_group_path:tools|outcome:status_answered=2".to_string(),
            ]
        );
    }

    #[test]
    fn grouped_delta_output_lines_are_stable() {
        let deltas = BTreeMap::from([
            ("path:model|outcome:message_merged".to_string(), -1),
            ("path:tools|outcome:status_answered".to_string(), 3),
        ]);

        assert_eq!(
            grouped_delta_lines(&deltas),
            [
                "delta_group_path:model|outcome:message_merged=-1".to_string(),
                "delta_group_path:tools|outcome:status_answered=3".to_string(),
            ]
        );
    }

    #[test]
    fn time_bucket_count_output_lines_are_stable() {
        let counts = BTreeMap::from([("1000-1999".to_string(), 4), ("2000-2999".to_string(), 7)]);

        assert_eq!(
            time_bucket_count_lines(&counts),
            [
                "stats_bucket_1000-1999=4".to_string(),
                "stats_bucket_2000-2999=7".to_string(),
            ]
        );
        assert_eq!(
            time_bucket_baseline_count_lines(&counts),
            [
                "baseline_stats_bucket_1000-1999=4".to_string(),
                "baseline_stats_bucket_2000-2999=7".to_string(),
            ]
        );
    }

    #[test]
    fn time_bucket_delta_output_lines_are_stable() {
        let deltas = BTreeMap::from([("1000-1999".to_string(), -2), ("2000-2999".to_string(), 5)]);

        assert_eq!(
            time_bucket_delta_lines(&deltas),
            [
                "delta_bucket_1000-1999=-2".to_string(),
                "delta_bucket_2000-2999=5".to_string(),
            ]
        );
    }

    #[test]
    fn aggregate_option_output_lines_are_stable() {
        let mut stats = empty_aggregate_stats();
        stats.bucket_size_ns = Some(60);
        stats.top_groups_limit = Some(5);

        assert_eq!(
            aggregate_option_lines(&stats),
            [
                "stats_bucket_size_ns=60".to_string(),
                "stats_top_groups_limit=5".to_string(),
            ]
        );
    }

    #[test]
    fn aggregate_option_output_lines_skip_absent_options() {
        let stats = empty_aggregate_stats();

        assert!(aggregate_option_lines(&stats).is_empty());
    }

    #[test]
    fn trace_query_result_output_lines_are_stable() {
        let result = PlanningTraceQueryResult {
            total: 13,
            offset: 5,
            returned: 8,
            traces: Vec::new(),
        };

        assert_eq!(
            trace_query_result_lines(&result),
            [
                "total=13".to_string(),
                "offset=5".to_string(),
                "returned=8".to_string(),
            ]
        );
    }

    #[test]
    fn global_trace_query_result_output_lines_are_stable() {
        let result = GlobalPlanningTraceQueryResult {
            total_sessions: 3,
            matched_sessions: 2,
            total: 13,
            offset: 5,
            returned: 8,
            stats: empty_aggregate_stats(),
            comparison: None,
            traces: Vec::new(),
        };

        assert_eq!(
            global_trace_query_result_lines(&result),
            [
                "sessions=3".to_string(),
                "matched_sessions=2".to_string(),
                "total=13".to_string(),
                "offset=5".to_string(),
                "returned=8".to_string(),
                "stats_planner_rounds_consumed_total=0".to_string(),
                "stats_consuming_traces=0".to_string(),
                "stats_non_consuming_resumed_total=0".to_string(),
                "stats_non_consuming_resumed_traces=0".to_string(),
                "stats_status_answer_total=0".to_string(),
                "stats_status_answer_traces=0".to_string(),
                "stats_resumed_append_total=0".to_string(),
                "stats_resumed_append_traces=0".to_string(),
            ]
        );
    }

    #[test]
    fn global_trace_query_result_output_lines_include_comparison() {
        let result = GlobalPlanningTraceQueryResult {
            total_sessions: 1,
            matched_sessions: 1,
            total: 2,
            offset: 0,
            returned: 2,
            stats: empty_aggregate_stats(),
            comparison: Some(empty_aggregate_comparison()),
            traces: Vec::new(),
        };

        assert_eq!(
            global_trace_query_result_lines(&result),
            [
                "sessions=1".to_string(),
                "matched_sessions=1".to_string(),
                "total=2".to_string(),
                "offset=0".to_string(),
                "returned=2".to_string(),
                "stats_planner_rounds_consumed_total=0".to_string(),
                "stats_consuming_traces=0".to_string(),
                "stats_non_consuming_resumed_total=0".to_string(),
                "stats_non_consuming_resumed_traces=0".to_string(),
                "stats_status_answer_total=0".to_string(),
                "stats_status_answer_traces=0".to_string(),
                "stats_resumed_append_total=0".to_string(),
                "stats_resumed_append_traces=0".to_string(),
                "comparison=true".to_string(),
                "baseline_stats_planner_rounds_consumed_total=0".to_string(),
                "baseline_stats_consuming_traces=0".to_string(),
                "baseline_stats_non_consuming_resumed_total=0".to_string(),
                "baseline_stats_non_consuming_resumed_traces=0".to_string(),
                "baseline_stats_status_answer_total=0".to_string(),
                "baseline_stats_status_answer_traces=0".to_string(),
                "baseline_stats_resumed_append_total=0".to_string(),
                "baseline_stats_resumed_append_traces=0".to_string(),
            ]
        );
    }

    #[test]
    fn aggregate_stats_output_lines_include_non_empty_dimensions_in_order() {
        let mut stats = empty_aggregate_stats();
        stats.resumed_append_state_counts = BTreeMap::from([("multiple".to_string(), 2)]);
        stats.resume_provenance_counts =
            BTreeMap::from([("history_based_status_follow_up_confirmation".to_string(), 3)]);
        stats.plan_control_kind_counts =
            BTreeMap::from([("resumed_resume_confirmation_follow_up".to_string(), 5)]);
        stats.resume_stop_reason_counts =
            BTreeMap::from([("history_based_confirmation".to_string(), 7)]);
        stats.dominant_resume_stop_reason_counts =
            BTreeMap::from([("history_based_confirmation".to_string(), 11)]);
        stats.resume_confirmation_source_counts =
            BTreeMap::from([("history_based".to_string(), 13)]);
        stats.dominant_resume_confirmation_pattern_counts =
            BTreeMap::from([("history_based|stop".to_string(), 17)]);
        stats.stop_aware_outcome_counts =
            BTreeMap::from([("history-based-clean-stop".to_string(), 19)]);
        stats.bucket_size_ns = Some(60);
        stats.top_groups_limit = Some(4);
        stats.path_counts = BTreeMap::from([("model".to_string(), 23)]);
        stats.outcome_counts = BTreeMap::from([("status_answered".to_string(), 29)]);
        stats.grouped_counts = BTreeMap::from([("path:model".to_string(), 31)]);
        stats.time_buckets = BTreeMap::from([("1000-1059".to_string(), 37)]);

        assert_eq!(
            aggregate_stats_lines(&stats),
            [
                "stats_planner_rounds_consumed_total=0".to_string(),
                "stats_consuming_traces=0".to_string(),
                "stats_non_consuming_resumed_total=0".to_string(),
                "stats_non_consuming_resumed_traces=0".to_string(),
                "stats_status_answer_total=0".to_string(),
                "stats_status_answer_traces=0".to_string(),
                "stats_resumed_append_total=0".to_string(),
                "stats_resumed_append_traces=0".to_string(),
                "stats_resumed_append_state_multiple=2".to_string(),
                "stats_resume_provenance_history_based_status_follow_up_confirmation=3".to_string(),
                "stats_plan_control_kind_resumed_resume_confirmation_follow_up=5".to_string(),
                "stats_resume_stop_reason_history_based_confirmation=7".to_string(),
                "stats_dominant_resume_stop_reason_history_based_confirmation=11".to_string(),
                "stats_resume_confirmation_source_history_based=13".to_string(),
                "stats_dominant_resume_confirmation_pattern_history_based|stop=17".to_string(),
                "stats_stop_aware_outcome_history-based-clean-stop=19".to_string(),
                "stats_bucket_size_ns=60".to_string(),
                "stats_top_groups_limit=4".to_string(),
                "stats_path_model=23".to_string(),
                "stats_outcome_status_answered=29".to_string(),
                "stats_group_path:model=31".to_string(),
                "stats_bucket_1000-1059=37".to_string(),
            ]
        );
    }

    #[test]
    fn aggregate_comparison_output_lines_include_non_empty_dimensions_in_order() {
        let mut comparison = empty_aggregate_comparison();
        comparison.baseline_stats.resumed_append_state_counts =
            BTreeMap::from([("multiple".to_string(), 2)]);
        comparison.baseline_stats.resume_provenance_counts =
            BTreeMap::from([("history_based_status_follow_up_confirmation".to_string(), 3)]);
        comparison.baseline_stats.plan_control_kind_counts =
            BTreeMap::from([("resumed_resume_confirmation_follow_up".to_string(), 5)]);
        comparison.baseline_stats.resume_stop_reason_counts =
            BTreeMap::from([("history_based_confirmation".to_string(), 7)]);
        comparison.baseline_stats.dominant_resume_stop_reason_counts =
            BTreeMap::from([("history_based_confirmation".to_string(), 11)]);
        comparison.baseline_stats.resume_confirmation_source_counts =
            BTreeMap::from([("history_based".to_string(), 13)]);
        comparison
            .baseline_stats
            .dominant_resume_confirmation_pattern_counts =
            BTreeMap::from([("history_based|stop".to_string(), 17)]);
        comparison.baseline_stats.stop_aware_outcome_counts =
            BTreeMap::from([("history-based-clean-stop".to_string(), 19)]);
        comparison.baseline_stats.path_counts = BTreeMap::from([("model".to_string(), 23)]);
        comparison.baseline_stats.outcome_counts =
            BTreeMap::from([("status_answered".to_string(), 29)]);
        comparison.baseline_stats.grouped_counts = BTreeMap::from([("path:model".to_string(), 31)]);
        comparison.baseline_stats.time_buckets = BTreeMap::from([("1000-1059".to_string(), 37)]);
        comparison.resume_provenance_deltas = BTreeMap::from([(
            "history_based_status_follow_up_confirmation".to_string(),
            -1,
        )]);
        comparison.plan_control_kind_deltas =
            BTreeMap::from([("resumed_resume_confirmation_follow_up".to_string(), 2)]);
        comparison.resume_stop_reason_deltas =
            BTreeMap::from([("history_based_confirmation".to_string(), -3)]);
        comparison.dominant_resume_stop_reason_deltas =
            BTreeMap::from([("history_based_confirmation".to_string(), 4)]);
        comparison.resumed_append_state_deltas = BTreeMap::from([("multiple".to_string(), -5)]);
        comparison.resume_confirmation_source_deltas =
            BTreeMap::from([("history_based".to_string(), 6)]);
        comparison.dominant_resume_confirmation_pattern_deltas =
            BTreeMap::from([("history_based|stop".to_string(), -7)]);
        comparison.stop_aware_outcome_deltas =
            BTreeMap::from([("history-based-clean-stop".to_string(), 8)]);
        comparison.path_deltas = BTreeMap::from([("model".to_string(), -9)]);
        comparison.outcome_deltas = BTreeMap::from([("status_answered".to_string(), 10)]);
        comparison.grouped_deltas = BTreeMap::from([("path:model".to_string(), -11)]);
        comparison.time_bucket_deltas = BTreeMap::from([("1000-1059".to_string(), 12)]);

        assert_eq!(
            aggregate_comparison_lines(&comparison),
            [
                "baseline_stats_planner_rounds_consumed_total=0".to_string(),
                "baseline_stats_consuming_traces=0".to_string(),
                "baseline_stats_non_consuming_resumed_total=0".to_string(),
                "baseline_stats_non_consuming_resumed_traces=0".to_string(),
                "baseline_stats_status_answer_total=0".to_string(),
                "baseline_stats_status_answer_traces=0".to_string(),
                "baseline_stats_resumed_append_total=0".to_string(),
                "baseline_stats_resumed_append_traces=0".to_string(),
                "baseline_stats_resumed_append_state_multiple=2".to_string(),
                "baseline_stats_resume_provenance_history_based_status_follow_up_confirmation=3"
                    .to_string(),
                "baseline_stats_plan_control_kind_resumed_resume_confirmation_follow_up=5"
                    .to_string(),
                "baseline_stats_resume_stop_reason_history_based_confirmation=7".to_string(),
                "baseline_stats_dominant_resume_stop_reason_history_based_confirmation=11"
                    .to_string(),
                "baseline_stats_resume_confirmation_source_history_based=13".to_string(),
                "baseline_stats_dominant_resume_confirmation_pattern_history_based|stop=17"
                    .to_string(),
                "baseline_stats_stop_aware_outcome_history-based-clean-stop=19".to_string(),
                "baseline_stats_path_model=23".to_string(),
                "baseline_stats_outcome_status_answered=29".to_string(),
                "baseline_stats_group_path:model=31".to_string(),
                "baseline_stats_bucket_1000-1059=37".to_string(),
                "delta_resume_provenance_history_based_status_follow_up_confirmation=-1"
                    .to_string(),
                "delta_plan_control_kind_resumed_resume_confirmation_follow_up=2".to_string(),
                "delta_resume_stop_reason_history_based_confirmation=-3".to_string(),
                "delta_dominant_resume_stop_reason_history_based_confirmation=4".to_string(),
                "delta_resumed_append_state_multiple=-5".to_string(),
                "delta_resume_confirmation_source_history_based=6".to_string(),
                "delta_dominant_resume_confirmation_pattern_history_based|stop=-7".to_string(),
                "delta_stop_aware_outcome_history-based-clean-stop=8".to_string(),
                "delta_path_model=-9".to_string(),
                "delta_outcome_status_answered=10".to_string(),
                "delta_group_path:model=-11".to_string(),
                "delta_bucket_1000-1059=12".to_string(),
            ]
        );
    }

    fn empty_trace_summary() -> PlanningTraceSummary {
        PlanningTraceSummary {
            trace_id: PlanningTraceId("trace-1".to_string()),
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
        }
    }

    fn trace_summary_with_request(request: Option<&str>) -> PlanningTraceSummary {
        PlanningTraceSummary {
            request: request.map(str::to_string),
            ..empty_trace_summary()
        }
    }

    #[test]
    fn trace_identity_output_lines_are_stable() {
        let trace = trace_summary_with_request(Some("继续"));

        assert_eq!(
            trace_identity_lines(&trace),
            [
                "trace_id=trace-1".to_string(),
                "trace_request=继续".to_string(),
            ]
        );
    }

    #[test]
    fn trace_identity_output_lines_skip_absent_request() {
        let trace = trace_summary_with_request(None);

        assert_eq!(
            trace_identity_lines(&trace),
            ["trace_id=trace-1".to_string()]
        );
    }

    #[test]
    fn trace_context_output_lines_are_stable() {
        let trace = PlanningTraceSummary {
            path: Some(PlannedExecutionPath::Model),
            plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
            instruction: Some("continue safely".to_string()),
            outcome: Some("message_merged".to_string()),
            ..empty_trace_summary()
        };

        assert_eq!(
            trace_context_lines(&trace),
            [
                "trace_path=Model".to_string(),
                "trace_plan_control_kind=ResumedResumeConfirmationFollowUp".to_string(),
                "trace_instruction=continue safely".to_string(),
                "trace_outcome=message_merged".to_string(),
            ]
        );
    }

    #[test]
    fn trace_context_output_lines_include_stop_aware_outcome() {
        let trace = PlanningTraceSummary {
            outcome: Some("history-based-clean-stop".to_string()),
            ..empty_trace_summary()
        };

        assert_eq!(
            trace_context_lines(&trace),
            [
                "trace_outcome=history-based-clean-stop".to_string(),
                "trace_stop_aware_outcome=history-based-clean-stop".to_string(),
            ]
        );
    }

    #[test]
    fn trace_resume_signal_output_lines_are_stable() {
        let trace = PlanningTraceSummary {
            resume_provenance: Some(ResumeProvenance::HistoryBasedStatusFollowUpConfirmation),
            resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
            resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
            dominant_resume_stop_reason: Some(
                ResumeStopReason::RepeatedContinuationPreservingConfirmation,
            ),
            dominant_resume_confirmation_pattern: Some(ResumeConfirmationPattern {
                source: ResumeConfirmationSource::LowBudget,
                control_kind: PlanControlKind::ResumedResumeConfirmationFollowUp,
            }),
            ..empty_trace_summary()
        };

        assert_eq!(
            trace_resume_signal_lines(&trace),
            [
                "trace_resume_provenance=HistoryBasedStatusFollowUpConfirmation".to_string(),
                "trace_resume_confirmation_source=HistoryBased".to_string(),
                "trace_resume_stop_reason=HistoryBasedConfirmation".to_string(),
                "trace_dominant_resume_stop_reason=RepeatedContinuationPreservingConfirmation"
                    .to_string(),
                "trace_dominant_resume_confirmation_source=LowBudget".to_string(),
                "trace_dominant_resume_confirmation_control_kind=ResumedResumeConfirmationFollowUp"
                    .to_string(),
            ]
        );
    }

    #[test]
    fn trace_resume_signal_output_lines_skip_absent_signals() {
        let trace = empty_trace_summary();

        assert!(trace_resume_signal_lines(&trace).is_empty());
    }

    #[test]
    fn trace_counter_output_lines_are_stable() {
        let trace = PlanningTraceSummary {
            planner_rounds_consumed: 2,
            non_consuming_resumed_count: 3,
            status_answer_count: 5,
            resumed_append_count: 7,
            event_count: 11,
            last_updated_at_ns: 13,
            ..empty_trace_summary()
        };

        assert_eq!(
            trace_counter_lines(&trace),
            [
                "trace_planner_rounds_consumed=2".to_string(),
                "trace_non_consuming_resumed=3".to_string(),
                "trace_status_answers=5".to_string(),
                "trace_resumed_appends=7".to_string(),
                "trace_events=11".to_string(),
                "trace_last_updated_at_ns=13".to_string(),
            ]
        );
    }

    #[test]
    fn trace_summary_output_lines_are_stable() {
        let trace = PlanningTraceSummary {
            request: Some("继续".to_string()),
            path: Some(PlannedExecutionPath::Model),
            plan_control_kind: Some(PlanControlKind::ResumedResumeConfirmationFollowUp),
            instruction: Some("continue safely".to_string()),
            outcome: Some("history-based-clean-stop".to_string()),
            observation_count: 2,
            resume_count: 3,
            resume_provenance: Some(ResumeProvenance::HistoryBasedStatusFollowUpConfirmation),
            resume_confirmation_source: Some(ResumeConfirmationSource::HistoryBased),
            resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
            dominant_resume_stop_reason: Some(ResumeStopReason::HistoryBasedConfirmation),
            planner_rounds_consumed: 5,
            non_consuming_resumed_count: 7,
            status_answer_count: 11,
            resumed_append_count: 13,
            event_count: 17,
            last_updated_at_ns: 19,
            ..empty_trace_summary()
        };

        assert_eq!(
            trace_summary_lines(&trace),
            [
                "trace_id=trace-1".to_string(),
                "trace_request=继续".to_string(),
                "trace_path=Model".to_string(),
                "trace_plan_control_kind=ResumedResumeConfirmationFollowUp".to_string(),
                "trace_instruction=continue safely".to_string(),
                "trace_outcome=history-based-clean-stop".to_string(),
                "trace_stop_aware_outcome=history-based-clean-stop".to_string(),
                "trace_observations=2".to_string(),
                "trace_resumes=3".to_string(),
                "trace_resume_provenance=HistoryBasedStatusFollowUpConfirmation".to_string(),
                "trace_resume_confirmation_source=HistoryBased".to_string(),
                "trace_resume_stop_reason=HistoryBasedConfirmation".to_string(),
                "trace_dominant_resume_stop_reason=HistoryBasedConfirmation".to_string(),
                "trace_planner_rounds_consumed=5".to_string(),
                "trace_non_consuming_resumed=7".to_string(),
                "trace_status_answers=11".to_string(),
                "trace_resumed_appends=13".to_string(),
                "trace_events=17".to_string(),
                "trace_last_updated_at_ns=19".to_string(),
            ]
        );
    }

    #[test]
    fn session_trace_summary_output_lines_are_stable() {
        let trace = SessionTraceSummary {
            session_id: SessionId("session-1".to_string()),
            trace: PlanningTraceSummary {
                request: Some("继续".to_string()),
                observation_count: 1,
                resume_count: 1,
                event_count: 3,
                last_updated_at_ns: 5,
                ..empty_trace_summary()
            },
        };

        assert_eq!(
            session_trace_summary_lines(&trace),
            [
                "session_id=session-1".to_string(),
                "trace_id=trace-1".to_string(),
                "trace_request=继续".to_string(),
                "trace_observations=1".to_string(),
                "trace_resumes=1".to_string(),
                "trace_planner_rounds_consumed=0".to_string(),
                "trace_non_consuming_resumed=0".to_string(),
                "trace_status_answers=0".to_string(),
                "trace_resumed_appends=0".to_string(),
                "trace_events=3".to_string(),
                "trace_last_updated_at_ns=5".to_string(),
            ]
        );
    }

    #[test]
    fn raw_trace_header_output_lines_are_stable() {
        let trace = PlanningTraceRecord {
            trace_id: PlanningTraceId("raw-trace-1".to_string()),
            events: Vec::new(),
        };

        assert_eq!(
            raw_trace_header_lines(&trace, 4),
            [
                "trace_id=raw-trace-1".to_string(),
                "events=0".to_string(),
                "nodes=4".to_string(),
            ]
        );
    }

    #[test]
    fn raw_trace_node_output_lines_are_stable() {
        assert_eq!(
            raw_trace_node_lines(
                2,
                PlanningTraceNodeKind::Plan,
                "PlannerDecisionRecorded",
                "planner selected resumed confirmation"
            ),
            [
                "node[2].kind=plan".to_string(),
                "node[2].event=PlannerDecisionRecorded".to_string(),
                "node[2].summary=planner selected resumed confirmation".to_string(),
            ]
        );
    }

    #[test]
    fn raw_trace_output_lines_are_stable() {
        let trace = PlanningTraceRecord {
            trace_id: PlanningTraceId("raw-trace-1".to_string()),
            events: vec![ExecutionEvent::MessageMerged {
                trace_id: Some(PlanningTraceId("raw-trace-1".to_string())),
                task_step_id: None,
                content: "merged output".to_string(),
            }],
        };

        assert_eq!(
            raw_trace_lines(&trace),
            [
                "trace_id=raw-trace-1".to_string(),
                "events=1".to_string(),
                "nodes=1".to_string(),
                "node[0].kind=merge".to_string(),
                "node[0].event=MessageMerged".to_string(),
                "node[0].summary=merged output".to_string(),
            ]
        );
    }
}
