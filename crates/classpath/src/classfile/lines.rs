//! JVMS 4.7.3 and 4.7.12. Inspect generated line tables without loading
//! the class, decoding method bodies or resolving any referenced types.
use super::{Header, Reader, read};
use anyhow::{Result, ensure};
use std::collections::BTreeSet;

/// Return the source lines for executable Java bytecode, checking that the
/// caller selected the intended class, including any nested-class suffix.
pub fn executable_lines(bytes: &[u8], binary_name: &str) -> Result<BTreeSet<u16>> {
    let mut lines = BTreeSet::new();
    let mut header = Header::default();
    read(
        bytes,
        |_| {},
        Some(&mut header),
        false,
        None,
        Some(&mut lines),
    )?;
    ensure!(
        header.name == binary_name,
        "Class name does not match bytecode path"
    );
    Ok(lines)
}

pub(super) fn collect(
    mut attr: Reader<'_>,
    names: &[Option<&str>],
    lines: &mut BTreeSet<u16>,
) -> Result<()> {
    attr.take(4)?; // max_stack, max_locals
    let len = attr.int()?;
    ensure!((1..=65535).contains(&len), "Invalid JVM code length");
    let code = attr.take(len)?;
    let handlers = attr.short()?;
    attr.take(handlers * 8)?;
    for _ in 0..attr.short()? {
        let key = attr.short()?;
        let size = attr.int()?;
        let mut table = Reader(attr.take(size)?);
        if !matches!(names.get(key), Some(Some("LineNumberTable"))) {
            continue;
        }
        let count = table.short()?;
        ensure!(table.0.len() == 4 * count, "Invalid LineNumberTable length");
        for _ in 0..count {
            let start = table.short()?;
            let number = table.short()?;
            ensure!(start < len, "Invalid line number bytecode offset");
            // javac emits a standalone void RETURN at the closing brace.
            // The hit-count agent omits this synthetic source position.
            if number != 0 && !(start + 1 == len && code[start] == 0xb1) {
                lines.insert(number as u16);
            }
        }
    }
    ensure!(attr.0.is_empty(), "Unexpected data in Code attribute");
    Ok(())
}

/// Bytecode offsets are method-local. The compiler may emit multiple
/// line tables and their entries need not be ordered (JVMS 4.7.12).
pub(super) fn positions(
    code: &mut Reader<'_>,
    names: &[Option<&str>],
    len: usize,
) -> Result<Vec<(u16, u16)>> {
    let mut lines = vec![];
    for _ in 0..code.short()? {
        let key = code.short()?;
        let n = code.int()?;
        let mut attr = Reader(code.take(n)?);
        if matches!(names.get(key), Some(Some("LineNumberTable"))) {
            let count = attr.short()?;
            ensure!(count * 4 == attr.0.len(), "Invalid LineNumberTable length");
            for _ in 0..count {
                let start = attr.short()?;
                ensure!(start < len, "Invalid line number bytecode offset");
                lines.push((start as u16, attr.short()? as u16));
            }
        }
    }

    lines.sort_unstable();
    Ok(lines)
}
