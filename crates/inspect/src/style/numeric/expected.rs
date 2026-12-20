//! Long contexts in ExpectedTypeUtils. Follow the nearest expression's
//! contract, not an enclosing assignment through an intermediate operator.
use super::{Context, same_operation};
use crate::{flow::children, source::constructor, style::boxing::param_type_at};
use rivo_java::SymbolId;
use rivo_syntax::Kind;
use tree_sitter::Node;

fn outer(mut node: Node<'_>) -> Node<'_> {
    while let Some(parent) = node.parent() {
        if parent.kind() != "parenthesized_expression" {
            break;
        }
        node = parent;
    }
    node
}

fn declared_long(declaration: Node<'_>, declarator: Node<'_>) -> bool {
    declaration.child_by_field_name("type").is_some_and(|t| {
        t.kind() == "integral_type" && t.child(0).is_some_and(|n| n.kind() == "long")
    }) && declarator.child_by_field_name("dimensions").is_none()
}

impl Context<'_, '_> {
    pub(super) fn expects_long(&mut self, node: Node<'_>) -> Option<bool> {
        let current = outer(node);
        let parent = current.parent()?;
        let field = |key: &str| parent.child_by_field_name(key);
        match parent.kind() {
            "variable_declarator" if field("value") == Some(current) => {
                Some(declared_long(parent.parent()?, parent))
            }
            "array_initializer" => self.array_element(parent),
            "assignment_expression" if field("right") == Some(current) => {
                let left = field("left")?;
                if field("operator")?.kind() == "=" {
                    Some(self.ty(left)? == "long")
                } else {
                    Some(self.promoted(left, None)? == "long")
                }
            }
            "ternary_expression" if field("condition") != Some(current) => {
                let yes = field("consequence")?;
                let no = field("alternative")?;
                Some(self.promoted(yes, Some(no))? == "long")
            }
            "unary_expression" => Some(self.ty(parent)? == "long"),
            "binary_expression" => self.operation(parent, current),
            "return_statement" | "lambda_expression" => self.return_value(parent),
            "argument_list" => self.argument(parent, current),
            "element_value_pair" if field("value") == Some(current) => {
                let name = &self.text[field("key")?.byte_range()];
                self.annotation_value(parent.parent()?.parent()?, name)
            }
            "annotation_argument_list" => self.annotation_value(parent.parent()?, "value"),
            // In particular the two-argument findExpectedType overload
            // leaves reportCasts off. Array indices have an int target.
            _ => None,
        }
    }

    fn declaration(&self, node: Node<'_>) -> Option<SymbolId> {
        let at = node.child_by_field_name("name")?.start_byte() as u32;
        self.r.db.target(self.file, at).ok().map(|d| d.symbol)
    }

    fn array_element(&mut self, mut init: Node<'_>) -> Option<bool> {
        let mut rank = 1;
        let mut owner = init.parent()?;
        while owner.kind() == "array_initializer" {
            rank += 1;
            init = owner;
            owner = init.parent()?;
        }
        let ty = match owner.kind() {
            "variable_declarator" => self.r.db.symbol(self.declaration(owner)?).ty.clone(),
            "array_creation_expression" => self.ty(owner)?,
            _ => return None,
        };
        let mut element = ty.as_str();
        for _ in 0..rank {
            element = element.strip_suffix("[]")?.trim_end();
        }
        Some(element == "long")
    }

    fn operation(&mut self, mut group: Node<'_>, current: Node<'_>) -> Option<bool> {
        let operator = group.child_by_field_name("operator")?.kind();
        if matches!(operator, "==" | "!=" | "<" | ">" | "<=" | ">=") {
            return self.comparison(group, matches!(operator, "==" | "!="));
        }
        while let Some(parent) = group.parent().filter(|p| same_operation(group, *p)) {
            group = parent;
        }
        if group.has_error() {
            return None;
        }
        match operator {
            "<<" | ">>" | ">>>" => Some(self.promoted(current, None)? == "long"),
            "+" | "-" | "*" | "/" | "%" | "&" | "|" | "^" => Some(self.ty(group)? == "long"),
            _ => None,
        }
    }

    fn comparison(&mut self, mut group: Node<'_>, equality: bool) -> Option<bool> {
        let left = group.child_by_field_name("left")?;
        let right = group.child_by_field_name("right")?;
        // A later operand of a flat equality can only expect boolean. For
        // relational operators ExpectedTypeUtils requires exactly two operands.
        if group.has_error() || same_operation(left, group) {
            return None;
        }
        // The direct parent of either of the first two operands is the
        // innermost comparison. Keep that pair, but require types for the
        // remaining operands before asking for numeric promotion.
        while let Some(parent) = group.parent().filter(|p| same_operation(group, *p)) {
            if !equality || parent.has_error() {
                return None;
            }
            self.ty(parent.child_by_field_name("right")?)?;
            group = parent;
        }
        Some(self.promoted(left, Some(right))? == "long")
    }

    fn return_value(&mut self, mut scope: Node<'_>) -> Option<bool> {
        loop {
            match scope.kind() {
                "method_declaration" => return Some(declared_long(scope, scope)),
                "lambda_expression" => {
                    let owner = std::iter::successors(scope.parent(), |n| n.parent())
                        .find_map(|n| match n.kind() {
                            "method_declaration"
                            | "constructor_declaration"
                            | "variable_declarator"
                            | "class_declaration" => self.declaration(n),
                            _ => None,
                        })
                        .map(|id| id.local);
                    let offset = scope.start_byte() as u32;
                    let output = self.r.functional_return_type(self.file, owner, offset)?;
                    return Some(output == "long");
                }
                "class_body" | "constructor_declaration" => return None,
                _ => scope = scope.parent()?,
            }
        }
    }

    fn argument(&mut self, list: Node<'_>, current: Node<'_>) -> Option<bool> {
        let pos = children(list).position(|n| n == current)?;
        let call = list.parent()?;
        let site = match call.kind() {
            "method_invocation" => {
                let name = call.child_by_field_name("name")?;
                if &self.text[name.byte_range()] == "assertEquals"
                    && children(list).any(|n| n != current && self.ty(n).as_deref() == Some("int"))
                {
                    return Some(false);
                }
                self.r
                    .db
                    .reference_at(self.file, name.start_byte() as u32)?
            }
            "object_creation_expression" => {
                constructor(self.r.db, self.file, call.child_by_field_name("type")?)?
            }
            "explicit_constructor_invocation" => {
                let caller = self.declaration(call.parent()?.parent()?)?;
                let target = self.r.constructor_delegate(caller)?;
                return Some(param_type_at(&self.r.db.symbol(target).params, pos) == "long");
            }
            _ => return None,
        };
        if let Some(def) = self.r.definition(site) {
            let method = self.r.db.symbol(def.symbol);
            return method
                .kind
                .callable()
                .then(|| param_type_at(&method.params, pos) == "long");
        }
        let method = self.r.api_method(site, None)?;
        if method.varargs && pos + 1 >= method.params.len() {
            // A scalar int expression cannot bind to the array parameter.
            return Some(method.params.last()? == "long[]");
        }
        Some(method.params.get(pos)? == "long")
    }

    fn annotation_value(&self, annotation: Node<'_>, name: &str) -> Option<bool> {
        let raw = &self.text[annotation.child_by_field_name("name")?.byte_range()];
        let owner = self.r.file_type(self.file, raw)?;
        if self.r.db.symbol(owner).kind != Kind::Annotation {
            return None;
        }
        let member =
            self.r.db.unit(owner.file).symbols.iter().find(|s| {
                s.owner == Some(owner.local) && s.kind == Kind::Method && s.name == name
            })?;
        Some(member.ty == "long")
    }
}
