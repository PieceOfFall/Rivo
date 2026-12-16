//! Load a single bounded chunk at a time. Metadata and compressed integer
//! pools are local to each chunk, including concatenated recordings.
mod events;
mod metadata;
mod pool;
mod reader;
mod row;

use crate::report::Report;
use anyhow::{Context, Result, ensure};
use metadata::Layout;
use pool::Pool;
use reader::Reader;
use rivo_core::Budget;
use row::Decoder;
pub(crate) use row::Frame;
use std::io::Read;

const HEADER: usize = 68;
const MAX_CHUNK: usize = 64 << 20;

pub(crate) fn parse(
    input: &mut impl Read,
    n: u64,
    report: &mut Report<'_>,
    budget: &Budget,
) -> Result<()> {
    ensure!(
        n >= HEADER as u64 && n <= crate::MAX_FILE,
        "Expected a complete JFR file up to 512 MiB"
    );
    let mut left = n;
    let mut chunk = Vec::new();
    while left != 0 {
        budget.check()?;
        ensure!(left >= HEADER as u64, "Truncated JFR chunk header");
        chunk.resize(HEADER, 0);
        input.read_exact(&mut chunk)?;
        ensure!(chunk.starts_with(b"FLR\0"), "Expected JFR recording");
        let major = u16::from_be_bytes(chunk[4..6].try_into()?);
        let minor = u16::from_be_bytes(chunk[6..8].try_into()?);
        ensure!(
            major == 2 && minor <= 1,
            "Unsupported JFR version {major}.{minor}, expected 2.0 or 2.1"
        );
        let get = |offset: usize| -> Result<u64> {
            Ok(u64::from_be_bytes(chunk[offset..offset + 8].try_into()?))
        };
        let size = get(8)?;
        ensure!(
            (HEADER as u64..=left).contains(&size),
            "Invalid or incomplete JFR chunk"
        );
        ensure!(size <= MAX_CHUNK as u64, "JFR chunk exceeds 64 MiB");
        let cp = usize::try_from(get(16)?)?;
        let meta = usize::try_from(get(24)?)?;
        let nanos = get(40)?;
        let hz = get(56)?;
        ensure!(
            hz != 0 && chunk[67] & 1 == 1,
            "Expected compressed JFR events and a valid clock"
        );
        ensure!(
            (HEADER..size as usize).contains(&meta),
            "Missing JFR metadata"
        );
        chunk.resize(size as usize, 0);
        input
            .read_exact(&mut chunk[HEADER..])
            .context("Truncated JFR chunk")?;
        report.chunk(minor, nanos, size)?;
        let (kind, metadata) = Reader::new(&chunk[meta..]).record()?;
        ensure!(kind == 0, "Invalid JFR metadata event");
        let layout = Layout::read(metadata, budget)?;
        let mut decoder = Decoder::new(&layout, budget);
        let pool = Pool::read(&chunk, cp, &mut decoder)?;
        events::read(&chunk[HEADER..], hz, &pool, report, &mut decoder)?;
        left -= size;
    }
    ensure!(
        input.read(&mut [0u8])? == 0,
        "JFR file changed during analysis"
    );
    budget.check()
}
