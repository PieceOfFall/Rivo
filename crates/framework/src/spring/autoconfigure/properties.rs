//! Compare only the keys named by conditions. Configuration values and
//! havingValue literals never form part of a serializable report.
use super::{Origin, Registry};
use crate::{
    annotations::{arguments, entries, literal},
    spring::config::{
        canonical,
        resources::{self, Declaration, Sink},
        valid,
    },
};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::Snapshot;
use rivo_syntax::Annotation;
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

pub(super) struct Property {
    pub key: String,
    pub origin: Origin,
    expected: Arc<str>,
    missing: bool,
}

impl Property {
    fn matches(&self, value: &str) -> bool {
        if self.expected.is_empty() {
            !value.eq_ignore_ascii_case("false")
        } else {
            value.eq_ignore_ascii_case(&self.expected)
        }
    }
    pub fn parse(a: &Annotation, origin: &Origin) -> Option<Vec<Self>> {
        let (mut prefix, mut expected, mut missing) = (String::new(), Arc::<str>::from(""), false);
        for (name, raw) in arguments(a) {
            match name {
                "prefix" => prefix = literal(raw)?.into_owned(),
                "havingValue" => expected = Arc::from(literal(raw)?.as_ref()),
                "matchIfMissing" => missing = raw.parse().ok()?,
                _ => {}
            }
        }
        if !prefix.is_empty() && !prefix.ends_with('.') {
            prefix.push('.');
        }
        let mut props = Vec::new();
        for raw in entries(a, &["value", "name"]) {
            let local = literal(raw)?;
            if prefix.len() + local.len() > 512 || props.len() >= 128 {
                return None;
            }
            let key = format!("{prefix}{local}");
            if !valid(&key) {
                return None;
            }
            props.push(Self {
                key,
                origin: origin.clone(),
                expected: expected.clone(),
                missing,
            });
        }
        (!props.is_empty()).then_some(props)
    }
}

#[derive(Default)]
struct Slot {
    definitions: Vec<(String, Origin)>,
    uncertain: bool,
    specific: bool,
}

#[derive(Default)]
pub(super) struct Settings {
    properties: BTreeMap<String, Slot>,
    exclusions: Vec<(String, Origin)>,
    incomplete: bool,
    unscoped: bool,
    count: usize,
}

impl Sink for Settings {
    fn unreadable(&mut self, _: &str) {
        self.incomplete = true;
    }
    fn setting(&mut self, d: Declaration<'_>) -> Result<()> {
        if d.active == Some(false) {
            return Ok(());
        }
        let s = d.setting;
        let key = canonical(&s.key);
        if key == "spring.autoconfigure.exclude" || key.starts_with("spring.autoconfigure.exclude[")
        {
            if d.active != Some(true) || s.value.contains("${") {
                self.unscoped = true;
                return Ok(());
            }
            for name in s.value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                ensure!(self.exclusions.len() < 4096, "Too many Boot exclusions");
                if super::valid(name) {
                    self.exclusions.push((
                        name.into(),
                        Origin::new("spring.autoconfigure.exclude", d.path, s.line),
                    ));
                } else {
                    self.unscoped = true;
                }
            }
        }
        let Some(slot) = self.properties.get_mut(&key) else {
            return Ok(());
        };
        self.count += 1;
        ensure!(self.count <= 16384, "Too many condition definitions");
        if d.active.is_none() {
            slot.uncertain = true;
            return Ok(());
        }
        let specific = !d.profile.is_empty();
        if !specific && slot.specific {
            return Ok(());
        }
        if specific && !slot.specific {
            slot.specific = true;
            slot.definitions.clear();
        }
        if slot.definitions.len() >= 16 || s.value.len() > 4096 {
            slot.uncertain = true;
        } else {
            slot.definitions
                .push((s.value.clone(), Origin::new(d.source, d.path, s.line)));
        }
        Ok(())
    }
}

impl Settings {
    pub fn read(
        registry: &mut Registry,
        p: &Project,
        db: &Snapshot,
        profile: Option<&str>,
        budget: &Budget,
    ) -> Result<Self> {
        let mut out = Self::default();
        for entry in registry.entries.values() {
            for rule in &entry.properties {
                out.properties.entry(canonical(&rule.key)).or_default();
            }
        }
        resources::collect(p, db, &mut out, profile, budget)?;
        if out.incomplete {
            registry.warn("Some configuration files could not be inspected");
        }
        if out.unscoped {
            registry.warn(
                "Some spring.autoconfigure.exclude declarations need a profile or runtime values",
            );
        }
        for (name, origin) in out.exclusions.drain(..) {
            registry.register(&name, origin, true)?;
        }
        Ok(out)
    }

    pub fn evidence(&self, rule: Property) -> Value {
        let slot = &self.properties[&canonical(&rule.key)];
        let status = if self.incomplete || slot.uncertain || slot.definitions.len() > 1 {
            "unknown"
        } else if let Some((value, _)) = slot.definitions.first() {
            if value.contains("${") || value.contains("#{") {
                "unknown"
            } else if rule.matches(value) {
                "matched"
            } else {
                "notMatched"
            }
        } else if rule.missing {
            "matchedByDefault"
        } else {
            "unknown"
        };
        let definitions = slot
            .definitions
            .iter()
            .map(|(_, loc)| loc)
            .collect::<Vec<_>>();
        json!({"kind":"ConditionalOnProperty","key":rule.key,"matchIfMissing":rule.missing,
             "status":status,"origin":rule.origin,"definitions":definitions})
    }
}
