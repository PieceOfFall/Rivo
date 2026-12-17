//! Entry point shared by the CLI and its disposable Kotlin worker.
//! Executable selection belongs to the host, never to project settings or MCP data.
mod compiler;
mod psi;
mod script;

use anyhow::{Context, Result, bail, ensure};
use std::{
    env, fs,
    io::{self, Write},
    path::PathBuf,
    sync::OnceLock,
};

const SWITCH: &str = "__rivo_kotlin_worker";
static WORKER: OnceLock<PathBuf> = OnceLock::new();

/// Register an executable that calls [dispatch] at startup. No JVM is loaded.
pub fn install(executable: PathBuf) -> Result<()> {
    ensure!(
        executable.is_absolute() && executable.is_file(),
        "Expected an absolute worker executable"
    );
    let installed = WORKER.get_or_init(|| executable.clone());
    ensure!(
        *installed == executable,
        "Inspection worker already configured"
    );
    Ok(())
}

pub(super) fn command() -> Result<tokio::process::Command> {
    let executable = WORKER
        .get()
        .context("The host must install a Kotlin worker")?;
    let mut command = tokio::process::Command::new(executable);
    command.arg(SWITCH);
    Ok(command)
}

/// Call before creating any async runtime. A child performs exactly one request.
pub fn dispatch() -> Result<bool> {
    let mut args = env::args_os().skip(1);
    if !args.next().is_some_and(|arg| arg == SWITCH) {
        return Ok(false);
    }
    let operation = args.next().context("Missing Kotlin operation")?;
    let input = args.next().context("Missing Kotlin input")?;
    ensure!(args.next().is_none(), "Unexpected Kotlin worker arguments");
    let home = rivo_toolchain::jdk::tools_home()?;
    let mut cp = rivo_jvm::jars(&crate::runtime::compiler()?)?;
    match operation.to_str() {
        Some("tree") => {
            let name = input.to_str().context("Bad source name")?;
            ensure!(
                matches!(name, "Source.kt" | "Source.java"),
                "Unexpected source name"
            );
            let source = fs::read_to_string(name)?;
            ensure!(source.len() <= 1024 * 1024, "PSI input exceeds 1 MiB");
            let mut out = io::BufWriter::new(io::stdout().lock());
            rivo_jvm::run(&home, &cp, &["-Xmx384m"], |env| {
                compiler::with_project(env, |env, project| {
                    let file = psi::parse(env, project, name, &source)?;
                    psi::tree(env, file, &mut out)
                })
            })?;
            out.flush()?;
        }
        Some("inspect") => {
            cp.push(input.into());
            rivo_jvm::run(&home, &cp, &["-Xmx384m"], |env| {
                compiler::with_project(env, script::run)
            })?;
        }
        _ => bail!("Unknown Kotlin operation"),
    }
    Ok(true)
}
