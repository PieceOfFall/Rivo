use crate::{Collector, Severity};
use anyhow::Result;
use rivo_classpath::Platform;
use rivo_java::{RefId, Resolver, Snapshot};
use rivo_syntax::{Expr, Lang, Span, Unit, UseKind};

fn qualified_receiver(unit: &Unit, expr: &Expr) -> Option<String> {
    let mut parts = Vec::new();
    let mut current = expr;
    for _ in 0..24 {
        let Expr::Ref(offset) = current else {
            return None;
        };
        let id = unit
            .refs
            .binary_search_by_key(offset, |r| r.at.start)
            .ok()?;
        let item = &unit.refs[id];
        if item.kind != UseKind::Value {
            return None;
        }
        parts.push(item.name.as_str());
        if item.receiver == Expr::Unqualified {
            if !matches!(item.name.as_str(), "java" | "javax") {
                return None;
            }
            parts.reverse();
            return Some(parts.join("."));
        }
        current = &item.receiver;
    }
    None
}

// Kotlin extensions can supply methods added later to java.lang.String or
// JDK collections. Check explicit Java class receivers, not Kotlin instances.
fn kotlin_qualifier(unit: &Unit, expr: &Expr) -> Option<String> {
    if let Some(raw) = qualified_receiver(unit, expr) {
        return Some(raw);
    }
    let Expr::Ref(start) = expr else {
        return None;
    };
    let id = unit.refs.binary_search_by_key(start, |r| r.at.start).ok()?;
    let receiver = &unit.refs[id];
    if receiver.kind != UseKind::Value || receiver.receiver != Expr::Unqualified {
        return None;
    }
    unit.imports
        .iter()
        .find(|i| {
            (i.path.starts_with("java.") || i.path.starts_with("javax."))
                && i.alias.as_deref().or_else(|| i.path.rsplit('.').next())
                    == Some(receiver.name.as_str())
        })
        .map(|i| i.path.clone())
}

impl Collector<'_> {
    pub(super) fn platform(
        &mut self,
        db: &Snapshot,
        file: u32,
        level: u16,
        api: &Platform,
    ) -> Result<()> {
        let unit = db.unit(file);
        let mut resolver = Resolver::new(db);
        let mut returns = std::collections::HashMap::<u32, String>::new();
        for import in &unit.imports {
            let since = if import.is_static
                && let Some((class, name)) = import.path.rsplit_once('.')
            {
                api.since(class, Some(name), self.budget)?
            } else {
                api.since(&import.path, None, self.budget)?
            };
            if let Some(v) = since
                && v > level
            {
                self.require(import.at, &import.path, v, level)?;
            }
        }
        for (local, reference) in unit.refs.iter().enumerate() {
            if local % 256 == 0 {
                self.budget.check()?;
            }
            if !matches!(
                reference.kind,
                UseKind::Call | UseKind::MethodRef | UseKind::New
            ) {
                continue;
            }
            let id = RefId {
                file,
                local: local as u32,
            };
            let constructor = reference.kind == UseKind::New;
            let receiver = if constructor {
                reference.owner().map(|local| {
                    resolver.type_name(rivo_java::SymbolId { file, local }, &reference.name)
                })
            } else if unit.lang == Lang::Kotlin {
                kotlin_qualifier(unit, &reference.receiver)
            } else {
                resolver
                    .receiver_type(id)
                    .or_else(|| match reference.receiver {
                        Expr::Ref(start) => returns.get(&start).cloned(),
                        _ => None,
                    })
                    .or_else(|| qualified_receiver(unit, &reference.receiver))
            };
            let Some(receiver) = receiver else {
                continue;
            };
            let raw = receiver.split('<').next().unwrap_or_default();
            if !db.types_named(raw).is_empty() {
                continue;
            }
            let class = if !raw.contains('.') && raw.starts_with(char::is_uppercase) {
                let mut matched = None;
                for package in std::iter::once("java.lang").chain(
                    unit.imports
                        .iter()
                        .filter(|i| !i.is_static)
                        .filter_map(|i| i.path.strip_suffix(".*")),
                ) {
                    let candidate = format!("{package}.{raw}");
                    if api.since(&candidate, None, self.budget)?.is_some() {
                        if matched.is_some() {
                            matched = None;
                            break;
                        }
                        matched = Some(candidate)
                    }
                }
                let Some(class) = matched else { continue };
                class
            } else {
                raw.to_owned()
            };
            let minimum = if reference.kind == UseKind::Call || constructor {
                let name = if constructor {
                    "<init>"
                } else {
                    &reference.name
                };
                let Some(found) = api.method(&class, name, reference.args.len(), self.budget)?
                else {
                    continue;
                };
                let required = found.required_release(|| resolver.call_types(id).1);
                if let Some(ty) = found.result
                    && returns.len() < 64_000
                {
                    returns.insert(reference.at.start, ty);
                }
                Some(required)
            } else {
                api.since(&class, Some(&reference.name), self.budget)?
            };
            if let Some(v) = minimum
                && v > level
                && resolver.definition(id).is_none()
            {
                let member = if constructor {
                    format!("new {class}")
                } else {
                    format!("{class}.{}", reference.name)
                };
                self.require(reference.at, &member, v, level)?;
            }
        }
        Ok(())
    }
    fn require(&mut self, at: Span, symbol: &str, minimum: u16, level: u16) -> Result<()> {
        self.add(
            self.lines.position(at.start as usize)?,
            Severity::Error,
            Some("Since15"),
            format!("{symbol} requires Java {minimum} or later (project target {level})"),
        );
        Ok(())
    }
}
