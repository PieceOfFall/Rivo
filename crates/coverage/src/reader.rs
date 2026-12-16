//! Read JetBrains coverage agent .ic streams and their branch extensions.
mod sections;
use crate::model::{Class, Line, Report, Stats};
use anyhow::{Context, Result, bail, ensure};
use rivo_core::Budget;
use std::collections::BTreeMap;

struct Stream<'a>(&'a [u8]);
impl<'a> Stream<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (slice, tail) = self
            .0
            .split_at_checked(n)
            .context("Truncated coverage report")?;
        self.0 = tail;
        Ok(slice)
    }
    fn byte(&mut self) -> Result<u32> {
        Ok(self.take(1)?[0] as u32)
    }
    fn int(&mut self) -> Result<u32> {
        let first = self.byte()?;
        if first < 192 {
            return Ok(first);
        }
        let mut value = first & 63;
        for shift in [6, 13, 20, 27] {
            let byte = self.byte()?;
            ensure!(shift < 27 || byte < 32, "Invalid coverage integer");
            value |= (byte & 127) << shift;
            if byte < 128 {
                return Ok(value);
            }
        }
        bail!("Invalid coverage integer")
    }
    fn string(&mut self) -> Result<String> {
        let head = self.byte()?;
        let size = if head == 255 {
            u16::from_be_bytes(self.take(2)?.try_into().unwrap()) as usize
        } else {
            head as usize
        };
        let data = self.take(size)?;
        if head == 255 && data == b"LONGER_THAN_64K" {
            let n = u32::from_be_bytes(self.take(4)?.try_into().unwrap()) as usize;
            ensure!(n <= 1_048_576, "Report string exceeds limit");
            let units = self
                .take(n * 2)?
                .as_chunks::<2>()
                .0
                .iter()
                .map(|s| u16::from_be_bytes([s[0], s[1]]))
                .collect::<Vec<_>>();
            return Ok(String::from_utf16(&units)?);
        }
        Ok(String::from_utf8_lossy(data).into_owned())
    }
    fn line(&mut self) -> Result<Line> {
        let _test = self.string()?;
        let hits = self.int()?;
        let mut data = Line {
            hits,
            ..Default::default()
        };
        if hits > 0 {
            for _ in 0..self.int()? {
                data.branch(self.int()?);
                data.branch(self.int()?);
            }
            for _ in 0..self.int()? {
                // The default target affects line completeness, not key count.
                data.missed_instructions |= self.int()? == 0;
                for _ in 0..self.int()? {
                    self.int()?; // switch key
                    data.branch(self.int()?);
                }
            }
        }
        Ok(data)
    }
}

pub(super) fn decode(
    bytes: &[u8],
    paths: &BTreeMap<String, String>,
    budget: &Budget,
) -> Result<Report> {
    let mut stream = Stream(bytes);
    let count = stream.int()? as usize;
    ensure!(count <= 200_000, "Too many covered classes");
    let mut names = Vec::with_capacity(count);
    for _ in 0..count {
        names.push(stream.string()?);
    }
    let mut report = Report::new(true);
    let mut total = 0;
    let mut pending = vec![None; count];
    for _ in 0..count {
        budget.check()?;
        let id = stream.int()? as usize;
        let name = names.get(id).context("Invalid class reference")?;
        ensure!(pending[id].is_none(), "Duplicate coverage class");
        let missing = pending[id].insert(sections::Unvisited::default());
        let methods = stream.int()?;
        let mut stats = Stats::default();
        let mut lines = BTreeMap::new();
        for _ in 0..methods {
            let _signature = stream.string()?;
            let n = stream.int()?;
            if n == 0 {
                continue;
            }
            stats.total_methods += 1;
            let mut covered = false;
            for _ in 0..n {
                total += 1;
                ensure!(total <= 2_000_000, "Coverage report exceeds line limit");
                if total % 4096 == 0 {
                    budget.check()?
                }
                let number = stream.int()?;
                let current = stream.line()?;
                covered |= current.hits > 0;
                lines
                    .entry(number)
                    .or_insert_with(Line::default)
                    .merge(current);
            }
            stats.covered_methods += u64::from(covered);
        }
        missing.lines = lines.values().filter(|line| line.hits == 0).count();
        let top = name.split('$').next().unwrap_or(name);
        let Some(path) = paths.get(top) else { continue };
        if lines.is_empty() {
            continue;
        }
        stats.total_classes = 1;
        stats.total_lines = lines.len() as u64;
        for line in lines.values() {
            stats.covered_lines += u64::from(line.hits > 0);
            stats.total_branches += line.branches;
            stats.covered_branches += line.covered;
        }
        stats.covered_classes = u64::from(stats.covered_lines > 0);
        missing.class = Some(report.classes.len());
        report.classes.push(Class {
            name: name.clone(),
            path: path.clone(),
            stats,
        });
        let index = report.files.entry(path.clone()).or_default();
        for (number, line) in lines {
            index.entry(number).or_default().merge(line);
        }
    }
    sections::read(&mut stream, &mut pending, &mut report, budget)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decode_large_and_truncated_counters() {
        assert_eq!(Stream(&[191]).int().unwrap(), 191);
        assert_eq!(Stream(&[192, 3]).int().unwrap(), 192);
        assert_eq!(Stream(&[255, 255, 255, 255, 31]).int().unwrap(), u32::MAX);
        assert!(Stream(&[192, 128]).int().is_err());
        assert!(decode(&[1, 2, b'A'], &BTreeMap::new(), &Budget::seconds(1)).is_err());
    }
}
