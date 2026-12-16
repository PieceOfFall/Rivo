//! Maintainer tool. Store release facts and public JVM type signatures.
//! The compiler archive itself and its bytecode never enter the distribution.
mod ancestry;
mod generics;
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fs::File,
    io::{BufReader, Read, Write},
};
use zip::{CompressionMethod, DateTime, ZipArchive, ZipWriter, write::SimpleFileOptions};

type Signature = (String, String, bool);
#[derive(Default)]
struct Type {
    first: u16,
    entries: BTreeMap<Signature, u16>,
    // Each bit denotes one JDK release. An inherited method is usable only
    // when the entire superclass path and the method exist in that release.
    parents: BTreeMap<String, u32>,
    inherited: BTreeMap<Signature, u32>,
}

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let mut source = ZipArchive::new(BufReader::new(File::open(
        args.next().context("Expected a JDK 25 lib/ct.sym")?,
    )?))?;
    let destination = args.next().context("Expected output file")?;
    ensure!(args.next().is_none(), "Too many arguments");
    let mut classes = BTreeMap::new();
    let mut generic = generics::Index::default();
    let mut graph = ancestry::Graph::default();
    let mut hidden = Vec::new();
    let mut observed = BTreeSet::new();
    let mut bytes = Vec::new();
    for i in 0..source.len() {
        let mut item = source.by_index(i)?;
        let full_name = item.name()?;
        let Some((versions, rest)) = full_name.split_once('/') else {
            continue;
        };
        let Some((_, name)) = rest.strip_suffix(".sig").and_then(|v| v.split_once('/')) else {
            continue;
        };
        if !name.starts_with("java/") && !name.starts_with("javax/") {
            continue;
        }
        let versions: BTreeSet<u16> = versions
            .chars()
            .filter_map(|c| c.to_digit(36).map(|v| v as u16))
            .collect();
        let since = *versions.first().context("Missing release")?;
        let mask = versions.iter().try_fold(0, |mask, v| {
            ensure!((8..=25).contains(v), "Unsupported release");
            Ok::<_, anyhow::Error>(mask | (1_u32 << v))
        })?;
        observed.extend(versions);
        let class = name.replace(['/', '$'], ".");
        ensure!(item.size() < 8 << 20, "Oversized SDK input");
        bytes.clear();
        item.read_to_end(&mut bytes)?;
        let Some(visible) = rivo_classpath::stable_api(&bytes)? else {
            continue;
        };
        graph.observe(&class, visible.public, &visible.parents, mask);
        if !visible.public {
            hidden.push((i, class, mask));
            continue;
        }
        generic.observe(&class, &visible, mask);
        let facts = classes.entry(class).or_insert_with(|| Type {
            first: since,
            ..Default::default()
        });
        facts.first = facts.first.min(since);
        for name in visible.parents {
            let parent = name.replace(['/', '$'], ".");
            *facts.parents.entry(parent).or_default() |= mask;
        }
        for member in visible.members {
            let descriptor = if member.descriptor.starts_with('(') {
                member.descriptor
            } else {
                "-"
            };
            let key = (
                member.name.to_owned(),
                descriptor.to_owned(),
                member.varargs,
            );
            if member.flags & 1 != 0
                && !member.name.starts_with('<')
                && !(visible.interface && member.flags & 8 != 0)
                && descriptor != "-"
            {
                *facts.inherited.entry(key.clone()).or_default() |= mask;
            }
            let release = facts.entries.entry(key).or_insert(since);
            *release = (*release).min(since);
        }
    }
    ensure!(
        observed == (8..=25).collect(),
        "Expected releases 8 through 25"
    );
    ensure!(classes.len() >= 3000, "Incomplete SDK archive");
    let hierarchy = graph.encode()?;
    // An inaccessible ancestor can still introduce inherited public
    // members. Include only the releases reached through exported types.
    for (i, class, mask) in hidden {
        let active = hierarchy.inherited.get(&class).copied().unwrap_or_default() & mask;
        if active == 0 {
            continue;
        }
        bytes.clear();
        source.by_index(i)?.read_to_end(&mut bytes)?;
        let api = rivo_classpath::stable_api(&bytes)?.context("Missing inherited type")?;
        generic.observe(&class, &api, active);
    }
    println!(
        "{} non-public ancestors with public descendants",
        hierarchy.inherited.len()
    );
    let mut shards = vec![Vec::<u8>::new(); 64];
    let count = classes.len();
    let mut members = 0;
    for (name, facts) in &classes {
        let i = blake3::hash(name.as_bytes()).as_bytes()[0] as usize % shards.len();
        let text = &mut shards[i];
        writeln!(text, "{name} {}", facts.first)?;
        for ((key, descriptor, varargs), release) in visible_members(&classes, facts) {
            let flag = if varargs { "*" } else { "" };
            writeln!(text, "{key} {release} {flag}{descriptor}")?;
            members += 1;
        }
        writeln!(text)?;
    }
    let mut zip = ZipWriter::new(File::create(destination)?);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(DateTime::default());
    for (i, text) in shards.iter().enumerate() {
        ensure!(text.len() < 1 << 20, "Oversized SDK shard");
        zip.start_file(format!("{i:02}.txt"), options)?;
        zip.write_all(text)?;
    }
    zip.start_file("hierarchy.txt", options)?;
    zip.write_all(&hierarchy.bytes)?;
    generic.write(&mut zip, options)?;
    let size = zip.finish()?.metadata()?.len();
    println!("{count} stable Java SE types, {members} release facts, {size} bytes");
    Ok(())
}

/// Keep inherited overloads when at least one is newer or is overridden
/// locally. Avoid materializing Object methods on every Java type.
fn visible_members(classes: &BTreeMap<String, Type>, ty: &Type) -> BTreeMap<Signature, u16> {
    let mut result = ty.entries.clone();
    let mut inherited = BTreeMap::new();
    let mut seen = BTreeMap::<&str, u32>::new();
    let mut pending: Vec<_> = ty
        .parents
        .iter()
        .map(|(name, mask)| (name, *mask))
        .collect();
    while let Some((name, mask)) = pending.pop() {
        let Some(parent) = classes.get(name) else {
            continue;
        };
        let visited = seen.entry(name.as_str()).or_default();
        let fresh = mask & !*visited;
        if fresh == 0 {
            continue;
        }
        *visited |= fresh;
        for (key, versions) in &parent.inherited {
            let via = fresh & versions;
            if via == 0 {
                continue;
            }
            let release = via.trailing_zeros() as u16;
            let first = inherited.entry(key).or_insert(release);
            *first = (*first).min(release);
        }
        for (ancestor, versions) in &parent.parents {
            pending.push((ancestor, fresh & versions));
        }
    }
    let mut names: BTreeSet<_> = ty.entries.keys().map(|k| k.0.as_str()).collect();
    for (key, release) in &inherited {
        if *release > ty.first {
            names.insert(key.0.as_str());
        }
    }
    for (key, release) in inherited {
        if names.contains(key.0.as_str()) {
            let first = result.entry(key.clone()).or_insert(release);
            *first = (*first).min(release);
        }
    }
    result
}
