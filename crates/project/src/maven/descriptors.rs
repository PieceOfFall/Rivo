//! Effective library declarations for one POM. Maven imports supply
//! defaults only. They never add a JAR on their own.
use super::{
    ContextData, child, context,
    coordinates::{Edge, Key},
    resolver::Resolver,
    value,
};
use anyhow::{Result, ensure};
use roxmltree::Node;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[derive(Clone)]
pub(super) struct Managed {
    pub edge: Edge,
    pub source: String,
    version_expression: Option<String>,
}

#[derive(Default)]
pub(super) struct Descriptor {
    pub gav: String,
    pub relocation: Option<(String, String)>,
    context: ContextData,
    pub managed: BTreeMap<Key, Arc<Managed>>,
    pub dependencies: Vec<Arc<Edge>>,
    pub unresolved: Vec<(String, bool)>,
}

impl Descriptor {
    pub fn parse(r: &mut Resolver<'_>, root: Node<'_, '_>, label: &str) -> Result<Self> {
        let mut current = Self::default();
        let raw = context(root, &ContextData::default(), ".");
        let mut parent = None;
        if let Some(node) = child(root, "parent") {
            if let Some(edge) = Edge::read(node, &raw)
                && let Some(version) = &edge.version
            {
                parent = r.lookup(&edge.key.name, version)?;
            } else {
                r.warn(format!("Missing parent coordinate for {label}"));
            }
        }
        if let Some(p) = &parent {
            current.context = context(root, &p.context, ".");
            r.records += p.managed.len() + p.dependencies.len() + p.context.properties.len();
            ensure!(
                r.records <= 500_000,
                "Too many inherited Maven declarations"
            );
            current.managed = p.managed.clone();
            current.dependencies = p.dependencies.clone();
            current.unresolved.clone_from(&p.unresolved);
            for value in current.managed.values_mut() {
                if let Some(expr) = &value.version_expression {
                    let version = current.context.expand(expr);
                    if Some(&version) != value.edge.version.as_ref() {
                        Arc::make_mut(value).edge.version = Some(version);
                    }
                }
            }
        } else {
            current.context = raw;
        }
        let prop = |key: &str| {
            current
                .context
                .properties
                .get(key)
                .map(String::as_str)
                .unwrap_or("")
        };
        current.gav = format!(
            "{}:{}:{}",
            prop("project.groupId"),
            current.context.artifact,
            prop("project.version")
        );
        if let Some(n) = child(root, "distributionManagement").and_then(|d| child(d, "relocation"))
        {
            let part = |name: &str, default: &str| {
                value(n, name)
                    .map(|s| current.context.expand(s))
                    .unwrap_or_else(|| default.into())
            };
            let g = part("groupId", prop("project.groupId"));
            let a = part("artifactId", &current.context.artifact);
            let v = part("version", prop("project.version"));
            if [&g, &a, &v]
                .into_iter()
                .all(|s| super::coordinates::segment(s))
            {
                current.relocation = Some((format!("{g}:{a}"), v));
            } else {
                r.warn(format!("Invalid relocation in {label}"));
            }
        }
        if let Some(managed) =
            child(root, "dependencyManagement").and_then(|m| child(m, "dependencies"))
        {
            current.management(r, managed)?;
        }
        if let Some(list) = child(root, "dependencies") {
            let mut direct = Vec::new();
            let mut keys = BTreeSet::new();
            for node in list.children().filter(|n| n.has_tag_name("dependency")) {
                r.budget.check()?;
                r.declarations += 1;
                ensure!(
                    r.declarations <= 100_000,
                    "Too many Maven dependency declarations"
                );
                if let Some(edge) = Edge::read(node, &current.context) {
                    if keys.insert(edge.key.clone()) {
                        direct.push(Arc::new(edge));
                    } else {
                        r.warn(format!(
                            "Duplicate dependency in {label}: {}",
                            edge.key.name
                        ));
                    }
                } else {
                    current.unresolved.push((
                        current
                            .context
                            .expand(value(node, "scope").unwrap_or("compile")),
                        value(node, "optional").is_some_and(|v| {
                            current.context.expand(v).eq_ignore_ascii_case("true")
                        }),
                    ));
                }
            }
            current.dependencies.retain(|e| !keys.contains(&e.key));
            current.dependencies.extend(direct);
        }
        Ok(current)
    }

    fn management(&mut self, r: &mut Resolver<'_>, list: Node<'_, '_>) -> Result<()> {
        let mut imports = vec![];
        for node in list.children().filter(|n| n.has_tag_name("dependency")) {
            r.budget.check()?;
            r.declarations += 1;
            ensure!(
                r.declarations <= 100_000,
                "Too many managed Maven dependencies"
            );
            let Some(edge) = Edge::read(node, &self.context) else {
                // An unused management entry is not itself on the classpath.
                // Report a referenced dependency at the point where it is used.
                if value(node, "scope") == Some("import") {
                    r.warn(format!("Unresolved BOM import in {}", self.gav));
                } else {
                    r.result.unresolved_management += 1;
                }
                continue;
            };
            if edge.key.kind == "pom" && edge.scope.as_deref() == Some("import") {
                imports.push(edge);
            } else {
                let expression = value(node, "version")
                    .filter(|s| s.contains('$'))
                    .map(str::to_owned);
                let key = edge.key.clone();
                self.managed.insert(
                    key,
                    Arc::new(Managed {
                        edge,
                        source: self.gav.clone(),
                        version_expression: expression,
                    }),
                );
            }
        }
        for dep in imports {
            let Some(version) = dep.version else {
                r.warn(format!("No BOM version for {}", dep.key.name));
                continue;
            };
            let Some(bom) = r.lookup(&dep.key.name, &version)? else {
                continue;
            };
            r.records += bom.managed.len();
            ensure!(r.records <= 500_000, "Too many imported Maven declarations");
            for (key, management) in &bom.managed {
                // Imported properties are interpolated in the BOM's own
                // context. Project properties cannot override them by name.
                self.managed.entry(key.clone()).or_insert_with(|| {
                    let mut imported = management.clone();
                    if imported.version_expression.is_some() {
                        Arc::make_mut(&mut imported).version_expression = None;
                    }
                    imported
                });
            }
        }
        Ok(())
    }
}
