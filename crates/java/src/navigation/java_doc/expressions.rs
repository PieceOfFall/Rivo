//! Source-backed facts and IDEA-compatible lightweight source inference
//! (`JavaSourceInference`, `ParameterNullityInference`, `MethodReturnInferenceVisitor`,
//! `ContractInferenceInterpreter`, `DelegationContract`) for quick documentation.
use super::Doc;
use crate::SymbolId;
use anyhow::{Context, Result};
use rivo_syntax::{Kind, Lang};
use std::collections::{HashSet, VecDeque};
use tree_sitter::{Node, Tree};

#[derive(Default)]
pub(super) struct InferredAnnotations {
    pub contract: Option<String>,
    pub pure: bool,
    pub return_not_null: bool,
    pub return_nullable: bool,
    pub not_null_params: Vec<bool>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum InferenceMode {
    Disabled,
    Parameters,
    Enabled,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Nullability {
    Top,
    NotNull,
    Nullable,
    Unknown,
}

impl Nullability {
    fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::Top, x) | (x, Self::Top) => x,
            (Self::Nullable, _) | (_, Self::Nullable) => Self::Nullable,
            (Self::Unknown, _) | (_, Self::Unknown) => Self::Unknown,
            (Self::NotNull, Self::NotNull) => Self::NotNull,
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Constraint {
    Any,
    Null,
    NotNull,
    True,
    False,
}

impl Constraint {
    fn negate(self) -> Self {
        match self {
            Self::Null => Self::NotNull,
            Self::NotNull => Self::Null,
            Self::True => Self::False,
            Self::False => Self::True,
            Self::Any => Self::Any,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Any => "_",
            Self::Null => "null",
            Self::NotNull => "!null",
            Self::True => "true",
            Self::False => "false",
        }
    }

    fn as_return(self) -> RetVal {
        match self {
            Self::Null => RetVal::Null,
            Self::NotNull => RetVal::NotNull,
            Self::True => RetVal::True,
            Self::False => RetVal::False,
            Self::Any => RetVal::Any,
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum RetVal {
    Any,
    Fail,
    New,
    This,
    NotNull,
    Null,
    True,
    False,
    Param(usize),
}

impl RetVal {
    fn is_null(self) -> bool {
        self == Self::Null
    }

    fn is_not_null(self) -> bool {
        matches!(self, Self::New | Self::This | Self::NotNull)
    }

    fn is_boolean(self) -> bool {
        matches!(self, Self::True | Self::False)
    }

    fn negate_bool(self) -> Self {
        match self {
            Self::True => Self::False,
            Self::False => Self::True,
            other => other,
        }
    }

    fn format(self) -> String {
        match self {
            Self::Any => "_".to_owned(),
            Self::Fail => "fail".to_owned(),
            Self::New => "new".to_owned(),
            Self::This => "this".to_owned(),
            Self::NotNull => "!null".to_owned(),
            Self::Null => "null".to_owned(),
            Self::True => "true".to_owned(),
            Self::False => "false".to_owned(),
            Self::Param(i) => format!("param{}", i + 1),
        }
    }
}

#[derive(Clone, Eq, PartialEq)]
struct Contract {
    constraints: Vec<Constraint>,
    ret: RetVal,
}

impl Contract {
    fn is_trivial(&self) -> bool {
        self.constraints.iter().all(|c| *c == Constraint::Any)
    }

    fn format(&self) -> String {
        let lhs = self
            .constraints
            .iter()
            .map(|c| c.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        format!("{lhs} -> {}", self.ret.format())
    }
}

const NPE_CATCHERS: &[&str] = &[
    "Throwable",
    "Exception",
    "RuntimeException",
    "NullPointerException",
    "java.lang.Throwable",
    "java.lang.Exception",
    "java.lang.RuntimeException",
    "java.lang.NullPointerException",
];

fn is_primitive_type(ty: &str) -> bool {
    matches!(
        ty.trim(),
        "boolean" | "byte" | "short" | "char" | "int" | "long" | "float" | "double" | "void"
    )
}

fn has_explicit_nullability(annotations: &[rivo_syntax::Annotation]) -> bool {
    annotations.iter().any(|ann| {
        let simple = ann.name.rsplit('.').next().unwrap_or(&ann.name);
        matches!(
            simple,
            "NotNull" | "Nullable" | "Nonnull" | "NonNull" | "CheckForNull" | "NullableDecl"
        )
    })
}

fn has_explicit_contract(annotations: &[rivo_syntax::Annotation]) -> bool {
    annotations.iter().any(|ann| {
        let simple = ann.name.rsplit('.').next().unwrap_or(&ann.name);
        simple == "Contract"
    })
}

impl Doc<'_> {
    /// Getter documentation, inference and value tags inspect the same
    /// immutable source. Keep one lazy tree only for this request.
    pub(super) fn declaration_tree(&self) -> Result<&Tree> {
        self.budget.check()?;
        if self.tree.get().is_none() {
            let tree = rivo_syntax::syntax_tree(Lang::Java, self.text, self.budget)?;
            let _ = self.tree.set(tree);
        }
        self.tree.get().context("Missing declaration tree")
    }

    fn name_node<'tree>(&self, tree: &'tree Tree) -> Option<Node<'tree>> {
        let span = self.db.symbol(self.id).at;
        tree.root_node()
            .named_descendant_for_byte_range(span.start as usize, span.end as usize)
    }

    pub(super) fn initializer(&self) -> Result<Option<String>> {
        let tree = self.declaration_tree()?;
        let Some(value) = self
            .name_node(tree)
            .and_then(|n| n.parent())
            .filter(|p| p.kind() == "variable_declarator")
            .and_then(|decl| decl.child_by_field_name("value"))
        else {
            return Ok(None);
        };
        let raw = &self.text[value.byte_range()];
        if raw.len() > 4096 || raw.contains('\n') {
            return Ok(None);
        }
        if value.kind() == "object_creation_expression"
            && let Some(ty) = value.child_by_field_name("type")
        {
            return Ok(Some(format!(
                "{}{}{}",
                &self.text[value.start_byte()..ty.start_byte()],
                self.ty(&self.text[ty.byte_range()]),
                &self.text[ty.end_byte()..value.end_byte()]
            )));
        }
        Ok(Some(raw.to_owned()))
    }

    pub(super) fn infer_method(&self) -> Result<InferredAnnotations> {
        let mut visited = HashSet::new();
        self.infer_symbol(self.id, self.text, None, &mut visited)
    }

    fn inference_mode(&self, id: SymbolId) -> InferenceMode {
        let sym = self.db.symbol(id);
        if sym.kind != Kind::Method || sym.has_flag("abstract") || sym.has_flag("native") {
            return InferenceMode::Disabled;
        }
        if sym.has_flag("static") || sym.has_flag("private") || sym.has_flag("final") {
            return InferenceMode::Enabled;
        }
        if let Some(owner) = self.db.owner_type(id) {
            let owner_sym = self.db.symbol(owner);
            if owner_sym.kind != Kind::Interface
                && (owner_sym.has_flag("final")
                    || owner_sym.kind == Kind::Record
                    || owner_sym.kind == Kind::Enum)
            {
                return InferenceMode::Enabled;
            }
        }
        InferenceMode::Parameters
    }

    fn infer_symbol(
        &self,
        id: SymbolId,
        text: &str,
        parsed_tree: Option<&Tree>,
        visited: &mut HashSet<SymbolId>,
    ) -> Result<InferredAnnotations> {
        let mode = self.inference_mode(id);
        let sym = self.db.symbol(id);
        if mode == InferenceMode::Disabled
            || (mode == InferenceMode::Parameters && sym.params.is_empty())
            || visited.len() >= 8
            || !visited.insert(id)
        {
            return Ok(InferredAnnotations::default());
        }
        let owned_tree;
        let tree = match parsed_tree {
            Some(t) => t,
            None if id.file == self.id.file => self.declaration_tree()?,
            None => {
                owned_tree = rivo_syntax::syntax_tree(Lang::Java, text, self.budget)?;
                &owned_tree
            }
        };
        let span = sym.at;
        let Some(body) = tree
            .root_node()
            .named_descendant_for_byte_range(span.start as usize, span.end as usize)
            .and_then(|n| n.parent())
            .and_then(|n| n.child_by_field_name("body"))
            .filter(|n| !n.has_error())
        else {
            visited.remove(&id);
            return Ok(InferredAnnotations::default());
        };

        let unit = self.db.unit(id.file);
        let param_names: Vec<Option<&str>> = sym
            .params
            .iter()
            .map(|p| {
                let anns = unit.parameter_annotations(p);
                if is_primitive_type(&p.ty) || has_explicit_nullability(anns) {
                    None
                } else {
                    Some(p.name.as_str())
                }
            })
            .collect();
        let not_null_params = infer_not_null_parameters(text, &param_names, body);

        if mode == InferenceMode::Parameters {
            // IDEA's `HardcodedContracts` attaches `@Contract(value = "null -> false", pure = true)`
            // to `Object.equals(Object)` and its overrides when no explicit `@Contract` is present.
            let is_object_equals = sym.name == "equals"
                && sym.ty == "boolean"
                && sym.params.len() == 1
                && matches!(sym.params[0].ty.as_str(), "Object" | "java.lang.Object")
                && !has_explicit_contract(&sym.annotations);
            visited.remove(&id);
            return Ok(InferredAnnotations {
                contract: is_object_equals.then(|| "null -> false".to_owned()),
                pure: is_object_equals,
                not_null_params,
                ..Default::default()
            });
        }

        let explicit_ret_null = has_explicit_nullability(&sym.annotations);
        let ret_is_prim = sym.ty.is_empty() || is_primitive_type(&sym.ty);
        let mut ret_nullability = if ret_is_prim || explicit_ret_null {
            Nullability::Unknown
        } else {
            self.infer_return_nullability(id, text, tree, body, &not_null_params, visited)?
        };

        let pure = !has_explicit_contract(&sym.annotations) && self.infer_purity(id, text, body);

        let is_object_equals = sym.name == "equals"
            && sym.ty == "boolean"
            && sym.params.len() == 1
            && matches!(sym.params[0].ty.as_str(), "Object" | "java.lang.Object");
        let contracts = if has_explicit_contract(&sym.annotations) {
            Vec::new()
        } else {
            let mut raw = self.infer_contracts(id, text, tree, body, visited)?;
            if raw.is_empty() && is_object_equals {
                raw.push(Contract {
                    constraints: vec![Constraint::Null],
                    ret: RetVal::False,
                });
            }
            post_process_contracts(raw, ret_is_prim, ret_nullability, &not_null_params)
        };
        let pure = pure || (!has_explicit_contract(&sym.annotations) && is_object_equals);

        if ret_nullability == Nullability::Nullable && contracts.iter().any(|c| c.ret.is_null()) {
            ret_nullability = Nullability::Unknown;
        }

        let contract = (!contracts.is_empty()).then(|| {
            contracts
                .iter()
                .map(Contract::format)
                .collect::<Vec<_>>()
                .join("; ")
        });

        visited.remove(&id);
        Ok(InferredAnnotations {
            contract,
            pure,
            return_not_null: !explicit_ret_null && ret_nullability == Nullability::NotNull,
            return_nullable: !explicit_ret_null && ret_nullability == Nullability::Nullable,
            not_null_params,
        })
    }

    /// Mirrors IDEA's `PurityInferenceVisitor`: a non-void method with `InferenceMode::Enabled`
    /// is pure if it performs no field/array/parameter mutations, no `volatile` field reads, and
    /// at most one call which is either a side-effect-free `new` (anonymous class or pure ctor)
    /// or zero calls.
    fn infer_purity(&self, id: SymbolId, text: &str, body: Node<'_>) -> bool {
        let unit = self.db.unit(id.file);
        let owner = self.db.owner_type(id);
        let mut volatile_fields = HashSet::new();
        let mut all_fields = HashSet::new();
        if let Some(o) = owner {
            for sym in &unit.symbols {
                if matches!(sym.kind, Kind::Field | Kind::Constant) && sym.owner == Some(o.local) {
                    all_fields.insert(sym.name.as_str());
                    if sym.has_flag("volatile") {
                        volatile_fields.insert(sym.name.as_str());
                    }
                }
            }
        }
        let mut locals = HashSet::new();
        let mut call_count = 0usize;
        let mut single_call: Option<Node<'_>> = None;
        let mut stack = vec![body];
        while let Some(node) = stack.pop() {
            match node.kind() {
                "class_declaration"
                | "interface_declaration"
                | "enum_declaration"
                | "record_declaration"
                | "lambda_expression"
                | "class_body" => continue,
                "local_variable_declaration" => {
                    let mut c = node.walk();
                    for ch in node.named_children(&mut c) {
                        if ch.kind() == "variable_declarator"
                            && let Some(n) = ch.child_by_field_name("name")
                        {
                            locals.insert(&text[n.byte_range()]);
                        }
                    }
                }
                "assignment_expression" => {
                    let Some(lhs) = node.child_by_field_name("left").map(skip_parens_and_casts)
                    else {
                        return false;
                    };
                    if lhs.kind() != "identifier" || !locals.contains(&text[lhs.byte_range()]) {
                        return false;
                    }
                }
                "update_expression" => {
                    let mut c = node.walk();
                    let operand = node
                        .named_children(&mut c)
                        .next()
                        .map(skip_parens_and_casts);
                    if !operand.is_some_and(|o| {
                        o.kind() == "identifier" && locals.contains(&text[o.byte_range()])
                    }) {
                        return false;
                    }
                }
                "synchronized_statement" => return false,
                "method_invocation" => {
                    call_count += 1;
                    if call_count > 1 {
                        return false;
                    }
                    single_call = Some(node);
                }
                "object_creation_expression" => {
                    call_count += 1;
                    if call_count > 1 {
                        return false;
                    }
                    single_call = Some(node);
                }
                "identifier" if !volatile_fields.is_empty() => {
                    let name = &text[node.byte_range()];
                    if volatile_fields.contains(name) && !locals.contains(name) {
                        return false;
                    }
                }
                _ => {}
            }
            let mut cursor = node.walk();
            for ch in node.named_children(&mut cursor) {
                stack.push(ch);
            }
        }
        let _ = all_fields;
        match single_call {
            None => true,
            Some(call) if call.kind() == "object_creation_expression" => {
                // Anonymous class creation (`new TimerTask() { ... }`) or simple value creation
                // with no nested calls inside constructor arguments is pure.
                let mut c = call.walk();
                call.named_children(&mut c)
                    .any(|ch| ch.kind() == "class_body")
            }
            Some(call) if call.kind() == "method_invocation" => is_pure_objects_call(text, call),
            Some(_) => false,
        }
    }

    fn infer_return_nullability(
        &self,
        id: SymbolId,
        text: &str,
        tree: &Tree,
        body: Node<'_>,
        not_null_params: &[bool],
        visited: &mut HashSet<SymbolId>,
    ) -> Result<Nullability> {
        let mut acc = Nullability::Top;
        let mut stack = vec![body];
        let mut saw_return = false;
        while let Some(node) = stack.pop() {
            match node.kind() {
                "class_declaration"
                | "interface_declaration"
                | "enum_declaration"
                | "record_declaration"
                | "lambda_expression"
                | "class_body" => continue,
                "return_statement" => {
                    saw_return = true;
                    let expr = node.named_child(0);
                    let val = match expr {
                        Some(e) => self.expr_nullability(
                            id,
                            text,
                            tree,
                            body,
                            e,
                            not_null_params,
                            visited,
                        )?,
                        None => Nullability::Unknown,
                    };
                    acc = acc.merge(val);
                    if acc == Nullability::Unknown {
                        break;
                    }
                    continue;
                }
                _ => {}
            }
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                stack.push(child);
            }
        }
        if !saw_return || acc == Nullability::Top {
            Ok(Nullability::Unknown)
        } else {
            Ok(acc)
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn expr_nullability(
        &self,
        id: SymbolId,
        text: &str,
        tree: &Tree,
        body: Node<'_>,
        mut expr: Node<'_>,
        not_null_params: &[bool],
        visited: &mut HashSet<SymbolId>,
    ) -> Result<Nullability> {
        expr = skip_parens_and_casts(expr);
        match expr.kind() {
            "null_literal" => Ok(Nullability::Nullable),
            "object_creation_expression"
            | "array_creation_expression"
            | "lambda_expression"
            | "method_reference"
            | "string_literal"
            | "text_block"
            | "decimal_integer_literal"
            | "hex_integer_literal"
            | "octal_integer_literal"
            | "binary_integer_literal"
            | "decimal_floating_point_literal"
            | "hex_floating_point_literal"
            | "character_literal"
            | "true"
            | "false"
            | "class_literal"
            | "this"
            | "binary_expression" => Ok(Nullability::NotNull),
            "identifier" => {
                let name = &text[expr.byte_range()];
                let sym = self.db.symbol(id);
                if let Some(pidx) = sym.params.iter().position(|p| p.name == name)
                    && not_null_params.get(pidx).copied().unwrap_or(false)
                {
                    return Ok(Nullability::NotNull);
                }
                self.local_variable_nullability(id, text, tree, body, expr, name, visited)
            }
            "ternary_expression" => {
                let Some(then_e) = expr.child_by_field_name("consequence") else {
                    return Ok(Nullability::Unknown);
                };
                let Some(else_e) = expr.child_by_field_name("alternative") else {
                    return Ok(Nullability::Unknown);
                };
                let a =
                    self.expr_nullability(id, text, tree, body, then_e, not_null_params, visited)?;
                let b =
                    self.expr_nullability(id, text, tree, body, else_e, not_null_params, visited)?;
                Ok(a.merge(b))
            }
            "method_invocation" => {
                if let Some(callee) = self.resolve_same_file_or_owner_call(id, text, expr) {
                    let sub = if callee.file == id.file {
                        self.infer_symbol(callee, text, Some(tree), visited)?
                    } else {
                        let sub_text =
                            self.db.files[callee.file as usize].checked_text(self.project)?;
                        self.infer_symbol(callee, &sub_text, None, visited)?
                    };
                    if sub.return_not_null {
                        return Ok(Nullability::NotNull);
                    }
                    return Ok(Nullability::Unknown);
                }
                if self.is_known_nonnull_string_call(id, text, expr) {
                    return Ok(Nullability::NotNull);
                }
                Ok(Nullability::Unknown)
            }
            _ => Ok(Nullability::Unknown),
        }
    }

    /// Mirrors IDEA's `MethodReturnInferenceVisitor.findVariableValue`: resolves a local
    /// variable's initializer, enclosing `if`/`while` null-check or dereference guards,
    /// and assignments before `expr` inside `body`.
    #[allow(clippy::too_many_arguments)]
    fn local_variable_nullability(
        &self,
        id: SymbolId,
        text: &str,
        tree: &Tree,
        body: Node<'_>,
        expr: Node<'_>,
        name: &str,
        visited: &mut HashSet<SymbolId>,
    ) -> Result<Nullability> {
        let before_byte = expr.start_byte();
        let sym = self.db.symbol(id);
        let is_param = sym.params.iter().any(|p| p.name == name);
        let mut is_local = is_param;
        let mut init_val: Option<Nullability> = None;
        let mut assigned_vals = Vec::new();
        let mut stack = vec![body];
        while let Some(node) = stack.pop() {
            if node.start_byte() >= before_byte {
                continue;
            }
            match node.kind() {
                "class_declaration"
                | "interface_declaration"
                | "enum_declaration"
                | "record_declaration"
                | "lambda_expression"
                | "class_body" => continue,
                "enhanced_for_statement" => {
                    if node
                        .child_by_field_name("name")
                        .is_some_and(|n| &text[n.byte_range()] == name)
                        && node.end_byte() >= expr.end_byte()
                    {
                        is_local = true;
                    }
                }
                "local_variable_declaration" => {
                    let mut c = node.walk();
                    for ch in node.named_children(&mut c) {
                        if ch.kind() == "variable_declarator"
                            && ch
                                .child_by_field_name("name")
                                .is_some_and(|n| &text[n.byte_range()] == name)
                        {
                            is_local = true;
                            if let Some(val) = ch.child_by_field_name("value") {
                                // Avoid infinite recursion if self-referential.
                                if val.kind() != "identifier" || &text[val.byte_range()] != name {
                                    init_val = Some(self.expr_nullability(
                                        id,
                                        text,
                                        tree,
                                        body,
                                        val,
                                        &[],
                                        visited,
                                    )?);
                                }
                            } else {
                                init_val = Some(Nullability::Unknown);
                            }
                        }
                    }
                }
                "assignment_expression" => {
                    if let Some(lhs) = node.child_by_field_name("left").map(skip_parens_and_casts)
                        && lhs.kind() == "identifier"
                        && &text[lhs.byte_range()] == name
                    {
                        if let Some(rhs) = node.child_by_field_name("right") {
                            assigned_vals.push(self.expr_nullability(
                                id,
                                text,
                                tree,
                                body,
                                rhs,
                                &[],
                                visited,
                            )?);
                        } else {
                            assigned_vals.push(Nullability::Unknown);
                        }
                    }
                }
                _ => {}
            }
            let mut cursor = node.walk();
            for ch in node.named_children(&mut cursor) {
                stack.push(ch);
            }
        }
        if is_local && enclosing_guard_guarantees_nonnull(expr, body, name, text) {
            return Ok(Nullability::NotNull);
        }
        let Some(mut acc) = init_val else {
            return Ok(Nullability::Unknown);
        };
        for v in assigned_vals {
            acc = acc.merge(v);
        }
        Ok(acc)
    }

    fn is_known_nonnull_string_call(&self, id: SymbolId, text: &str, expr: Node<'_>) -> bool {
        let (Some(name), Some(receiver), Some(args)) = (
            expr.child_by_field_name("name"),
            expr.child_by_field_name("object"),
            expr.child_by_field_name("arguments"),
        ) else {
            return false;
        };
        let argc = named_children_vec(args).len();
        let mname = &text[name.byte_range()];
        let rec = skip_parens_and_casts(receiver);
        let rec_raw = text[rec.byte_range()].trim();
        // Well-known JDK `@NotNull` static factories & collection/string helpers
        // (`jdkAnnotations.jar`).
        if matches!(
            (rec_raw, mname, argc),
            ("Pattern" | "java.util.regex.Pattern", "compile", 1 | 2)
                | (
                    "Integer" | "java.lang.Integer" | "Long" | "java.lang.Long",
                    "toHexString" | "toOctalString" | "toBinaryString" | "toString",
                    1 | 2
                )
                | (
                    "String" | "java.lang.String",
                    "valueOf" | "format" | "join",
                    _
                )
                | ("Objects" | "java.util.Objects", "requireNonNull", 1 | 2)
        ) {
            return true;
        }
        if mname == "toArray" && argc <= 1 {
            return true;
        }
        let method_ok = matches!(
            (mname, argc),
            (
                "trim" | "toString" | "intern" | "strip" | "stripLeading" | "stripTrailing",
                0
            ) | ("toUpperCase" | "toLowerCase", 0 | 1)
                | ("substring", 1 | 2)
                | ("concat" | "repeat", 1)
                | ("replace" | "replaceAll" | "replaceFirst", 2)
        );
        if !method_ok {
            return false;
        }
        if rec.kind() == "string_literal" || rec.kind() == "text_block" {
            return true;
        }
        if rec.kind() == "method_invocation" {
            return self.is_known_nonnull_string_call(id, text, rec);
        }
        if rec.kind() == "identifier" {
            let var = &text[rec.byte_range()];
            let sym = self.db.symbol(id);
            return sym
                .params
                .iter()
                .any(|p| p.name == var && self.qualified(id, &p.ty) == "java.lang.String");
        }
        false
    }

    fn infer_contracts(
        &self,
        id: SymbolId,
        text: &str,
        tree: &Tree,
        body: Node<'_>,
        visited: &mut HashSet<SymbolId>,
    ) -> Result<Vec<Contract>> {
        let statements = block_statements(body);
        if statements.is_empty() {
            return Ok(Vec::new());
        }
        let sym = self.db.symbol(id);
        let params: Vec<&str> = sym.params.iter().map(|p| p.name.as_str()).collect();
        let prim_params: Vec<bool> = sym
            .params
            .iter()
            .map(|p| is_primitive_type(&p.ty))
            .collect();
        let bool_params: Vec<bool> = sym
            .params
            .iter()
            .map(|p| p.ty.trim() == "boolean")
            .collect();

        // Single-statement `Objects.requireNonNull(param, ...)` in void methods -> `null -> fail`.
        if statements.len() == 1
            && statements[0].kind() == "expression_statement"
            && let Some(expr) = statements[0].named_child(0).map(skip_parens_and_casts)
            && expr.kind() == "method_invocation"
            && is_objects_require_non_null(text, expr)
            && let Some(first_arg) = expr
                .child_by_field_name("arguments")
                .and_then(|a| named_children_vec(a).into_iter().next())
                .map(skip_parens_and_casts)
            && first_arg.kind() == "identifier"
            && let Some(pidx) = params
                .iter()
                .position(|&p| p == &text[first_arg.byte_range()])
            && !prim_params[pidx]
        {
            let mut constraints = vec![Constraint::Any; params.len()];
            constraints[pidx] = Constraint::Null;
            return Ok(vec![Contract {
                constraints,
                ret: RetVal::Fail,
            }]);
        }

        // Single-statement delegation (`ContractInferenceInterpreter.handleSingleStatement`).
        if statements.len() == 1
            && statements[0].kind() == "return_statement"
            && let Some(returned) = statements[0].named_child(0)
        {
            if literal_constraint(text, returned).is_some() {
                return Ok(Vec::new());
            }
            // Known JDK factory returning a fresh object (`Pattern.compile(...)` -> `-> new`).
            let ret_expr = skip_parens_and_casts(returned);
            if ret_expr.kind() == "method_invocation" && is_jdk_new_factory(text, ret_expr) {
                return Ok(vec![Contract {
                    constraints: vec![Constraint::Any; params.len()],
                    ret: RetVal::New,
                }]);
            }
            if let Some(delegated) =
                self.try_delegation(id, text, tree, returned, false, &params, visited)?
            {
                return Ok(delegated);
            }
        }

        let initial_states = vec![vec![Constraint::Any; params.len()]];
        let mut contracts = visit_statements(
            text,
            &params,
            &prim_params,
            &bool_params,
            initial_states,
            &statements,
        );
        if contracts.is_empty()
            && let Some(default_ret) = default_return_value(text, &params, &statements)
            && !matches!(default_ret, RetVal::Fail | RetVal::Any)
        {
            contracts.push(Contract {
                constraints: vec![Constraint::Any; params.len()],
                ret: default_ret,
            });
        }
        Ok(contracts)
    }

    #[allow(clippy::too_many_arguments)]
    fn try_delegation(
        &self,
        id: SymbolId,
        text: &str,
        tree: &Tree,
        mut expr: Node<'_>,
        mut negated: bool,
        caller_params: &[&str],
        visited: &mut HashSet<SymbolId>,
    ) -> Result<Option<Vec<Contract>>> {
        loop {
            match expr.kind() {
                "parenthesized_expression" => {
                    let Some(inner) = expr.named_child(0) else {
                        return Ok(None);
                    };
                    expr = inner;
                }
                "unary_expression" if text[expr.byte_range()].trim_start().starts_with('!') => {
                    let Some(inner) = expr.named_child(0) else {
                        return Ok(None);
                    };
                    negated = !negated;
                    expr = inner;
                }
                _ => break,
            }
        }
        if expr.kind() != "method_invocation" {
            return Ok(None);
        }
        let Some(callee) = self.resolve_same_file_or_owner_call(id, text, expr) else {
            return Ok(Some(Vec::new()));
        };
        if callee == id || visited.contains(&callee) {
            return Ok(Some(Vec::new()));
        }
        let Some(arg_list) = expr.child_by_field_name("arguments") else {
            return Ok(Some(Vec::new()));
        };
        let call_args = named_children_vec(arg_list);
        let callee_info = if callee.file == id.file {
            self.infer_symbol(callee, text, Some(tree), visited)?
        } else {
            let sub_text = self.db.files[callee.file as usize].checked_text(self.project)?;
            self.infer_symbol(callee, &sub_text, None, visited)?
        };
        let callee_contracts = callee_info
            .contract
            .as_deref()
            .map(parse_contracts_str)
            .unwrap_or_default();
        let mut out = Vec::new();
        for target in callee_contracts {
            if let Some(mapped) =
                convert_delegated_contract(text, caller_params, &call_args, &target, negated)
            {
                out.push(mapped);
            }
        }
        while out.last().is_some_and(|c| c.ret == RetVal::Any) {
            out.pop();
        }
        if callee_info.return_not_null && out.iter().all(|c| !c.is_trivial()) {
            out.push(Contract {
                constraints: vec![Constraint::Any; caller_params.len()],
                ret: RetVal::NotNull,
            });
        }
        Ok(Some(out))
    }

    fn resolve_same_file_or_owner_call(
        &self,
        caller: SymbolId,
        text: &str,
        call: Node<'_>,
    ) -> Option<SymbolId> {
        let name_node = call.child_by_field_name("name")?;
        let name = &text[name_node.byte_range()];
        let args = call
            .child_by_field_name("arguments")
            .map(named_children_vec)
            .unwrap_or_default();
        let owner = self.db.owner_type(caller)?;
        let owner_sym = self.db.symbol(owner);
        let owner_fqn = self.db.fqn(owner);

        // Determine target owner class from receiver (if any).
        let target_owner = match call.child_by_field_name("object") {
            None => owner,
            Some(recv) => {
                let raw = text[recv.byte_range()].trim();
                if raw == "this" || raw == owner_sym.name || raw == owner_fqn {
                    owner
                } else {
                    let fqn = self.target(caller, raw)?;
                    let [one] = self.db.types_named(&fqn) else {
                        return None;
                    };
                    *one
                }
            }
        };

        let candidates: Vec<SymbolId> = self
            .db
            .named(name)
            .iter()
            .copied()
            .filter(|&cand| {
                let s = self.db.symbol(cand);
                s.kind == Kind::Method
                    && self.db.owner_type(cand) == Some(target_owner)
                    && s.params.len() == args.len()
            })
            .collect();
        if candidates.len() == 1 {
            return Some(candidates[0]);
        }
        if candidates.is_empty() {
            return None;
        }
        // Disambiguate overloads with the same arity using argument expressions.
        let caller_sym = self.db.symbol(caller);
        let arg_types: Vec<Option<String>> = args
            .iter()
            .map(|&arg| {
                let a = skip_parens_and_casts(arg);
                match a.kind() {
                    "string_literal" | "text_block" => Some("java.lang.String".to_owned()),
                    "decimal_integer_literal"
                    | "hex_integer_literal"
                    | "octal_integer_literal"
                    | "binary_integer_literal" => Some("int".to_owned()),
                    "true" | "false" => Some("boolean".to_owned()),
                    "identifier" => {
                        let ident = &text[a.byte_range()];
                        caller_sym
                            .params
                            .iter()
                            .find(|p| p.name == ident)
                            .map(|p| self.qualified(caller, &p.ty))
                    }
                    "method_invocation" => wrapper_value_of_type(text, a),
                    _ => None,
                }
            })
            .collect();
        let mut best: Option<(usize, SymbolId)> = None;
        for cand in candidates {
            let s = self.db.symbol(cand);
            let mut score = 0usize;
            let mut compatible = true;
            for (arg_ty, param) in arg_types.iter().zip(&s.params) {
                let p_fqn = self.qualified(cand, &param.ty);
                if let Some(a_fqn) = arg_ty {
                    if *a_fqn == p_fqn {
                        score += 2;
                    } else if p_fqn == "java.lang.Object" && !is_primitive_type(a_fqn) {
                        score += 1;
                    } else {
                        compatible = false;
                        break;
                    }
                }
            }
            if compatible && best.is_none_or(|(b, _)| score > b) {
                best = Some((score, cand));
            }
        }
        best.map(|(_, id)| id)
    }
}

/// Faithful port of IDEA's `ParameterNullityInferenceKt.inferNotNullParameters`.
fn infer_not_null_parameters(
    text: &str,
    parameter_names: &[Option<&str>],
    body: Node<'_>,
) -> Vec<bool> {
    let mut can_be_nulls: HashSet<&str> = parameter_names.iter().flatten().copied().collect();
    if can_be_nulls.is_empty() {
        return vec![false; parameter_names.len()];
    }
    let mut not_nulls: HashSet<&str> = HashSet::new();
    let mut queue: VecDeque<Node<'_>> = block_statements(body).into_iter().collect();

    while let Some(node) = queue.pop_front() {
        if can_be_nulls.is_empty() {
            break;
        }
        match node.kind() {
            "line_comment" | "block_comment" => {}
            "expression_statement" => {
                if let Some(expr) = first_non_comment_child(node) {
                    queue.push_front(expr);
                }
            }
            "ternary_expression" => {
                if let Some(cond) = node.child_by_field_name("condition") {
                    queue.push_front(cond);
                }
            }
            "return_statement" => {
                queue.clear();
                if let Some(expr) = first_non_comment_child(node) {
                    queue.push_front(expr);
                }
            }
            "for_statement" => {
                queue.clear();
                if let Some(cond) = node.child_by_field_name("condition") {
                    queue.push_front(cond);
                    if let Some(init) = node.child_by_field_name("init") {
                        queue.push_front(init);
                    }
                } else {
                    push_children_reversed(&mut queue, node);
                }
            }
            "while_statement" => {
                queue.clear();
                let cond = node.child_by_field_name("condition").map(skip_parens);
                if cond.is_some_and(|c| c.kind() == "true") {
                    if let Some(b) = node.child_by_field_name("body") {
                        queue.push_front(b);
                    }
                } else if let Some(c) = cond {
                    dereference(text, c, &mut can_be_nulls, &mut not_nulls, &mut queue);
                }
            }
            "switch_expression" | "switch_statement" => {
                queue.clear();
                let has_null_case = switch_has_null_case(node);
                if let Some(cond) = node.child_by_field_name("condition") {
                    if has_null_case {
                        ignore_param(text, cond, &mut can_be_nulls);
                    } else {
                        dereference(text, cond, &mut can_be_nulls, &mut not_nulls, &mut queue);
                    }
                }
            }
            "if_statement" => {
                queue.clear();
                if let Some(cond) = node.child_by_field_name("condition") {
                    dereference(text, cond, &mut can_be_nulls, &mut not_nulls, &mut queue);
                }
            }
            "enhanced_for_statement" => {
                queue.clear();
                if let Some(val) = node.child_by_field_name("value") {
                    dereference(text, val, &mut can_be_nulls, &mut not_nulls, &mut queue);
                }
            }
            "throw_statement" => {
                queue.clear();
                if let Some(expr) = first_non_comment_child(node) {
                    dereference(text, expr, &mut can_be_nulls, &mut not_nulls, &mut queue);
                }
            }
            "binary_expression" => {
                let op = node
                    .child_by_field_name("operator")
                    .map(|n| &text[n.byte_range()]);
                if matches!(op, Some("&&" | "||")) {
                    if let Some(left) = node.child_by_field_name("left") {
                        queue.push_front(left);
                    }
                } else {
                    if let Some(right) = node.child_by_field_name("right") {
                        queue.push_front(right);
                    }
                    if let Some(left) = node.child_by_field_name("left") {
                        queue.push_front(left);
                    }
                }
            }
            "synchronized_statement" => {
                if let Some(b) = node.child_by_field_name("body") {
                    queue.push_front(b);
                }
                if let Some(lock) = node
                    .child_by_field_name("lock")
                    .or_else(|| node.named_child(0))
                {
                    dereference(text, lock, &mut can_be_nulls, &mut not_nulls, &mut queue);
                }
            }
            "block"
            | "local_variable_declaration"
            | "assert_statement"
            | "do_statement"
            | "resource_specification" => {
                push_children_reversed(&mut queue, node);
            }
            "variable_declarator" | "resource" => {
                if let Some(name) = node.child_by_field_name("name") {
                    can_be_nulls.remove(&text[name.byte_range()]);
                }
                if let Some(val) = node.child_by_field_name("value") {
                    queue.push_front(val);
                }
            }
            "argument_list" => {
                let args = named_children_vec(node);
                for &arg in &args {
                    ignore_param(text, arg, &mut can_be_nulls);
                }
                for &arg in args.iter().rev() {
                    queue.push_front(arg);
                }
            }
            "assignment_expression" => {
                if let Some(left) = node.child_by_field_name("left") {
                    ignore_param(text, left, &mut can_be_nulls);
                }
                if let Some(right) = node.child_by_field_name("right") {
                    queue.push_front(right);
                }
                if let Some(left) = node.child_by_field_name("left") {
                    queue.push_front(left);
                }
            }
            "array_access" => {
                if let Some(index) = node.child_by_field_name("index") {
                    dereference(text, index, &mut can_be_nulls, &mut not_nulls, &mut queue);
                }
                if let Some(array) = node.child_by_field_name("array") {
                    dereference(text, array, &mut can_be_nulls, &mut not_nulls, &mut queue);
                }
            }
            "field_access" => {
                if let Some(obj) = node.child_by_field_name("object") {
                    dereference(text, obj, &mut can_be_nulls, &mut not_nulls, &mut queue);
                }
            }
            "method_invocation" => {
                if let Some(args) = node.child_by_field_name("arguments") {
                    queue.push_front(args);
                }
                if let Some(obj) = node.child_by_field_name("object") {
                    dereference(text, obj, &mut can_be_nulls, &mut not_nulls, &mut queue);
                }
            }
            "method_reference" => {
                if let Some(recv) = first_non_comment_child(node) {
                    dereference(text, recv, &mut can_be_nulls, &mut not_nulls, &mut queue);
                }
            }
            "try_statement" | "try_with_resources_statement" => {
                queue.clear();
                if !try_catches_npe(text, node) {
                    if let Some(b) = node.child_by_field_name("body") {
                        queue.push_front(b);
                    }
                    if let Some(res) = node.child_by_field_name("resources") {
                        queue.push_front(res);
                    }
                }
            }
            "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration"
            | "lambda_expression"
            | "class_body" => {}
            "break_statement" | "continue_statement" | "labeled_statement" | "yield_statement" => {
                queue.clear();
            }
            "object_creation_expression" => {
                let mut cursor = node.walk();
                let children: Vec<_> = node
                    .named_children(&mut cursor)
                    .filter(|c| c.kind() != "class_body")
                    .collect();
                for child in children.into_iter().rev() {
                    queue.push_front(child);
                }
            }
            _ => {
                push_children_reversed(&mut queue, node);
            }
        }
    }

    parameter_names
        .iter()
        .map(|opt| opt.is_some_and(|name| not_nulls.contains(name)))
        .collect()
}

fn ignore_param(text: &str, expr: Node<'_>, can_be_nulls: &mut HashSet<&str>) {
    let stripped = skip_parens(expr);
    if stripped.kind() == "identifier" {
        can_be_nulls.remove(&text[stripped.byte_range()]);
    }
}

fn dereference<'s, 'tree>(
    text: &'s str,
    expr: Node<'tree>,
    can_be_nulls: &mut HashSet<&'s str>,
    not_nulls: &mut HashSet<&'s str>,
    queue: &mut VecDeque<Node<'tree>>,
) {
    let stripped = skip_parens(expr);
    if stripped.kind() == "identifier" {
        let name = &text[stripped.byte_range()];
        if can_be_nulls.remove(name) {
            not_nulls.insert(name);
        }
    } else {
        queue.push_front(stripped);
    }
}

fn try_catches_npe(text: &str, try_node: Node<'_>) -> bool {
    let mut cursor = try_node.walk();
    for child in try_node.named_children(&mut cursor) {
        if child.kind() != "catch_clause" {
            continue;
        }
        let mut c2 = child.walk();
        for sub in child.named_children(&mut c2) {
            if sub.kind() == "catch_formal_parameter" {
                let raw = &text[sub.byte_range()];
                if NPE_CATCHERS.iter().any(|k| {
                    raw.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '.')
                        .any(|tok| tok == *k)
                }) {
                    return true;
                }
            }
        }
    }
    false
}

fn switch_has_null_case(switch_node: Node<'_>) -> bool {
    let Some(body) = switch_node.child_by_field_name("body") else {
        return false;
    };
    let mut stack = vec![body];
    while let Some(n) = stack.pop() {
        if n.kind() == "switch_label" {
            let mut c = n.walk();
            for ch in n.named_children(&mut c) {
                if ch.kind() == "null_literal" {
                    return true;
                }
            }
            continue;
        }
        if matches!(
            n.kind(),
            "switch_block" | "switch_block_statement_group" | "switch_rule"
        ) {
            let mut c = n.walk();
            for ch in n.named_children(&mut c) {
                stack.push(ch);
            }
        }
    }
    false
}

fn skip_parens(mut node: Node<'_>) -> Node<'_> {
    while node.kind() == "parenthesized_expression" {
        let Some(inner) = node.named_child(0) else {
            break;
        };
        node = inner;
    }
    node
}

fn skip_parens_and_casts(mut node: Node<'_>) -> Node<'_> {
    loop {
        match node.kind() {
            "parenthesized_expression" => {
                let Some(inner) = node.named_child(0) else {
                    break;
                };
                node = inner;
            }
            "cast_expression" => {
                let Some(val) = node.child_by_field_name("value") else {
                    break;
                };
                node = val;
            }
            _ => break,
        }
    }
    node
}

fn first_non_comment_child(node: Node<'_>) -> Option<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .find(|c| !matches!(c.kind(), "line_comment" | "block_comment"))
}

fn block_statements(block: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = block.walk();
    block
        .named_children(&mut cursor)
        .filter(|c| !matches!(c.kind(), "line_comment" | "block_comment"))
        .collect()
}

fn named_children_vec(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter(|c| !matches!(c.kind(), "line_comment" | "block_comment"))
        .collect()
}

fn push_children_reversed<'tree>(queue: &mut VecDeque<Node<'tree>>, node: Node<'tree>) {
    let children = named_children_vec(node);
    for child in children.into_iter().rev() {
        queue.push_front(child);
    }
}

fn literal_constraint(text: &str, node: Node<'_>) -> Option<Constraint> {
    match skip_parens(node).kind() {
        "true" => Some(Constraint::True),
        "false" => Some(Constraint::False),
        "null_literal" => Some(Constraint::Null),
        "string_literal"
        | "text_block"
        | "decimal_integer_literal"
        | "hex_integer_literal"
        | "octal_integer_literal"
        | "binary_integer_literal"
        | "decimal_floating_point_literal"
        | "hex_floating_point_literal"
        | "character_literal" => {
            let _ = text;
            Some(Constraint::NotNull)
        }
        _ => None,
    }
}

fn resolve_param(text: &str, params: &[&str], node: Node<'_>) -> Option<usize> {
    let n = skip_parens(node);
    if n.kind() != "identifier" {
        return None;
    }
    let name = &text[n.byte_range()];
    params.iter().position(|p| *p == name)
}

fn with_constraint(
    state: &[Constraint],
    index: usize,
    constraint: Constraint,
) -> Option<Vec<Constraint>> {
    if state[index] == constraint {
        return Some(state.to_vec());
    }
    let neg = constraint.negate();
    if neg != constraint && state[index] == neg {
        return None;
    }
    let mut copy = state.to_vec();
    copy[index] = constraint;
    Some(copy)
}

fn antecedents_returning(contracts: &[Contract], ret: RetVal) -> Vec<Vec<Constraint>> {
    contracts
        .iter()
        .filter(|c| c.ret == ret)
        .map(|c| c.constraints.clone())
        .collect()
}

fn visit_statements(
    text: &str,
    params: &[&str],
    prim_params: &[bool],
    bool_params: &[bool],
    mut states: Vec<Vec<Constraint>>,
    statements: &[Node<'_>],
) -> Vec<Contract> {
    let mut out = Vec::new();
    for &stmt in statements {
        if states.is_empty() {
            break;
        }
        match stmt.kind() {
            "block" => {
                let inner = block_statements(stmt);
                out.extend(visit_statements(
                    text,
                    params,
                    prim_params,
                    bool_params,
                    states,
                    &inner,
                ));
                break;
            }
            "if_statement" => {
                let Some(cond) = stmt.child_by_field_name("condition") else {
                    break;
                };
                let cond_contracts =
                    visit_expr(text, params, prim_params, bool_params, &states, cond);
                let true_states = antecedents_returning(&cond_contracts, RetVal::True);
                let false_states = antecedents_returning(&cond_contracts, RetVal::False);
                if let Some(then_s) = stmt.child_by_field_name("consequence") {
                    out.extend(visit_statements(
                        text,
                        params,
                        prim_params,
                        bool_params,
                        true_states,
                        &[then_s],
                    ));
                }
                if let Some(else_s) = stmt.child_by_field_name("alternative") {
                    out.extend(visit_statements(
                        text,
                        params,
                        prim_params,
                        bool_params,
                        false_states,
                        &[else_s],
                    ));
                    break;
                }
                states = false_states;
            }
            "throw_statement" => {
                for s in states {
                    out.push(Contract {
                        constraints: s,
                        ret: RetVal::Fail,
                    });
                }
                break;
            }
            "return_statement" => {
                if let Some(expr) = first_non_comment_child(stmt) {
                    out.extend(visit_expr(
                        text,
                        params,
                        prim_params,
                        bool_params,
                        &states,
                        expr,
                    ));
                }
                break;
            }
            "local_variable_declaration" => {}
            _ => break,
        }
    }
    out
}

fn visit_expr(
    text: &str,
    params: &[&str],
    prim_params: &[bool],
    bool_params: &[bool],
    states: &[Vec<Constraint>],
    expr: Node<'_>,
) -> Vec<Contract> {
    if states.is_empty() || states.len() > 300 {
        return Vec::new();
    }
    let expr = skip_parens(expr);
    match expr.kind() {
        "binary_expression" => {
            let (Some(left), Some(op_n), Some(right)) = (
                expr.child_by_field_name("left"),
                expr.child_by_field_name("operator"),
                expr.child_by_field_name("right"),
            ) else {
                return Vec::new();
            };
            let op = &text[op_n.byte_range()];
            match op {
                "+" => states
                    .iter()
                    .map(|s| Contract {
                        constraints: s.clone(),
                        ret: RetVal::NotNull,
                    })
                    .collect(),
                "==" | "!=" => {
                    let eq = op == "==";
                    let (param, lit) = match (
                        resolve_param(text, params, left),
                        literal_constraint(text, right),
                    ) {
                        (Some(p), Some(l)) => (p, l),
                        _ => match (
                            resolve_param(text, params, right),
                            literal_constraint(text, left),
                        ) {
                            (Some(p), Some(l)) => (p, l),
                            _ => return Vec::new(),
                        },
                    };
                    let mut res = Vec::new();
                    for s in states {
                        if lit == Constraint::NotNull {
                            if !prim_params[param]
                                && let Some(ns) = with_constraint(s, param, Constraint::Null)
                            {
                                res.push(Contract {
                                    constraints: ns,
                                    ret: if eq { RetVal::False } else { RetVal::True },
                                });
                            }
                        } else {
                            if let Some(ns) = with_constraint(s, param, lit) {
                                res.push(Contract {
                                    constraints: ns,
                                    ret: if eq { RetVal::True } else { RetVal::False },
                                });
                            }
                            if let Some(ns) = with_constraint(s, param, lit.negate()) {
                                res.push(Contract {
                                    constraints: ns,
                                    ret: if eq { RetVal::False } else { RetVal::True },
                                });
                            }
                        }
                    }
                    res
                }
                "&&" | "||" => {
                    let break_val = if op == "&&" {
                        RetVal::False
                    } else {
                        RetVal::True
                    };
                    let cont_val = break_val.negate_bool();
                    let mut final_contracts = Vec::new();
                    let mut cur = states.to_vec();
                    for op_node in [left, right] {
                        let r = visit_expr(text, params, prim_params, bool_params, &cur, op_node);
                        final_contracts.extend(r.iter().filter(|c| c.ret == break_val).cloned());
                        cur = antecedents_returning(&r, cont_val);
                    }
                    for s in cur {
                        final_contracts.push(Contract {
                            constraints: s,
                            ret: cont_val,
                        });
                    }
                    final_contracts
                }
                _ => Vec::new(),
            }
        }
        "ternary_expression" => {
            let (Some(cond), Some(t), Some(f)) = (
                expr.child_by_field_name("condition"),
                expr.child_by_field_name("consequence"),
                expr.child_by_field_name("alternative"),
            ) else {
                return Vec::new();
            };
            let cc = visit_expr(text, params, prim_params, bool_params, states, cond);
            let mut out = visit_expr(
                text,
                params,
                prim_params,
                bool_params,
                &antecedents_returning(&cc, RetVal::True),
                t,
            );
            out.extend(visit_expr(
                text,
                params,
                prim_params,
                bool_params,
                &antecedents_returning(&cc, RetVal::False),
                f,
            ));
            out
        }
        "unary_expression" if text[expr.byte_range()].trim_start().starts_with('!') => {
            let Some(inner) = expr.named_child(0) else {
                return Vec::new();
            };
            visit_expr(text, params, prim_params, bool_params, states, inner)
                .into_iter()
                .map(|mut c| {
                    c.ret = c.ret.negate_bool();
                    c
                })
                .collect()
        }
        "instanceof_expression" => {
            let Some(left) = expr.child_by_field_name("left") else {
                return Vec::new();
            };
            let Some(p) = resolve_param(text, params, left) else {
                return Vec::new();
            };
            states
                .iter()
                .filter_map(|s| {
                    with_constraint(s, p, Constraint::Null).map(|ns| Contract {
                        constraints: ns,
                        ret: RetVal::False,
                    })
                })
                .collect()
        }
        "object_creation_expression" | "array_creation_expression" => states
            .iter()
            .map(|s| Contract {
                constraints: s.clone(),
                ret: RetVal::New,
            })
            .collect(),
        "this" => states
            .iter()
            .map(|s| Contract {
                constraints: s.clone(),
                ret: RetVal::This,
            })
            .collect(),
        "method_invocation" if is_jdk_nonnull_static_call(text, expr) => states
            .iter()
            .map(|s| Contract {
                constraints: s.clone(),
                ret: RetVal::NotNull,
            })
            .collect(),
        _ => {
            if let Some(lit) = literal_constraint(text, expr) {
                return states
                    .iter()
                    .map(|s| Contract {
                        constraints: s.clone(),
                        ret: lit.as_return(),
                    })
                    .collect();
            }
            if let Some(p) = resolve_param(text, params, expr) {
                let mut out = Vec::new();
                for s in states {
                    if matches!(
                        s[p],
                        Constraint::True | Constraint::False | Constraint::Null
                    ) {
                        out.push(Contract {
                            constraints: s.clone(),
                            ret: s[p].as_return(),
                        });
                    } else if bool_params[p] {
                        if let Some(ns) = with_constraint(s, p, Constraint::True) {
                            out.push(Contract {
                                constraints: ns,
                                ret: RetVal::True,
                            });
                        }
                        if let Some(ns) = with_constraint(s, p, Constraint::False) {
                            out.push(Contract {
                                constraints: ns,
                                ret: RetVal::False,
                            });
                        }
                    } else {
                        out.push(Contract {
                            constraints: s.clone(),
                            ret: RetVal::Param(p),
                        });
                    }
                }
                return out;
            }
            Vec::new()
        }
    }
}

fn default_return_value(text: &str, params: &[&str], statements: &[Node<'_>]) -> Option<RetVal> {
    let mut ret = RetVal::Fail;
    let mut assigned = vec![false; params.len()];
    let mut stack: Vec<Node<'_>> = statements.iter().rev().copied().collect();
    while let Some(node) = stack.pop() {
        match node.kind() {
            "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration"
            | "lambda_expression"
            | "class_body" => continue,
            "assignment_expression" | "update_expression" => {
                if let Some(lhs) = node
                    .child_by_field_name("left")
                    .or_else(|| node.named_child(0))
                    && let Some(idx) = resolve_param(text, params, skip_parens_and_casts(lhs))
                {
                    assigned[idx] = true;
                    if ret == RetVal::Param(idx) {
                        return Some(RetVal::Any);
                    }
                }
            }
            "return_statement" => {
                let cur = match first_non_comment_child(node).map(skip_parens) {
                    Some(e)
                        if matches!(
                            e.kind(),
                            "object_creation_expression" | "array_creation_expression"
                        ) =>
                    {
                        RetVal::New
                    }
                    Some(e) if e.kind() == "this" => RetVal::This,
                    Some(e) => match resolve_param(text, params, e) {
                        Some(idx) if !assigned[idx] => RetVal::Param(idx),
                        _ => RetVal::Any,
                    },
                    None => RetVal::Any,
                };
                if ret == RetVal::Fail {
                    ret = cur;
                } else if ret != cur {
                    return Some(RetVal::Any);
                }
            }
            _ => {}
        }
        let children = named_children_vec(node);
        for ch in children.into_iter().rev() {
            stack.push(ch);
        }
    }
    Some(ret)
}

fn post_process_contracts(
    mut contracts: Vec<Contract>,
    ret_is_prim: bool,
    nullability: Nullability,
    not_null_params: &[bool],
) -> Vec<Contract> {
    if !ret_is_prim {
        for c in &mut contracts {
            if c.ret.is_boolean() {
                c.ret = RetVal::NotNull;
            }
        }
    }
    // Collapse complementary clauses differing at a single position (e.g. `null -> !null` +
    // `!null -> !null` => `_ -> !null`), mirroring IDEA's contract simplification.
    let mut changed = true;
    while changed {
        changed = false;
        'outer: for i in 0..contracts.len() {
            for j in (i + 1)..contracts.len() {
                if contracts[i].ret != contracts[j].ret
                    || contracts[i].constraints.len() != contracts[j].constraints.len()
                {
                    continue;
                }
                let mut diff_pos = None;
                let mut can_merge = true;
                for (k, (&a, &b)) in contracts[i]
                    .constraints
                    .iter()
                    .zip(&contracts[j].constraints)
                    .enumerate()
                {
                    if a == b {
                        continue;
                    }
                    if diff_pos.is_none()
                        && matches!(
                            (a, b),
                            (Constraint::Null, Constraint::NotNull)
                                | (Constraint::NotNull, Constraint::Null)
                                | (Constraint::True, Constraint::False)
                                | (Constraint::False, Constraint::True)
                        )
                    {
                        diff_pos = Some(k);
                    } else {
                        can_merge = false;
                        break;
                    }
                }
                if can_merge && let Some(pos) = diff_pos {
                    contracts[i].constraints[pos] = Constraint::Any;
                    contracts.remove(j);
                    changed = true;
                    break 'outer;
                }
            }
        }
    }
    contracts.retain(|c| {
        for (i, &con) in c.constraints.iter().enumerate() {
            if con == Constraint::Null && not_null_params.get(i).copied().unwrap_or(false) {
                return false;
            }
        }
        if nullability == Nullability::NotNull && matches!(c.ret, RetVal::NotNull | RetVal::Null) {
            return false;
        }
        if nullability == Nullability::Nullable && c.ret.is_not_null() && c.is_trivial() {
            return false;
        }
        if ret_is_prim
            && matches!(
                c.ret,
                RetVal::New | RetVal::This | RetVal::NotNull | RetVal::Null
            )
        {
            return false;
        }
        true
    });
    contracts.truncate(10);
    contracts
}

fn convert_delegated_contract(
    text: &str,
    caller_params: &[&str],
    call_args: &[Node<'_>],
    target: &Contract,
    negated: bool,
) -> Option<Contract> {
    let mut answer = vec![Constraint::Any; caller_params.len()];
    for (i, &arg_constraint) in target.constraints.iter().enumerate() {
        if i >= call_args.len() {
            return None;
        }
        if arg_constraint == Constraint::Any {
            continue;
        }
        let arg = skip_parens(call_args[i]);
        if let Some(param_idx) = resolve_param(text, caller_params, arg) {
            answer = with_constraint(&answer, param_idx, arg_constraint)?;
        } else if literal_constraint(text, arg) != Some(arg_constraint) {
            return None;
        }
    }
    let ret = match target.ret {
        r if r.is_boolean() => {
            if negated {
                r.negate_bool()
            } else {
                r
            }
        }
        RetVal::Param(idx) => {
            let arg = *call_args.get(idx)?;
            if let Some(p) = resolve_param(text, caller_params, arg) {
                RetVal::Param(p)
            } else {
                literal_constraint(text, arg)?.as_return()
            }
        }
        other => other,
    };
    Some(Contract {
        constraints: answer,
        ret,
    })
}

fn parse_contracts_str(s: &str) -> Vec<Contract> {
    s.split(';')
        .filter_map(|part| {
            let (lhs, rhs) = part.split_once("->")?;
            let lhs = lhs.trim();
            let constraints = if lhs.is_empty() {
                Vec::new()
            } else {
                lhs.split(',')
                    .map(|c| match c.trim() {
                        "null" => Constraint::Null,
                        "!null" => Constraint::NotNull,
                        "true" => Constraint::True,
                        "false" => Constraint::False,
                        _ => Constraint::Any,
                    })
                    .collect()
            };
            let ret = match rhs.trim() {
                "fail" => RetVal::Fail,
                "new" => RetVal::New,
                "this" => RetVal::This,
                "!null" => RetVal::NotNull,
                "null" => RetVal::Null,
                "true" => RetVal::True,
                "false" => RetVal::False,
                other => other
                    .strip_prefix("param")
                    .and_then(|n| n.parse::<usize>().ok())
                    .and_then(|n| n.checked_sub(1))
                    .map_or(RetVal::Any, RetVal::Param),
            };
            Some(Contract { constraints, ret })
        })
        .collect()
}

/// Mirrors IDEA's `MethodReturnInferenceVisitor.findValueBeforeStatement` +
/// `findValueInExpression`: checks whether an enclosing `if`/`while`/`ternary`
/// condition guarantees `name` is non-null (via `name != null`, `name instanceof`,
/// or a guaranteed dereference like `name.foo()` / `name.field` / `name[i]`) and
/// `name` is not reassigned between the guard and `expr`.
fn enclosing_guard_guarantees_nonnull(
    expr: Node<'_>,
    body: Node<'_>,
    name: &str,
    text: &str,
) -> bool {
    let mut cur = expr;
    while let Some(parent) = cur.parent() {
        match parent.kind() {
            "block" => {
                if !is_reassigned_in_range(parent, expr.start_byte(), name, text) {
                    let mut c = parent.walk();
                    for stmt in parent.named_children(&mut c) {
                        if stmt.start_byte() >= cur.start_byte() {
                            break;
                        }
                        if stmt.kind() == "expression_statement"
                            && let Some(e) = stmt.named_child(0).map(skip_parens_and_casts)
                            && (stmt_requires_nonnull(e, name, text)
                                || expr_always_dereferences(e, name, text))
                        {
                            return true;
                        }
                    }
                }
            }
            "if_statement" => {
                if let Some(cond) = parent.child_by_field_name("condition") {
                    let in_then = parent
                        .child_by_field_name("consequence")
                        .is_some_and(|c| c.id() == cur.id());
                    let in_else = parent
                        .child_by_field_name("alternative")
                        .is_some_and(|a| a.id() == cur.id());
                    if in_then
                        && !is_reassigned_in_range(cur, expr.start_byte(), name, text)
                        && (cond_guarantees_nonnull(cond, name, text, false)
                            || cond_dereferences_var(cond, name, text))
                    {
                        return true;
                    }
                    if in_else
                        && !is_reassigned_in_range(cur, expr.start_byte(), name, text)
                        && cond_guarantees_nonnull(cond, name, text, true)
                    {
                        return true;
                    }
                }
            }
            "while_statement" => {
                if let Some(cond) = parent.child_by_field_name("condition")
                    && parent
                        .child_by_field_name("body")
                        .is_some_and(|b| b.id() == cur.id())
                    && !is_reassigned_in_range(cur, expr.start_byte(), name, text)
                    && cond_guarantees_nonnull(cond, name, text, false)
                {
                    return true;
                }
            }
            "ternary_expression" => {
                if let Some(cond) = parent.child_by_field_name("condition") {
                    let in_then = parent
                        .child_by_field_name("consequence")
                        .is_some_and(|c| c.id() == cur.id());
                    let in_else = parent
                        .child_by_field_name("alternative")
                        .is_some_and(|a| a.id() == cur.id());
                    if in_then && cond_guarantees_nonnull(cond, name, text, false) {
                        return true;
                    }
                    if in_else && cond_guarantees_nonnull(cond, name, text, true) {
                        return true;
                    }
                }
            }
            _ => {}
        }
        if parent.id() == body.id() {
            break;
        }
        cur = parent;
    }
    false
}

fn is_reassigned_in_range(root: Node<'_>, before_byte: usize, name: &str, text: &str) -> bool {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.start_byte() >= before_byte {
            continue;
        }
        if node.kind() == "assignment_expression"
            && let Some(lhs) = node.child_by_field_name("left").map(skip_parens_and_casts)
            && lhs.kind() == "identifier"
            && &text[lhs.byte_range()] == name
        {
            return true;
        }
        let mut c = node.walk();
        for ch in node.named_children(&mut c) {
            stack.push(ch);
        }
    }
    false
}

fn cond_guarantees_nonnull(cond: Node<'_>, name: &str, text: &str, negated: bool) -> bool {
    let cond = skip_parens_and_casts(cond);
    match cond.kind() {
        "unary_expression" => {
            let op = cond
                .child_by_field_name("operator")
                .map(|n| &text[n.byte_range()]);
            if op == Some("!")
                && let Some(inner) = cond.child_by_field_name("operand")
            {
                return cond_guarantees_nonnull(inner, name, text, !negated);
            }
            false
        }
        "binary_expression" => {
            let op = cond
                .child_by_field_name("operator")
                .map(|n| &text[n.byte_range()]);
            let (Some(l), Some(r)) = (
                cond.child_by_field_name("left").map(skip_parens_and_casts),
                cond.child_by_field_name("right").map(skip_parens_and_casts),
            ) else {
                return false;
            };
            match op {
                Some("&&") if !negated => {
                    cond_guarantees_nonnull(l, name, text, false)
                        || cond_guarantees_nonnull(r, name, text, false)
                }
                Some("||") if negated => {
                    cond_guarantees_nonnull(l, name, text, true)
                        || cond_guarantees_nonnull(r, name, text, true)
                }
                Some("!=") if !negated => is_var_null_pair(l, r, name, text),
                Some("==") if negated => is_var_null_pair(l, r, name, text),
                _ => false,
            }
        }
        "instanceof_expression" if !negated => cond
            .child_by_field_name("left")
            .map(skip_parens_and_casts)
            .is_some_and(|l| l.kind() == "identifier" && &text[l.byte_range()] == name),
        _ => false,
    }
}

fn is_var_null_pair(l: Node<'_>, r: Node<'_>, name: &str, text: &str) -> bool {
    (l.kind() == "identifier" && &text[l.byte_range()] == name && r.kind() == "null_literal")
        || (r.kind() == "identifier" && &text[r.byte_range()] == name && l.kind() == "null_literal")
}

/// Mirrors `MethodReturnInferenceVisitor.isDereferencedInside` for an `if` condition:
/// returns true if evaluating the condition to `true` necessarily dereferences `name`
/// without reassigning it.
fn cond_dereferences_var(cond: Node<'_>, name: &str, text: &str) -> bool {
    let cond = skip_parens_and_casts(cond);
    if is_reassigned_in_range(cond, cond.end_byte(), name, text) {
        return false;
    }
    match cond.kind() {
        "binary_expression" => {
            let op = cond
                .child_by_field_name("operator")
                .map(|n| &text[n.byte_range()]);
            let (Some(l), Some(r)) = (
                cond.child_by_field_name("left"),
                cond.child_by_field_name("right"),
            ) else {
                return false;
            };
            match op {
                Some("&&") => {
                    cond_dereferences_var(l, name, text) || cond_dereferences_var(r, name, text)
                }
                Some("||") => cond_dereferences_var(l, name, text),
                _ => {
                    expr_always_dereferences(l, name, text)
                        || expr_always_dereferences(r, name, text)
                }
            }
        }
        _ => expr_always_dereferences(cond, name, text),
    }
}

fn expr_always_dereferences(expr: Node<'_>, name: &str, text: &str) -> bool {
    let expr = skip_parens_and_casts(expr);
    match expr.kind() {
        "method_invocation" => {
            if let Some(obj) = expr
                .child_by_field_name("object")
                .map(skip_parens_and_casts)
            {
                if obj.kind() == "identifier" && &text[obj.byte_range()] == name {
                    return true;
                }
                if expr_always_dereferences(obj, name, text) {
                    return true;
                }
            }
            if let Some(args) = expr.child_by_field_name("arguments") {
                let mut c = args.walk();
                for ch in args.named_children(&mut c) {
                    if expr_always_dereferences(ch, name, text) {
                        return true;
                    }
                }
            }
            false
        }
        "field_access" => {
            if let Some(obj) = expr
                .child_by_field_name("object")
                .map(skip_parens_and_casts)
            {
                if obj.kind() == "identifier" && &text[obj.byte_range()] == name {
                    return true;
                }
                return expr_always_dereferences(obj, name, text);
            }
            false
        }
        "array_access" => {
            if let Some(arr) = expr.child_by_field_name("array").map(skip_parens_and_casts) {
                if arr.kind() == "identifier" && &text[arr.byte_range()] == name {
                    return true;
                }
                return expr_always_dereferences(arr, name, text);
            }
            false
        }
        "unary_expression" => expr
            .child_by_field_name("operand")
            .is_some_and(|op| expr_always_dereferences(op, name, text)),
        "binary_expression" => {
            let op = expr
                .child_by_field_name("operator")
                .map(|n| &text[n.byte_range()]);
            let (Some(l), Some(r)) = (
                expr.child_by_field_name("left"),
                expr.child_by_field_name("right"),
            ) else {
                return false;
            };
            match op {
                Some("&&" | "||") => expr_always_dereferences(l, name, text),
                _ => {
                    expr_always_dereferences(l, name, text)
                        || expr_always_dereferences(r, name, text)
                }
            }
        }
        _ => false,
    }
}

fn is_objects_require_non_null(text: &str, call: Node<'_>) -> bool {
    let Some(name) = call.child_by_field_name("name") else {
        return false;
    };
    if &text[name.byte_range()] != "requireNonNull" {
        return false;
    }
    match call.child_by_field_name("object") {
        None => true,
        Some(obj) => matches!(
            text[obj.byte_range()].trim(),
            "Objects" | "java.util.Objects"
        ),
    }
}

fn is_pure_objects_call(text: &str, call: Node<'_>) -> bool {
    let Some(name) = call.child_by_field_name("name") else {
        return false;
    };
    let mname = &text[name.byte_range()];
    if !matches!(
        mname,
        "requireNonNull" | "equals" | "hashCode" | "isNull" | "nonNull"
    ) {
        return false;
    }
    match call.child_by_field_name("object") {
        None => mname == "requireNonNull",
        Some(obj) => matches!(
            text[obj.byte_range()].trim(),
            "Objects" | "java.util.Objects"
        ),
    }
}

fn stmt_requires_nonnull(expr: Node<'_>, name: &str, text: &str) -> bool {
    if expr.kind() != "method_invocation" || !is_objects_require_non_null(text, expr) {
        return false;
    }
    expr.child_by_field_name("arguments")
        .and_then(|a| named_children_vec(a).into_iter().next())
        .map(skip_parens_and_casts)
        .is_some_and(|arg| arg.kind() == "identifier" && &text[arg.byte_range()] == name)
}

fn is_jdk_nonnull_static_call(text: &str, call: Node<'_>) -> bool {
    let Some(name) = call.child_by_field_name("name") else {
        return false;
    };
    let Some(obj) = call.child_by_field_name("object") else {
        return false;
    };
    matches!(
        (text[obj.byte_range()].trim(), &text[name.byte_range()]),
        (
            "IntStream"
                | "java.util.stream.IntStream"
                | "LongStream"
                | "java.util.stream.LongStream"
                | "DoubleStream"
                | "java.util.stream.DoubleStream"
                | "Stream"
                | "java.util.stream.Stream",
            "empty"
                | "of"
                | "ofNullable"
                | "concat"
                | "generate"
                | "iterate"
                | "range"
                | "rangeClosed"
                | "builder"
        ) | (
            "Optional" | "java.util.Optional" | "OptionalInt" | "OptionalLong" | "OptionalDouble",
            "empty" | "of" | "ofNullable"
        ) | (
            "Collections" | "java.util.Collections",
            "emptyList" | "emptySet" | "emptyMap" | "singleton" | "singletonList" | "singletonMap"
        )
    )
}

fn is_jdk_new_factory(text: &str, call: Node<'_>) -> bool {
    let Some(name) = call.child_by_field_name("name") else {
        return false;
    };
    let Some(obj) = call.child_by_field_name("object") else {
        return false;
    };
    matches!(
        (text[obj.byte_range()].trim(), &text[name.byte_range()]),
        ("Pattern" | "java.util.regex.Pattern", "compile")
    )
}

fn wrapper_value_of_type(text: &str, call: Node<'_>) -> Option<String> {
    let name = call.child_by_field_name("name")?;
    if &text[name.byte_range()] != "valueOf" {
        return None;
    }
    let obj = call.child_by_field_name("object")?;
    let cls = match text[obj.byte_range()].trim() {
        "Boolean" | "java.lang.Boolean" => "java.lang.Boolean",
        "Byte" | "java.lang.Byte" => "java.lang.Byte",
        "Short" | "java.lang.Short" => "java.lang.Short",
        "Character" | "java.lang.Character" => "java.lang.Character",
        "Integer" | "java.lang.Integer" => "java.lang.Integer",
        "Long" | "java.lang.Long" => "java.lang.Long",
        "Float" | "java.lang.Float" => "java.lang.Float",
        "Double" | "java.lang.Double" => "java.lang.Double",
        _ => return None,
    };
    Some(cls.to_owned())
}
