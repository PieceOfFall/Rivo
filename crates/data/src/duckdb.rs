//! On-demand DuckDB CLI. Use an empty home and a private directory, no
//! extensions, no startup script, short-lived storage, and a bounded result.
use crate::{Table, input};
use anyhow::{Context, Result, ensure};
use rivo_core::Budget;
use std::{
    env,
    path::{Path, PathBuf},
};
use tokio::process::Command;
use uuid::Uuid;

fn executable() -> Result<PathBuf> {
    let path = env::var_os("RIVO_DUCKDB")
        .map(PathBuf::from)
        .or_else(|| {
            env::split_paths(&env::var_os("PATH")?)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(format!("duckdb{}", env::consts::EXE_SUFFIX)))
                .find(|p| p.is_file())
        })
        .context("Set RIVO_DUCKDB or install DuckDB CLI 2.0+ for this operation")?;
    ensure!(
        path.is_absolute() && path.is_file(),
        "RIVO_DUCKDB must specify an absolute executable path"
    );
    Ok(path)
}

const SETUP: &str = "SET threads=2; SET memory_limit='192MB'; SET temp_directory=''; SET autoinstall_known_extensions=false; SET autoload_known_extensions=false;";
const LOCK: &str = "SET enable_external_access=false; SET lock_configuration=true;";

async fn run(dir: &Path, setup: &str, sql: &str, budget: &Budget) -> Result<Table> {
    ensure!(
        sql.len() <= 96 * 1024 && setup.len() <= 96 * 1024,
        "DuckDB statement exceeds 96 KiB"
    );
    let null = format!("NULL_{}", Uuid::new_v4().simple());
    let mut command = Command::new(executable()?);
    command
        .current_dir(dir)
        .env_clear()
        .env("HOME", dir)
        .env("TMPDIR", dir)
        .env("LANG", "C.UTF-8")
        .args([
            "-no-agent",
            "-no-init",
            "-batch",
            "-bail",
            "-header",
            "-csv",
            "-nullvalue",
            &null,
            "-cmd",
        ])
        .arg(format!("{SETUP} {setup} {LOCK}"))
        .args([":memory:", sql]);
    let data = rivo_process::run(command, budget, 16 * 1024 * 1024)
        .await?
        .checked()?;
    budget.check()?;
    input::duck_result(std::str::from_utf8(&data)?, null, budget)
}

pub(crate) async fn parquet(bytes: Vec<u8>, budget: &Budget) -> Result<Table> {
    ensure!(
        bytes.starts_with(b"PAR1") && bytes.ends_with(b"PAR1"),
        "Invalid Parquet file"
    );
    let dir = tempfile::tempdir()?;
    tokio::fs::write(dir.path().join("input.parquet"), bytes).await?;
    run(
        dir.path(),
        "SET allowed_paths=['input.parquet'];",
        "SELECT * FROM read_parquet('input.parquet') LIMIT 100001",
        budget,
    )
    .await
}

fn storage_type(table: &Table, col: usize) -> String {
    let name = table.columns[col].type_name.to_ascii_lowercase();
    match name.split([' ', '(']).next().unwrap_or("") {
        "integer" | "smallint" | "bigint" | "int" | "int2" | "int4" | "int8" | "tiny" | "short"
        | "long" | "longlong" | "int24" => "HUGEINT",
        "real" | "float" | "float4" | "float8" | "double" => "DOUBLE",
        "bool" | "boolean" => "BOOLEAN",
        "date" => "DATE",
        "timestamp" | "datetime" => "TIMESTAMP",
        "timestamptz" => "TIMESTAMPTZ",
        "numeric" | "decimal" | "number" | "newdecimal" => {
            let scale = table
                .rows
                .iter()
                .filter_map(|r| r[col].as_ref()?.split_once('.').map(|(_, s)| s.len()))
                .max()
                .unwrap_or(0);
            if scale <= 38 {
                return format!("DECIMAL(38,{scale})");
            }
            "VARCHAR"
        }
        _ => "VARCHAR",
    }
    .to_owned()
}

fn prepare_input(dir: &Path, i: usize, table: Table, budget: &Budget) -> Result<String> {
    use std::io::{BufWriter, Write};
    ensure!(
        !table.columns.is_empty() && table.read_only,
        "Expected tabular read-only input"
    );
    let mut definitions = Vec::new();
    for (col, c) in table.columns.iter().enumerate() {
        let field = rivo_db_core::identifier(&c.name, '"')?;
        definitions.push(format!("{field} {}", storage_type(&table, col)));
    }
    let mut setup = format!("CREATE TABLE rivo_input_{i} ({}); ", definitions.join(", "));
    if !table.rows.is_empty() {
        let null = format!("NULL_{}", Uuid::new_v4().simple());
        let mut csv = BufWriter::new(std::fs::File::create_new(dir.join(format!("{i}.csv")))?);
        for row in table.rows {
            budget.check()?;
            for (n, value) in row.into_iter().enumerate() {
                if n > 0 {
                    csv.write_all(b",")?;
                }
                if let Some(s) = value {
                    write!(csv, "\"{}\"", s.replace('"', "\"\""))?;
                } else {
                    csv.write_all(null.as_bytes())?;
                }
            }
            csv.write_all(b"\n")?;
        }
        csv.flush()?;
        setup.push_str(&format!(
            "COPY rivo_input_{i} FROM '{i}.csv' (FORMAT CSV, HEADER false, NULL '{null}'); "
        ));
    }
    Ok(setup)
}

/// Inputs are produced by the read-only driver. Each named field is quoted,
/// types come from our own set, and values are transferred through CSV only.
pub async fn join(tables: Vec<Table>, outer: &str, budget: &Budget) -> Result<Table> {
    let guard = budget.clone();
    let (dir, setup) = tokio::task::spawn_blocking(move || -> Result<_> {
        let dir = tempfile::tempdir()?;
        let mut setup = String::new();
        for (i, table) in tables.into_iter().enumerate() {
            setup.push_str(&prepare_input(dir.path(), i, table, &guard)?);
        }
        Ok((dir, setup))
    })
    .await??;
    run(dir.path(), &setup, outer, budget).await
}
