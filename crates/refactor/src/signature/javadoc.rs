//! Move existing @param blocks with their parameters, without synthesizing
//! descriptions or touching generic type parameters and other tags.
use super::{Analysis, parameters::Slot, sites::Site};
use crate::Stop;
use anyhow::Result;
use std::ops::Range;
use tree_sitter::Node;

impl Analysis<'_> {
    pub fn javadoc(
        &self,
        source: &str,
        root: Node<'_>,
        site: &Site,
    ) -> Result<Option<(Range<usize>, String)>> {
        let db = self.resolver.db;
        let symbol = db.symbol(site.method);
        let name = site.at.range();
        let Some(comment) = root
            .descendant_for_byte_range(name.start, name.end)
            .and_then(|n| n.parent())
            .and_then(|n| n.prev_named_sibling())
            .filter(|n| n.kind() == "block_comment" && source[n.byte_range()].starts_with("/**"))
        else {
            return Ok(None);
        };
        let unsupported = || {
            Stop::new(
                "javadoc_layout",
                "Put each value parameter tag on its own line in a single Javadoc section first.",
            )
            .at(db.path(site.method.file), site.at)
        };
        let mut blocks = vec![None; symbol.params.len()];
        let mut first = None;
        let mut end = None;
        let mut active = None;
        let mut offset = comment.start_byte();
        for line in source[comment.byte_range()].split_inclusive('\n') {
            let at = offset;
            offset += line.len();
            let content = line.trim_start();
            let body = content
                .strip_prefix("/**")
                .or_else(|| content.strip_prefix('*'))
                .unwrap_or(content)
                .trim_start();
            if !body.starts_with('@') && !line.contains("*/") {
                continue;
            }
            if let Some((param, start)) = active.take() {
                blocks[param] = Some(&source[start..at]);
            }
            let mut words = body.split_whitespace();
            let param = if words.next() == Some("@param") {
                words
                    .next()
                    .and_then(|word| symbol.params.iter().position(|p| p.name == word))
            } else {
                None
            };
            if let Some(index) = param {
                if at == comment.start_byte()
                    || line.contains("*/")
                    || blocks[index].is_some()
                    || end.is_some()
                {
                    if self
                        .layout
                        .positions
                        .iter()
                        .enumerate()
                        .all(|(i, p)| *p == Some(i))
                    {
                        return Ok(None);
                    }
                    return Err(unsupported().into());
                }
                first.get_or_insert(at);
                active = Some((index, at));
            } else if first.is_some() {
                end.get_or_insert(at);
                if line.contains("*/") && !content.starts_with("*/") {
                    return Err(unsupported().into());
                }
            }
        }
        let (Some(start), Some(end)) = (first, end) else {
            return Ok(None);
        };
        let mut next = String::new();
        for slot in &self.layout.slots {
            if let Slot::Keep(index) = slot
                && let Some(block) = blocks[*index]
            {
                next.push_str(block);
            }
        }
        Ok((source[start..end] != next).then_some((start..end, next)))
    }
}
