//! javac inlines a finally block on normal exits as well as in a catch-all
//! handler. Retain the maximum multiplicity of each call on a source line
//! across copies, preserving multiple occurrences within each copy.
use super::Reader;
use anyhow::Result;
use std::collections::HashMap;

pub(crate) struct Copies {
    lines: Vec<(u16, u16)>,
    ranges: Vec<(u16, u16, u16)>,
}

impl Copies {
    pub(super) fn parse(mut table: Reader<'_>, lines: &[(u16, u16)]) -> Result<Option<Self>> {
        let mut ranges = vec![];
        while !table.0.is_empty() {
            let lo = table.short()? as u16;
            let hi = table.short()? as u16;
            let handler = table.short()? as u16;
            if table.short()? == 0 && hi < handler {
                ranges.push((lo, hi, handler));
            }
        }
        if ranges.is_empty() || ranges.len() > 256 {
            return Ok(None);
        }
        if lines.is_empty() {
            return Ok(None);
        }
        // The nearest preceding protected-region end wins. The outer
        // try can start earlier, yet end after all of its nested handlers.
        ranges.sort_unstable_by_key(|&(_, end, _)| end);
        Ok(Some(Self {
            lines: lines.to_vec(),
            ranges,
        }))
    }

    fn location(&self, pc: u16) -> Option<(u16, u16, u16)> {
        let i = self.lines.partition_point(|&(start, _)| start <= pc);
        let (_, line) = self.lines[i.checked_sub(1)?];
        let &(_, hi, handler) = self.ranges.iter().rev().find(|&&(_, hi, _)| hi <= pc)?;
        if self
            .ranges
            .iter()
            .any(|&(start, end, h)| h == handler && start <= pc && pc < end)
        {
            return None;
        }
        let block = if pc >= handler { handler } else { hi };
        // Disjoint try statements on one line have distinct handler PCs.
        Some((handler, line, block))
    }
}

type Site = (u16, u16, u16, u8);
type Occurrences = (u16, usize, usize);
#[derive(Default)]
pub(crate) struct Counts(HashMap<Site, Occurrences>);

impl Counts {
    pub fn repeated(&mut self, copies: Option<&Copies>, pc: u16, opcode: u8, index: u16) -> bool {
        let Some((handler, line, block)) = copies.and_then(|c| c.location(pc)) else {
            return false;
        };
        let (last, count, max) = self.0.entry((handler, line, index, opcode)).or_default();
        if *last != block {
            *last = block;
            *count = 0;
        }
        *count += 1;
        if *count <= *max {
            return true;
        }
        *max = *count;
        false
    }
}
