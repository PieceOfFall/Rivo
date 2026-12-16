//! Static Spring interception candidates. Pointcuts and built-in policies are
//! reported separately from source calls. No proxy or user code is executed.
mod execution;
mod pointcut;
mod policy;

use crate::annotations::{entries, known, short};
use anyhow::{Result, ensure};
use pointcut::{Pointcut, expression};
use rivo_core::Budget;
use rivo_java::{Resolver, Snapshot, SymbolId};
use rivo_syntax::Kind;
use serde_json::{Value, json};

struct Advice {
    id: SymbolId,
    kind: String,
    order: Option<i32>,
    rule: Pointcut,
    expression: String,
}

pub struct AdviceIndex {
    supported: Vec<Advice>,
    pub unsupported: Vec<Value>,
}

impl AdviceIndex {
    pub fn collect(db: &Snapshot, budget: &Budget) -> Result<Self> {
        let r = Resolver::new(db);
        let mut supported = vec![];
        let mut unsupported = vec![];
        for id in db.symbols() {
            let sym = db.symbol(id);
            if sym.kind != Kind::Method || sym.annotations.is_empty() {
                continue;
            }
            budget.check()?;
            let Some(owner) = db.owner_type(id) else {
                continue;
            };
            let class = db.symbol(owner);
            let Some(aspect) = class.annotated("Aspect") else {
                continue;
            };
            let unit = db.unit(id.file);
            if !known(unit, &aspect.name, &["org.aspectj.lang.annotation."]) {
                continue;
            }
            for a in &sym.annotations {
                let kind = short(&a.name);
                if !matches!(
                    kind,
                    "Before" | "After" | "AfterThrowing" | "AfterReturning" | "Around"
                ) || !known(unit, &a.name, &["org.aspectj.lang.annotation."])
                {
                    continue;
                }
                ensure!(
                    supported.len() + unsupported.len() < 1024,
                    "Too many source advice declarations"
                );
                let compiled = expression(a)
                    .and_then(|text| Pointcut::parse(&r, id, &text).map(|rule| (text, rule)));
                let Some((expression, rule)) = compiled else {
                    unsupported.push(json!({"kind":kind,"method":db.describe(id),"reason":"Unsupported or dynamic pointcut"}));
                    continue;
                };
                let order = class
                    .annotated("Order")
                    .and_then(|o| entries(o, &["value"]).next())
                    .and_then(|s| s.parse().ok());
                supported.push(Advice {
                    id,
                    kind: kind.to_owned(),
                    rule,
                    order,
                    expression,
                });
            }
        }
        supported.sort_by_key(|a| a.order.unwrap_or(i32::MAX));
        Ok(Self {
            supported,
            unsupported,
        })
    }

    pub fn for_method(
        &self,
        r: &Resolver<'_>,
        id: SymbolId,
        filter: Option<SymbolId>,
    ) -> Option<Value> {
        let db = r.db;
        if db.symbol(id).kind != Kind::Method {
            return None;
        }
        let class = db.owner_type(id)?;
        if db.symbol(class).annotated("Aspect").is_some() {
            return None;
        }
        let mut advice = vec![];
        for a in &self.supported {
            if filter.is_some_and(|f| f != a.id) || !a.rule.matches(r, id, class) {
                continue;
            }
            advice.push(json!({"kind":a.kind,"method":db.describe(a.id),"expression":a.expression,"order":a.order}));
        }
        if filter.is_some() && advice.is_empty() {
            return None;
        }
        let policies = policy::policies(db, id, class);
        if advice.is_empty() && policies.is_empty() {
            return None;
        }
        Some(
            json!({"target":db.describe(id),"advice":advice,"policies":policies,
            "proxyLimitations":policy::limitations(db,id,class)}),
        )
    }

    pub fn query(
        &self,
        db: &Snapshot,
        symbol: Option<&str>,
        advice: Option<&str>,
        limit: usize,
        offset: usize,
        budget: &Budget,
    ) -> Result<Value> {
        ensure!(
            symbol.is_some() || advice.is_some(),
            "Pass symbolFqn or adviceFqn"
        );
        ensure!((1..=100).contains(&limit), "limit must be in 1..=100");
        let from = symbol.map(|s| db.lookup(s)).transpose()?;
        let filter = advice.map(|s| db.lookup(s)).transpose()?;
        if let Some(advice) = filter {
            ensure!(
                self.supported.iter().any(|a| a.id == advice),
                "Expected a supported advice method"
            );
        }
        let mut r = Resolver::new(db);
        let mut total = 0;
        let mut items = vec![];
        let mut bytes = 0;
        for id in db.symbols() {
            if db.symbol(id).kind != Kind::Method {
                continue;
            }
            budget.check()?;
            if from.is_some_and(|f| f != id && db.owner_type(id) != Some(f)) {
                continue;
            }
            let Some(mut item) = self.for_method(&r, id, filter) else {
                continue;
            };
            total += 1;
            if total <= offset || items.len() >= limit || bytes >= 3 * 1024 * 1024 {
                continue;
            }
            if let Some(owner) = db.owner_type(id) {
                let (calls, more) = policy::internal_calls(&mut r, id, owner, budget)?;
                item["selfInvocations"] = Value::Array(calls);
                item["selfInvocationsTruncated"] = json!(more);
            }
            bytes += serde_json::to_vec(&item)?.len();
            if bytes > 3 * 1024 * 1024 {
                ensure!(!items.is_empty(), "Advice response too large");
            } else {
                items.push(item);
            }
        }
        let next = offset.saturating_add(items.len());
        Ok(
            json!({"items":items,"total":total,"unsupported":self.unsupported,
            "resolution":"source","nextOffset":(next<total).then_some(next)}),
        )
    }
}
