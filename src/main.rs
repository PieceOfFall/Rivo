use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use rivo_core::CancellationToken;
use rivo_engine::{Config, Engine, Profile};
use serde_json::{Value, json};
use std::{
    io::{self, Write},
    path::PathBuf,
};

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Permission {
    ReadOnly,
    Development,
    Autonomous,
}

#[derive(Parser)]
#[command(version, about = "Rivo • headless Java development tools")]
struct Cli {
    /// Configure one or more project directories. Defaults to the working directory.
    #[arg(long, global = true, value_name = "DIR")]
    root: Vec<PathBuf>,
    /// Only select development or autonomous for trusted projects.
    #[arg(long, global = true, value_enum, default_value = "read-only")]
    profile: Permission,
    /// Include Rivo's extended tools alongside the IDEA-compatible tools.
    #[arg(long, global = true)]
    enhanced: bool,
    /// Expose tools only through execute_tool.
    #[arg(long, global = true)]
    router_only: bool,
    /// Restrict tools (also enforced for routed calls).
    #[arg(long, global = true, value_delimiter = ',')]
    allow_tools: Vec<String>,
    /// Permit arbitrary terminal commands in development mode.
    #[arg(long, global = true)]
    allow_shell: bool,
    /// Permit database writes in a trusted project. Defaults to disabled in all profiles.
    #[arg(long, global = true)]
    allow_database_write: bool,
    #[command(subcommand)]
    command: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Start a Model Context Protocol server on standard input/output.
    Mcp,
    /// Serve shared MCP on localhost over Streamable HTTP and legacy SSE.
    Serve {
        /// Port, or 0 to let the OS choose. Set RIVO_TOKEN for bearer authentication.
        #[arg(long, default_value_t = 6432)]
        port: u16,
    },
    /// Inspect local SDKs and build metadata without running any project code.
    Doctor,
    /// Build or refresh the Java and Kotlin declaration index.
    Index,
    /// Print exposed tool descriptors, including input schemas.
    Tools,
    /// Invoke one tool locally with JSON arguments.
    Call {
        name: String,
        #[arg(default_value = "{}")]
        arguments: String,
    },
    /// Search a project for literal text, a regular expression or a file glob.
    Search {
        #[arg(value_name = "QUERY")]
        q: String,
        #[arg(long,default_value="text",value_parser=["file","text","regex","symbol"])]
        mode: String,
        #[arg(long)]
        paths: Vec<String>,
        #[arg(long, default_value_t = 100)]
        limit: usize,
    },
}

fn main() -> Result<()> {
    if rivo_inspection_kts::worker::dispatch()? {
        return Ok(());
    }
    rivo_inspection_kts::worker::install(std::env::current_exe()?)?;
    cli()
}

#[tokio::main(worker_threads = 2)]
async fn cli() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();
    let mut cli = Cli::parse();
    if cli.root.is_empty() {
        cli.root.push(std::env::current_dir()?);
    }
    let engine = Engine::new(
        &cli.root,
        Config {
            profile: match cli.profile {
                Permission::ReadOnly => Profile::ReadOnly,
                Permission::Development => Profile::Development,
                Permission::Autonomous => Profile::Autonomous,
            },
            enhanced: cli.enhanced || matches!(cli.command, Action::Index | Action::Doctor),
            allow_tools: cli.allow_tools,
            router_only: cli.router_only,
            allow_shell: cli.allow_shell,
            database_write: cli.allow_database_write,
        },
    )?;
    let cancel = CancellationToken::new();
    let weak = std::sync::Arc::downgrade(&engine);
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
        loop {
            tick.tick().await;
            let Some(engine) = weak.upgrade() else { break };
            engine.release_idle(std::time::Duration::from_secs(900));
        }
    });
    let response = match cli.command {
        Action::Serve { port } => {
            return rivo_mcp::serve(engine, port, std::env::var("RIVO_TOKEN").ok()).await;
        }
        Action::Mcp => return rivo_mcp::stdio(engine).await,
        Action::Doctor => engine.call("inspect_toolchains", json!({}), cancel).await?,
        Action::Index => engine.call("index_project", json!({}), cancel).await?,
        Action::Tools => Value::Array(engine.descriptors()),
        Action::Call { name, arguments } => {
            engine
                .call(&name, serde_json::from_str(&arguments)?, cancel)
                .await?
        }
        Action::Search {
            q,
            mode,
            paths,
            limit,
        } => {
            engine
                .call(
                    &format!("search_{mode}"),
                    json!({"q":q,"paths":paths,"limit":limit}),
                    cancel,
                )
                .await?
        }
    };
    match write_response(&response) {
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        result => Ok(result?),
    }
}

fn write_response(response: &Value) -> io::Result<()> {
    let mut output = io::BufWriter::new(io::stdout().lock());
    if let Value::String(text) = response {
        output.write_all(text.as_bytes())?;
    } else {
        serde_json::to_writer_pretty(&mut output, response)?;
    }
    output.write_all(b"\n")?;
    output.flush()
}
