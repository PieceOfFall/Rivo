//! Evaluate a bounded Java expression tree against a suspended frame.
//! Explicit evaluations can invoke JVM methods. Conditions and logpoints
//! restrict execution to operations that do not run application methods.
mod arrays;
mod classes;
mod places;
use super::{Binding, arithmetic};
use crate::vm::Vm;
use anyhow::{Context, Result, bail, ensure};
use rivo_core::Budget;
use rivo_jdwp::{Invocation, Value};
use rivo_syntax::{Lang, syntax_tree};
use tree_sitter::Node;

struct Eval<'a> {
    vm: &'a mut Vm,
    src: &'a str,
    thread: u64,
    index: u32,
    class: u64,
    invoke: bool,
    left: usize,
    array_budget: usize,
    locals: Option<&'a [Binding]>,
}
fn part<'a>(node: Node<'a>, field: &str) -> Result<Node<'a>> {
    node.child_by_field_name(field)
        .with_context(|| format!("Expected {field}"))
}
fn boolean(value: Value) -> Result<bool> {
    match value {
        Value::Bool(b) => Ok(b),
        _ => bail!("Expected a boolean expression"),
    }
}
fn literal(text: &str, base: u32, prefix: usize) -> Result<Value> {
    let digits = text[prefix..].replace('_', "");
    let long = digits.ends_with(['L', 'l']);
    let value = u64::from_str_radix(digits.trim_end_matches(['L', 'l']), base)?;
    if long || value > u32::MAX as u64 || base == 10 && value > i32::MAX as u64 {
        Ok(Value::Long(value as i64))
    } else {
        Ok(Value::Int(value as i32))
    }
}
impl Vm {
    pub(crate) fn evaluate_value(
        &mut self,
        thread: u64,
        index: u32,
        expression: &str,
        invoke: bool,
    ) -> Result<Value> {
        ensure!(expression.len() <= 16 * 1024, "Expression exceeds 16 KiB");
        let text = expression.trim();
        let prefix = "class Expression { Object run(){return ";
        let src = format!("{prefix}{text};}}}}");
        let tree = syntax_tree(Lang::Java, &src, &Budget::seconds(2))?;
        let root = tree.root_node();
        ensure!(
            !text.is_empty() && !root.has_error(),
            "Invalid Java expression"
        );
        let range = prefix.len()..prefix.len() + text.len();
        let node = root
            .named_descendant_for_byte_range(range.start, range.end)
            .context("Expected an expression")?;
        ensure!(
            node.byte_range() == range
                && node
                    .parent()
                    .is_some_and(|p| p.kind() == "return_statement"),
            "Provide exactly one expression"
        );
        let class = self.frame(thread, index)?.location.class;
        Eval {
            vm: self,
            src: &src,
            thread,
            index,
            class,
            invoke,
            left: 256,
            array_budget: 65536,
            locals: None,
        }
        .eval(node, 0)
    }
}

impl<'a> Eval<'a> {
    fn text(&self, node: Node<'_>) -> &'a str {
        &self.src[node.byte_range()]
    }
    fn eval(&mut self, node: Node<'_>, depth: usize) -> Result<Value> {
        ensure!(
            depth <= 32 && self.left > 0,
            "Expression exceeds the debugger evaluation budget"
        );
        self.left -= 1;
        let next = depth + 1;
        let text = self.text(node);
        match node.kind() {
            "identifier" | "this" | "field_access" | "array_access" => {
                Ok(self.place(node, depth)?.value)
            }
            "assignment_expression" | "update_expression" => self.update(node, next),
            "true" | "false" => Ok(Value::Bool(text == "true")),
            "null_literal" => Ok(Value::Object { tag: b'L', id: 0 }),
            "decimal_integer_literal" => literal(text, 10, 0),
            "hex_integer_literal" => literal(text, 16, 2),
            "octal_integer_literal" => literal(text, 8, 1),
            "binary_integer_literal" => literal(text, 2, 2),
            "decimal_floating_point_literal" => {
                let digits = text.trim_end_matches(['f', 'F', 'd', 'D']).replace('_', "");
                if text.ends_with(['f', 'F']) {
                    Ok(Value::Float(digits.parse()?))
                } else {
                    Ok(Value::Double(digits.parse()?))
                }
            }
            "character_literal" => {
                let raw = &text[1..text.len() - 1];
                let s = if raw == "\\'" {
                    "'".to_string()
                } else {
                    serde_json::from_str::<String>(&format!("\"{raw}\""))?
                };
                let mut chars = s.encode_utf16();
                let unit = chars.next().context("Empty character")?;
                ensure!(chars.next().is_none(), "Expected one UTF-16 unit");
                Ok(Value::Char(unit))
            }
            "string_literal" if self.locals.is_some() => {
                bail!("Automatic expressions cannot allocate strings")
            }
            "string_literal" => self
                .vm
                .wire
                .create_string(&serde_json::from_str::<String>(text)?),
            "parenthesized_expression" => {
                self.eval(node.named_child(0).context("Empty parentheses")?, next)
            }
            "cast_expression" => self.cast(node, next),
            "instanceof_expression" => self.instance_of(node, next),
            "class_literal" => self.class_literal(node),
            "object_creation_expression" => self.construct(node, next),
            "array_creation_expression" => self.new_array(node, next),
            "unary_expression" => {
                let x = self.eval(part(node, "operand")?, next)?;
                arithmetic::unary(self.text(part(node, "operator")?), x)
            }
            "binary_expression" => {
                let op = self.text(part(node, "operator")?);
                let x = self.eval(part(node, "left")?, next)?;
                if (op == "&&" && !boolean(x)?) || (op == "||" && boolean(x)?) {
                    return Ok(x);
                }
                let y = self.eval(part(node, "right")?, next)?;
                if op == "+" && (x.tag() == b's' || y.tag() == b's') {
                    ensure!(
                        self.locals.is_none(),
                        "Automatic expressions cannot allocate strings"
                    );
                    let joined = self.plain(x)? + &self.plain(y)?;
                    return self.vm.wire.create_string(&joined);
                }
                arithmetic::binary(x, op, y)
            }
            "ternary_expression" => {
                let test = self.eval(part(node, "condition")?, next)?;
                let side = if boolean(test)? {
                    "consequence"
                } else {
                    "alternative"
                };
                self.eval(part(node, side)?, next)
            }
            "method_invocation" => self.method(node, next),
            other => bail!("Unsupported expression element {other}"),
        }
    }
    fn plain(&mut self, value: Value) -> Result<String> {
        match value {
            Value::Object { tag: b's', id } if id != 0 => self.vm.wire.string_value(id),
            Value::Char(c) => Ok(char::from_u32(c.into())
                .unwrap_or(char::REPLACEMENT_CHARACTER)
                .to_string()),
            _ => self.vm.display(value),
        }
    }
    fn method(&mut self, node: Node<'_>, depth: usize) -> Result<Value> {
        ensure!(
            self.invoke,
            "Method calls require explicit expression evaluation"
        );
        let name = self.text(part(node, "name")?);
        let (object, class) = if let Some(receiver) = node.child_by_field_name("object") {
            match self.eval(receiver, depth) {
                Ok(value) => {
                    let id = value
                        .object()
                        .context("Expected non-null method receiver")?;
                    (Some(id), self.vm.wire.object_type(id)?.1)
                }
                Err(original) => (
                    None,
                    self.vm
                        .resolve_class(self.text(receiver), self.class)
                        .map_err(|_| original)?,
                ),
            }
        } else {
            let frame = self.vm.frame(self.thread, self.index)?;
            let this = if self.vm.method(frame.location)?.is_static() {
                None
            } else {
                self.vm.wire.this_object(self.thread, frame.id)?.object()
            };
            (this, self.class)
        };
        let args = self.arguments(node, depth)?;
        if name == "clone"
            && args.is_empty()
            && let Some(id) = object
            && self.vm.wire.signature(class)?.starts_with('[')
        {
            return self.clone_array(id, class);
        }
        let kind = object.map_or(Invocation::Static, Invocation::Instance);
        self.vm.call_method(self.thread, kind, class, name, &args)
    }
    fn arguments(&mut self, node: Node<'_>, depth: usize) -> Result<Vec<Value>> {
        let list = part(node, "arguments")?;
        let mut cursor = list.walk();
        list.named_children(&mut cursor)
            .filter(|n| !n.is_extra())
            .map(|arg| self.eval(arg, depth))
            .collect()
    }
}

impl Vm {
    pub(super) fn watch_binding(
        &mut self,
        text: &str,
        node: Node<'_>,
        locals: &[Binding],
    ) -> Result<Binding> {
        // Automatic expressions exclusively use pre-resolved frame values.
        // They cannot look up new classes or invoke application code.
        Eval {
            vm: self,
            src: text,
            thread: 0,
            index: 0,
            class: 0,
            invoke: false,
            left: 64,
            array_budget: 0,
            locals: Some(locals),
        }
        .place(node, 0)
    }
}
