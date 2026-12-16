mod objects;
use super::Binding;
use crate::vm::{Vm, type_name};
use anyhow::{Result, ensure};
use rivo_jdwp::Value;
use std::fmt::Write;

impl Vm {
    pub(crate) fn display(&mut self, value: Value) -> Result<String> {
        self.render(value, true)
    }
    fn render(&mut self, value: Value, preview: bool) -> Result<String> {
        Ok(match value {
            Value::Void => "void".into(),
            Value::Bool(n) => n.to_string(),
            Value::Byte(n) => n.to_string(),
            Value::Char(n) => format!(
                "{:?} {n}",
                char::from_u32(n.into()).unwrap_or(char::REPLACEMENT_CHARACTER)
            ),
            Value::Short(n) => n.to_string(),
            Value::Int(n) => n.to_string(),
            Value::Long(n) => n.to_string(),
            Value::Float(n) => format!("{n:?}"),
            Value::Double(n) => format!("{n:?}"),
            Value::Object { id: 0, .. } => "null".into(),
            Value::Object { tag: b's', id } => {
                let text = self.wire.string_value(id)?;
                let mut short = text.chars().take(4096).collect::<String>();
                if short.len() < text.len() {
                    short.push('…');
                }
                format!("{short:?}")
            }
            Value::Object { id, .. } => {
                let (kind, class) = self.wire.object_type(id)?;
                let sig = self.wire.signature(class)?;
                let ty = type_name(&sig);
                let short = ty.rsplit('.').next().unwrap_or(&ty);
                if kind == 3 {
                    let length = self.wire.array_length(id)?;
                    let elem = short.trim_end_matches("[]");
                    let rank = sig.bytes().take_while(|ch| *ch == b'[').count();
                    let trailing = "[]".repeat(rank.saturating_sub(1));
                    let mut summary = String::new();
                    if preview && rank == 1 && (sig.len() == 2 || sig == "[Ljava/lang/String;") {
                        let items = self.wire.array_values(id, 0, length.min(100))?;
                        let mut values = Vec::new();
                        let mut chars = 0;
                        for item in items {
                            if chars >= 16 * 1024 {
                                break;
                            }
                            values.push(match item {
                                Value::Char(n) => char::from_u32(n.into())
                                    .unwrap_or(char::REPLACEMENT_CHARACTER)
                                    .escape_default()
                                    .to_string(),
                                other => self.render(other, false)?,
                            });
                            chars += values.last().map_or(0, String::len);
                        }
                        if values.len() < length as usize {
                            values.push("…".into());
                        }
                        summary = format!("[{}]", values.join(", "));
                    }
                    format!("{summary} {{{elem}[{length}]{trailing}@{id}}}")
                } else {
                    let summary = self.object_summary(id, class, &sig)?;
                    format!("{summary} {{{short}@{id}}}")
                }
            }
        })
    }

    pub(super) fn children(&mut self, value: Value) -> Result<Vec<Binding>> {
        let Some(object) = value.object() else {
            return Ok(vec![]);
        };
        let (kind, class) = self.wire.object_type(object)?;
        if kind == 3 {
            let size = self.wire.array_length(object)?.min(128);
            let values = self.wire.array_values(object, 0, size)?;
            return Ok(values
                .into_iter()
                .enumerate()
                .map(|(i, v)| Binding::constant(&i.to_string(), v))
                .collect());
        }
        let fields = self
            .field_hierarchy(class)?
            .into_iter()
            .map(|(_, field)| field)
            .filter(|f| !f.is_static())
            .take(128)
            .collect::<Vec<_>>();
        if fields.is_empty() {
            return Ok(vec![]);
        }
        let ids = fields.iter().map(|f| f.id).collect::<Vec<_>>();
        let values = self.wire.object_fields(object, &ids)?;
        Ok(fields
            .into_iter()
            .zip(values)
            .map(|(f, value)| Binding::constant(&f.name, value))
            .collect())
    }

    fn tree(
        &mut self,
        buf: &mut String,
        rows: &[Binding],
        prefix: &str,
        depth: u32,
        remaining: &mut u32,
    ) -> Result<()> {
        for (i, binding) in rows.iter().enumerate() {
            if *remaining == 0 || buf.len() > 512 * 1024 {
                buf.push_str("…\n");
                break;
            }
            *remaining -= 1;
            let last = i + 1 == rows.len();
            let marker = if last { "└─ " } else { "├─ " };
            let value = binding.value;
            let plus = if value.object().is_some() { "+ " } else { "" };
            let text = if let Some(error) = &binding.error {
                format!("<error: {error}>")
            } else {
                self.render(value, true)?
            };
            writeln!(buf, "{prefix}{marker}{plus}{} = {text}", binding.name)?;
            if depth != 0 && value.object().is_some() {
                let children = self.children(value)?;
                let next = format!("{prefix}{}", if last { "   " } else { "│  " });
                self.tree(buf, &children, &next, depth - 1, remaining)?;
            }
        }
        Ok(())
    }

    pub(crate) fn frame_values(&mut self, thread: u64, index: u32, depth: u32) -> Result<String> {
        ensure!(depth <= 16, "Depth cannot exceed 16");
        let frame = self.frame(thread, index)?;
        let mut bindings = self.bindings(thread, frame)?;
        let watches = self.watch_rows(frame, &bindings)?;
        bindings.extend(watches);
        let mut buf = String::new();
        self.tree(&mut buf, &bindings, "", depth, &mut 1024)?;
        Ok(buf)
    }
    fn labeled(&mut self, label: &str, value: Value, depth: u32) -> Result<String> {
        ensure!(depth <= 16, "Depth cannot exceed 16");
        let mut buf = format!("{label} = {}", self.display(value)?);
        if depth > 0 {
            let children = self.children(value)?;
            buf.push('\n');
            self.tree(&mut buf, &children, "  ", depth - 1, &mut 1024)?;
        }
        Ok(buf.trim_end().to_owned())
    }
    pub(crate) fn read_path(
        &mut self,
        thread: u64,
        index: u32,
        path: &[String],
        depth: u32,
        enhanced: bool,
    ) -> Result<String> {
        let binding = self.path(thread, index, path, enhanced)?;
        if let Some(error) = binding.error {
            return Ok(format!("{} = <error: {error}>", binding.name));
        }
        self.labeled(&binding.name, binding.value, depth)
    }
    pub(crate) fn evaluate(
        &mut self,
        thread: u64,
        index: u32,
        text: &str,
        depth: u32,
    ) -> Result<String> {
        let value = match self.evaluate_value(thread, index, text, true) {
            Ok(value) => value,
            Err(e) => {
                if let Some(thrown) = e.downcast_ref::<rivo_jdwp::Thrown>() {
                    return self.thrown(text, thrown.object);
                }
                anyhow::bail!("Evaluation failed: {e}")
            }
        };
        self.labeled(text, value, depth)
    }
}
