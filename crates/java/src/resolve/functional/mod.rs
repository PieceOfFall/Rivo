//! Java 8 target typing. The lexical declaration remains authoritative even
//! when a target interface cannot be inferred from the current snapshot.
pub(super) mod platform;
mod projection;
mod references;
use super::{Bindings, Resolver, Ty};
use crate::RefId;
use rivo_syntax::{Expr, FunctionalTarget, Kind};

#[derive(PartialEq, Eq)]
struct Shape {
    inputs: Vec<Ty>,
    output: Ty,
}

fn object_method(name: &str, params: &[Ty]) -> bool {
    match name {
        "equals" => matches!(params,[p] if p.name=="Object" && p.dims==0),
        "hashCode" | "toString" => params.is_empty(),
        _ => false,
    }
}

impl Resolver<'_> {
    // Loading an SDK source attachment adds navigable declarations, but
    // must not replace target typing with a partial library hierarchy.
    pub(in crate::resolve) fn platform_type(&self, ty: &Ty) -> bool {
        self.class(ty).is_none_or(|id| {
            self.db.path(id.file).contains("!/")
                && (ty.name.starts_with("java.")
                    || ty.name.starts_with("javax.")
                    || !ty.name.contains('.'))
                && rivo_java_se::is_platform_type(&ty.name)
        })
    }

    /// Reject impossible overloads before target typing a lambda. A
    /// descriptor may be unavailable for a partial classpath, so the
    /// absence of a descriptor alone must not choose another method.
    pub(super) fn possible_functional_target(
        &self,
        file: u32,
        offset: u32,
        target: &Ty,
        release: Option<u16>,
    ) -> bool {
        if target.dims != 0 || target.primitive() {
            return false;
        }
        if let Some(id) = self.class(target) {
            if self.db.symbol(id).kind != Kind::Interface {
                return false;
            }
        } else if let Some(first) = platform::member_views(target, release).next()
            && !first.decl.interface
        {
            return false;
        }
        let Some(site) = self.db.unit(file).functional_site(offset) else {
            return true;
        };
        if !matches!(site.kind, rivo_syntax::FunctionalKind::Lambda(_)) {
            return true;
        }
        self.descriptor(target, release)
            .is_none_or(|shape| site.accepts_arity(shape.inputs.len()))
    }

    fn descriptor(&self, target: &Ty, release: Option<u16>) -> Option<Shape> {
        if target.unknown() || target.dims != 0 {
            return None;
        }
        if self.platform_type(target) {
            return platform::descriptor(target, release);
        }
        let mut method = None;
        let mut result = None;
        for (class, ty, _) in self.lineage(target) {
            if self.db.symbol(class).kind != Kind::Interface {
                return None;
            }
            let args = self.class_params(class, &ty);
            for sym in &self.db.unit(class.file).symbols {
                if sym.owner != Some(class.local)
                    || sym.kind != Kind::Method
                    || ["static", "default", "private"]
                        .iter()
                        .any(|flag| sym.has_flag(flag))
                {
                    continue;
                }
                let parse = |text: &str| self.ty(class.file, sym.owner, text, &args);
                let inputs: Vec<_> = sym.params.iter().map(|p| parse(&p.ty)).collect();
                if object_method(&sym.name, &inputs) {
                    continue;
                }
                let next = Shape {
                    inputs,
                    output: parse(&sym.ty),
                };
                if result.as_ref().is_some_and(|s| *s != next)
                    || method.is_some_and(|n| n != sym.name.as_str())
                {
                    return None;
                }
                method = Some(sym.name.as_str());
                result = Some(next);
            }
        }
        result
    }

    pub(super) fn lambda_input(
        &mut self,
        file: u32,
        owner: Option<u32>,
        start: u32,
        index: u16,
    ) -> Option<Ty> {
        self.functional_shape(file, owner, start, 0)?
            .inputs
            .into_iter()
            .nth(index as usize)
    }

    /// Signatures required to resolve a functional expression in a partial
    /// classpath. A method reference uses its target descriptor as its
    /// argument list. The interface itself must be requested even before
    /// that descriptor is available. Outer lambdas supply nested targets.
    pub fn functional_dependencies(
        &mut self,
        file: u32,
        owner: Option<u32>,
        mut start: u32,
    ) -> Vec<String> {
        let mut result = Vec::new();
        let unit = self.db.unit(file);
        for _ in 0..16 {
            let Some(site) = unit.functional_site(start) else {
                break;
            };
            if let Some(target) = self.target_interface(file, owner, &site.target, 0)
                && !target.unknown()
            {
                result.push(target.display());
                if let Some(shape) = self.descriptor(&target, self.db.release(file)) {
                    result.extend(
                        shape
                            .inputs
                            .iter()
                            .filter(|ty| !ty.unknown())
                            .map(Ty::display),
                    );
                    if !shape.output.unknown() {
                        result.push(shape.output.display());
                    }
                }
                break;
            }
            let FunctionalTarget::Outer(outer) = site.target else {
                break;
            };
            start = outer;
        }
        result
    }

    fn functional_shape(
        &mut self,
        file: u32,
        owner: Option<u32>,
        start: u32,
        depth: u8,
    ) -> Option<Shape> {
        if depth >= 16 {
            return None;
        }
        let site = self.db.unit(file).functional_site(start)?;
        let target = self.target_interface(file, owner, &site.target, depth)?;
        let shape = self.descriptor(&target, self.db.release(file))?;
        site.accepts_arity(shape.inputs.len()).then_some(shape)
    }

    fn target_interface(
        &mut self,
        file: u32,
        owner: Option<u32>,
        target: &FunctionalTarget,
        depth: u8,
    ) -> Option<Ty> {
        let target = match target {
            FunctionalTarget::Declared(text) => {
                self.ty(file, owner, &text.replace("? super ", ""), &Bindings::new())
            }
            FunctionalTarget::Assigned(offset) => self.expr_ty(file, owner, &Expr::Ref(*offset)),
            FunctionalTarget::Outer(outer) => {
                self.functional_shape(file, owner, *outer, depth + 1)?
                    .output
            }
            FunctionalTarget::Argument { call, index } => {
                let id = self.db.reference_at(file, *call)?;
                self.functional_argument(id, *index as usize)?
            }
            FunctionalTarget::Unknown => return None,
        };
        Some(target)
    }

    /// An unresolved functional interface is not evidence of a void result.
    pub fn discards_result(&mut self, site: RefId) -> bool {
        use rivo_syntax::ResultContext;
        let reference = self.db.reference(site);
        match self.db.unit(site.file).result_context(reference) {
            ResultContext::Value | ResultContext::Standalone => false,
            ResultContext::Discarded => true,
            ResultContext::Functional(offset) => {
                self.functional_returns_void(site.file, reference.owner(), offset)
            }
        }
    }

    /// True only when the target interface is bound and its declared
    /// single abstract method requires no return value.
    pub fn functional_returns_void(&mut self, file: u32, owner: Option<u32>, start: u32) -> bool {
        self.functional_shape(file, owner, start, 0)
            .is_some_and(|shape| shape.output.name == "void" && shape.output.dims == 0)
    }

    /// Return type of the single abstract method, after resolving the
    /// lambda target and applying its type arguments.
    pub fn functional_return_type(
        &mut self,
        file: u32,
        owner: Option<u32>,
        start: u32,
    ) -> Option<String> {
        let output = self.functional_shape(file, owner, start, 0)?.output;
        (!output.unknown()).then(|| output.display())
    }

    pub(super) fn functional_inputs(
        &mut self,
        file: u32,
        owner: Option<u32>,
        start: u32,
    ) -> Option<Vec<Ty>> {
        self.functional_shape(file, owner, start, 0)
            .map(|s| s.inputs)
    }

    pub(super) fn functional_interface(
        &mut self,
        file: u32,
        owner: Option<u32>,
        offset: u32,
    ) -> Option<(Ty, usize)> {
        let site = self.db.unit(file).functional_site(offset)?;
        let target = self.target_interface(file, owner, &site.target, 0)?;
        let arity = self
            .descriptor(&target, self.db.release(file))?
            .inputs
            .len();
        site.accepts_arity(arity).then_some((target, arity))
    }

    pub(super) fn target_dependent_call(&self, id: RefId, receiver: &Ty) -> bool {
        let r = self.db.reference(id);
        platform::method(receiver, &r.name, r.args.len(), self.db.release(id.file))
            .is_none_or(|method| !method.signature().parameters.is_empty())
    }

    fn functional_argument(&mut self, id: RefId, position: usize) -> Option<Ty> {
        let file = id.file;
        let r = self.db.reference(id);
        let receiver = if r.kind == rivo_syntax::UseKind::New {
            let raw = if let Expr::Typed(ty) = &r.receiver {
                ty.as_str()
            } else {
                r.name.as_str()
            };
            self.ty(file, r.owner(), raw, &Bindings::new())
        } else if r.receiver == Expr::Unqualified {
            self.expr_ty(file, r.owner(), &Expr::This)
        } else {
            self.receiver(file, r)
        };
        if !receiver.unknown() && self.platform_type(&receiver) {
            if r.kind == rivo_syntax::UseKind::New {
                let release = self.db.release(file);
                let view = platform::views(&receiver, release).next()?;
                let mut selected = None;
                for ctor in view.decl.methods("<init>") {
                    let sig = ctor.signature()?;
                    if sig.inputs.len() != r.args.len() {
                        continue;
                    }
                    let target = platform::expand(sig.inputs.get(position)?, &view.args)?;
                    let Some(shape) = self.descriptor(&target, release) else {
                        continue;
                    };
                    let Expr::Functional(at) = r.args.get(position)? else {
                        return None;
                    };
                    if !self
                        .db
                        .unit(file)
                        .functional_site(*at)?
                        .accepts_arity(shape.inputs.len())
                    {
                        continue;
                    }
                    if selected.as_ref().is_some_and(|old| old != &target) {
                        return None;
                    }
                    selected = Some(target);
                }
                return selected;
            }
            let method = platform::method(&receiver, &r.name, r.args.len(), self.db.release(file))?;
            let formal = method.signature().inputs.get(position)?;
            return platform::expand(formal, &method.args);
        }
        // An unambiguous source method can infer its type variables from
        // the non-lambda arguments, including arguments after this one.
        let method = self.definition(id)?.symbol;
        let s = self.db.symbol(method);
        let class = self.db.owner_type(method)?;
        let mut bindings = self
            .lineage(&receiver)
            .into_iter()
            .find(|(i, _, _)| *i == class)
            .map(|(_, ty, _)| self.class_params(class, &ty))
            .unwrap_or_default();
        for v in &s.type_params {
            bindings.remove(v);
        }
        if !s.type_params.is_empty()
            && !self.bind_explicit(
                file,
                r,
                s.type_params.iter().map(String::as_str),
                &mut bindings,
            )?
        {
            for (p, a) in s.params.iter().zip(&r.args) {
                if !matches!(a, Expr::Functional(_)) {
                    let actual = self.expr_ty(file, r.owner(), a);
                    let formal = self.ty(method.file, s.owner, &p.ty, &bindings);
                    self.infer_input(s, &formal, &actual, &mut bindings, self.db.release(file));
                }
            }
        }
        let param = s.params.get(position)?;
        Some(self.ty(
            method.file,
            s.owner,
            &param.ty.replace("? super ", ""),
            &bindings,
        ))
    }
}
