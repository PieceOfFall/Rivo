//! Public entry points for Kotlin toolchain operations.
mod batch;
mod compile;
pub use batch::{Example, examples, project};
pub mod reference;
mod run;
mod runtime;
mod validation;
pub use validation::validate;

pub async fn compile_script(code: &str, budget: &Budget) -> Result<serde_json::Value> {
    let runtime = Runtime::prepare(budget).await?;
    Ok(compile::compile(&runtime, code, budget).await?.status)
}
use anyhow::{Context, Result, ensure};
use rivo_core::Budget;
use runtime::Runtime;

pub async fn run_file(
    p: &rivo_core::Project,
    code: &str,
    path: &str,
    content: Option<&str>,
    budget: &Budget,
) -> Result<serde_json::Value> {
    let input = run::Input::load(p, 0, path, content, true)?;
    let runtime = Runtime::prepare(budget).await?;
    let program = compile::compile(&runtime, code, budget).await?;
    if program.classes.is_none() {
        return Ok(program.status);
    }
    let mut batch = batch::Batch::default();
    let siblings =
        code.contains("findPsiFileByRelativeToProjectPath") || code.contains("globalInspection");
    batch.target(p, input, siblings, budget)?;
    let problems = run::execute(&runtime, &program, &batch.files, budget).await?;
    let mut status = program.status;
    status["problems"] = serde_json::Value::Array(problems.into_iter().map(|p| p.data).collect());
    Ok(status)
}

pub async fn psi_tree(language: &str, code: &str, budget: &Budget) -> Result<String> {
    let name = match language.to_ascii_lowercase().as_str() {
        "java" => "Source.java",
        "kotlin" => "Source.kt",
        _ => {
            return Ok(format!(
                "Error: Unsupported language '{language}'. Supported: Java, Kotlin"
            ));
        }
    };
    ensure!(code.len() <= 1024 * 1024, "PSI input exceeds 1 MiB");
    let runtime = Runtime::prepare(budget).await?;
    let temp = tempfile::tempdir()?;
    tokio::fs::write(temp.path().join(name), code).await?;
    let mut cmd = runtime.command(temp.path(), &[], "rivo.bridge.PsiBridge")?;
    cmd.arg(name);
    let bytes = rivo_process::run(cmd, budget, 8 * 1024 * 1024)
        .await?
        .checked()?;
    let mut tree = String::new();
    for line in std::str::from_utf8(&bytes)?.lines() {
        let (level, node) = line
            .split_once('\t')
            .context("Unexpected PSI adapter output")?;
        let depth = level.parse::<usize>()?;
        ensure!(
            depth <= 384 && tree.len() <= 16 * 1024 * 1024,
            "PSI tree too large"
        );
        tree.push_str(&"  ".repeat(depth));
        tree.push_str(node);
        tree.push('\n');
    }
    ensure!(!tree.is_empty(), "Empty PSI tree");
    Ok(tree)
}
