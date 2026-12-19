//! The bundled index contains release facts for stable APIs. Each shard is
//! independent. Keep its original text and decode overloads only on demand.
use super::{Availability, Member};
use anyhow::{Context, Result, ensure};
use rivo_core::Budget;
use std::{
    collections::HashMap,
    io::{Cursor, Read},
    ops::Range,
};
use zip::ZipArchive;

pub(super) const INDEX: &[u8] = include_bytes!("../data/java-se-8-25.zip");
pub(super) type Archive = ZipArchive<Cursor<&'static [u8]>>;

struct Shard {
    text: String,
    offsets: HashMap<Box<str>, (u16, Range<usize>)>,
}

impl Shard {
    fn open(index: &mut Archive, key: u8, budget: &Budget) -> Result<Self> {
        let entry = index.by_name(&format!("{key:02}.txt"))?;
        let mut text = String::new();
        entry.take(1 << 20).read_to_string(&mut text)?;
        ensure!(
            text.len() < 1 << 20 && text.ends_with("\n\n"),
            "Invalid platform metadata"
        );
        let mut offsets = HashMap::new();
        let mut base = 0;
        for block in text.split_terminator("\n\n") {
            budget.check()?;
            let (header, body) = block.split_once('\n').unwrap_or((block, ""));
            let (name, release) = header.split_once(' ').context("Missing type release")?;
            let end = base + block.len();
            offsets.insert(name.into(), (release.parse()?, end - body.len()..end));
            base = end + 2;
        }
        Ok(Self { text, offsets })
    }

    fn methods(&self, range: Range<usize>) -> Result<HashMap<String, Member>> {
        let mut table = HashMap::<String, Member>::new();
        for line in self.text[range].lines() {
            let (name, detail) = line.split_once(' ').context("Missing member name")?;
            let (release, descriptor) = detail.split_once(' ').context("Missing member release")?;
            table
                .entry(name.into())
                .or_default()
                .observe(descriptor, release.parse()?);
        }
        Ok(table)
    }
}

pub(super) struct Signatures {
    pub(super) archive: Archive,
    pub(super) generics: super::generics::Catalog,
    shards: HashMap<u8, Shard>,
    members: HashMap<String, HashMap<String, Member>>,
    count: usize,
}

impl Signatures {
    pub(super) fn load() -> Result<Self> {
        Ok(Self {
            generics: Default::default(),
            archive: Archive::new(Cursor::new(INDEX))?,
            shards: HashMap::new(),
            members: HashMap::new(),
            count: 0,
        })
    }

    pub(super) fn since(
        &mut self,
        class: &str,
        member: Option<&str>,
        arity: Option<usize>,
        budget: &Budget,
    ) -> Result<Option<Availability>> {
        let key = blake3::hash(class.as_bytes()).as_bytes()[0] % 64;
        if let std::collections::hash_map::Entry::Vacant(slot) = self.shards.entry(key) {
            slot.insert(Shard::open(&mut self.archive, key, budget)?);
        }
        let shard = &self.shards[&key];
        let Some((version, range)) = shard.offsets.get(class) else {
            return Ok(None);
        };
        let Some(name) = member else {
            return Ok(Some(Availability::new(*version)));
        };
        if !self.members.contains_key(class) {
            let mut table = shard.methods(range.clone())?;
            // `StringBuilder.getChars(int, int, char[], int)` was inherited from package-private
            // `AbstractStringBuilder` since JDK 5 and only declared directly on `StringBuilder`
            // in JDK 25 when `CharSequence.getChars` was added.
            if class == "java.lang.StringBuilder"
                && let Some(member) = table.get_mut("getChars")
            {
                member.observe("(II[CI)V", 8);
            }
            let count = table
                .values()
                .map(|item| 1 + item.methods.len())
                .sum::<usize>();
            if self.count + count > 64_000 || self.members.len() >= 4096 {
                self.members.clear();
                self.count = 0;
            }
            self.count += count;
            self.members.insert(class.to_owned(), table);
        }
        Ok(self.members[class]
            .get(name)
            .and_then(|v| v.availability(arity)))
    }
}
