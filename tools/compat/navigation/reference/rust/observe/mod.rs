//! Read-only probes for the loopback IDE instance started by launch.py.
mod read;
mod record;
mod sites;

use anyhow::{Context, Result, ensure};
use rivo_jdwp::{Batch, Connection, Kind, Policy};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    io::{self, Write},
    net::{Ipv4Addr, TcpStream},
    path::Path,
    time::{Duration, Instant},
};

fn class_name(signature: &str) -> String {
    signature
        .strip_prefix('L')
        .and_then(|name| name.strip_suffix(';'))
        .unwrap_or(signature)
        .replace('/', ".")
}

fn emit(event: &str, fields: &[String]) -> Result<()> {
    let mut out = io::stdout().lock();
    write!(out, "{event}")?;
    for field in fields {
        let text = field
            .replace('\n', "\\n")
            .replace('\t', "\\t")
            .replace('\r', "\\r");
        write!(out, "\t{text}")?;
    }
    writeln!(out)?;
    out.flush()?;
    Ok(())
}

fn resume(vm: &mut Connection, batch: &Batch) -> Result<()> {
    match batch.policy {
        Policy::None => Ok(()),
        Policy::All => vm.resume(),
        Policy::Thread => {
            for id in batch
                .events
                .iter()
                .map(|e| e.thread)
                .collect::<BTreeSet<_>>()
            {
                if id != 0 {
                    vm.resume_thread(id)?;
                }
            }
            Ok(())
        }
    }
}

fn watch(vm: &mut Connection, mode: &str, stop: &Path) -> Result<()> {
    let mut sites = sites::Sites::register(vm, mode)?;
    let mut info = read::Metadata::default();
    let mut printed = false;
    emit("ready", &[])?;
    let mut last = Instant::now();
    while !stop.try_exists()? {
        let Some(batch) = vm.next_event(Duration::from_millis(250))? else {
            ensure!(
                last.elapsed() < Duration::from_secs(180),
                "No events for three minutes"
            );
            continue;
        };
        last = Instant::now();
        let result = batch.events.iter().try_for_each(|event| -> Result<()> {
            match event.kind {
                Kind::ClassPrepare => {
                    sites.install(vm, event.prepared.as_ref().context("Missing type")?)
                }
                Kind::Breakpoint => {
                    let method = sites.method(event.request)?;
                    let frame = vm
                        .frames(event.thread, 0, 1)?
                        .into_iter()
                        .next()
                        .context("Missing frame")?;
                    ensure!(
                        event.location == Some(frame.location),
                        "Breakpoint frame moved"
                    );
                    let mut data = read::Stop::new(vm, &mut info, event.thread, frame);
                    record::record(&mut data, method, frame.location.offset, &mut printed)
                        .with_context(|| format!("{method} at {}", frame.location.offset))
                }
                Kind::VmDeath => anyhow::bail!("IDEA exited unexpectedly"),
                _ => Ok(()),
            }
        });
        let resumed = resume(vm, &batch);
        result?;
        resumed?;
    }
    Ok(())
}

pub fn run(mut args: impl Iterator<Item = OsString>) -> Result<()> {
    let port = args
        .next()
        .context("Missing JDWP port")?
        .to_string_lossy()
        .parse::<u16>()?;
    let mode = args.next().context("Missing mode")?;
    let stop = args.next().context("Missing stop signal path")?;
    ensure!(args.next().is_none(), "Unexpected observer arguments");
    let socket =
        TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_secs(15))?;
    let mut vm = Connection::handshake(socket)?;
    let result = watch(&mut vm, &mode.to_string_lossy(), Path::new(&stop));
    let detached = vm.dispose();
    result.and(detached)
}
