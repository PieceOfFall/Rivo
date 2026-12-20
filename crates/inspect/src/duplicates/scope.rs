use rivo_classpath::CheckClasspath;
use rivo_java::Snapshot;
use roxmltree::Node;
use std::{collections::HashMap, path::Path};

#[derive(Clone, Copy)]
enum Scope {
    File,
    Module,
    Dependencies,
    Everywhere,
}

pub(crate) struct Settings {
    scope: Scope,
    pub(super) enabled: bool,
    pub(super) min_weight: u32,
    pub(super) min_occurrences: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            scope: Scope::Dependencies,
            enabled: true,
            min_weight: 45,
            min_occurrences: 2,
        }
    }
}
impl Settings {
    pub(crate) fn read(&mut self, tool: Node<'_, '_>) {
        for config in tool.children() {
            if config.has_tag_name("GlobalSettings") {
                self.scope = match config.attribute("restrictedDuplicateScope") {
                    Some("SAME_FILE") => Scope::File,
                    Some("SAME_MODULE") => Scope::Module,
                    Some("EVERYWHERE") => Scope::Everywhere,
                    _ => Scope::Dependencies,
                };
            } else if config.has_tag_name("Languages") {
                for lang in config
                    .children()
                    .filter(|n| n.has_tag_name("language") && n.attribute("name") == Some("Java"))
                {
                    if let Some(enabled) = lang.attribute("isEnabled") {
                        self.enabled = enabled.eq_ignore_ascii_case("true");
                    }
                    if let Some(value) = lang.attribute("minSize").and_then(|v| v.parse().ok()) {
                        self.min_weight = value;
                    }
                    if let Some(value) = lang
                        .attribute("minimumOccurrences")
                        .and_then(|v| v.parse().ok())
                    {
                        self.min_occurrences = value;
                    }
                }
            }
        }
    }
}

pub(super) struct ScopeFilter<'a> {
    db: &'a Snapshot,
    classpath: &'a CheckClasspath,
    current: u32,
    scope: Scope,
    accepted: HashMap<u32, Option<bool>>,
}

impl<'a> ScopeFilter<'a> {
    pub(super) fn new(
        db: &'a Snapshot,
        current: u32,
        classpath: &'a CheckClasspath,
        settings: &Settings,
    ) -> Self {
        Self {
            db,
            classpath,
            current,
            scope: settings.scope,
            accepted: HashMap::new(),
        }
    }

    // Ineligible files never enter the IDE index. The module restriction is
    // applied later, to the joined and de-nested candidates.
    pub(super) fn accepts(&mut self, file: u32) -> Option<bool> {
        *self.accepted.entry(file).or_insert_with(|| {
            let path = Path::new(self.db.path(file));
            if path.components().any(|c| c.as_os_str() == "generated") {
                return None;
            }
            let model = self.classpath.model();
            let other = model.module_for(path)?;
            if other.is_test_path(path) {
                return None;
            }
            if file == self.current {
                return Some(true);
            }
            let current = model.module_for(Path::new(self.db.path(self.current)))?;
            Some(match self.scope {
                Scope::Everywhere => true,
                Scope::File => false,
                Scope::Module => current.name == other.name,
                Scope::Dependencies => {
                    current.name == other.name
                        || current.requires.contains(&other.name)
                        || other.requires.contains(&current.name)
                }
            })
        })
    }
}
