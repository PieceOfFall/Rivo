//! JFR uses big-endian fixed headers and a compact integer encoding inside
//! events. Byte nine contributes all eight bits, including the sign bit.
use anyhow::{Context, Result, bail, ensure};
use std::borrow::Cow;

#[derive(Clone, Copy)]
pub(super) struct Reader<'a> {
    data: &'a [u8],
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data }
    }

    pub fn remaining(&self) -> usize {
        self.data.len()
    }

    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (bytes, rest) = self
            .data
            .split_at_checked(n)
            .context("Truncated JFR data")?;
        self.data = rest;
        Ok(bytes)
    }

    pub fn byte(&mut self) -> Result<u8> {
        let (&b, rest) = self.data.split_first().context("Truncated JFR value")?;
        self.data = rest;
        Ok(b)
    }

    pub fn var(&mut self) -> Result<u64> {
        let mut result = 0;
        for shift in (0..56).step_by(7) {
            let b = self.byte()?;
            result |= u64::from(b & 127) << shift;
            if b < 128 {
                return Ok(result);
            }
        }
        Ok(result | (u64::from(self.byte()?) << 56))
    }

    pub fn count(&mut self, max: usize) -> Result<usize> {
        let count = usize::try_from(self.var()?)?;
        ensure!(count <= max, "JFR count exceeds limit of {max}");
        Ok(count)
    }

    pub fn record(&mut self) -> Result<(u64, Self)> {
        let before = self.remaining();
        let size = self.count(before)?;
        let n = size
            .checked_sub(before - self.remaining())
            .context("Invalid JFR event length")?;
        let mut body = Self::new(self.take(n)?);
        let kind = body.var()?;
        Ok((kind, body))
    }

    pub fn text(&mut self, keep: bool) -> Result<Cow<'a, str>> {
        let encoding = self.byte()?;
        match encoding {
            0 | 1 => Ok("".into()),
            2 => {
                self.var()?;
                ensure!(!keep, "Unexpected pooled reference in JFR symbol");
                Ok("".into())
            }
            3 | 5 => {
                let len = self.count(1 << 20)?;
                let bytes = self.take(len)?;
                if !keep {
                    Ok("".into())
                } else if encoding == 3 || bytes.is_ascii() {
                    Ok(String::from_utf8_lossy(bytes))
                } else {
                    Ok(Cow::Owned(bytes.iter().copied().map(char::from).collect()))
                }
            }
            4 => {
                let len = self.count(1 << 20)?;
                let mut units = Vec::new();
                for _ in 0..len {
                    let unit = self.var()?;
                    if keep {
                        units.push(u16::try_from(unit)?);
                    }
                }
                Ok(Cow::Owned(String::from_utf16_lossy(&units)))
            }
            _ => bail!("Unknown JFR string encoding"),
        }
    }
}
