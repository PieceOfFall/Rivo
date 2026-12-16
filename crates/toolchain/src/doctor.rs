//! Read-only toolchain discovery. Never launch a project wrapper, Java
//! executable or compiler for this report. Do not echo environment paths.
use crate::{artifacts, commands, gradle, jdk};
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_project::BuildSystem;
use serde_json::{Value, json};
use std::{collections::BTreeSet, env, path::Path};

fn sdk(home: Option<&Path>, variable: &str) -> Value {
    let Some(home) = home else {
        return json!({"status":if env::var_os(variable).is_some(){"invalid"}else{"missing"},
            "major":null,"sdk8":false});
    };
    let major = jdk::major(home);
    let tools = ["java", "javac", "jar", "javap", "jcmd"]
        .into_iter()
        .filter(|name| jdk::tool(home, name).is_file())
        .collect::<Vec<_>>();
    json!({"status":"located","major":major,"sdk8":major==Some(8),"commands":tools,
        "sources":(["src.zip","lib/src.zip"].iter().any(|name|home.join(name).is_file())),
        "runtimeArchive":home.join("jre/lib/rt.jar").is_file(),
        "historicalSignatures":home.join("lib/ct.sym").is_file()})
}

fn launcher(p: &Project, system: BuildSystem) -> &'static str {
    let (wrapper, global) = match system {
        BuildSystem::Maven => (if cfg!(windows) { "mvnw.cmd" } else { "mvnw" }, "mvn"),
        BuildSystem::Gradle => (
            if cfg!(windows) {
                "gradlew.bat"
            } else {
                "gradlew"
            },
            "gradle",
        ),
        _ => return "direct",
    };
    let path = p.root().join(wrapper);
    if path.symlink_metadata().is_ok() {
        if path
            .canonicalize()
            .is_ok_and(|t| t.is_file() && t.starts_with(p.root()))
        {
            "wrapper"
        } else {
            "invalid"
        }
    } else if commands::locate(global).is_some() {
        "path"
    } else {
        "missing"
    }
}

fn optional(found: Result<Option<std::path::PathBuf>>) -> &'static str {
    match found {
        Ok(Some(_)) => "located",
        Ok(None) => "missing",
        Err(_) => "invalid",
    }
}

pub fn inspect(p: &Project, budget: &Budget) -> Result<Value> {
    let (model, _) = gradle::workspace(p, budget)?;
    let home = jdk::java_home();
    let tools = jdk::tools_home().ok();
    let major = home.as_deref().and_then(jdk::major);
    let tool_major = tools.as_deref().and_then(jdk::major);
    let targets = model
        .modules
        .iter()
        .filter_map(|m| jdk::version(m.java_version.as_deref()?))
        .collect::<BTreeSet<_>>();
    let launcher = launcher(p, model.system);
    let gradle = if model.system == BuildSystem::Gradle {
        gradle::distribution_major(p)?
    } else {
        None
    };
    let separate = model.system == BuildSystem::Gradle
        && major.is_some_and(|n| n < 17)
        && gradle.is_none_or(|v| v >= 9);
    let host = if separate { tool_major } else { major };
    let mut notes = vec![];
    if home.is_none() {
        notes.push("Select a complete project JDK with RIVO_JAVA_HOME to compile or run Java.");
    }
    if tools.is_none() {
        notes.push("Set RIVO_TOOLS_JAVA_HOME to JDK 17+ for modern auxiliary tools.");
    }
    if major
        .zip(targets.last())
        .is_some_and(|(jdk, target)| jdk < *target)
    {
        notes.push("The project JDK is older than a declared target. Check the module toolchain.");
    }
    if targets.contains(&8) && major.is_some_and(|n| n > 8) {
        notes.push("For exact Java 8 execution, select JDK 8 with RIVO_JAVA_HOME. Keep a separate tool host.");
    }
    if matches!(launcher, "missing" | "invalid") {
        notes.push("Install the build tool or restore a trusted project wrapper.");
    }
    let mut jars = serde_json::Map::new();
    for name in ["coverage", "jacoco-agent", "jacoco-cli", "vineflower"] {
        budget.check()?;
        jars.insert(name.to_owned(), json!(optional(artifacts::optional(name))));
    }
    let kotlin = optional(commands::kotlin_home());
    Ok(json!({"nativeAnalysis":true,"executedPrograms":false,
        "projectJdk":sdk(home.as_deref(),"RIVO_JAVA_HOME"),
        "toolsJdk":sdk(tools.as_deref(),"RIVO_TOOLS_JAVA_HOME"),
        "build":{"system":model.system,"javaTargets":targets,"launcher":launcher,
            "gradleMajor":gradle,"hostJdk":host,"modules":model.modules.len()},
        "kotlinCompiler":kotlin,"artifacts":jars,"recommendations":notes}))
}
