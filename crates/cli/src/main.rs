use anyhow::Result;
use clap::{Parser, Subcommand};
use xagents_core::{AgentProfile, SessionId};
use xagents_protocol::export_schema_bundle;
use xagents_runtime::{AgentRuntime, StaticPermissionGate};
use xagents_session::FileSessionStore;
use xagents_tools::BasicToolExecutor;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Parser)]
#[command(name = "xagents")]
#[command(about = "Minimal Rust multi-agent runtime CLI")]
struct Cli {
    #[arg(long, default_value = ".xagents-state")]
    state_dir: PathBuf,
    #[arg(long)]
    trace: bool,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    Run {
        input: String,
    },
    Resume {
        session_id: String,
    },
    Schema,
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
        Commands::Run { input } => {
            let runtime = build_runtime(&cli.state_dir)?;
            let handle = runtime.start_task(input, AgentProfile::coding_default()).await?;
            println!("session_id={}", handle.session_id.0);
            println!("state={:?}", handle.state);
            println!("{}", handle.final_output);
        }
        Commands::Resume { session_id } => {
            let runtime = build_runtime(&cli.state_dir)?;
            let record = runtime.resume_session(&SessionId(session_id)).await?;
            println!("session_id={}", record.session_id.0);
            println!("events={}", record.events.len());
            if let Some(snapshot) = record.latest_snapshot {
                println!("snapshot_state={:?}", snapshot.state);
                if let Some(output) = snapshot.final_output {
                    println!("{output}");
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
    ))
}
