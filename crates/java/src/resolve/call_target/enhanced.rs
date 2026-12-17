//! Enhanced mode accepts normalized type spelling and explicit constructor
//! references. Only exact declarations can be selected here.
use super::{Resolver, Snapshot, SymbolId, display_type, split_generics};
use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_syntax::Kind;

fn compact(text: &str) -> String {
    text.split_whitespace()
        .collect::<String>()
        .replace('$', ".")
        .replace("...", "[]")
}

impl Snapshot {
    pub fn enhanced_call_target(&self, query: &str, budget: &Budget) -> Result<SymbolId> {
        ensure!(query.len() <= 8192, "Callable name is too long");
        let text = compact(query);
        let (name, params) = if let Some((head, tail)) = text.split_once('(') {
            let Some(args) = tail.strip_suffix(')') else {
                return super::no_callable(query);
            };
            (head, Some(split_generics(args)))
        } else {
            (text.as_str(), None)
        };
        let short = name.rsplit('.').next().unwrap_or(name);
        let suffix = format!(".{name}");
        let mut choices = Vec::new();
        let resolver = Resolver::new(self);
        for (n, &id) in self.named(short).iter().enumerate() {
            if n.is_multiple_of(128) {
                budget.check()?;
            }
            let fqn = self.fqn(id);
            if fqn != name && !fqn.ends_with(&suffix) {
                continue;
            }
            match self.symbol(id).kind {
                Kind::Class | Kind::Record | Kind::Enum => choices.extend(self.constructors(id)),
                Kind::Method | Kind::Constructor => choices.push(id),
                _ => {}
            }
        }
        if let Some(params) = params {
            let mut exact = Vec::new();
            for id in choices {
                budget.check()?;
                if resolver.accepts_types(id, &params) {
                    exact.push(id);
                }
            }
            choices = exact;
        }
        self.select_call_target(query, &choices, false)
    }
}

impl Resolver<'_> {
    fn accepts_types(&self, id: SymbolId, args: &[&str]) -> bool {
        let symbol = self.db.symbol(id);
        args.len() == symbol.params.len()
            && args.iter().zip(&symbol.params).all(|(provided, actual)| {
                if *provided == compact(&actual.ty)
                    || *provided == compact(&display_type(&actual.ty))
                {
                    return true;
                }
                let actual = self.ty(id.file, symbol.owner, &actual.ty, &Default::default());
                if provided.starts_with("java.lang.")
                    && actual.name.contains('.')
                    && !actual.name.starts_with("java.lang.")
                {
                    return false;
                }
                self.ty(id.file, symbol.owner, provided, &Default::default()) == actual
            })
    }
}
