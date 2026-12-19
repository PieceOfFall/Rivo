//! Store each declaration once with its release mask. Keep overloads even
//! when they have no Signature attribute, so arity checks see all candidates.
use anyhow::{Result, ensure};
use rivo_classpath::StableApi;
use rivo_java_se::descriptor::{ArgumentCounts, arity};
use std::{collections::BTreeMap, fs::File, io::Write};
use zip::{ZipWriter, write::SimpleFileOptions};

#[derive(Default)]
pub(super) struct Index {
    rows: BTreeMap<String, BTreeMap<String, u32>>,
    throws: BTreeMap<String, ArgumentCounts>,
}

impl Index {
    pub fn observe(&mut self, name: &str, api: &StableApi<'_>, mask: u32) {
        let group = self.rows.entry(name.to_owned()).or_default();
        let signature = api.signature.map(str::to_owned).unwrap_or_else(|| {
            api.parents
                .iter()
                .map(|parent| format!("L{parent};"))
                .collect()
        });
        let kind = match (api.interface, api.public) {
            (true, true) => "I",
            (false, true) => "C",
            (true, false) => "i",
            (false, false) => "c",
        };
        *group.entry(format!("{kind} {signature}")).or_default() |= mask;
        for member in &api.members {
            let protected = member.flags & 4 != 0;
            if protected && (member.name == "<init>" || !member.descriptor.starts_with('(')) {
                continue;
            }
            if !protected && (member.flags & 1 == 0 || (!api.public && member.name == "<init>")) {
                continue;
            }
            if !member.descriptor.starts_with('(') {
                // Only the static bit and declared type are needed. Never
                // record a field's value or an initializer.
                let flags = member.flags & 8;
                let signature = member.signature.unwrap_or(member.descriptor);
                *group
                    .entry(format!("F {flags:x} {} {signature}", member.name))
                    .or_default() |= mask;
                continue;
            }
            // Only static, abstract and variable arity influence projection.
            let flags = member.flags & (0x08 | 0x400 | 0x80);
            let signature = member.signature.unwrap_or(member.descriptor);
            let kind = if protected { "P" } else { "M" };
            let mut row = format!("{kind} {flags:x} {} {signature}", member.name);
            // Keep the public call-site prefilter independent of inherited
            // protected methods. Their throws clauses still belong to the row.
            if !protected && !member.exceptions.is_empty() {
                let spelling = if member.name == "<init>" {
                    name.rsplit('.').next().unwrap_or(name)
                } else {
                    member.name
                };
                let counts = self.throws.entry(spelling.to_owned()).or_default();
                if let Some(n) = arity(member.descriptor) {
                    counts.insert(n, flags & 0x80 != 0);
                } else {
                    // An unsupported descriptor cannot rule out any arity.
                    counts.0 = u64::MAX;
                }
            }
            for ty in &member.exceptions {
                row.push(' ');
                row.push_str(&ty.replace(['/', '$'], "."));
            }
            *group.entry(row).or_default() |= mask;
        }
    }

    pub fn write(self, zip: &mut ZipWriter<File>, options: SimpleFileOptions) -> Result<()> {
        let mut shards = vec![Vec::<u8>::new(); 64];
        for (name, rows) in self.rows {
            let key = blake3::hash(name.as_bytes()).as_bytes()[0] as usize % shards.len();
            let text = &mut shards[key];
            writeln!(text, "{name}")?;
            for (line, mask) in rows {
                writeln!(text, "{mask:x} {line}")?;
            }
            writeln!(text)?;
        }
        for (key, shard) in shards.iter().enumerate() {
            ensure!(shard.len() < 1 << 20, "Oversized generic signature shard");
            zip.start_file(format!("types/{key:02}.txt"), options)?;
            zip.write_all(shard)?;
        }
        zip.start_file("throws.txt", options)?;
        for (name, counts) in self.throws {
            writeln!(zip, "{name} {:x}", counts.0)?;
        }
        Ok(())
    }
}
