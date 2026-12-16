//! Enumerate MVC handlers separately from outbound declarative clients.
mod mapping;
pub(super) mod path;

use super::{Spring, beans::spring};
use crate::annotations::{entries, first, short};
use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_java::{Resolver, Snapshot, SymbolId};
use rivo_syntax::Kind;
use serde_json::{Value, json};

pub struct Route {
    pub handler: SymbolId,
    pub binding: SymbolId,
    pub path: String,
    pub method: String,
    pub produces: Vec<String>,
    pub consumes: Vec<String>,
    pub service: Option<String>,
}

impl Route {
    pub fn matches(&self, method: Option<&str>, path: Option<&str>) -> Result<bool> {
        if method.is_some_and(|m| self.method != "ANY" && !self.method.eq_ignore_ascii_case(m)) {
            return Ok(false);
        }
        if let Some(p) = path {
            let p = p.split(['?', '#']).next().unwrap_or(p);
            return path::matches(&self.path, p);
        }
        Ok(true)
    }
    pub fn describe(&self, db: &Snapshot) -> Value {
        let mut v = json!({"path":self.path,"method":self.method,"handler":db.describe(self.handler),
            "produces":self.produces,"consumes":self.consumes,"parameters":self.parameters(db)});
        if self.binding != self.handler {
            v["mappingSource"] = db.describe(self.binding);
        }
        if let Some(service) = &self.service {
            v["service"] = json!(service);
        }
        v
    }
    fn parameters(&self, db: &Snapshot) -> Vec<Value> {
        let handler = db.symbol(self.handler);
        let contract = db.symbol(self.binding);
        handler
            .params
            .iter()
            .enumerate()
            .map(|(idx, p)| {
                let bound = db
                    .unit(self.handler.file)
                    .parameter_annotations(p)
                    .iter()
                    .chain(
                        contract
                            .params
                            .get(idx)
                            .into_iter()
                            .flat_map(|p| db.unit(self.binding.file).parameter_annotations(p)),
                    )
                    .find(|a| {
                        matches!(
                            short(&a.name),
                            "PathVariable"
                                | "RequestParam"
                                | "RequestBody"
                                | "RequestHeader"
                                | "CookieValue"
                                | "RequestPart"
                                | "ModelAttribute"
                                | "RequestAttribute"
                                | "MatrixVariable"
                                | "SessionAttribute"
                        )
                    });
                let mut row =
                    json!({"name":p.name,"type":p.ty,"line":p.at.line,"column":p.at.column});
                if let Some(a) = bound {
                    if let Some(name) = first(a, &["name", "value"]) {
                        row["name"] = name.into();
                    }
                    let optional = entries(a, &["required"]).any(|s| s == "false")
                        || entries(a, &["defaultValue"]).next().is_some()
                        || p.ty.ends_with('?')
                        || p.ty.starts_with("Optional<");
                    row["binding"] = json!(short(&a.name));
                    row["required"] = json!(!optional);
                }
                row
            })
            .collect()
    }
}

impl Spring {
    pub(super) fn scan_routes(&mut self, r: &Resolver<'_>, budget: &Budget) -> Result<()> {
        let db = r.db;
        for bean in &self.beans {
            let owner = bean.id;
            let class = db.symbol(owner);
            let unit = db.unit(owner.file);
            if !class.kind.is_type() {
                continue;
            }
            let client = class.annotated("FeignClient").filter(|a| spring(unit, a));
            if client.is_none()
                && !matches!(bean.origin.as_str(), "Controller" | "RestController")
                && !class.annotations.iter().any(|a| {
                    let ty = r.type_name(owner, &a.name);
                    db.types_named(&ty).iter().any(|id| {
                        db.symbol(*id).annotations.iter().any(|attr| {
                            matches!(short(&attr.name), "Controller" | "RestController")
                        })
                    })
                })
            {
                continue;
            }
            for (local, m) in unit.symbols.iter().enumerate() {
                if m.kind != Kind::Method || m.owner != Some(owner.local) {
                    continue;
                }
                budget.check()?;
                let handler = SymbolId {
                    file: owner.file,
                    local: local as u32,
                };
                let routes = mapping::routes_for(r, owner, handler, client)?;
                if client.is_some() {
                    self.clients.insert(handler, routes);
                } else {
                    self.routes.extend(routes);
                    ensure!(self.routes.len() < 50_000, "Too many HTTP routes");
                }
            }
        }
        self.routes
            .sort_by(|a, b| (&a.path, &a.method, a.handler).cmp(&(&b.path, &b.method, b.handler)));
        Ok(())
    }
}

impl Spring {
    pub fn matching_routes(
        &self,
        method: Option<&str>,
        path: Option<&str>,
        handler: Option<SymbolId>,
        budget: &Budget,
    ) -> Result<(Vec<&Route>, usize)> {
        self.matching_routes_in(method, path, budget, |route| {
            handler.is_none_or(|s| s == route.handler || s == route.binding)
        })
    }

    /// Filter by service or symbol before comparing route specificity.
    pub fn matching_routes_in(
        &self,
        method: Option<&str>,
        path: Option<&str>,
        budget: &Budget,
        mut eligible: impl FnMut(&Route) -> bool,
    ) -> Result<(Vec<&Route>, usize)> {
        let mut found = vec![];
        for route in &self.routes {
            budget.check()?;
            if !eligible(route) || !route.matches(method, path)? {
                continue;
            }
            found.push(route);
        }
        let original = found.len();
        if let Some(p) = path {
            let p = p.split(['?', '#']).next().unwrap_or(p);
            let rank = |r: &Route| {
                (
                    p != r.path,
                    path::specificity(&r.path),
                    method.is_some() && r.method == "ANY",
                )
            };
            if let Some(best) = found.iter().map(|r| rank(r)).min() {
                found.retain(|r| rank(r) == best);
            }
        }
        let skipped = original - found.len();
        Ok((found, skipped))
    }
}
