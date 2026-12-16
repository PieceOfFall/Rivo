//! Read the class resources of a JDK runtime image (lib/modules) directly.
//! The index is native-endian. Each location is a compact, big-endian
//! attribute list. Values are offsets into bounded metadata and file data.
mod index;
use crate::roots::{MAX_ARCHIVE, Root};
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, MAX_FILE_BYTES};
use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
};

struct Entry {
    path: Box<str>,
    offset: u64,
    size: u64,
    compressed: u64,
}

pub(super) struct Image {
    file: BufReader<File>,
    entries: Vec<Entry>,
    strings: Vec<u8>,
    little: bool,
}

impl Image {
    pub fn open(root: &Root, budget: &Budget) -> Result<Self> {
        let file = root.owner.open_regular(&root.path, MAX_ARCHIVE)?;
        let length = file.metadata()?.len();
        let mut file = BufReader::with_capacity(64 << 10, file);
        let (entries, strings, little) = index::parse(&mut file, length, budget)?;
        Ok(Self {
            file,
            entries,
            strings,
            little,
        })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn paths(&self) -> impl Iterator<Item = &[u8]> {
        self.entries.iter().map(|e| e.path.as_bytes())
    }
    pub fn name(&self, index: usize) -> Option<&str> {
        self.entries.get(index).map(|e| e.path.as_ref())
    }
    pub fn index(&self, name: &str) -> Option<usize> {
        self.entries
            .binary_search_by(|e| e.path.as_ref().cmp(name))
            .ok()
    }
    pub fn read(&mut self, name: &str, budget: &Budget) -> Result<Vec<u8>> {
        let entry = &self.entries[self.index(name).context("Missing runtime class")?];
        ensure!(
            entry.size <= MAX_FILE_BYTES && entry.compressed <= MAX_FILE_BYTES,
            "Runtime class too large"
        );
        self.file.seek(SeekFrom::Start(entry.offset))?;
        let mut bytes = vec![
            0;
            if entry.compressed == 0 {
                entry.size
            } else {
                entry.compressed
            } as usize
        ];
        for chunk in bytes.chunks_mut(64 << 10) {
            budget.check()?;
            self.file.read_exact(chunk)?;
        }
        if entry.compressed == 0 {
            return Ok(bytes);
        }
        // Standard jlink --compress zip-N. Older compact-cp images require
        // a separate constant-pool decoder and must not be treated as ZIP.
        let header = bytes
            .get(..29)
            .context("Truncated runtime compression header")?;
        let read = |i: usize| index::integer(&header[i..i + 4], self.little);
        ensure!(
            read(0) == 0xcafefafa && header[28] == 1,
            "Unsupported runtime compression header"
        );
        let algorithm = index::string(&self.strings, read(20) as usize)?;
        ensure!(
            algorithm == "zip",
            "Unsupported runtime image compressor {algorithm}"
        );
        let mut raw = Vec::with_capacity(entry.size as usize);
        flate2::read::ZlibDecoder::new(&bytes[29..])
            .take(entry.size + 1)
            .read_to_end(&mut raw)?;
        budget.check()?;
        ensure!(raw.len() as u64 == entry.size, "Invalid runtime class size");
        Ok(raw)
    }
}
