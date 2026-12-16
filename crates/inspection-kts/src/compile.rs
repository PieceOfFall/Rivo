use crate::runtime::Runtime;
use anyhow::{Context, Result, ensure};
use rivo_core::Budget;
use rivo_toolchain::jdk;
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

const API: &str = include_str!("../bridge/InspectionApi.kt");

pub(super) struct Program {
    pub status: Value,
    pub classes: Option<PathBuf>,
    _temp: Option<tempfile::TempDir>,
}

fn failure(details: &str) -> Program {
    Program {
        status: json!({"compilationSuccess":false,"compilationStatus":"Kotlin compilation failed","compilationErrorDetails":details}),
        classes: None,
        _temp: None,
    }
}

/// Compiles a script to class files. Compilation never invokes the script
/// constructor. Only the separate run command may instantiate the script.
pub(super) async fn compile(runtime: &Runtime, code: &str, budget: &Budget) -> Result<Program> {
    ensure!(
        !code.trim().is_empty() && code.len() <= 512 * 1024,
        "Expected a non-empty script up to 512 KiB"
    );
    budget.check()?;
    let source = with_default_imports(code);
    let mut hash = blake3::Hasher::new();
    hash.update(API.as_bytes());
    hash.update(source.as_bytes());
    let key = hash.finalize().to_hex();
    let cache = runtime.cache.join("scripts");
    fs::create_dir_all(&cache)?;
    let path = cache.join(key.as_str());
    if let Some(program) = cached(&path)? {
        return Ok(program);
    }
    let stage = tempfile::tempdir_in(&cache)?;
    fs::write(stage.path().join("RivoScript.kts"), source)?;
    fs::write(stage.path().join("InspectionApi.kt"), API)?;
    let compiler = runtime.lib.join("kotlin-compiler.jar");
    let annotations = runtime.lib.join("annotations-13.0.jar");
    let cp = env::join_paths([&runtime.bridge, &compiler, &annotations])?;
    let kotlin = runtime.lib.parent().context("Missing Kotlin directory")?;
    let mut cmd = jdk::host_command("java")?;
    cmd.current_dir(stage.path())
        .args([
            "-Xmx640m",
            "-XX:ActiveProcessorCount=2",
            "-XX:TieredStopAtLevel=1",
            "-Djava.awt.headless=true",
            "-Dfile.encoding=UTF-8",
        ])
        .arg(format!("-Dkotlin.home={}", kotlin.display()))
        .arg("-cp")
        .arg(runtime.lib.join("*"))
        .args([
            "org.jetbrains.kotlin.cli.jvm.K2JVMCompiler",
            "-Xallow-any-scripts-in-source-roots",
            "-cp",
        ])
        .arg(cp)
        .args(["-d", "classes", "InspectionApi.kt", "RivoScript.kts"]);
    let out = rivo_process::run(cmd, budget, 512 * 1024).await?;
    ensure!(!out.timed_out, "Kotlin compiler timed out");
    if !out.success() {
        return Ok(failure(&out.text()));
    }
    let classes = stage.path().join("classes");
    if !classes.join("RivoScript.class").is_file() {
        return Ok(failure("Expected a default-package inspection.kts script"));
    }
    // Read getter signatures from the bytecode without running initializers.
    let mut inspect = jdk::host_command("javap")?;
    inspect.current_dir(&classes).args([
        "-J-XX:TieredStopAtLevel=1",
        "-public",
        "RivoScript.class",
    ]);
    let output = rivo_process::run(inspect, budget, 512 * 1024)
        .await?
        .checked()?;
    let mut metadata = vec![];
    for line in std::str::from_utf8(&output)?.lines() {
        for kind in ["LocalInspection", "GlobalInspection"] {
            if let Some((_, after)) = line.split_once(&format!("rivo.bridge.{kind} get"))
                && let Some((getter, _)) = after.split_once('(')
                && let Some(first) = getter.chars().next()
            {
                let name = format!("{}{}", first.to_lowercase(), &getter[first.len_utf8()..]);
                metadata.push(json!({"name":name,"kind":kind}));
            }
        }
    }
    let status = json!({"compilationSuccess":true,"compilationStatus":"OK","inspections":metadata});
    fs::write(classes.join("metadata.json"), serde_json::to_vec(&status)?)?;
    budget.check()?;
    // Keep a bounded number of compiled programs. New scripts can always
    // run from temporary storage even when the persistent cache is full.
    if fs::read_dir(&cache)?.take(129).count() <= 128 && fs::rename(&classes, &path).is_ok() {
        Ok(Program {
            status,
            classes: Some(path),
            _temp: None,
        })
    } else {
        Ok(Program {
            status,
            classes: Some(classes),
            _temp: Some(stage),
        })
    }
}

fn cached(path: &Path) -> Result<Option<Program>> {
    let metadata = path.join("metadata.json");
    if path.join("RivoScript.class").is_file()
        && metadata.metadata().is_ok_and(|m| m.len() <= 512 * 1024)
    {
        let status: Value = serde_json::from_slice(&fs::read(metadata)?)?;
        return Ok(Some(Program {
            status,
            classes: Some(path.to_owned()),
            _temp: None,
        }));
    }
    Ok(None)
}

fn with_default_imports(code: &str) -> String {
    // Kotlin permits file annotations before imports. Avoid shifting script
    // diagnostic line numbers by separating the first import with a semicolon.
    let mut offset = 0;
    for line in code.split_inclusive('\n') {
        if line.trim().is_empty()
            || line.starts_with("#!")
            || line.trim_start().starts_with("@file:")
        {
            offset += line.len();
        } else {
            break;
        }
    }
    format!(
        "{}import rivo.bridge.*; {}",
        &code[..offset],
        &code[offset..]
    )
}
