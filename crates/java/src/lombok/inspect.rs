//! Read-only source projections with the declaration coordinates needed to
//! audit a use or start a rename. No annotation processor is loaded.
use crate::{Resolver, Snapshot, SymbolId, lombok::Role};
use anyhow::{Context, Result, ensure};
use rivo_core::Budget;
use rivo_syntax::{Kind, Lang};
use serde_json::{Value, json};

impl Snapshot {
    pub fn generated_members(
        &self,
        target: SymbolId,
        offset: usize,
        limit: usize,
        budget: &Budget,
    ) -> Result<Value> {
        ensure!((1..=500).contains(&limit), "limit must be in 1..=500");
        let unit = self.unit(target.file);
        let s = self.symbol(target);
        ensure!(
            unit.lang == Lang::Java && (s.kind.is_type() || s.kind == Kind::Field),
            "Select a Java class or field"
        );
        let class = if s.kind == Kind::Field {
            self.owner_type(target).context("Field has no owner")?
        } else {
            target
        };
        let owner = self.fqn(class);
        let builder = self.lombok_builder(class);
        let resolver = Resolver::new(self);
        let mut members = vec![];
        let mut total = 0;
        for (n, field) in unit.symbols.iter().enumerate() {
            if n % 32 == 0 {
                budget.check()?;
            }
            if field.owner != Some(class.local) || field.kind != Kind::Field {
                continue;
            }
            let id = SymbolId {
                file: target.file,
                local: n as u32,
            };
            if class != target && id != target {
                continue;
            }
            for method in self.lombok_members(id) {
                total += 1;
                if total <= offset || members.len() >= limit {
                    continue;
                }
                let ty = resolver.java_type_text(id, &field.ty);
                let declaring = if method.role == Role::BuilderSetter {
                    &builder
                        .as_ref()
                        .context("Missing generated builder")?
                        .class_name
                } else {
                    &owner
                };
                let args = if method.arity() == 1 {
                    vec![ty.as_str()]
                } else {
                    vec![]
                };
                let ret = if method.role == Role::Getter {
                    ty.as_str()
                } else if method.chain {
                    declaring
                } else {
                    "void"
                };
                members.push(json!({
                    "name":method.name,"role":method.role,"field":self.describe(id),"returnType":ret,
                    "parameterTypes":args,"declaringClass":declaring,
                    "signature":format!("{declaring}.{}({})",method.name,args.join(","))
                }));
            }
        }
        let next = offset.saturating_add(members.len());
        Ok(
            json!({"class":owner,"generator":"lombok","resolution":"source","builder":builder,
            "members":members,"total":total,"nextOffset":(next<total).then_some(next)}),
        )
    }
}
