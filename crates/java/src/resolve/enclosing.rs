//! Java enclosing instances and lexical capture (JLS 6.4.1, 8.1.3 and 15.8.4).
use super::{Expr, Kind, Reference, Resolved, Resolver, SymbolId, Ty, UseKind};
use rivo_syntax::{Lang, Unit};

fn enclosing(unit: &Unit, mut at: Option<u32>, instance: &mut bool) -> Option<u32> {
    while let Some(i) = at {
        let s = unit.symbols.get(i as usize)?;
        if s.kind.is_type() {
            return Some(i);
        }
        *instance &= !s.has_flag("static");
        at = s.owner.filter(|id| *id < i);
    }
    None
}

fn outer(unit: &Unit, class: u32, instance: &mut bool) -> Option<u32> {
    let symbol = &unit.symbols[class as usize];
    let parent = symbol.owner.filter(|&i| i < class)?;
    *instance &= symbol.kind == Kind::Class
        && !symbol.has_flag("static")
        && !matches!(
            unit.symbols[parent as usize].kind,
            Kind::Interface | Kind::Annotation
        );
    enclosing(unit, Some(parent), instance)
}

impl Resolver<'_> {
    /// Nearest lexical class in which a local hides a visible field.
    /// Search each class with its bases, retaining the lexical class in
    /// the result. Crossing a static boundary removes the outer instance.
    pub fn hidden_field_context(&self, local: SymbolId, static_block: bool) -> Option<SymbolId> {
        let db = self.db;
        let unit = db.unit(local.file);
        let variable = db.symbol(local);
        let mut instance = !static_block;
        let mut class = enclosing(unit, variable.owner, &mut instance)?;
        loop {
            let context = SymbolId {
                file: local.file,
                local: class,
            };
            for (owner, _, _) in self.lineage(&self.declaration_type(context)) {
                let source = db.unit(owner.file);
                let Some(field) = source.symbols.iter().find(|s| {
                    s.owner == Some(owner.local)
                        && matches!(s.kind, Kind::Field | Kind::Constant)
                        && s.name == variable.name
                }) else {
                    continue;
                };
                let constant = field.kind == Kind::Constant;
                let visible = owner == context
                    || constant
                    || (!field.has_flag("private")
                        && (field.has_flag("public")
                            || field.has_flag("protected")
                            || unit.package == source.package));
                if visible && (instance || constant || field.has_flag("static")) {
                    return Some(context);
                }
                break;
            }
            class = outer(unit, class, &mut instance)?;
        }
    }

    fn interface_type(&self, ty: &Ty, file: u32) -> bool {
        if let Some(id) = self.class(ty) {
            return matches!(self.db.symbol(id).kind, Kind::Interface | Kind::Annotation);
        }
        let name = if ty.name.contains('.') {
            ty.name.clone()
        } else {
            format!("java.lang.{}", ty.name)
        };
        rivo_java_se::generics::class_for_inheritance(&name, self.db.release(file))
            .is_some_and(|info| info.interface)
    }

    pub(super) fn super_expression_type(
        &mut self,
        file: u32,
        owner: Option<u32>,
        qualifier: Option<&str>,
    ) -> Ty {
        let unit = self.db.unit(file);
        let Some(current) = unit.enclosing_type(owner) else {
            return Ty::default();
        };
        let class = SymbolId {
            file,
            local: current as u32,
        };
        let mut ty = self.declaration_type(class);
        if unit.lang != Lang::Java {
            return self
                .immediate_parents(class, &ty)
                .into_iter()
                .next()
                .unwrap_or_default();
        }
        if let Some(name) = qualifier {
            let named = self.ty(file, owner, name, &super::Bindings::new());
            if self.interface_type(&named, file) {
                // The direct edge, e.g. I<String>, supplies the actual
                // substitution even though the qualifier spells only I.
                return self
                    .immediate_parents(class, &ty)
                    .into_iter()
                    .find(|parent| parent.name == named.name)
                    .unwrap_or_else(|| Ty::named("Object"));
            }
            ty = self.enclosing_this(file, owner, name);
        }
        let Some(id) = self.class(&ty) else {
            return Ty::default();
        };
        if self.db.fqn(id) == "java.lang.Object" {
            return Ty::default();
        }
        self.immediate_parents(id, &ty)
            .into_iter()
            .next()
            .filter(|parent| !self.interface_type(parent, file))
            .unwrap_or_else(|| Ty::named("Object"))
    }

    pub(super) fn enclosing_this(&mut self, file: u32, owner: Option<u32>, name: &str) -> Ty {
        let unit = self.db.unit(file);
        let mut instance = true;
        let mut next = enclosing(unit, owner, &mut instance);
        let qualifier = name.split_whitespace().collect::<String>();
        while let Some(class) = next {
            if !instance {
                break;
            }
            let id = SymbolId { file, local: class };
            let qualified = || {
                let fqn = self.db.fqn(id);
                fqn == qualifier
                    || fqn
                        .strip_suffix(&qualifier)
                        .is_some_and(|p| p.ends_with('.'))
            };
            if self.db.symbol(id).name == qualifier.as_str()
                || qualifier.contains('.') && qualified()
            {
                return self.expr_ty(file, Some(class), &Expr::This);
            }
            next = outer(unit, class, &mut instance);
        }
        Ty::default()
    }

    // An inapplicable overload in the inner class still hides methods
    // with the same name in the enclosing scope.
    fn hides_method(&mut self, file: u32, class: u32, name: &str) -> bool {
        let ty = self.expr_ty(file, Some(class), &Expr::This);
        self.lineage(&ty).iter().any(|(owner, _, level)| {
            self.db.unit(owner.file).symbols.iter().any(|s| {
                s.owner == Some(owner.local)
                    && s.kind == Kind::Method
                    && s.name == name
                    && (*level == 0 || !s.has_flag("private"))
            })
        })
    }

    pub(super) fn captured(&mut self, file: u32, r: &Reference, args: &[Ty]) -> Option<Resolved> {
        let unit = self.db.unit(file);
        if unit.lang != Lang::Java {
            return None;
        }
        let mut instance = true;
        let mut class = enclosing(unit, r.owner(), &mut instance)?;
        for _ in 0..32 {
            let ty = &unit.symbols[class as usize];
            let parent = ty.owner.filter(|&i| i < class)?;
            if r.kind == UseKind::Call && self.hides_method(file, class, &r.name) {
                return Some(Resolved::default());
            }
            if unit.is_local_type(class)
                && ty.kind == Kind::Class
                && !ty.has_flag("static")
                && r.kind == UseKind::Value
                && let Some(value) = self.local(file, parent, r)
            {
                return Some(value);
            }
            class = outer(unit, class, &mut instance)?;
            let receiver = self.expr_ty(file, Some(class), &Expr::This);
            let found = self.member(file, &receiver, r, args);
            if let Some(def) = found.def {
                let symbol = self.db.symbol(def.symbol);
                if !instance
                    && !symbol.has_flag("static")
                    && !symbol.kind.is_type()
                    && symbol.kind != Kind::Constant
                {
                    return Some(Resolved::default());
                }
                return Some(found);
            }
            if !found.ambiguous.is_empty() || !found.ty.unknown() {
                return Some(found);
            }
        }
        None
    }
}
