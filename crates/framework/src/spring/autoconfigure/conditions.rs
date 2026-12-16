use super::{
    Origin, Registry,
    properties::Property,
    source::{Scope, boot_name},
    type_id, valid,
};
use crate::{
    annotations::{entries, short},
    spring::Spring,
};
use anyhow::Result;
use rivo_core::Budget;
use rivo_java::Snapshot;
use serde_json::{Value, json};

impl Registry {
    pub(super) fn declarations(
        &mut self,
        db: &Snapshot,
        scope: &Scope<'_>,
        budget: &Budget,
    ) -> Result<()> {
        let registered = self
            .entries
            .iter()
            .filter(|(_, e)| !e.origins.is_empty())
            .map(|(name, _)| name.clone())
            .collect::<Vec<_>>();
        for name in registered {
            budget.check()?;
            let [id] = db.types_named(&name) else {
                continue;
            };
            let path = db.path(id.file);
            for a in &db.symbol(*id).annotations {
                let Some(kind) = boot_name(db, *id, a) else {
                    continue;
                };
                let flag = match kind {
                    "AutoConfiguration" => "AutoConfiguration",
                    "AutoConfigureBefore" => "AutoConfigureBefore",
                    "AutoConfigureAfter" => "AutoConfigureAfter",
                    "AutoConfigureOrder" => "AutoConfigureOrder",
                    "ConditionalOnClass" => "ConditionalOnClass",
                    "ConditionalOnMissingClass" => "ConditionalOnMissingClass",
                    "ConditionalOnBean" => "ConditionalOnBean",
                    "ConditionalOnMissingBean" => "ConditionalOnMissingBean",
                    "ConditionalOnSingleCandidate" => "ConditionalOnSingleCandidate",
                    "ConditionalOnProperty" => "ConditionalOnProperty",
                    k if k.starts_with("Conditional") || k == "Profile" => "OtherCondition",
                    _ => continue,
                };
                self.allocate(path)?;
                let origin = Origin::new(flag, path, a.at.line as usize);
                let class = |s: &str| {
                    scope
                        .literal_class(*id, s)
                        .filter(|v| valid(v))
                        .map(|v| type_id(&v))
                };
                let row = self.entries.get_mut(&name).unwrap();
                match flag {
                    "AutoConfiguration" => {
                        row.before.extend(
                            entries(a, &["before", "beforeName"])
                                .filter_map(class)
                                .take(512),
                        );
                        row.after.extend(
                            entries(a, &["after", "afterName"])
                                .filter_map(class)
                                .take(512),
                        );
                    }
                    "AutoConfigureBefore" => row
                        .before
                        .extend(entries(a, &["value", "name"]).filter_map(class).take(512)),
                    "AutoConfigureAfter" => row
                        .after
                        .extend(entries(a, &["value", "name"]).filter_map(class).take(512)),
                    "AutoConfigureOrder" => {
                        row.order = entries(a, &["value"]).next().and_then(|s| s.parse().ok())
                    }
                    "ConditionalOnProperty" => {
                        if let Some(rules) = Property::parse(a, &origin) {
                            for rule in rules {
                                self.allocate(path)?;
                                self.entries.get_mut(&name).unwrap().properties.push(rule);
                            }
                        } else {
                            row.unknown.push(origin);
                        }
                    }
                    "OtherCondition" => row.unknown.push(origin),
                    _ => {
                        let mut count = 0;
                        let by_name = flag.ends_with("Bean");
                        let keys = if by_name {
                            ["value", "type"]
                        } else {
                            ["value", "name"]
                        };
                        let by_type = entries(a, &keys).map(class);
                        if by_name && entries(a, &["name"]).next().is_some() {
                            row.unknown.push(origin.clone());
                            count += 1;
                        }
                        for ty in by_type {
                            budget.check()?;
                            self.allocate(path)?;
                            let row = self.entries.get_mut(&name).unwrap();
                            if let Some(ty) = ty {
                                row.conditions.insert((flag, ty), origin.clone());
                            } else {
                                row.unknown.push(origin.clone());
                            }
                            count += 1;
                        }
                        if count == 0 {
                            self.entries.get_mut(&name).unwrap().unknown.push(origin);
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

pub(super) fn evidence(
    spring: &Spring,
    kind: &str,
    ty: &str,
    known: bool,
    origin: &Origin,
) -> Value {
    let status = match (kind, known) {
        ("ConditionalOnClass", true) => "matched",
        ("ConditionalOnMissingClass", true) => "notMatched",
        _ => "unknown",
    };
    let mut value = json!({"kind":kind,"className":ty,"status":status,"origin":origin});
    if matches!(
        kind,
        "ConditionalOnBean" | "ConditionalOnMissingBean" | "ConditionalOnSingleCandidate"
    ) {
        let mut beans = spring
            .candidates(ty)
            .filter(|b| b.has_type(ty))
            .take(33)
            .map(|b| json!({"name":b.name,"symbol":b.symbol,"filePath":b.file_path,"line":b.line}))
            .collect::<Vec<_>>();
        value["moreBeanCandidates"] = json!(beans.len() > 32);
        beans.truncate(32);
        value["beanCandidates"] = json!(beans);
        value["simpleName"] = json!(short(ty));
    }
    value
}
