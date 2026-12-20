//! Parse IDE library declarations without loading archives or executing
//! repository resolvers. Only project and configured Maven roots are admitted.
use super::Scope;
use crate::{Dependency, Module, xml};
use anyhow::{Result, ensure};
use percent_encoding::percent_decode_str;
use rivo_core::{Budget, Project, slash};
use roxmltree::Node;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Debug, Clone)]
pub struct LibraryEntry {
    pub definition: Arc<Library>,
    pub scope: Scope,
    pub exported: bool,
}

#[derive(Debug, Default)]
pub struct Library {
    pub name: String,
    pub classes: Vec<LibraryRoot>,
    pub sources: Vec<LibraryRoot>,
    pub incomplete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRoot {
    pub maven: bool,
    pub relative: PathBuf,
    /// A jarDirectory is a directory of archives, not a Java package root.
    pub archives: Option<bool>,
}

fn location(p: &Project, dir: &Path, url: &str) -> Option<LibraryRoot> {
    let raw = if let Some(jar) = url.strip_prefix("jar://") {
        jar.strip_suffix("!/").or_else(|| jar.strip_suffix('!'))?
    } else {
        url.strip_prefix("file://")?
    };
    let path = percent_decode_str(raw)
        .decode_utf8()
        .ok()?
        .replace('\\', "/");
    let maven = path.starts_with("$MAVEN_REPOSITORY$/");
    let relative = if let Some(rel) = path.strip_prefix("$MAVEN_REPOSITORY$/") {
        if Path::new(rel).is_absolute() {
            return None;
        }
        p.relative(rel).ok()?
    } else {
        let resolved = path
            .replace("$PROJECT_DIR$", ".")
            .replace("$MODULE_DIR$", &slash(dir));
        if resolved.contains('$') {
            return None;
        }
        p.relative(resolved).ok()?
    };
    if relative == Path::new(".") || relative.to_str()?.contains(['\n', '\r']) {
        return None;
    }
    Some(LibraryRoot {
        maven,
        relative,
        archives: None,
    })
}

fn parse(
    p: &Project,
    node: Node<'_, '_>,
    dir: &Path,
    name: &str,
    budget: &Budget,
) -> Result<Library> {
    let mut def = Library {
        name: name.into(),
        ..Default::default()
    };
    for group in node.children().filter(|n| n.is_element()) {
        let dest = match group.tag_name().name() {
            "CLASSES" => &mut def.classes,
            "SOURCES" => &mut def.sources,
            _ => continue,
        };
        for item in group.children().filter(|n| n.has_tag_name("root")) {
            budget.check()?;
            let Some(root) = item.attribute("url").and_then(|s| location(p, dir, s)) else {
                def.incomplete |= group.has_tag_name("CLASSES");
                continue;
            };
            ensure!(dest.len() < 4096, "Too many IDEA library roots");
            dest.push(root);
        }
    }
    for folder in node.children().filter(|n| n.has_tag_name("jarDirectory")) {
        budget.check()?;
        if let Some(root) = folder.attribute("url").and_then(|s| location(p, dir, s)) {
            let entries = if folder.attribute("type") == Some("SOURCES") {
                &mut def.sources
            } else {
                &mut def.classes
            };
            for item in entries
                .iter_mut()
                .filter(|v| v.relative == root.relative && v.maven == root.maven)
            {
                item.archives = Some(folder.attribute("recursive") == Some("true"));
            }
        }
    }
    def.incomplete |= def.classes.is_empty();
    Ok(def)
}

#[derive(Default)]
pub(super) struct Table(Option<BTreeMap<String, Arc<Library>>>);

impl Table {
    fn load(&mut self, p: &Project, budget: &Budget) -> Result<()> {
        if self.0.is_some() {
            return Ok(());
        }
        let mut all = BTreeMap::new();
        let mut total = 0;
        let mut files = p.direct_files(".idea/libraries", budget)?;
        files.retain(|p| p.extension().is_some_and(|x| x == "xml"));
        ensure!(files.len() <= 4096, "Too many IDEA library descriptors");
        for file in files {
            budget.check()?;
            let text = p.text(&file)?;
            total += text.len();
            ensure!(total <= 32 << 20, "IDEA library descriptors exceed 32 MiB");
            let doc = xml(&text)?;
            for lib in doc.descendants().filter(|n| n.has_tag_name("library")) {
                let Some(name) = lib.attribute("name") else {
                    continue;
                };
                let entry = Arc::new(parse(p, lib, Path::new("."), name, budget)?);
                ensure!(all.len() < 8192, "Too many IDEA libraries");
                ensure!(
                    all.insert(name.to_owned(), entry).is_none(),
                    "Duplicate IDEA library name"
                );
            }
        }
        self.0 = Some(all);
        Ok(())
    }

    pub fn attach(
        &mut self,
        p: &Project,
        m: &mut Module,
        dir: &Path,
        node: Node<'_, '_>,
        budget: &Budget,
    ) -> Result<()> {
        let definition = if node.attribute("type") == Some("module-library") {
            let Some(lib) = node.children().find(|n| n.has_tag_name("library")) else {
                return Ok(());
            };
            let name = lib
                .attribute("name")
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{}#{}", m.name, m.idea.libraries.len() + 1));
            Arc::new(parse(p, lib, dir, &name, budget)?)
        } else {
            let Some(name) = node.attribute("name") else {
                return Ok(());
            };
            let found = if node
                .attribute("level")
                .is_none_or(|level| level == "project")
            {
                self.load(p, budget)?;
                self.0.as_ref().and_then(|t| t.get(name)).cloned()
            } else {
                None
            };
            found.unwrap_or_else(|| {
                Arc::new(Library {
                    name: name.into(),
                    incomplete: true,
                    ..Default::default()
                })
            })
        };
        ensure!(
            m.idea.libraries.len() < 4096,
            "Too many IDEA library references"
        );
        m.dependencies.push(Dependency::new(
            &definition.name,
            None,
            node.attribute("scope").unwrap_or("COMPILE"),
            "jps-library",
        ));
        m.idea
            .order
            .push(super::OrderEntry::Library(m.idea.libraries.len()));
        m.idea.libraries.push(LibraryEntry {
            definition,
            scope: Scope::parse(node.attribute("scope"))?,
            exported: node.attribute("exported").is_some_and(|s| s != "false"),
        });
        Ok(())
    }
}
