use super::{Invocation, Registry};
use crate::{
    number,
    schema::{boolean, int, string, tool},
};
use anyhow::{Result, bail, ensure};
use rivo_project::ProjectModel;
use rivo_project::maven::Classpath;
use serde_json::{Value, json};

pub(super) fn register(registry: &mut Registry) {
    registry.blocking(tool("inspect_toolchains",
        "Inspect project Java targets, JDKs, build launchers and optional tools without executing them or revealing environment paths.").enhanced(),
        |i| rivo_toolchain::doctor::inspect(&i.workspace.project,&i.budget));
    registry.blocking(
        tool(
            "get_project_modules",
            "List modules and module types discovered from Maven, Gradle or IDEA metadata.",
        ),
        modules,
    );
    registry.blocking(tool("get_project_dependencies","List project libraries with versions, dependency scopes and metadata sources when known."),dependencies);
    registry.blocking(tool("analyze_dependencies","Show internal module edges, external dependencies, source roots and Java versions without running scripts.")
        .opt("module",string(),"Optional module name for forward and reverse dependency analysis.")
        .opt("resolveLibraries",boolean(),"Resolve local Maven or IDEA libraries or use a synchronized Gradle model.")
        .opt("classpath",string(),"Choose compile (default), runtime, test, or Gradle/IDEA testCompile.")
        .opt("library",string(),"Exact group:artifact or IDEA library name.")
        .opt("offset",int(),"Skip matching dependencies.")
        .opt("limit",int(),"Dependencies per page, default 100, maximum 500.")
        .opt("timeout",int(),"Time limit in milliseconds.").enhanced(),analyze);
}
fn discover(i: &Invocation) -> Result<ProjectModel> {
    Ok(rivo_toolchain::gradle::workspace(&i.workspace.project, &i.budget)?.0)
}

fn modules(i: Invocation) -> Result<Value> {
    let model = discover(&i)?;
    let modules: Vec<_> = model
        .modules
        .iter()
        .map(|m| json!({"name":m.name,"type":m.module_type}))
        .collect();
    Ok(json!({"modules":modules}))
}
fn dependencies(i: Invocation) -> Result<Value> {
    let model = discover(&i)?;
    if !i.enhanced && model.system == rivo_project::BuildSystem::Maven {
        let report = i.workspace.libraries.maven(
            &i.workspace.project,
            &model,
            None,
            Classpath::Test,
            &i.budget,
        )?;
        // IDEA's JpsDependenciesProvider emits module libraries in Maven's
        // pre-order DFS dependency-tree order, deduplicated by JAR filename.
        let mut children: std::collections::HashMap<(&str, &[String]), Vec<usize>> =
            std::collections::HashMap::new();
        let mut roots: Vec<usize> = Vec::new();
        let mut by_path: std::collections::HashSet<(&str, &[String])> =
            std::collections::HashSet::new();
        for artifact in &report.artifacts {
            by_path.insert((artifact.module.as_str(), artifact.path.as_slice()));
        }
        for (idx, artifact) in report.artifacts.iter().enumerate() {
            let parent = if artifact.path.len() > 1 {
                &artifact.path[..artifact.path.len() - 1]
            } else {
                &[][..]
            };
            if parent.len() > 1 && by_path.contains(&(artifact.module.as_str(), parent)) {
                children
                    .entry((artifact.module.as_str(), parent))
                    .or_default()
                    .push(idx);
            } else {
                roots.push(idx);
            }
        }
        let mut seen = std::collections::HashSet::new();
        let mut deps = Vec::new();
        let mut stack: Vec<usize> = roots.into_iter().rev().collect();
        while let Some(idx) = stack.pop() {
            let artifact = &report.artifacts[idx];
            if artifact.jar_available
                && let Some(jar) = artifact
                    .archive(false)
                    .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                && seen.insert(jar.clone())
            {
                deps.push(json!({"name": jar, "source": "jps-library"}));
            }
            if let Some(kids) = children.get(&(artifact.module.as_str(), artifact.path.as_slice()))
            {
                for &child in kids.iter().rev() {
                    stack.push(child);
                }
            }
        }
        if !deps.is_empty() {
            return Ok(json!({"dependencies": deps}));
        }
    }
    Ok(json!({"dependencies":model.dependencies()}))
}

fn analyze(i: Invocation) -> Result<Value> {
    let (model, imported) = rivo_toolchain::gradle::workspace(&i.workspace.project, &i.budget)?;
    let mut result = if let Some(module) = i.args["module"].as_str() {
        json!({"system":model.system,"modules":[model.by_name(module)?],"warnings":model.warnings,
            "transitive":model.transitive(module,false)?,"dependents":model.transitive(module,true)?})
    } else {
        serde_json::to_value(&model)?
    };
    result["resolution"] = if imported.is_some() {
        "gradle-resolved"
    } else {
        "declarative"
    }
    .into();
    if i.args["resolveLibraries"] == true
        || i.args["library"].is_string()
        || i.args["classpath"].is_string()
    {
        if model.system == rivo_project::BuildSystem::Gradle {
            super::gradle::analyze(&i, &model, imported.as_ref(), &mut result)?;
            return Ok(result);
        }
        if model.system == rivo_project::BuildSystem::Idea {
            result["libraries"] = super::idea::libraries(&i, &model)?;
            result["resolution"] = "idea-libraries".into();
            return Ok(result);
        }
        result["libraries"] = libraries(&i, &model)?;
        result["resolution"] = "maven-local".into();
    }
    Ok(result)
}

fn libraries(i: &Invocation, model: &ProjectModel) -> Result<Value> {
    let scope = i.args["classpath"].as_str().unwrap_or("compile");
    let cp = match scope {
        "compile" => Classpath::Compile,
        "runtime" => Classpath::Runtime,
        "test" => Classpath::Test,
        _ => bail!("Expected compile, runtime or test classpath"),
    };
    let offset = number(&i.args, "offset", 0)?;
    let limit = number(&i.args, "limit", 100)?;
    ensure!((1..=500).contains(&limit), "limit must be in 1..=500");
    let library = i.args["library"].as_str();
    let report = i.workspace.libraries.maven(
        &i.workspace.project,
        model,
        i.args["module"].as_str(),
        cp,
        &i.budget,
    )?;
    let all = report
        .artifacts
        .iter()
        .filter(|a| library.is_none_or(|q| q == a.name));
    let total = all.clone().count();
    let entries = all.skip(offset).take(limit).collect::<Vec<_>>();
    let next = offset.saturating_add(entries.len());
    let result = json!({"classpath":scope,"total":total,"items":entries,"incomplete":report.incomplete,
        "unresolvedManagement":report.unresolved_management,"warnings":report.warnings,"nextOffset":(next<total).then_some(next)});
    ensure!(
        serde_json::to_vec(&result)?.len() <= 4 << 20,
        "Reduce the dependency page size"
    );
    Ok(result)
}
