use super::Entry;
use anyhow::{Context, Result, ensure};
use rivo_core::Budget;
use std::io::{Read, Seek, SeekFrom};

pub(super) fn integer(data: &[u8], little: bool) -> u32 {
    let word = data.try_into().expect("fixed 4-byte image word");
    if little {
        u32::from_le_bytes(word)
    } else {
        u32::from_be_bytes(word)
    }
}

pub(super) fn string(data: &[u8], id: usize) -> Result<&str> {
    let raw = data.get(id..).context("Invalid runtime name offset")?;
    let end =
        memchr::memchr(0, &raw[..raw.len().min(4096)]).context("Unterminated runtime name")?;
    Ok(std::str::from_utf8(&raw[..end])?)
}

fn attributes(mut data: &[u8]) -> Result<[u64; 8]> {
    let mut attrs = [0; 8];
    for _ in 0..8 {
        let (&tag, rest) = data.split_first().context("Missing runtime location")?;
        let id = (tag >> 3) as usize;
        if id == 0 {
            return Ok(attrs);
        }
        let value = attrs.get_mut(id).context("Unknown runtime attribute")?;
        let size = (tag & 7) as usize + 1;
        let (bytes, tail) = rest
            .split_at_checked(size)
            .context("Short runtime attribute")?;
        *value = bytes.iter().fold(0, |v, &b| (v << 8) | u64::from(b));
        data = tail;
    }
    anyhow::bail!("Runtime location exceeds attribute limit")
}

pub(super) fn parse(
    file: &mut (impl Read + Seek),
    length: u64,
    budget: &Budget,
) -> Result<(Vec<Entry>, Vec<u8>, bool)> {
    let mut header = [0u8; 28];
    file.read_exact(&mut header)?;
    let little = integer(&header[..4], true) == 0xcafedada;
    let word = |i: usize| integer(&header[i * 4..i * 4 + 4], little) as usize;
    ensure!(
        word(0) == 0xcafedada && word(1) == 0x10000,
        "Unsupported JDK runtime image"
    );
    let (resources, count, locations, names) = (word(3), word(4), word(5), word(6));
    ensure!(
        resources <= count && count <= 500_000 && locations <= 32 << 20 && names <= 32 << 20,
        "JDK image index too large"
    );
    let start = (28 + count * 8 + locations + names) as u64;
    ensure!(start <= length, "Truncated JDK image");
    file.seek(SeekFrom::Current((count * 4) as i64))?;
    let mut offsets = vec![0; count * 4];
    let mut records = vec![0; locations];
    let mut strings = vec![0; names];
    for part in [&mut offsets, &mut records, &mut strings] {
        budget.check()?;
        file.read_exact(part)?;
    }
    let mut entries = Vec::with_capacity(resources);
    let mut total = 0;
    for (n, raw) in offsets.as_chunks::<4>().0.iter().enumerate() {
        if n % 256 == 0 {
            budget.check()?;
        }
        let offset = integer(raw, little) as usize;
        if offset == 0 {
            continue;
        }
        let attrs = attributes(records.get(offset..).context("Invalid location offset")?)?;
        let name = |i: usize| string(&strings, attrs[i].try_into()?);
        if name(4)? != "class" {
            continue;
        }
        let (module, parent, base) = (name(1)?, name(2)?, name(3)?);
        if module.is_empty() || matches!(module, "modules" | "packages") {
            continue;
        }
        let sep = if parent.is_empty() { "" } else { "/" };
        let path = format!("{module}/{parent}{sep}{base}.class");
        crate::archive::validate(&path)?;
        total += path.len();
        ensure!(total <= 32 << 20, "Too many runtime class names");
        let offset = start
            .checked_add(attrs[5])
            .context("Invalid image offset")?;
        let stored = if attrs[6] == 0 { attrs[7] } else { attrs[6] };
        ensure!(
            offset <= length && stored <= length - offset,
            "Invalid runtime class bounds"
        );
        entries.push(Entry {
            path: path.into(),
            offset,
            compressed: attrs[6],
            size: attrs[7],
        });
    }
    entries.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    Ok((entries, strings, little))
}
