//! Infer the result of a generic library call only when the receiver,
//! selected method and the variables in its result can be identified.
use super::{Bindings, Resolver, Ty, platform};
use rivo_syntax::{Expr, FunctionalTarget, Reference};

impl Resolver<'_> {
    fn infer_platform_input(
        &self,
        formal: &Ty,
        actual: &Ty,
        slots: &mut Bindings,
        values: &mut Bindings,
        release: Option<u16>,
    ) {
        if actual.unknown() || matches!(actual.name.as_str(), "<lambda>" | "<null>" | "void") {
            return;
        }
        if slots.contains_key(&formal.name) {
            let Some(dims) = actual.dims.checked_sub(formal.dims) else {
                return;
            };
            let mut ty = actual.clone();
            ty.dims = dims;
            let ty = ty.boxed();
            if values.get(&formal.name).is_some_and(|v| *v != ty) {
                // A common supertype needs a full constraint solver.
                values.remove(&formal.name);
                slots.remove(&formal.name);
            } else {
                values.insert(formal.name.clone(), ty);
            }
        } else if let Some(actual) = self.inference_input(formal, actual, release) {
            for (f, a) in formal.args.iter().zip(&actual.args) {
                self.infer_platform_input(f, a, slots, values, release);
            }
        }
    }

    pub(in crate::resolve) fn project_call(
        &mut self,
        file: u32,
        r: &Reference,
        receiver: &Ty,
        args: &[Ty],
    ) -> Option<Ty> {
        if receiver.dims > 0
            || (!receiver.name.starts_with("java.") && receiver.name != "Iterable")
            || !self.platform_type(receiver)
            || (receiver.args.is_empty() && !receiver.name.starts_with("java.util."))
        {
            return None;
        }
        let release = self.db.release(file);
        let unique = platform::method(receiver, &r.name, args.len(), release);
        let overloaded = unique.is_none();
        let bound = unique.or_else(|| {
            self.select_platform(
                release,
                receiver,
                &r.name,
                crate::resolve::api::PlatformArguments::invocation(file, r, args),
                None,
                platform::Bound::bind,
            )
        })?;
        let method = bound.signature();
        let output = &method.output;
        if !overloaded && !output.variable && output.arguments.is_empty() {
            return None;
        }
        let bindings = self.project_bindings(file, r, &bound, args)?;
        let ty = platform::expand(output, &bindings)?;
        (!ty.unknown()).then_some(ty)
    }

    pub(in crate::resolve) fn project_bindings(
        &mut self,
        file: u32,
        r: &Reference,
        bound: &platform::Bound,
        args: &[Ty],
    ) -> Option<Bindings> {
        let release = self.db.release(file);
        let method = bound.signature();
        let mut bindings = bound.args.clone();
        if !method.parameters.is_empty() {
            if self.bind_explicit(
                file,
                r,
                method.parameters.iter().map(|p| p.name.as_ref()),
                &mut bindings,
            )? {
                return Some(bindings);
            }
            let mut slots = Bindings::new();
            for p in &method.parameters {
                slots.insert(p.name.clone(), Ty::named(&p.name));
            }
            let mut markers = bindings.clone();
            markers.extend(slots.clone());
            for (index, actual) in args.iter().enumerate() {
                let formal = method.inputs.get(index).or_else(|| method.inputs.last())?;
                let mut template = platform::expand(formal, &markers)?;
                if bound.varargs()
                    && index + 1 >= method.inputs.len()
                    && (method.inputs.len() != args.len()
                        || actual.dims < template.dims
                        // T cannot stand for a primitive component. int[]
                        // binds T to int[] as one element of T..., while
                        // int[][] is already an array of reference values.
                        || (formal.variable && actual.dims == template.dims && actual.primitive_element()))
                {
                    template.dims = template.dims.checked_sub(1)?;
                }
                if let Some(Expr::Functional(offset)) = r.args.get(index) {
                    let Some(site) = self.db.unit(file).functional_site(*offset) else {
                        continue;
                    };
                    if !matches!(site.target, FunctionalTarget::Argument { call, index: i }
                        if call == r.at.start && i as usize == index)
                    {
                        continue;
                    }
                    if site.result == Expr::Unknown {
                        continue;
                    }
                    let Some(shape) = self.descriptor(&template, release) else {
                        continue;
                    };
                    if !site.accepts_arity(shape.inputs.len()) {
                        continue;
                    }
                    let value = self.expr_ty(file, r.owner(), &site.result);
                    self.infer_platform_input(
                        &shape.output,
                        &value,
                        &mut slots,
                        &mut bindings,
                        release,
                    );
                } else {
                    self.infer_platform_input(
                        &template,
                        actual,
                        &mut slots,
                        &mut bindings,
                        release,
                    );
                }
            }
        }
        Some(bindings)
    }
}
