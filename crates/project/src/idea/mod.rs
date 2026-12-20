mod layout;
mod libraries;
use crate::{Module, ProjectModel, xml};
use anyhow::{Context, Result, ensure};
pub use layout::{Layout, ModuleEdge, OrderEntry, Scope};
pub use libraries::{Library, LibraryEntry, LibraryRoot};
use rivo_core::{Budget, Project, slash};
use std::{collections::BTreeMap, path::Path};

fn language_level(level: &str) -> Option<String> {
    let v = level.strip_prefix("JDK_")?;
    let v = v.strip_prefix("1_").unwrap_or(v);
    v.parse::<u16>().ok().map(|n| n.to_string())
}

fn target(level: &str) -> Option<String> {
    let level = level.strip_prefix("1.").unwrap_or(level);
    level
        .parse::<u16>()
        .ok()
        .filter(|n| *n > 0)
        .map(|n| n.to_string())
}

/// Source language levels are more precise than bytecode targets. Apply
/// defaults after creating the fallback module so a partial IDEA checkout
/// still keeps its declared Java level. Project SDK names are user labels.
pub(crate) fn inherit_levels(p: &Project, model: &mut ProjectModel, budget: &Budget) -> Result<()> {
    budget.check()?;
    if let Some(text) = p.snapshot(".idea/misc.xml")?
        && let Some(level) = xml(&text)?
            .descendants()
            .find(|n| n.attribute("name") == Some("ProjectRootManager"))
            .and_then(|n| n.attribute("languageLevel"))
            .and_then(language_level)
    {
        for m in &mut model.modules {
            m.java_version.get_or_insert_with(|| level.clone());
        }
        return Ok(());
    }
    let Some(text) = p.snapshot(".idea/compiler.xml")? else {
        return Ok(());
    };
    let doc = xml(&text)?;
    let Some(config) = doc.descendants().find(|n| {
        n.has_tag_name("bytecodeTargetLevel")
            && n.parent().and_then(|p| p.attribute("name")) == Some("CompilerConfiguration")
    }) else {
        return Ok(());
    };
    let project_target = config.attribute("target").and_then(target);
    let mut by_module = BTreeMap::new();
    for child in config.children().filter(|n| n.has_tag_name("module")) {
        budget.check()?;
        if let Some(name) = child.attribute("name")
            && let Some(value) = child.attribute("target").and_then(target)
        {
            by_module.insert(name, value);
        }
    }
    for m in &mut model.modules {
        if m.java_version.is_none() {
            m.java_version = by_module
                .get(m.name.as_str())
                .or(project_target.as_ref())
                .cloned();
        }
    }
    Ok(())
}

pub(crate) fn discover(
    p: &Project,
    text: &str,
    model: &mut ProjectModel,
    budget: &Budget,
) -> Result<()> {
    let doc = xml(text)?;
    let mut libraries = libraries::Table::default();
    for entry in doc.descendants().filter(|n| n.has_tag_name("module")) {
        budget.check()?;
        ensure!(model.modules.len() < 4096, "Too many modules");
        let Some(raw) = entry
            .attribute("filepath")
            .or_else(|| entry.attribute("fileurl"))
        else {
            continue;
        };
        let rel = raw
            .trim_start_matches("file://")
            .trim_start_matches("$PROJECT_DIR$/");
        let path = p.relative(rel)?;
        let Some(src) = p.snapshot(&path)? else {
            model
                .warnings
                .push(format!("Missing module file {}", slash(&path)));
            continue;
        };
        let data = xml(&src)?;
        let file = path
            .file_stem()
            .and_then(|s| s.to_str())
            .context("Missing module name")?;
        let dir = path
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut m = Module::new(file, &slash(dir), &slash(&path));
        m.java_version = data
            .descendants()
            .find_map(|n| n.attribute("LANGUAGE_LEVEL").and_then(language_level));
        m.idea.external = data
            .root_element()
            .attribute("external.system.id")
            .is_some()
            || data.descendants().any(|n| {
                n.attribute("name") == Some("ExternalSystem")
                    && n.attribute("externalSystemId").is_some()
            });
        m.module_type = data
            .root_element()
            .attribute("type")
            .unwrap_or("JAVA_MODULE")
            .into();
        for node in data.descendants().filter(|n| n.is_element()) {
            budget.check()?;
            match node.tag_name().name() {
                "facet" if node.attribute("type") == Some("kotlin-language") => {
                    m.kotlin_configured = true
                }
                "orderEntry" => match node.attribute("type") {
                    Some("library" | "module-library") => {
                        libraries.attach(p, &mut m, dir, node, budget)?;
                    }
                    Some("module") => {
                        if let Some(name) = node.attribute("module-name") {
                            m.requires.push(name.into());
                            m.idea
                                .order
                                .push(OrderEntry::Module(m.idea.dependencies.len()));
                            m.idea.dependencies.push(ModuleEdge {
                                name: name.to_owned(),
                                scope: Scope::parse(node.attribute("scope"))?,
                                exported: node.attribute("exported").is_some_and(|s| s != "false"),
                            });
                        }
                    }
                    _ => {}
                },
                kind @ ("content" | "excludeFolder" | "sourceFolder") => {
                    if let Some(url) = node.attribute("url") {
                        let raw = url
                            .trim_start_matches("file://")
                            .replace("$MODULE_DIR$", &slash(dir))
                            .replace("$PROJECT_DIR$", ".");
                        if let Ok(source) = p.relative(raw) {
                            let ty = node.attribute("type");
                            if kind == "sourceFolder"
                                && !matches!(ty, Some("java-resource" | "java-test-resource"))
                                && !m.idea.explicit_sources
                            {
                                m.idea.explicit_sources = true;
                                m.sources.clear();
                                m.tests.clear();
                            }
                            if kind == "sourceFolder"
                                && let Some(prefix) =
                                    node.attribute("packagePrefix").filter(|p| !p.is_empty())
                            {
                                m.idea
                                    .package_prefixes
                                    .insert(slash(&source), prefix.to_owned());
                            }
                            let roots = match ty {
                                _ if kind == "content" => &mut m.idea.content,
                                _ if kind == "excludeFolder" => &mut m.idea.excluded,
                                Some("java-resource") => &mut m.resources,
                                Some("java-test-resource") => &mut m.test_resources,
                                _ if node.attribute("isTestSource") == Some("true") => &mut m.tests,
                                _ => &mut m.sources,
                            };
                            if !roots.contains(&slash(&source)) {
                                roots.push(slash(&source));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if let [root] = m.idea.content.as_slice() {
            m.dir.clone_from(root);
        }
        model.modules.push(m);
    }
    Ok(())
}
