//! Gradle queries never invoke a wrapper. Report literal dependencies with
//! an explicit incomplete flag until an authorized sync provides the variants.
use super::{Invocation, Registry};
use crate::{
    number,
    schema::{Access, boolean, int, tool},
};
use anyhow::{Result, bail, ensure};
use rivo_project::{BuildSystem, ProjectModel};
use rivo_toolchain::gradle::{self, Scope};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(super) fn register(registry: &mut Registry) {
    registry.asynchronous(tool("sync_gradle_project",
        "Run trusted Gradle build logic to import main and test classpaths. Reuse them offline for analysis and compilation.")
        .opt("offline",boolean(),"Pass --offline to Gradle for dependency resolution (default true).")
        .opt("timeout",int(),"Time limit in milliseconds.").enhanced().access(Access::Execute),sync);
}

async fn sync(i: Invocation) -> Result<Value> {
    let (p, b) = (i.workspace.project.clone(), i.budget.clone());
    let system = tokio::task::spawn_blocking(move || ProjectModel::discover(&p, &b))
        .await??
        .system;
    ensure!(system == BuildSystem::Gradle, "Select a Gradle workspace");
    let offline = i.args["offline"].as_bool().unwrap_or(true);
    let model = gradle::sync(&i.workspace.project, offline, &i.budget).await?;
    let modules = model
        .modules
        .iter()
        .map(|m| {
            json!({"name":m.key(),"javaVersion":m.release,"testJavaVersion":m.test_release,
        "compile":m.paths.get(&Scope::Compile).map(Vec::len),
        "runtime":m.paths.get(&Scope::Runtime).map(Vec::len),
        "testCompile":m.paths.get(&Scope::TestCompile).map(Vec::len),
        "test":m.paths.get(&Scope::Test).map(Vec::len)})
        })
        .collect::<Vec<_>>();
    Ok(json!({"ok":true,"offline":offline,"gradleVersion":model.version,"modules":modules}))
}

fn visible(configuration: &str, scope: Scope) -> bool {
    match configuration {
        "implementation" | "api" => true,
        "compileOnly" | "compileOnlyApi" => scope == Scope::Compile,
        "runtimeOnly" => matches!(scope, Scope::Runtime | Scope::Test),
        "testImplementation" | "testApi" => matches!(scope, Scope::Test | Scope::TestCompile),
        "testRuntimeOnly" => scope == Scope::Test,
        "testCompileOnly" => scope == Scope::TestCompile,
        _ => false,
    }
}

pub(super) fn analyze(
    i: &Invocation,
    declared: &ProjectModel,
    imported: Option<&gradle::Model>,
    result: &mut Value,
) -> Result<()> {
    let label = i.args["classpath"].as_str().unwrap_or("compile");
    let scope = match label {
        "compile" => Scope::Compile,
        "runtime" => Scope::Runtime,
        "testCompile" => Scope::TestCompile,
        "test" => Scope::Test,
        _ => bail!("Expected compile, runtime, testCompile or test classpath"),
    };
    let module = i.args["module"].as_str();
    let library = i.args["library"].as_str();
    let offset = number(&i.args, "offset", 0)?;
    let limit = number(&i.args, "limit", 100)?;
    ensure!((1..=500).contains(&limit), "limit must be in 1..=500");
    let mut items = Vec::new();
    let mut total = 0;
    let mut seen = BTreeSet::new();
    let mut include = |owner: &str,
                       name: &str,
                       version: Option<&str>,
                       configuration: &str,
                       available: Option<bool>| {
        if library.is_some_and(|q| q != name)
            || !seen.insert((
                owner.to_owned(),
                name.to_owned(),
                version.map(str::to_owned),
            ))
        {
            return;
        }
        if total >= offset && items.len() < limit {
            items.push(json!({"module":owner,"name":name,"version":version,"scope":configuration,"jarAvailable":available}));
        }
        total += 1;
    };
    let mut warnings = Vec::new();
    if let Some(model) = imported {
        result["resolution"] = "gradle-resolved".into();
        result["gradleVersion"] = model.version.clone().into();
        for m in &model.modules {
            if module.is_some_and(|q| q != m.key()) {
                continue;
            }
            i.budget.check()?;
            if let Some(entries) = m.paths.get(&scope) {
                for e in entries {
                    if let Some(name) = &e.name {
                        include(m.key(), name, e.version.as_deref(), label, Some(true));
                    }
                }
            } else if module.is_some() {
                warnings.push("The selected Gradle source set is absent.");
            }
        }
    } else {
        result["resolution"] = "gradle-declarative".into();
        warnings.push("No current Gradle import. Showing direct declarations only. Run sync_gradle_project in a trusted workspace.");
        for m in &declared.modules {
            i.budget.check()?;
            if module.is_some_and(|q| q != m.name) {
                continue;
            }
            for d in &m.dependencies {
                if visible(&d.dependency_type, scope) {
                    include(
                        &m.name,
                        &d.name,
                        d.version.as_deref(),
                        &d.dependency_type,
                        None,
                    );
                }
            }
        }
    }
    let next = offset.saturating_add(items.len());
    result["libraries"] = json!({"classpath":label,"items":items,"total":total,"warnings":warnings,
        "incomplete":!warnings.is_empty(),"nextOffset":(next<total).then_some(next)});
    ensure!(
        serde_json::to_vec(&result["libraries"])?.len() <= 4 << 20,
        "Reduce the dependency page size"
    );
    Ok(())
}
