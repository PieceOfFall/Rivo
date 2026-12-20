//! Syntax and binding checks piggyback on the existing Java tree walk.
mod annotations;
pub(super) mod boolean;
mod boxing;
mod casts;
mod conditions;
mod control;
mod declarations;
mod diamond;
mod field_local;
mod hashcode;
mod javadoc;
mod jumps;
mod lambda;
mod logging;
mod modifiers;
mod monitors;
mod numeric;
mod objects_equals;
mod optional;
mod rawtypes;
pub(super) mod regexp;
mod sizes;
mod static_init;
mod strings;
pub(super) mod unicode;
mod visibility;
mod wrapper;

use crate::{Collector, Severity, flow::children, source::unparen};
use anyhow::Result;
use rivo_classpath::CheckClasspath;
use rivo_java::Resolver;
use rivo_syntax::Operator;
use tree_sitter::Node;

const DUPLICATE: &str = "DuplicateCondition";
const FEW: &str = "SwitchStatementWithTooFewBranches";
const EMPTY: &str = "EmptyStatementBody";
const DEFAULT: &str = "DefaultNotLastCaseInSwitch";
const ARRAY: &str = "CStyleArrayDeclaration";
const MONITOR: &str = "SynchronizationOnLocalVariableOrMethodParameter";
const CHARACTERS: &str = "NonAsciiCharacters";

pub(super) struct Checks<'tree> {
    tree: &'tree tree_sitter::Tree,
    bitwise: bool,
    casts: bool,
    unchecked_cast: bool,
    use_hashcode: bool,
    objects_equals: bool,
    sizes: bool,
    strings: bool,
    jumps: bool,
    semicolon: bool,
    sync_body: bool,
    conditions: bool,
    switch: bool,
    empty: bool,
    monitors: bool,
    arrays: bool,
    characters: bool,
    unnecessary_modifier: bool,
    method_modifiers: bool,
    protected_member: bool,
    varargs: bool,
    field_may_be_final: bool,
    missing_serial: bool,
    diamond: bool,
    javadoc_decl: bool,
    javadoc_link: bool,
    javadoc_dangling: bool,
    javadoc_blank_lines: bool,
    javadoc_ref: bool,
    doc_links: Option<rivo_classpath::DocLinks>,
    field_can_be_local: bool,
    default_anno_param: bool,
    wrapper_primitive: bool,
    text_block: bool,
    string_repeat: bool,
    identical_branches: bool,
    rawtypes: bool,
    class_escapes: Option<visibility::Inspection>,
    lambda_block: bool,
    lambda_mref: bool,
    unnecessary_boxing: bool,
    unnecessary_unboxing: bool,
    empty_catch: bool,
    int_mul_to_long: bool,
    negative_hex: bool,
    optional_get: bool,
    logging_placeholders: bool,
    buffer_may_be_builder: bool,
    buffer_replaceable_by_string: bool,
    static_init_subclass: bool,
    level: Option<u16>,
    anno_defaults: annotations::DefaultsCache,
}

impl<'tree> Checks<'tree> {
    pub(super) fn new(
        report: &Collector<'_>,
        text: &str,
        level: Option<u16>,
        resolver: &Resolver<'_>,
        classpath: &CheckClasspath,
        file: u32,
        tree: &'tree tree_sitter::Tree,
    ) -> Option<Self> {
        let javadoc_ref = report
            .profile
            .level(javadoc::REFERENCE, Severity::Error)
            .is_some_and(|severity| severity >= report.minimum);
        if report.minimum == Severity::Error && !report
            .profile
            .promotes_warnings() && !javadoc_ref
            && resolver.db.unit(file).doc_references.is_empty()
        {
            return None;
        }
        let enabled = |id| {
            report
                .profile
                .level(id, Severity::Warning)
                .is_some_and(|severity| severity >= report.minimum)
        };
        Some(Self {
            tree,
            bitwise: enabled(numeric::BITWISE),
            casts: enabled(casts::RULE),
            unchecked_cast: enabled(casts::UNCHECKED),
            use_hashcode: enabled(hashcode::RULE),
            objects_equals: report
                .profile
                .level(objects_equals::RULE, Severity::WeakWarning)
                .is_some_and(|severity| severity >= report.minimum),
            strings: strings::RULES.into_iter().any(enabled),
            sizes: [sizes::RULE, sizes::EQUALITY, "ConstantValue"]
                .into_iter()
                .any(enabled),
            jumps: jumps::RULES.into_iter().any(enabled),
            semicolon: enabled("UnnecessarySemicolon"),
            sync_body: enabled("EmptySynchronizedStatement"),
            conditions: enabled(DUPLICATE) || enabled("ConstantValue"),
            switch: [FEW, EMPTY, DEFAULT].into_iter().any(enabled),
            empty: enabled(EMPTY),
            monitors: enabled(MONITOR),
            arrays: enabled(ARRAY),
            characters: enabled(CHARACTERS) && !text.is_ascii(),
            unnecessary_modifier: enabled(modifiers::UNNECESSARY_MODIFIER),
            method_modifiers: modifiers::METHOD_RULES.into_iter().any(enabled),
            protected_member: enabled(modifiers::PROTECTED_IN_FINAL),
            varargs: modifiers::VARARGS_RULES.into_iter().any(enabled),
            field_may_be_final: enabled(modifiers::FIELD_MAY_BE_FINAL),
            missing_serial: enabled(modifiers::MISSING_SERIAL),
            diamond: enabled(diamond::RULE),
            javadoc_decl: enabled(javadoc::DECLARATION),
            javadoc_link: enabled(javadoc::PLAIN_LINK),
            javadoc_dangling: enabled(javadoc::DANGLING),
            javadoc_blank_lines: enabled(javadoc::BLANK_LINES),
            javadoc_ref,
            doc_links: None,
            field_can_be_local: enabled(field_local::RULE),
            default_anno_param: enabled(annotations::RULE),
            wrapper_primitive: enabled(wrapper::RULE),
            text_block: enabled(strings::TEXT_BLOCK),
            string_repeat: enabled(strings::STRING_REPEAT),
            identical_branches: report
                .profile
                .level(control::IDENTICAL_BRANCHES, Severity::WeakWarning)
                .is_some_and(|severity| severity >= report.minimum),
            rawtypes: enabled(rawtypes::RULE),
            class_escapes: enabled(visibility::RULE)
                .then(|| visibility::Inspection::new(report, resolver, classpath, file, level)),
            lambda_block: enabled(lambda::BLOCK_TO_EXPR),
            lambda_mref: enabled(lambda::TO_METHOD_REF),
            unnecessary_boxing: enabled(boxing::BOXING),
            unnecessary_unboxing: enabled(boxing::UNBOXING),
            empty_catch: enabled(control::EMPTY_CATCH),
            int_mul_to_long: enabled(control::INT_MUL_TO_LONG),
            negative_hex: enabled(numeric::HEX),
            optional_get: enabled(optional::RULE),
            logging_placeholders: enabled(logging::RULE),
            buffer_may_be_builder: enabled(strings::BUFFER_MAY_BE_BUILDER),
            buffer_replaceable_by_string: enabled(strings::BUFFER_REPLACEABLE_BY_STRING),
            static_init_subclass: enabled(static_init::RULE),
            level,
            anno_defaults: Default::default(),
        })
    }

    pub(super) fn bitwise_operator(&self, node: Node<'_>) -> Option<Operator> {
        if !self.bitwise {
            return None;
        }
        let op = Operator::for_node(node)?;
        matches!(
            op,
            Operator::And
                | Operator::Or
                | Operator::Xor
                | Operator::Left
                | Operator::Right
                | Operator::UnsignedRight
        )
        .then_some(op)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn visit(
        &mut self,
        report: &mut Collector<'_>,
        resolver: &mut Resolver<'_>,
        classpath: &CheckClasspath,
        file: u32,
        node: Node<'_>,
        kind: &str,
        text: &str,
        group: Option<Operator>,
    ) -> Result<()> {
        if report.problems.len() >= 1000 {
            return Ok(());
        }
        if kind == "if_statement" {
            if self.conditions {
                conditions::check(report, resolver, file, node, text)?;
            }
            if self.identical_branches {
                control::identical_branches(report, node, text)?;
            }
        }
        match kind {
            "program" if self.negative_hex => {
                numeric::references(report, resolver, file, node, text)
            }
            "hex_integer_literal" if self.negative_hex => {
                numeric::literal(report, resolver, file, node, text)
            }
            "modifiers" if self.protected_member => {
                modifiers::protected(report, resolver, file, node, classpath)
            }
            "spread_parameter" if self.varargs => {
                modifiers::check_varargs(report, resolver, file, node, text, self.level)
            }
            "unary_expression" if self.bitwise => numeric::prefix(report, node, text),
            "binary_expression" => {
                if let Some(op) = group {
                    numeric::bitwise(
                        report,
                        resolver,
                        classpath,
                        file,
                        (node, op),
                        text,
                        self.tree,
                    )?;
                }
                if self.sizes {
                    sizes::check(report, resolver, file, node, text)?;
                }
                if self.strings {
                    strings::comparison(report, resolver, file, node, text)?;
                }
                if self.text_block {
                    strings::text_block(report, node, text, self.level)?;
                }
                if self.int_mul_to_long {
                    control::int_mul_to_long(report, resolver, file, node, text)?;
                }
                Ok(())
            }
            "ternary_expression" if self.objects_equals => {
                objects_equals::check_ternary(report, node, text, self.level)
            }
            "cast_expression" if self.use_hashcode => {
                hashcode::check_cast(report, resolver, file, node, text, self.level)
            }
            "catch_clause" if self.empty_catch => control::empty_catch(report, node, text),
            "local_variable_declaration"
                if self.buffer_may_be_builder || self.buffer_replaceable_by_string =>
            {
                strings::check_local_buffer(
                    report,
                    node,
                    text,
                    self.buffer_may_be_builder,
                    self.buffer_replaceable_by_string,
                )
            }
            "annotation" if self.default_anno_param => annotations::check(
                report,
                resolver,
                classpath,
                &mut self.anno_defaults,
                file,
                node,
                text,
            ),
            "for_statement" => {
                if self.empty {
                    control::empty_body(report, node)?;
                }
                if self.string_repeat {
                    strings::string_repeat(report, resolver, file, node, text, self.level)?;
                }
                Ok(())
            }
            "object_creation_expression" => {
                if self.strings {
                    strings::constructor(report, resolver, file, node, text)?;
                }
                if self.diamond {
                    diamond::check(report, resolver, file, node, text, self.level)?;
                }
                Ok(())
            }
            "lambda_expression" if self.lambda_block || self.lambda_mref => {
                lambda::check(report, node, text, self.lambda_block, self.lambda_mref)
            }
            "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration"
            | "annotation_type_declaration"
                if self.unnecessary_modifier || self.field_can_be_local =>
            {
                if self.unnecessary_modifier {
                    modifiers::check_type(report, node, kind, text, self.level)?;
                }
                if self.field_can_be_local
                    && matches!(kind, "class_declaration" | "enum_declaration")
                {
                    field_local::check_class(report, resolver, file, node, text)?;
                }
                Ok(())
            }
            "method_declaration"
            | "constructor_declaration"
            | "annotation_type_element_declaration"
                if self.unnecessary_modifier
                    || self.method_modifiers
                    || self.wrapper_primitive
                    || self.class_escapes.is_some() =>
            {
                if self.unnecessary_modifier || self.method_modifiers {
                    modifiers::check_method(report, resolver, file, node, text, self,
                    )?;
                }
                if let Some(check) = &self.class_escapes {
                    check.member(report, resolver, classpath, node, text)?;
                }
                if self.wrapper_primitive
                    && kind != "annotation_type_element_declaration"
                    && let Some(body) = node.child_by_field_name("body")
                {
                    let ret_prim = if kind == "method_declaration" {
                        node.child_by_field_name("type")
                            .map(|t| wrapper::is_primitive_name(&text[t.byte_range()]))
                    } else {
                        None
                    };
                    wrapper::check_body(report, resolver, file, body, ret_prim, text)?;
                }
                Ok(())
            }
            "field_declaration" | "constant_declaration"
                if self.unnecessary_modifier
                    || self.field_may_be_final
                    || self.missing_serial
                    || self.class_escapes.is_some()
                    || self.static_init_subclass =>
            {
                if self.unnecessary_modifier || self.protected_member
                    || self.field_may_be_final || self.missing_serial {
                    modifiers::check_field(
                        report,
                        resolver,
                        file,
                        node,
                        kind,
                        text,
                        self.level,
                        self.unnecessary_modifier,
                        self.field_may_be_final,
                        self.missing_serial,
                    )?;
                }
                if let Some(check) = &self.class_escapes {
                    check.member(report, resolver, classpath, node, text)?;
                }
                if self.static_init_subclass && kind == "field_declaration" {
                    static_init::check_static_scope(report, resolver, file, node, text)?;
                }
                Ok(())
            }
            "static_initializer" if self.static_init_subclass => {
                static_init::check_static_scope(report, resolver, file, node, text)
            }
            "block_comment"
                if self.javadoc_decl
                    || self.javadoc_link
                    || self.javadoc_dangling
                    || self.javadoc_blank_lines
                    || self.javadoc_ref || !resolver.db.unit(file).doc_references.is_empty() =>
            {
                javadoc::check_comment(report, resolver, classpath, file, node, text, self)
            }
            "method_invocation"
                if self.strings
                    || self.unnecessary_boxing
                    || self.unnecessary_unboxing
                    || self.optional_get
                    || self.logging_placeholders =>
            {
                if self.strings {
                    strings::method(report, resolver, file, node, text)?;
                }
                if self.unnecessary_boxing || self.unnecessary_unboxing {
                    boxing::check_invocation(
                        report,
                        resolver,
                        file,
                        node,
                        text,
                        self.level,
                        self.unnecessary_boxing,
                        self.unnecessary_unboxing,
                    )?;
                }
                if self.optional_get {
                    optional::check(report, resolver, file, node, text)?;
                }
                if self.logging_placeholders {
                    logging::check(report, resolver, file, node, text)?;
                }
                Ok(())
            }
            "block" | "constructor_body" | "switch_block_statement_group" if self.semicolon => {
                let punctuation = if kind == "switch_block_statement_group" {
                    1
                } else {
                    2
                };
                if node.child_count() > node.named_child_count() + punctuation {
                    control::extra_semicolons(report, node)?;
                }
                Ok(())
            }
            "return_statement" if self.jumps => jumps::terminal_return(report, node),
            "continue_statement" | "break_statement" if self.jumps => {
                jumps::check(report, node, text)
            }
            "switch_expression" if self.switch => control::switch(report, node),
            "if_statement" | "while_statement" | "do_statement" | "enhanced_for_statement"
                if self.empty =>
            {
                control::empty_body(report, node)
            }
            "dimensions" if self.arrays => declarations::array(report, node, text),
            "synchronized_statement" if self.monitors || self.sync_body => {
                if self.sync_body
                    && let Some(body) = node.child_by_field_name("body")
                    && children(body).next().is_none()
                {
                    warn(
                        report,
                        node.start_byte(),
                        "EmptySynchronizedStatement",
                        "Empty 'synchronized' statement".into(),
                    )?;
                }
                if !self.monitors {
                    return Ok(());
                }
                monitors::check(report, resolver, file, node, text)
            }
            "type_identifier" if self.characters || self.rawtypes => {
                if self.characters {
                    declarations::identifier(report, node, text)?;
                }
                if self.rawtypes {
                    rawtypes::check(report, resolver, file, node, text, self.level)?;
                }
                Ok(())
            }
            "scoped_type_identifier" if self.rawtypes => {
                rawtypes::check(report, resolver, file, node, text, self.level)
            }
            "identifier" if self.characters => declarations::identifier(report, node, text),
            _ => Ok(()),
        }
    }
}

fn warn(
    report: &mut Collector<'_>,
    offset: usize,
    rule: &str,
    description: String,
) -> Result<()> {
    if !report.suppressed(offset, rule) {
        let position = report.lines.position(offset)?;
        let level = if matches!(
            rule,
            sizes::EQUALITY | control::IDENTICAL_BRANCHES | objects_equals::RULE
        ) {
            Severity::WeakWarning
        } else {
            Severity::Warning
        };
        report.add(position, level, Some(rule), description);
    }
    Ok(())
}

// ProblemDescriptorUtil.extractHighlightedText counts Java UTF-16 units
// before collapsing whitespace in the selected source range.
fn highlighted(text: &str) -> String {
    let mut units = text.encode_utf16();
    let mut label = String::from_utf16_lossy(&units.by_ref().take(100).collect::<Vec<_>>());
    if units.next().is_some() {
        label.push_str("...");
    }
    label
        .split([' ', '\t', '\n'])
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
