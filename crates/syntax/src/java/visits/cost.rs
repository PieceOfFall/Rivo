//! Count Java PSI children without retaining a second syntax tree.
//! Tree-sitter exposes anonymous tokens but folds whitespace into gaps.
//! JavaStubPsiElement.getChildren also emits empty lists and type wrappers.
use tree_sitter::Node;

fn missing(node: Node<'_>, kind: &str) -> u32 {
    u32::from(!node.children(&mut node.walk()).any(|n| n.kind() == kind))
}

fn type_wrapper(parent: &str) -> u32 {
    u32::from(!matches!(
        parent,
        "superclass"
            | "super_interfaces"
            | "type_list"
            | "throws"
            | "type_bound"
            | "scoped_type_identifier"
            | "generic_type"
            | "object_creation_expression"
            | "permits"
            | "catch_type"
    ))
}

fn identifier(parent: &str) -> u32 {
    match parent {
        // An expression reference contains a reference parameter list,
        // even in source that doesn't specify any type arguments.
        "method_invocation"
        | "field_access"
        | "argument_list"
        | "return_statement"
        | "throw_statement"
        | "expression_statement"
        | "binary_expression"
        | "update_expression"
        | "unary_expression"
        | "assignment_expression"
        | "parenthesized_expression"
        | "ternary_expression"
        | "array_access"
        | "marker_annotation"
        | "annotation"
        | "scoped_identifier" => 3,
        _ => 1,
    }
}

/// Count the elements introduced by the production itself. Each concrete
/// child and each gap between two tokens is visited separately by the cursor.
pub(super) fn nodes(node: Node<'_>, parent: &str, source: &str) -> u32 {
    match node.kind() {
        "line_comment" => super::doc::line(node, source),
        "block_comment" => super::doc::nodes(&source[node.byte_range()]),
        "class_declaration"
        | "interface_declaration"
        | "enum_declaration"
        | "record_declaration"
        | "annotation_type_declaration" => {
            1 + missing(node, "modifiers")
                + missing(node, "type_parameters")
                + missing(node, "superclass")
                + missing(node, "super_interfaces")
        }
        "class_body" if matches!(parent, "object_creation_expression" | "enum_constant") => 1,
        "@interface" => 2, // separate '@' and 'interface' tokens
        "annotation_type_element_declaration" => {
            // Parameter list delimiters are direct children of this tree-sitter node.
            1 + missing(node, "modifiers")
                + missing(node, "type_parameters")
                + missing(node, "throws")
                + missing(node, "formal_parameters")
        }
        "class_body"
        | "annotation_type_body"
        | "interface_body"
        | "enum_body"
        | "enum_body_declarations"
        | "type_list"
        | "scoped_identifier" => 0,
        "method_declaration" | "constructor_declaration" | "compact_constructor_declaration" => {
            1 + missing(node, "modifiers") + missing(node, "type_parameters")
        }
        // The throws list follows parameter declarations and precedes the body.
        "block" | "constructor_body" | ";"
            if matches!(
                parent,
                "method_declaration"
                    | "constructor_declaration"
                    | "compact_constructor_declaration"
            ) =>
        {
            1 + node.parent().map_or(0, |owner| missing(owner, "throws"))
        }
        "formal_parameter" | "catch_formal_parameter" | "spread_parameter" => {
            1 + missing(node, "modifiers")
        }
        "enum_constant" => 1 + missing(node, "modifiers") + missing(node, "argument_list"),
        // Each variable_declarator introduces its own PSI field. The type
        // and modifiers only occur on the first field of the group.
        "field_declaration" | "constant_declaration" => missing(node, "modifiers"),
        "local_variable_declaration" => 1 + missing(node, "modifiers"),
        "marker_annotation" => 2,
        "annotation_argument_list" => {
            1 + u32::from(node.named_child_count() > 0 && missing(node, "element_value_pair") != 0)
        }
        // Parentheses around the condition belong to the statement.
        "parenthesized_expression"
            if matches!(
                parent,
                "if_statement"
                    | "while_statement"
                    | "do_statement"
                    | "switch_expression"
                    | "synchronized_statement"
            ) =>
        {
            0
        }
        "block"
            if matches!(
                parent,
                "for_statement"
                    | "enhanced_for_statement"
                    | "if_statement"
                    | "while_statement"
                    | "do_statement"
                    | "block"
            ) =>
        {
            2
        }
        "update_expression" | "assignment_expression" | "method_invocation"
            if parent == "for_statement" =>
        {
            2
        }
        "this" | "super" => 3,
        "object_creation_expression" => 1 + missing(node, "type_arguments"),
        // A field access is a reference expression. Its two identifiers
        // introduce the corresponding reference nodes and parameter lists.
        "field_access" => 0,
        "type_parameter" => 1 + missing(node, "type_bound"),
        "type_identifier" if parent == "type_parameter" => 1,
        "identifier"
            if parent == "variable_declarator"
                && node.parent().and_then(|p| p.child_by_field_name("value")) == Some(node) =>
        {
            3
        }
        "identifier" => identifier(parent),
        "type_identifier" => 2 + u32::from(parent != "generic_type") + type_wrapper(parent),
        // A qualified generic replaces its final empty reference list
        // with the explicit type arguments. The type element belongs
        // only to the outermost production.
        "type_arguments"
            if parent == "generic_type"
                && node
                    .prev_named_sibling()
                    .is_some_and(|n| n.kind() == "scoped_type_identifier") =>
        {
            0
        }
        "scoped_type_identifier" | "generic_type" => type_wrapper(parent),
        "void_type" | "boolean_type" => 2,
        "decimal_integer_literal"
        | "hex_integer_literal"
        | "octal_integer_literal"
        | "binary_integer_literal"
        | "decimal_floating_point_literal"
        | "hex_floating_point_literal"
        | "true"
        | "false"
        | "null_literal"
        | "character_literal" => 2,
        "string_literal" => 2,
        "dimensions" => 0,
        "array_type" => 1,
        _ => 1,
    }
}
