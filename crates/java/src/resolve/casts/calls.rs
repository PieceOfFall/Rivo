//! Compare method bindings with and without a cast. Looking at the
//! destination parameter alone misses both overloads and varargs packing.
use super::{Resolver, SymbolId, Ty};
use rivo_syntax::{Expr, UseKind};
use tree_sitter::Node;

impl Resolver<'_> {
    pub(super) fn cast_operand_type(
        &mut self,
        owner: SymbolId,
        text: &str,
        node: Node<'_>,
    ) -> Option<Ty> {
        if let Some(ty) = self.standalone(owner, text, node, 0, &mut 1024) {
            return Some(ty);
        }
        if node.kind() == "ternary_expression" {
            let mut branch =
                |key| self.standalone(owner, text, node.child_by_field_name(key)?, 0, &mut 256);
            let yes = branch("consequence")?;
            let no = branch("alternative")?;
            return (yes.primitive() && yes == no).then_some(yes);
        }
        // Arity alone cannot select overloaded factories such as valueOf.
        // Recover a fixed platform result only after overload selection.
        if node.kind() != "method_invocation" {
            return None;
        }
        let name = node.child_by_field_name("name")?;
        let id = self.db.reference_at(owner.file, name.start_byte() as u32)?;
        let site = self.db.reference(id);
        let receiver = self.receiver(owner.file, site);
        if self.definition(id).is_some() {
            return None;
        }
        let args = self.arguments(owner.file, site);
        self.fixed_api_result(owner.file, &receiver, &site.name, &args)
    }

    pub(super) fn static_receiver(&mut self, file: u32, call: Node<'_>) -> bool {
        call.child_by_field_name("name")
            .and_then(|n| self.db.reference_at(file, n.start_byte() as u32))
            .is_some_and(|site| self.static_member_label(site).is_some())
    }
    pub(super) fn cast_argument(
        &mut self,
        file: u32,
        list: Node<'_>,
        argument: Node<'_>,
        from: &Ty,
        to: &Ty,
    ) -> Option<bool> {
        let call = list.parent()?;
        let name = call.child_by_field_name("name")?;
        let id = self.db.reference_at(file, name.start_byte() as u32)?;
        let site = self.db.reference(id);
        if site.kind != UseKind::Call || from.primitive() || to.primitive() {
            return None;
        }
        let position = list
            .named_children(&mut list.walk())
            .filter(|n| !n.is_extra())
            .position(|n| n == argument)?;
        let receiver = if site.receiver == Expr::Unqualified {
            self.expr_ty(file, site.owner(), &Expr::This)
        } else {
            self.receiver(file, site)
        };
        let selected = self.resolve(id).def?;
        let declaration = self.db.symbol(selected.symbol);
        if !declaration.type_params.is_empty()
            || declaration
                .params
                .last()
                .is_some_and(|p| p.ty.ends_with("..."))
        {
            return None;
        }
        let mut args = self.arguments(file, site);
        let arg_matches = args.get(position).is_some_and(|a| {
            a == to || (from.name == "<null>" && a.name == to.name && a.dims == to.dims)
        });
        if !arg_matches || args.iter().any(|t| t.unknown() || t.name == "<lambda>") {
            return None;
        }
        args[position] = from.clone();
        let after = self.member(file, &receiver, site, &args);
        Some(after.def? == selected)
    }

    pub(super) fn cast_receiver(
        &mut self,
        file: u32,
        call: Node<'_>,
        from: &Ty,
        to: &Ty,
    ) -> Option<bool> {
        if from.primitive()
            || from.dims != 0
            || !self.platform_type(from)
            || !self.platform_type(to)
        {
            return None;
        }
        let name = call.child_by_field_name("name")?;
        let id = self.db.reference_at(file, name.start_byte() as u32)?;
        let site = self.db.reference(id);
        let args = self.arguments(file, site);
        if args.iter().any(|t| t.unknown() || t.name == "<lambda>") {
            return None;
        }
        // Only infer receiver safety for virtual calls with the same
        // parameters, result and exception contract. Keep reference-returning
        // Object calls: getClass() in particular depends on the receiver.
        let signature = |receiver| {
            self.select_api(
                self.db.release(file),
                receiver,
                &site.name,
                &args,
                Some(false),
                |_, method| {
                    let sig = method.signature()?;
                    if method.varargs
                        || !sig.parameters.is_empty()
                        || sig.output.variable
                        || !sig.output.arguments.is_empty()
                        || (to.name == "Object"
                            && sig.output.name != "void"
                            && !Ty::named(&sig.output.name).primitive())
                        || sig.inputs.iter().any(|p| p.variable)
                    {
                        return None;
                    }
                    Some((
                        sig.inputs.clone(),
                        sig.output.clone(),
                        method.exceptions().map(str::to_owned).collect::<Vec<_>>(),
                    ))
                },
            )
        };
        Some(signature(from)? == signature(to)?)
    }
}
