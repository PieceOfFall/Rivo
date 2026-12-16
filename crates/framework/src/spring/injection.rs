use super::{Bean, Spring, beans::spring};
use crate::annotations::{first, named, short, split};
use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_java::{Resolver, SymbolId};
use rivo_syntax::{Annotation, Kind, Lang, Span, Unit};
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dependency {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
    pub qualifier: Option<String>,
    pub kind: &'static str,
    pub line: u32,
    pub column: u32,
    pub status: &'static str,
    pub reason: Option<&'static str>,
    pub candidates: Vec<String>,
    pub selected: Option<String>,
    #[serde(skip)]
    pub selected_id: Option<SymbolId>,
}

struct Site<'a> {
    kind: &'static str,
    context: SymbolId,
    name: &'a str,
    ty: &'a str,
    annotations: &'a [Annotation],
    at: Span,
}

fn auto(u: &Unit, attrs: &[Annotation]) -> bool {
    attrs
        .iter()
        .any(|a| matches!(short(&a.name), "Autowired" | "Inject" | "Resource") && spring(u, a))
}

fn qualifier(attrs: &[Annotation]) -> Option<String> {
    attrs.iter().find_map(|a| match short(&a.name) {
        "Qualifier" | "Named" => first(a, &["value"]),
        "Resource" => first(a, &["name"]),
        _ => None,
    })
}

fn choose<'a>(sites: &[&'a Bean], name: &str, by_name: bool) -> Option<&'a Bean> {
    if let [one] = sites {
        return Some(*one);
    }
    let matching = || {
        let mut matches = sites.iter().filter(|b| b.named(name));
        let first = matches.next()?;
        matches.next().is_none().then_some(*first)
    };
    if by_name && let Some(item) = matching() {
        return Some(item);
    }
    let mut primary = sites.iter().filter(|b| b.primary);
    if let Some(item) = primary.next() {
        return primary.next().is_none().then_some(*item);
    }
    matching()
}

impl Spring {
    fn dependency(&self, r: &Resolver<'_>, site: Site<'_>) -> Result<Dependency> {
        let qualifier = qualifier(site.annotations);
        let raw = site.ty.trim_end_matches('?');
        let mut ty = r.type_name(site.context, raw);
        let mut multiple = false;
        if let Some((_, generics)) = raw.split_once('<')
            && let Some(inner) = generics.strip_suffix('>')
        {
            match short(&ty) {
                "List" | "Collection" | "Set" | "Map" => {
                    multiple = true;
                    let t = split(inner, ',').last().unwrap_or(inner);
                    ty = r.type_name(site.context, t);
                }
                "ObjectProvider" | "Provider" | "ObjectFactory" | "Optional" => {
                    ty = r.type_name(site.context, inner);
                }
                _ => {}
            }
        }
        let choices = self
            .candidates(&ty)
            .filter(|b| {
                qualifier
                    .as_ref()
                    .is_none_or(|q| b.named(q) || b.qualifiers.contains(q))
            })
            .take(513)
            .collect::<Vec<_>>();
        ensure!(choices.len() <= 512, "Too many injection candidates");
        let selected = if multiple {
            None
        } else {
            choose(
                &choices,
                site.name,
                named(site.annotations, "Resource").is_some(),
            )
        };
        let status = if choices.is_empty() {
            "unresolved"
        } else if multiple {
            "collection"
        } else if selected.is_none() {
            "ambiguous"
        } else {
            "resolved"
        };
        let reason = selected.map(|bean| {
            if choices.len() == 1 {
                if qualifier.is_some() {
                    "qualifier"
                } else {
                    "uniqueType"
                }
            } else if named(site.annotations, "Resource").is_some() && bean.named(site.name) {
                "resourceName"
            } else if bean.primary {
                "primary"
            } else {
                "parameterName"
            }
        });
        Ok(Dependency {
            name: site.name.into(),
            reason,
            ty,
            qualifier,
            kind: site.kind,
            line: site.at.line,
            column: site.at.column,
            status,
            candidates: choices.iter().map(|b| b.name.clone()).collect(),
            selected: selected.map(|b| b.name.clone()),
            selected_id: selected.map(|b| b.id),
        })
    }

    fn sites<'a>(r: &Resolver<'a>, id: SymbolId) -> Vec<Site<'a>> {
        let db = r.db;
        let s = db.symbol(id);
        let unit = db.unit(id.file);
        let members = || {
            unit.symbols
                .iter()
                .enumerate()
                .filter(|(_, s)| s.owner == Some(id.local))
        };
        let mut sites = Vec::new();
        let mut params = |context: SymbolId, kind| {
            let m = db.symbol(context);
            for p in &m.params {
                let attrs = unit.parameter_annotations(p);
                if named(attrs, "Value").is_some() {
                    continue;
                }
                sites.push(Site {
                    kind,
                    context,
                    name: &p.name,
                    ty: &p.ty,
                    annotations: attrs,
                    at: p.at,
                });
            }
        };
        if s.kind == Kind::Method {
            params(id, "factory");
            return sites;
        }
        if unit.lang == Lang::Kotlin || s.kind == Kind::Record {
            params(id, "constructor");
        }
        let ctors = members()
            .filter(|(_, m)| m.kind == Kind::Constructor)
            .count();
        for (index, member) in members() {
            let ctx = SymbolId {
                file: id.file,
                local: index as u32,
            };
            if member.kind == Kind::Constructor && (ctors == 1 || auto(unit, &member.annotations)) {
                params(ctx, "constructor");
            } else if member.kind == Kind::Method && auto(unit, &member.annotations) {
                params(ctx, "method");
            }
        }
        let required = ctors == 0 && s.annotated("RequiredArgsConstructor").is_some();
        let all = ctors == 0 && s.annotated("AllArgsConstructor").is_some();
        for (n, m) in members() {
            if m.kind != Kind::Field || m.has_flag("static") || m.annotated("Value").is_some() {
                continue;
            }
            let explicit = auto(unit, &m.annotations);
            if explicit
                || all
                || required && (m.has_flag("final") || m.annotated("NonNull").is_some())
            {
                if sites.iter().any(|p| p.at == m.at) {
                    continue;
                }
                sites.push(Site {
                    context: SymbolId {
                        file: id.file,
                        local: n as u32,
                    },
                    kind: if explicit { "field" } else { "constructor" },
                    name: &m.name,
                    ty: &m.ty,
                    annotations: &m.annotations,
                    at: m.at,
                });
            }
        }
        sites
    }

    pub(super) fn bind(&mut self, r: &Resolver<'_>, budget: &Budget) -> Result<()> {
        let mut count = 0usize;
        for i in 0..self.beans.len() {
            budget.check()?;
            let mut deps = Vec::new();
            for site in Self::sites(r, self.beans[i].id) {
                let dep = self.dependency(r, site)?;
                count += 1 + dep.candidates.len();
                ensure!(count <= 200_000, "Too many injection edges");
                deps.push(dep);
            }
            deps.sort_by_key(|d| (d.line, d.column));
            self.beans[i].dependencies = deps;
        }
        Ok(())
    }
}
