use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;
use std::sync::Arc;
use xagents_core::{AgentProfile, PlannedExecutionPath, PlanningTraceId, SessionId};
use xagents_protocol::export_schema_bundle;
use xagents_runtime::{
    AgentRuntime, CapabilityRegistry, HistoryWindowCompactionHook, StaticPermissionGate,
};
use xagents_session::{FileSessionStore, PlanningTraceRecord, PlanningTraceSummary};
use xagents_tools::BasicToolExecutor;

#[derive(Parser)]
#[command(name = "xagents")]
#[command(about = "Minimal Rust multi-agent runtime CLI")]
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
    Run {
        #[arg(long, default_value = "coding-default")]
        profile: String,
        input: String,
    },
    Continue {
        session_id: String,
        #[arg(long, default_value = "coding-default")]
        profile: String,
        input: String,
    },
    Resume {
        session_id: String,
    },
    Trace {
        session_id: String,
        trace_id: Option<String>,
        #[arg(long)]
        path: Option<TracePathFilter>,
        #[arg(long)]
        outcome: Option<String>,
        #[arg(long, value_enum, default_value_t = TraceSort::Recent)]
        sort: TraceSort,
    },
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
enum TraceSort {
    Recent,
    Events,
    TraceId,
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
        Commands::Run { profile, input } => {
            let profile = load_profile(&cli.profiles_dir, &profile)?;
            let runtime = build_runtime_for_profile(&cli.state_dir, &profile)?;
            let handle = runtime.start_task(input, profile).await?;
            println!("session_id={}", handle.session_id.0);
            println!("state={:?}", handle.state);
            println!("{}", handle.final_output);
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
            println!("session_id={}", handle.session_id.0);
            println!("state={:?}", handle.state);
            println!("{}", handle.final_output);
        }
        Commands::Resume { session_id } => {
            let runtime = build_runtime(&cli.state_dir)?;
            let session_id = SessionId(session_id);
            let record = runtime.resume_session(&session_id).await?;
            let context = runtime.resume_context(&session_id).await?;
            println!("session_id={}", record.session_id.0);
            println!("events={}", record.events.len());
            println!("active_events={}", record.active_events.len());
            if let Some(snapshot) = record.latest_snapshot {
                println!("snapshot_state={:?}", snapshot.state);
                println!("turns_completed={}", snapshot.turns_completed);
                if let Some(seq) = snapshot.last_compaction_seq {
                    println!("last_compaction_seq={seq}");
                }
                if let Some(output) = snapshot.final_output {
                    println!("{output}");
                }
            }
            if let Some(compaction) = record.latest_compaction {
                println!(
                    "active_events_from_seq={}",
                    compaction.active_events_from_seq
                );
                println!("compaction_summary={}", compaction.summary);
            }
            println!("context_turns_completed={}", context.turns_completed);
            println!(
                "context_active_window_start_seq={}",
                context.active_window_start_seq
            );
            println!("context_active_events={}", context.active_events.len());
            if let Some(summary) = context.summary {
                println!("context_summary={summary}");
            }
        }
        Commands::Trace {
            session_id,
            trace_id,
            path,
            outcome,
            sort,
        } => {
            let runtime = build_runtime(&cli.state_dir)?;
            let session_id = SessionId(session_id);
            let record = runtime.resume_session(&session_id).await?;
            if let Some(trace_id) = trace_id {
                let trace_id = PlanningTraceId(trace_id);
                let trace = record
                    .planning_trace(&trace_id)
                    .ok_or_else(|| anyhow::anyhow!("trace {} not found", trace_id.0))?;
                print_trace(&trace)?;
            } else {
                let traces = filter_and_sort_trace_summaries(
                    record.planning_trace_summaries(),
                    path.map(Into::into),
                    outcome.as_deref(),
                    sort,
                );
                println!("session_id={}", record.session_id.0);
                println!("traces={}", traces.len());
                for trace in traces {
                    print_trace_summary(&trace);
                }
            }
        }
        Commands::Schema => {
            let bundle = export_schema_bundle();
            println!("{}", serde_json::to_string_pretty(&bundle)?);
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

fn load_profile(profiles_dir: &PathBuf, profile_name: &str) -> Result<AgentProfile> {
    let path = AgentProfile::path_in(profiles_dir, profile_name);
    AgentProfile::load_from_path(path)
}

fn print_trace(trace: &PlanningTraceRecord) -> Result<()> {
    println!("trace_id={}", trace.trace_id.0);
    println!("events={}", trace.events.len());
    for (index, event) in trace.events.iter().enumerate() {
        println!("event[{index}]={}", serde_json::to_string(event)?);
    }
    Ok(())
}

fn print_trace_summary(trace: &PlanningTraceSummary) {
    println!("trace_id={}", trace.trace_id.0);
    if let Some(request) = &trace.request {
        println!("trace_request={request}");
    }
    if let Some(path) = &trace.path {
        println!("trace_path={path:?}");
    }
    if let Some(instruction) = &trace.instruction {
        println!("trace_instruction={instruction}");
    }
    if let Some(outcome) = &trace.outcome {
        println!("trace_outcome={outcome}");
    }
    println!("trace_events={}", trace.event_count);
}

fn filter_and_sort_trace_summaries(
    mut traces: Vec<PlanningTraceSummary>,
    path: Option<PlannedExecutionPath>,
    outcome: Option<&str>,
    sort: TraceSort,
) -> Vec<PlanningTraceSummary> {
    traces.retain(|trace| {
        let path_matches = path
            .as_ref()
            .is_none_or(|expected| trace.path.as_ref() == Some(expected));
        let outcome_matches =
            outcome.is_none_or(|expected| trace.outcome.as_deref() == Some(expected));
        path_matches && outcome_matches
    });

    match sort {
        TraceSort::Recent => traces.reverse(),
        TraceSort::Events => traces.sort_by(|left, right| {
            right
                .event_count
                .cmp(&left.event_count)
                .then_with(|| left.trace_id.0.cmp(&right.trace_id.0))
        }),
        TraceSort::TraceId => traces.sort_by(|left, right| left.trace_id.0.cmp(&right.trace_id.0)),
    }

    traces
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
