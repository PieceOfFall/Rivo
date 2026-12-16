//! Offline Maven reactor discovery. Project dependencies are read only from
//! dependency sections. Plugin classpaths must not appear as user libraries.
mod coordinates;
mod descriptors;
mod graph;
mod resolver;
use crate::{Dependency, Module, ProjectModel, xml};
use anyhow::{Context, Result, ensure};
pub use graph::{Artifact, Classpath, ReactorOutput, Resolution};
pub use resolver::resolve;
use rivo_core::{Budget, Project, slash};
use roxmltree::Node;
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};

fn child<'a, 'b>(node: Node<'a, 'b>, tag: &str) -> Option<Node<'a, 'b>> {
    node.children().find(|n| n.has_tag_name(tag))
}
fn value<'a>(node: Node<'a, '_>, tag: &str) -> Option<&'a str> {
    child(node, tag)?
        .text()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

#[derive(Default, Clone)]
struct ContextData {
    artifact: String,
    properties: BTreeMap<String, String>,
    managed: BTreeMap<String, String>,
    inherited: Vec<Dependency>,
    kotlin: bool,
}
impl ContextData {
    fn expand(&self, s: &str) -> String {
        let mut out = s.to_string();
        for _ in 0..24 {
            let Some(start) = out.find("${") else {
                break;
            };
            let Some(len) = out[start..].find('}') else {
                break;
            };
            let Some(v) = self.properties.get(&out[start + 2..start + len]) else {
                break;
            };
            if out.len() + v.len() > 65536 {
                break;
            }
            out.replace_range(start..=start + len, v);
        }
        out
    }
    fn dependency(&self, node: Node<'_, '_>) -> Option<Dependency> {
        let key = format!(
            "{}:{}",
            self.expand(value(node, "groupId")?),
            self.expand(value(node, "artifactId")?)
        );
        let version = value(node, "version")
            .map(|s| self.expand(s))
            .or_else(|| self.managed.get(&key).cloned());
        Some(Dependency::new(
            key,
            version,
            self.expand(value(node, "scope").unwrap_or("compile")),
            "pom.xml",
        ))
    }
}

fn context(node: Node<'_, '_>, parent: &ContextData, dir: &str) -> ContextData {
    let parent_node = child(node, "parent");
    let mut ctx = if parent_node.and_then(|p| value(p, "artifactId")) == Some(&parent.artifact) {
        parent.clone()
    } else {
        ContextData::default()
    };
    if let Some(properties) = child(node, "properties") {
        for prop in properties.children().filter(|n| n.is_element()) {
            let val = prop.text().unwrap_or_default();
            ctx.properties
                .insert(prop.tag_name().name().into(), val.trim().into());
        }
    }
    for key in ["groupId", "artifactId", "version"] {
        if let Some(v) = parent_node.and_then(|p| value(p, key)) {
            ctx.properties
                .insert(format!("project.parent.{key}"), v.into());
        }
        if let Some(v) = value(node, key).or_else(|| parent_node.and_then(|p| value(p, key))) {
            let resolved = ctx.expand(v);
            for prefix in ["project", "pom"] {
                ctx.properties
                    .insert(format!("{prefix}.{key}"), resolved.clone());
            }
        }
    }
    ctx.artifact = ctx.expand(value(node, "artifactId").unwrap_or(""));
    ctx.properties.insert("project.basedir".into(), dir.into());
    ctx.properties.insert("basedir".into(), dir.into());
    ctx
}

pub(crate) fn discover(
    p: &Project,
    text: String,
    model: &mut ProjectModel,
    budget: &Budget,
) -> Result<()> {
    let mut seen = HashSet::new();
    let mut queue = vec![(
        PathBuf::from("pom.xml"),
        Some(text),
        Arc::new(ContextData::default()),
    )];
    while let Some((file, given, parent)) = queue.pop() {
        budget.check()?;
        if !seen.insert(file.clone()) {
            continue;
        }
        ensure!(seen.len() <= 4096, "Maven module count exceeds 4096");
        let src = match given {
            Some(raw) => raw,
            None => {
                if let Some(raw) = p.snapshot(&file)? {
                    raw
                } else {
                    model
                        .warnings
                        .push(format!("Missing Maven module {}", slash(&file)));
                    continue;
                }
            }
        };
        let doc = xml(&src).with_context(|| format!("Invalid XML in {}", slash(&file)))?;
        let root = doc.root_element();
        ensure!(
            root.has_tag_name("project"),
            "Not a Maven project in {}",
            slash(&file)
        );
        let dir = file
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut ctx = context(root, &parent, &slash(dir));
        ensure!(
            !ctx.artifact.is_empty(),
            "Missing artifactId in {}",
            slash(&file)
        );
        let mut module = Module::new(&ctx.artifact, &slash(dir), &slash(&file));
        if let Some(plugins) = child(root, "build").and_then(|b| child(b, "plugins")) {
            for plugin in plugins.children().filter(|p| p.has_tag_name("plugin")) {
                if value(plugin, "groupId") == Some("org.jetbrains.kotlin")
                    && value(plugin, "artifactId") == Some("kotlin-maven-plugin")
                {
                    module.kotlin_configured = true;
                    ctx.kotlin = value(plugin, "inherited") != Some("false");
                }
            }
        }
        module.kotlin_configured |= ctx.kotlin;
        module.packaging = value(root, "packaging").unwrap_or("jar").to_string();
        module.group = ctx.properties.get("project.groupId").cloned();
        module.version = ctx.properties.get("project.version").cloned();
        module.java_version = [
            "maven.compiler.release",
            "maven.compiler.source",
            "java.version",
            "maven.compiler.target",
        ]
        .iter()
        .find_map(|&k| ctx.properties.get(k))
        .map(|s| ctx.expand(s));
        if let Some(build) = child(root, "build") {
            for (key, target) in [
                ("sourceDirectory", &mut module.sources),
                ("testSourceDirectory", &mut module.tests),
            ] {
                if let Some(raw) = value(build, key) {
                    let expanded = ctx.expand(raw);
                    let resolved = if raw.contains("basedir}") {
                        PathBuf::from(expanded)
                    } else {
                        dir.join(expanded)
                    };
                    if let Ok(path) = p.relative(resolved) {
                        target.insert(0, slash(&path));
                    }
                }
            }
        }
        if let Some(managed) =
            child(root, "dependencyManagement").and_then(|n| child(n, "dependencies"))
        {
            for n in managed.children().filter(|n| n.has_tag_name("dependency")) {
                if let Some(dep) = ctx.dependency(n)
                    && let Some(ver) = dep.version
                {
                    ctx.managed.insert(dep.name, ver);
                }
            }
        }
        if let Some(deps) = child(root, "dependencies") {
            for n in deps.children().filter(|n| n.has_tag_name("dependency")) {
                if let Some(d) = ctx.dependency(n) {
                    ctx.inherited.retain(|x| x.name != d.name);
                    ctx.inherited.push(d);
                }
            }
        }
        module.dependencies = ctx.inherited.clone();
        model.modules.push(module);
        let ctx = Arc::new(ctx);
        if let Some(modules) = child(root, "modules").or_else(|| child(root, "subprojects")) {
            for m in modules
                .children()
                .rev()
                .filter(|n| n.has_tag_name("module") || n.has_tag_name("subproject"))
            {
                let Some(relative) = m.text().map(str::trim).filter(|s| !s.is_empty()) else {
                    continue;
                };
                let mut target = dir.join(ctx.expand(relative));
                if target.extension().is_none_or(|e| e != "xml") {
                    target.push("pom.xml");
                }
                match p.relative(target) {
                    Ok(path) => queue.push((path, None, ctx.clone())),
                    Err(_) => model.warnings.push(format!(
                        "Module outside configured project ignored: {relative}"
                    )),
                }
            }
        }
    }
    Ok(())
}
