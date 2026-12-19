//! Java inspection IDs can have aliases that differ from the configured rule.
use tree_sitter::Node;

pub(super) fn matches(part: &str, id: &str) -> bool {
    // IDEA registers this profile key with a different suppression ID.
    let suppression_id = match id {
        "IgnoreResultOfCall" => "ResultOfMethodCallIgnored",
        "EmptyStatementBody" => "StatementWithEmptyBody",
        "Deprecation" => "deprecation",
        "UnnecessaryReturn" => "UnnecessaryReturnStatement",
        "UNCHECKED_WARNING" | "SafeVarargsDetector" => "unchecked",
        "UnusedDeclaration" => "unused",
        other => other,
    };
    part == suppression_id
        || part.eq_ignore_ascii_case("all")
        || (part == "ConstantConditions" && matches!(id, "DataFlowIssue" | "ConstantValue"))
        || (part == "unused" && matches!(id, "UnusedReturnValue" | "FieldCanBeLocal"))
}

fn suppresses(annotation: Node<'_>, text: &str, id: &str) -> bool {
    if annotation.kind() != "annotation"
        || annotation.child_by_field_name("name").is_none_or(|n| {
            !matches!(
                &text[n.byte_range()],
                "SuppressWarnings" | "java.lang.SuppressWarnings"
            )
        })
    {
        return false;
    }
    let Some(args) = annotation.child_by_field_name("arguments") else {
        return false;
    };
    let mut cursor = args.walk();
    // Accept literal annotation elements, including value={...}. Do not
    // interpret expressions, comments or annotations on another declaration.
    for _ in 0..1024 {
        let node = cursor.node();
        if node.kind() == "string_literal" {
            if let Some(raw) = text[node.byte_range()]
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                && matches(raw, id)
            {
                return true;
            }
        } else if matches!(
            node.kind(),
            "annotation_argument_list" | "element_value_pair" | "element_value_array_initializer"
        ) && cursor.goto_first_child()
        {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return false;
            }
        }
    }
    false
}

pub(super) fn java(scope: Node<'_>, text: &str, byte: usize, id: &str) -> bool {
    let mut current = scope.descendant_for_byte_range(byte, byte.saturating_add(1));
    for _ in 0..128 {
        let Some(node) = current else { break };
        if matches!(
            node.kind(),
            "method_declaration"
                | "constructor_declaration"
                | "compact_constructor_declaration"
                | "class_declaration"
                | "enum_declaration"
                | "interface_declaration"
                | "record_declaration"
                | "local_variable_declaration"
                | "field_declaration"
                | "constant_declaration"
                | "formal_parameter"
        ) && let Some(modifiers) = node.named_child(0).filter(|n| n.kind() == "modifiers")
            && modifiers
                .named_children(&mut modifiers.walk())
                .any(|n| suppresses(n, text, id))
        {
            return true;
        }
        current = node.parent();
    }
    false
}

/// A Java suppression comment belongs to the following syntactic construct.
/// Several statements can share a physical line, or one can span many lines.
#[derive(Default)]
pub(super) struct Comments(Vec<(std::ops::Range<usize>, String)>);

impl Comments {
    pub(super) fn collect(
        root: Node<'_>,
        text: &str,
        budget: &rivo_core::Budget,
    ) -> anyhow::Result<Self> {
        let mut scopes = Vec::new();
        const PREFIX: &str = "//noinspection";
        for (offset, _) in text.match_indices(PREFIX) {
            budget.check()?;
            let Some(comment) = root
                .descendant_for_byte_range(offset, offset + PREFIX.len())
                .filter(|n| n.kind() == "line_comment" && n.start_byte() == offset)
            else {
                continue;
            };
            let Some(target) = comment.next_named_sibling() else {
                continue;
            };
            scopes.push((
                target.byte_range(),
                text[offset + PREFIX.len()..comment.end_byte()].to_owned(),
            ));
        }
        Ok(Self(scopes))
    }

    pub(super) fn covers(
        &self,
        lines: &rivo_core::Lines<'_>,
        pos: rivo_core::Position,
        id: &str,
    ) -> bool {
        if self.0.is_empty() {
            return false;
        }
        let Ok(byte) = lines.offset(pos) else {
            return false;
        };
        self.0
            .iter()
            .take_while(|(range, _)| range.start <= byte)
            .any(|(range, list)| range.contains(&byte) && contains(list, id))
    }
}

pub(super) fn contains(list: &str, id: &str) -> bool {
    list.split([',', ' ', '\t']).any(|part| matches(part, id))
}
