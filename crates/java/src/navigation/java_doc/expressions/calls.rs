//! A single declaration lookup feeds return, contract and mutation inference.
//! The cache is scoped to rendering one method, including its delegates.
use super::{Doc, Mutability, Mutation, guards};
use crate::{ApiMethod, Resolver, SymbolId};
use anyhow::Result;
use rivo_syntax::Kind;
use std::collections::{HashMap, HashSet};
use tree_sitter::{Node, Tree};

#[derive(Default)]
pub(super) struct Inference {
    pub active: HashSet<SymbolId>,
    calls: HashMap<(SymbolId, usize, usize), CallInfo>,
}

#[derive(Default, Clone)]
pub(super) struct CallInfo {
    pub mutation: Mutation,
    pub mutability: Mutability,
    pub contract: Option<String>,
    pub return_not_null: bool,
    pub recursive: bool,
}

impl Inference {
    pub(super) fn nonnull(&self, id: SymbolId, expr: Node<'_>) -> bool {
        self.calls
            .get(&(id, expr.start_byte(), expr.end_byte()))
            .is_some_and(|c| c.return_not_null && !c.recursive)
    }
}

impl Doc<'_> {
    pub(super) fn call_info(
        &self,
        id: SymbolId,
        text: &str,
        tree: &Tree,
        expr: Node<'_>,
        inference: &mut Inference,
    ) -> Result<CallInfo> {
        let key = (id, expr.start_byte(), expr.end_byte());
        if let Some(cached) = inference.calls.get(&key) {
            return Ok(cached.clone());
        }
        self.budget.check()?;
        let mut info = self.resolve_call_info(id, text, tree, expr, inference)?;
        if info.mutation == Mutation::Unknown
            && self.pure_default_construction(id, text, tree, expr)?
        {
            info.mutation = Mutation::Pure;
        }
        inference.calls.insert(key, info.clone());
        Ok(info)
    }

    fn resolve_call_info(
        &self,
        id: SymbolId,
        text: &str,
        tree: &Tree,
        expr: Node<'_>,
        inference: &mut Inference,
    ) -> Result<CallInfo> {
        let Some(name) = call_name(expr) else {
            return Ok(CallInfo::default());
        };
        let Some(site) = self.db.reference_at(id.file, name.start_byte() as u32) else {
            return Ok(CallInfo::default());
        };
        let mut resolver = Resolver::new(self.db);
        if let Some(d) = resolver.definition(site) {
            let callee = d.symbol;
            let sym = self.db.symbol(callee);
            if sym.kind != Kind::Method || !self.db.path(callee.file).ends_with(".java") {
                return Ok(CallInfo::default());
            }
            if inference.active.contains(&callee) {
                return Ok(CallInfo {
                    recursive: true,
                    return_not_null: true,
                    ..Default::default()
                });
            }
            let info = if callee.file == id.file {
                self.infer_symbol(callee, text, Some(tree), inference)?
            } else {
                let inner = self.db.files[callee.file as usize].checked_text(self.project)?;
                self.infer_symbol(callee, &inner, None, inference)?
            };
            return Ok(CallInfo {
                return_not_null: info.effective_return_not_null
                    || super::is_primitive_type(&sym.ty),
                contract: info.contract,
                mutation: info.mutation,
                mutability: self.delegate_mutability(callee, info.mutability)?,
                recursive: false,
            });
        }
        if let Some((api, mutability)) = resolver.api_method_with(site, Mutability::platform) {
            let mut info = platform_info(&api, self.db.release(id.file));
            if mutability != Mutability::Unknown {
                info.mutability = mutability;
            }
            if info.mutation == Mutation::Unknown
                && info.contract.is_none()
                && self.library.pure_platform_call(&api)?
            {
                info.mutation = Mutation::Pure;
            }
            return Ok(info);
        }
        Ok(CallInfo {
            return_not_null: self.is_known_nonnull_string_call(id, text, expr),
            ..Default::default()
        })
    }
}

fn call_name(expr: Node<'_>) -> Option<Node<'_>> {
    if expr.kind() == "method_invocation" {
        return expr.child_by_field_name("name");
    }
    let mut ty = expr.child_by_field_name("type")?;
    loop {
        ty = match ty.kind() {
            "generic_type" => ty.named_child(0)?,
            "scoped_type_identifier" => {
                ty.named_child(ty.named_child_count().checked_sub(1)? as u32)?
            }
            "type_identifier" | "identifier" => return Some(ty),
            _ => return None,
        };
    }
}

fn platform_info(api: &ApiMethod, release: Option<u16>) -> CallInfo {
    let mut info = CallInfo::default();
    for annotation in
        rivo_java_se::annotations::lookup(&api.annotation_key()).filter(|a| a.slot == "-")
    {
        match annotation.name {
            "NotNull" => info.return_not_null = true,
            "Unmodifiable" => info.mutability = Mutability::Unmodifiable,
            "UnmodifiableView" => info.mutability = Mutability::View,
            "Contract" => {
                for (key, value) in annotation.attributes() {
                    // SDK rows retain the source literal, including quotes.
                    let value = value
                        .strip_prefix('"')
                        .and_then(|v| v.strip_suffix('"'))
                        .unwrap_or(value);
                    match (key, value) {
                        ("pure", "true") => info.mutation = Mutation::Pure,
                        ("mutates", "this") => info.mutation = Mutation::Receiver,
                        ("value", value) => info.contract = Some(value.to_owned()),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    // HardcodedContracts.failIfNull: the supplier overload may run arbitrary
    // user code. All overloads have the same check and return their first argument.
    if let Some(contract) = guards::contract(
        &api.owner,
        &api.name,
        api.is_static,
        api.params.len(),
        false,
    ) {
        info.contract = Some(contract);
        info.mutation = if api
            .params
            .get(1)
            .is_some_and(|p| p == "java.util.function.Supplier")
        {
            Mutation::Unknown
        } else {
            Mutation::Pure
        };
    }
    if !api.is_static
        && api.params.is_empty()
        && api.name == "size"
        && ["java.util.Collection", "java.util.Map"]
            .iter()
            .any(|parent| {
                rivo_java_se::reference_assignable(&api.owner, parent, release) == Some(true)
            })
    {
        info.mutation = Mutation::Pure;
    }
    // SpecialField.STRING_LENGTH, including inherited CharSequence contracts.
    if !api.is_static
        && api.params.is_empty()
        && api.owner == "java.lang.String"
        && matches!(api.name.as_str(), "length" | "isEmpty" | "isBlank")
    {
        info.mutation = Mutation::Pure;
    }
    info
}
