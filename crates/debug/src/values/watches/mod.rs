//! Nearby, non-invoking debugger expressions share the frame's local values.
mod source;
use super::Binding;
use crate::vm::Vm;
use anyhow::Result;
use rivo_core::Budget;
use rivo_jdwp::{Frame, Value};
use rivo_syntax::{Lang, syntax_tree};
use std::time::Duration;

impl Vm {
    pub(super) fn watch_rows(&mut self, frame: Frame, locals: &[Binding]) -> Result<Vec<Binding>> {
        let Some(line) = self.line(frame.location)? else {
            return Ok(vec![]);
        };
        let class = self.class_name(frame.location.class)?;
        let Some(src) = self.sources.java_text(&class) else {
            return Ok(vec![]);
        };
        let time = Budget::new(Default::default(), Duration::from_millis(500));
        let Ok(tree) = syntax_tree(Lang::Java, &src, &time) else {
            return Ok(vec![]);
        };
        let candidates = source::candidates(&tree, &src, line);
        if candidates.is_empty() {
            return Ok(vec![]);
        }
        let mut roots = locals.to_vec();
        let receiver = locals
            .iter()
            .find(|b| b.name == "this")
            .and_then(|b| b.value.object());
        let mut fields = None;
        for node in &candidates {
            if node.kind() != "identifier" {
                continue;
            }
            let name = &src[node.byte_range()];
            if roots.iter().any(|b| b.name == name) {
                continue;
            }
            if fields.is_none() {
                fields = Some(self.field_hierarchy(frame.location.class)?);
            }
            if fields
                .as_ref()
                .is_some_and(|fs| fs.iter().any(|(_, f)| f.name == name))
                && let Some(binding) = self.field_binding(receiver, frame.location.class, name)?
            {
                roots.push(binding);
            }
            if roots.len() >= locals.len() + 32 {
                break;
            }
        }
        let mut out = Vec::new();
        for node in candidates {
            if time.check().is_err() || out.len() >= 32 {
                break;
            }
            let text = &src[node.byte_range()];
            if locals.iter().any(|b| b.name == text) {
                continue;
            }
            let mut binding = match self.watch_binding(&src, node, &roots) {
                Ok(value) => value,
                Err(e) if e.to_string().starts_with("java.lang.") => {
                    let mut failed = Binding::constant(text, Value::Void);
                    failed.error = Some(e.to_string());
                    failed
                }
                Err(_) => continue,
            };
            binding.name = text.to_string();
            out.push(binding);
        }
        let size = out.len();
        out.sort_by_key(|b| rivo_core::java_name_bucket(&b.name, size));
        Ok(out)
    }
}
