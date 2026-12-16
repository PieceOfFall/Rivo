use super::{Origin, Registry, type_id, valid};
use crate::spring::config::properties;
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project, slash};
use std::borrow::Cow;

const FACTORIES: &str = "META-INF/spring.factories";
const IMPORTS: &str =
    "META-INF/spring/org.springframework.boot.autoconfigure.AutoConfiguration.imports";
const REPLACEMENTS: &str =
    "META-INF/spring/org.springframework.boot.autoconfigure.AutoConfiguration.replacements";
const METADATA: &str = "META-INF/spring-autoconfigure-metadata.properties";
const ENABLE: &str = "org.springframework.boot.autoconfigure.EnableAutoConfiguration";
pub const NAMES: &[&str] = &[FACTORIES, IMPORTS, REPLACEMENTS, METADATA];

impl Registry {
    pub(super) fn project(&mut self, p: &Project, budget: &Budget) -> Result<()> {
        let mut files = Vec::new();
        for entry in p.walk(false) {
            budget.check()?;
            let entry = entry?;
            if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                continue;
            }
            if let Some(name) = NAMES.iter().find(|n| entry.path().ends_with(n)) {
                let relative = slash(entry.path().strip_prefix(p.root())?);
                files.push((relative, *name));
                ensure!(files.len() <= 1024, "Too many project Boot resources");
            }
        }
        files.sort_unstable();
        let mut size = 0;
        for (path, name) in files {
            budget.check()?;
            let Ok(data) = p.bytes(&path, 2 << 20) else {
                self.warn(&format!("Unable to read {path}"));
                continue;
            };
            size += data.len();
            ensure!(size <= 16 << 20, "Project Boot metadata exceeds 16 MiB");
            self.add_resource(name, &path, &data, budget)?;
        }
        Ok(())
    }

    pub fn add_resource(
        &mut self,
        name: &str,
        path: &str,
        data: &[u8],
        budget: &Budget,
    ) -> Result<()> {
        budget.check()?;
        let text = match std::str::from_utf8(data) {
            Ok(s) => Cow::Borrowed(s.trim_start_matches('\u{feff}')),
            Err(_) if name != IMPORTS => Cow::Owned(data.iter().copied().map(char::from).collect()),
            Err(_) => {
                self.warn(&format!("Invalid imports resource in {path}"));
                return Ok(());
            }
        };
        if name == IMPORTS {
            for (n, line) in text.lines().enumerate() {
                budget.check()?;
                let value = line.split('#').next().unwrap_or_default().trim();
                if !value.is_empty() {
                    self.register(
                        value,
                        Origin::new("AutoConfiguration.imports", path, n + 1),
                        false,
                    )?;
                }
            }
            return Ok(());
        }
        let Ok(settings) = properties::parse(&text, budget) else {
            budget.check()?;
            self.warn(&format!("Invalid properties in {path}"));
            return Ok(());
        };
        for s in settings {
            budget.check()?;
            match name {
                FACTORIES if s.key == ENABLE => {
                    for class in s.value.split(',').map(str::trim).filter(|v| !v.is_empty()) {
                        self.register(class, Origin::new("spring.factories", path, s.line), false)?;
                    }
                }
                REPLACEMENTS if valid(&s.key) && valid(s.value.trim()) => {
                    self.allocate(path)?;
                    self.replacements
                        .insert(type_id(&s.key), type_id(s.value.trim()));
                }
                METADATA => {
                    if let Some((class, kind)) = s.key.rsplit_once('.')
                        && valid(class)
                    {
                        self.metadata(class, kind, &s.value, path, s.line, budget)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn metadata(
        &mut self,
        class: &str,
        kind: &str,
        value: &str,
        path: &str,
        line: usize,
        budget: &Budget,
    ) -> Result<()> {
        let class = type_id(class);
        for name in value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            budget.check()?;
            self.allocate(path)?;
            if kind == "AutoConfigureOrder" {
                if let Ok(order) = name.parse() {
                    self.entries.entry(class.clone()).or_default().order = Some(order);
                }
                continue;
            }
            if !valid(name) {
                continue;
            }
            let ty = type_id(name);
            let row = self.entries.entry(class.clone()).or_default();
            let flag = match kind {
                "AutoConfigureBefore" => {
                    row.before.insert(ty);
                    continue;
                }
                "AutoConfigureAfter" => {
                    row.after.insert(ty);
                    continue;
                }
                "ConditionalOnClass" => "ConditionalOnClass",
                "ConditionalOnMissingClass" => "ConditionalOnMissingClass",
                "ConditionalOnBean" => "ConditionalOnBean",
                "ConditionalOnMissingBean" => "ConditionalOnMissingBean",
                "ConditionalOnSingleCandidate" => "ConditionalOnSingleCandidate",
                _ => continue,
            };
            row.conditions.insert(
                (flag, ty),
                Origin::new("spring-autoconfigure-metadata.properties", path, line),
            );
        }
        Ok(())
    }
}
