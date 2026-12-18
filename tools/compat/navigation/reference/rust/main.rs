//! Local conformance tool. It calls the pinned IDE, without linking the
//! Rivo navigation engine or making any reference code part of the server.
mod names;
mod observe;
mod patterns;
mod signatures;

use anyhow::{Context, Result, bail, ensure};
use jni::Env;
use std::{
    env,
    io::{self, BufRead, Write},
    path::Path,
};

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let idea = args.next().context("Expected IDEA home")?;
    if idea == "observe" {
        return observe::run(args);
    }
    let idea = Path::new(&idea).canonicalize()?;
    let adapter = args.next().context("Expected adapter name")?;
    let adapter = adapter.to_str().context("Invalid adapter name")?;
    ensure!(args.next().is_none(), "Unexpected adapter argument");
    let mut cp = rivo_jvm::jars(&idea.join("lib"))?;
    if adapter != "NameMatches" {
        for plugin in ["mcpserver-plugin", "java"] {
            let lib = idea.join("plugins").join(plugin).join("lib");
            cp.extend(rivo_jvm::jars(&lib)?);
            cp.extend(rivo_jvm::jars(&lib.join("modules"))?);
        }
    }
    let jbr = idea.join("jbr/Contents/Home");
    let jbr = if jbr.is_dir() { jbr } else { idea.join("jbr") };
    rivo_jvm::run(&jbr, &cp, &["-Xmx256m"], |env| match adapter {
        "NameMatches" => rows(env, names::probe),
        "Signatures" => rows(env, signatures::probe),
        "Patterns" => patterns::run(env),
        _ => bail!("Unknown adapter {adapter}"),
    })
}

fn rows(env: &mut Env, mut probe: impl FnMut(&mut Env, &str) -> Result<String>) -> Result<()> {
    let mut output = io::BufWriter::new(io::stdout().lock());
    for (index, line) in io::stdin().lock().lines().enumerate() {
        let line = line?;
        let value = env
            .with_local_frame(64, |env| probe(env, &line))
            .with_context(|| format!("Input row {}", index + 1))?;
        writeln!(output, "{line}\t{value}")?;
    }
    output.flush()?;
    Ok(())
}
