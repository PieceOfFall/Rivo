//! Two source edits and their coordinate transform. Keep the selected tokens
//! byte for byte, recording the new start of each reindented line for rebinding.
use super::{
    Selection,
    flow::{Flow, Output},
};
use crate::Stop;
use anyhow::Result;
use std::ops::Range;

pub(super) struct Edit {
    pub text: String,
    pub call: usize,
    pub arguments: Vec<usize>,
    pub declaration: Option<usize>,
    pub helper: usize,
    pub returned: Option<usize>,
    lines: Vec<(usize, usize)>,
    selection: Range<usize>,
    call_end: usize,
    tail: (usize, usize),
}

impl Edit {
    pub fn offset(&self, byte: u32) -> u32 {
        let at = byte as usize;
        let (old, new) = if at < self.selection.start {
            return byte;
        } else if self.selection.contains(&at) {
            self.lines[self.lines.partition_point(|(start, _)| *start <= at) - 1]
        } else if at < self.tail.0 {
            (self.selection.end, self.call_end)
        } else {
            self.tail
        };
        (new + (at - old)) as u32
    }
}

fn leading(text: &str, at: usize) -> &str {
    let line = text[..at].rsplit('\n').next().unwrap_or_default();
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

impl Selection<'_, '_> {
    pub(super) fn render(&self, flow: &Flow) -> Result<Edit> {
        let method = self.db.symbol(self.method);
        let owner = self
            .db
            .owner_type(self.method)
            .expect("validated class method");
        let class = self.db.symbol(owner);
        let src = self.source;
        let nl = if src.contains("\r\n") { "\r\n" } else { "\n" };
        let class_indent = leading(src, class.extent.start as usize);
        let indent = leading(src, self.node.start_byte());
        let spaces = indent
            .strip_prefix(class_indent)
            .filter(|s| !s.is_empty())
            .unwrap_or("    ");
        let member = if indent.len() > class_indent.len() {
            indent.to_owned()
        } else {
            format!("{class_indent}{spaces}")
        };
        let body = format!("{member}{spaces}");
        let selection = self.range.clone();
        let mut text = String::with_capacity(src.len() + 512);
        text.push_str(&src[..selection.start]);
        let mut declaration = None;
        match &flow.output {
            Output::Declaration(v) => {
                let local = self.db.symbol(v.def.symbol);
                if !local.annotations.is_empty() {
                    return Err(Stop::new(
                        "unsupported_scope",
                        "Annotated local results need a manual declaration.",
                    )
                    .into());
                }
                if local.has_flag("final") {
                    text.push_str("final ");
                }
                text.push_str(&v.ty);
                text.push(' ');
                declaration = Some(text.len());
                text.push_str(&v.name);
                text.push_str(" = ");
            }
            Output::Assignment(v) => {
                text.push_str(&v.name);
                text.push_str(" = ");
            }
            Output::Return { ty } if ty != "void" => text.push_str("return "),
            _ => {}
        }
        if !method.type_params.is_empty() {
            let qualifier = if method.has_flag("static") {
                class.name.as_str()
            } else {
                "this"
            };
            text.push_str(&format!("{qualifier}.<{}>", method.type_params.join(", ")));
        }
        let call = text.len();
        text.push_str(self.name);
        text.push('(');
        let mut arguments = Vec::new();
        for (i, v) in flow.inputs.iter().enumerate() {
            if i != 0 {
                text.push_str(", ");
            }
            arguments.push(text.len());
            text.push_str(&v.name);
        }
        text.push_str(");");
        if matches!(&flow.output, Output::Return { ty } if ty == "void") {
            text.push_str(nl);
            text.push_str(leading(src, selection.start));
            text.push_str("return;");
        }
        let call_end = text.len();
        let close = self.node.parent().expect("validated class body").end_byte() - 1;
        // Keep the class's original blank lines and closing brace after the
        // new member. Insert one blank line between adjacent methods.
        let prefix = src[..close].trim_end_matches([' ', '\t', '\n', '\r']);
        let closing = &src[prefix.len()..close];
        text.push_str(&prefix[selection.end..]);
        text.push_str(nl);
        text.push_str(nl);
        text.push_str(&member);
        text.push_str("private ");
        if method.has_flag("static") {
            text.push_str("static ");
        }
        if method.has_flag("strictfp") {
            text.push_str("strictfp ");
        }
        if let Some(params) = self.node.child_by_field_name("type_parameters") {
            text.push_str(&src[params.byte_range()]);
            text.push(' ');
        }
        text.push_str(flow.output.ty());
        text.push(' ');
        let helper = text.len();
        text.push_str(self.name);
        text.push('(');
        for (i, v) in flow.inputs.iter().enumerate() {
            if i != 0 {
                text.push_str(", ");
            }
            text.push_str(&v.ty);
            text.push(' ');
            text.push_str(&v.name);
        }
        text.push(')');
        if let Some(throws) = self
            .node
            .named_children(&mut self.node.walk())
            .find(|n| n.kind() == "throws")
        {
            text.push(' ');
            text.push_str(&src[throws.byte_range()]);
        }
        if self.node.child_by_field_name("body").is_some_and(|block| {
            let line = src[..block.start_byte()]
                .rsplit('\n')
                .next()
                .unwrap_or_default();
            line.trim().is_empty()
        }) {
            text.push_str(nl);
            text.push_str(&member);
            text.push('{');
        } else {
            text.push_str(" {");
        }
        text.push_str(nl);
        let original = leading(src, selection.start);
        let mut lines = Vec::new();
        let mut old = selection.start;
        for line in src[selection.clone()].split_inclusive('\n') {
            if lines.len().is_multiple_of(256) {
                self.budget.check()?;
            }
            if text.len() + src.len() >= 4 * 1024 * 1024 {
                return Err(Stop::new(
                    "edit_limit",
                    "The Java file exceeds the preview size limit.",
                )
                .into());
            }
            let trimmed = if lines.is_empty() {
                line
            } else {
                line.strip_prefix(original).unwrap_or(line)
            };
            if !trimmed.trim().is_empty() {
                text.push_str(&body);
            }
            lines.push((old + line.len() - trimmed.len(), text.len()));
            text.push_str(trimmed);
            old += line.len();
        }
        text.push_str(nl);
        let mut returned = None;
        if let Output::Declaration(v) | Output::Assignment(v) = &flow.output {
            text.push_str(&body);
            text.push_str("return ");
            returned = Some(text.len());
            text.push_str(&v.name);
            text.push(';');
            text.push_str(nl);
        }
        text.push_str(&member);
        text.push('}');
        if closing.contains('\n') {
            text.push_str(closing);
        } else {
            text.push_str(nl);
            text.push_str(class_indent);
        }
        let tail = (close, text.len());
        text.push_str(&src[close..]);
        if src.len() + text.len() >= 4 * 1024 * 1024 {
            return Err(Stop::new(
                "edit_limit",
                "The Java file exceeds the preview size limit.",
            )
            .into());
        }
        Ok(Edit {
            text,
            call,
            arguments,
            declaration,
            helper,
            returned,
            lines,
            selection,
            call_end,
            tail,
        })
    }
}
