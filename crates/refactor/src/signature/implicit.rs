//! Java 8 target typing can introduce an implementation without a declaration.
use super::Analysis;
use crate::Stop;
use anyhow::Result;
use rivo_java::{RefId, SymbolId};
use rivo_syntax::{Expr, UseKind};

impl Analysis<'_> {
    pub fn check_implicit(&mut self, interfaces: &[String]) -> Result<()> {
        let db = self.resolver.db;
        let matches = |ty: &str| interfaces.iter().any(|name| name == ty);
        let implicit = || {
            Stop::new(
                "implicit_implementation",
                "A lambda, method reference or anonymous class can implement this interface. Convert it into a named implementation first.",
            )
        };
        for id in db.symbols() {
            if id.local % 128 == 0 {
                self.budget.check()?;
            }
            let s = db.symbol(id);
            if matches!(s.value, Expr::Functional(_))
                && matches(&self.resolver.type_name(id, &s.ty))
            {
                return Err(implicit().at(db.path(id.file), s.at).into());
            }
        }
        for (file, source) in db.files.iter().enumerate() {
            let file = file as u32;
            for (local, r) in source.unit.refs.iter().enumerate() {
                if local % 256 == 0 {
                    self.budget.check()?;
                }
                let id = RefId {
                    file,
                    local: local as u32,
                };
                if r.kind == UseKind::New
                    && interfaces
                        .iter()
                        .any(|name| name.rsplit('.').next() == Some(&r.name))
                    && self
                        .resolver
                        .definition(id)
                        .is_some_and(|d| matches(&db.fqn(d.symbol)))
                {
                    return Err(implicit().at(&source.path, r.at).into());
                }
                if !r.args.iter().any(|v| matches!(v, Expr::Functional(_))) {
                    continue;
                }
                let accepts = |target: SymbolId| {
                    let method = db.symbol(target);
                    method.kind.callable() && method.params.len() == r.args.len()
                };
                let targets = if let Some(target) = self.resolver.definition(id) {
                    vec![target.symbol]
                } else {
                    db.named(&r.name)
                        .iter()
                        .copied()
                        .filter(|&id| accepts(id))
                        .collect()
                };
                for target in targets {
                    if r.args
                        .iter()
                        .zip(&db.symbol(target).params)
                        .any(|(value, param)| {
                            matches!(value, Expr::Functional(_))
                                && matches(&self.resolver.type_name(target, &param.ty))
                        })
                    {
                        return Err(implicit().at(&source.path, r.at).into());
                    }
                }
            }
        }
        Ok(())
    }
}
