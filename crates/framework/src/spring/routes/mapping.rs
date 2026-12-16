use super::{Route, path};
use crate::annotations::{entries, first, imported, literal, short, strings};
use crate::spring::beans::spring;
use anyhow::{Result, ensure};
use rivo_java::{Resolver, SymbolId};
use rivo_syntax::{Annotation, Kind, Unit};

#[derive(Default)]
struct Mapping {
    methods: Vec<String>,
    paths: Vec<String>,
    produces: Vec<String>,
    consumes: Vec<String>,
}

fn mapping(u: &Unit, a: &Annotation) -> Option<Mapping> {
    if !spring(u, a) {
        return None;
    }
    let name = short(imported(u, &a.name));
    let method = name
        .strip_suffix("Mapping")
        .or_else(|| name.strip_suffix("Exchange"))?;
    let methods = match method {
        "Request" | "Http" => entries(a, &["method"])
            .map(|m| short(m.trim_matches('"')).to_ascii_uppercase())
            .collect(),
        "Get" | "Post" | "Put" | "Delete" | "Patch" => vec![method.to_ascii_uppercase()],
        _ => return None,
    };
    let paths = entries(a, &["value", "path", "url"])
        .map(|s| {
            literal(s)
                .map(|s| s.into_owned())
                .unwrap_or_else(|| format!("{{expr:{}}}", regex::escape(s)))
        })
        .collect();
    Some(Mapping {
        methods,
        paths,
        produces: strings(a, &["produces", "accept"]),
        consumes: strings(a, &["consumes", "contentType"]),
    })
}

fn mapping_of(r: &Resolver<'_>, id: SymbolId) -> Option<Mapping> {
    let db = r.db;
    let u = db.unit(id.file);
    let attrs = &db.symbol(id).annotations;
    for a in attrs {
        if let Some(m) = mapping(u, a) {
            return Some(m);
        }
        let ty = r.type_name(id, &a.name);
        if let [custom] = db.types_named(&ty)
            && db.symbol(*custom).kind == Kind::Annotation
        {
            for meta in &db.symbol(*custom).annotations {
                if let Some(mut m) = mapping(db.unit(custom.file), meta) {
                    let overridden = strings(a, &["value", "path"]);
                    if !overridden.is_empty() {
                        m.paths = overridden;
                    }
                    return Some(m);
                }
            }
        }
    }
    None
}

fn mapped_method(r: &Resolver<'_>, id: SymbolId) -> Option<(SymbolId, Mapping)> {
    if let Some(m) = mapping_of(r, id) {
        return Some((id, m));
    }
    let db = r.db;
    let owner = db.owner_type(id)?;
    if db.symbol(owner).parents.is_empty() {
        return None;
    }
    for &candidate in db.named(&db.symbol(id).name) {
        if candidate != id
            && !db.symbol(candidate).annotations.is_empty()
            && let Some(m) = mapping_of(r, candidate)
            && r.overrides(id, candidate)
        {
            return Some((candidate, m));
        }
    }
    None
}

fn inherited(local: Vec<String>, parent: Vec<String>, default: &str) -> Vec<String> {
    if !local.is_empty() {
        local
    } else if !parent.is_empty() {
        parent
    } else {
        vec![default.to_string()]
    }
}

pub(super) fn routes_for(
    r: &Resolver<'_>,
    owner: SymbolId,
    handler: SymbolId,
    client: Option<&Annotation>,
) -> Result<Vec<Route>> {
    let Some((binding, mapping)) = mapped_method(r, handler) else {
        return Ok(vec![]);
    };
    let db = r.db;
    let mut base = mapping_of(r, owner)
        .or_else(|| db.owner_type(binding).and_then(|id| mapping_of(r, id)))
        .unwrap_or_default();
    let service = client.map(|c| {
        if let Some(p) = first(c, &["path"]) {
            base.paths = vec![p];
        }
        first(c, &["name", "value", "contextId"]).unwrap_or_else(|| db.fqn(owner))
    });
    let paths = inherited(mapping.paths, Vec::new(), "");
    let methods = inherited(mapping.methods, base.methods, "ANY");
    let prefixes = inherited(base.paths, Vec::new(), "");
    let produces = if mapping.produces.is_empty() {
        base.produces
    } else {
        mapping.produces
    };
    let consumes = if mapping.consumes.is_empty() {
        base.consumes
    } else {
        mapping.consumes
    };
    ensure!(
        paths
            .len()
            .saturating_mul(methods.len())
            .saturating_mul(prefixes.len())
            <= 256,
        "Excessive mapping combinations"
    );
    let mut out = Vec::new();
    for prefix in prefixes {
        for local in &paths {
            let path = path::join(&prefix, local);
            if path.len() > 2048 {
                continue;
            }
            for method in &methods {
                out.push(Route {
                    handler,
                    binding,
                    method: method.clone(),
                    path: path.clone(),
                    produces: produces.clone(),
                    consumes: consumes.clone(),
                    service: service.clone(),
                });
            }
        }
    }
    Ok(out)
}
