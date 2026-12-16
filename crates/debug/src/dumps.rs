use crate::{Manager, runtime::Events, vm::Vm};
use anyhow::{Result, ensure};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fmt::Write as _,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};
use tempfile::NamedTempFile;

#[derive(Default, Clone)]
pub(crate) struct Files(Arc<Mutex<VecDeque<NamedTempFile>>>);

impl Manager {
    /// Reopen only files still retained by this workspace, checking identity.
    pub fn read_dump(&self, path: &Path) -> Option<Result<String>> {
        let files = self.dumps.0.lock();
        let file = files.iter().find(|f| f.path() == path)?;
        Some((|| {
            let mut text = String::new();
            file.reopen()?
                .take(rivo_core::MAX_FILE_BYTES)
                .read_to_string(&mut text)?;
            Ok(text)
        })())
    }
}

pub(crate) struct Dump {
    pub path: PathBuf,
    pub bytes: usize,
    started: String,
    preview: String,
    truncated: bool,
    count: usize,
    items: usize,
}
impl Dump {
    pub fn result(self, number: usize) -> Value {
        json!({"sequenceNumber":number,"captureStartedAt":self.started,
            "platformThreadCount":self.count,"dumpItemCount":self.items,"byteCount":self.bytes,
            "fullOutputPath":self.path,"preview":self.preview,"previewTruncated":self.truncated})
    }
}
impl Vm {
    pub(crate) fn dump(&mut self, events: &Events, extended: bool) -> Result<Dump> {
        let started = jiff::Timestamp::now().to_string();
        self.wire.suspend()?;
        let result = self.collect_threads(extended);
        // Balance exactly the suspension introduced here on every error path.
        self.wire.resume()?;
        let (text, count, items) = result?;
        let mut file = tempfile::Builder::new()
            .prefix("rivo-threads-")
            .suffix(".txt")
            .tempfile()?;
        file.write_all(text.as_bytes())?;
        let path = file.path().to_owned();
        let mut files = events.dumps.0.lock();
        if files.len() >= 33 {
            files.pop_front();
        }
        files.push_back(file);
        let preview: String = text.chars().take(8192).collect();
        Ok(Dump {
            path,
            bytes: text.len(),
            started,
            truncated: preview.len() < text.len(),
            preview,
            count,
            items,
        })
    }
    fn collect_threads(&mut self, extended: bool) -> Result<(String, usize, usize)> {
        let threads = self.wire.threads()?;
        let mut text = String::new();
        let mut items = 0;
        let mut frames_budget = 8192usize;
        let started = std::time::Instant::now();
        for &id in threads.iter().take(4096) {
            ensure!(
                started.elapsed().as_secs() < 30,
                "Thread dump exceeded 30 seconds"
            );
            let Ok(name) = self.wire.thread_name(id) else {
                continue;
            };
            let (status, _) = self.wire.thread_status(id)?;
            let state = match status {
                0 => "TERMINATED",
                1 => "RUNNABLE",
                2 => "TIMED_WAITING",
                3 => "BLOCKED",
                4 => "WAITING",
                _ => "UNKNOWN",
            };
            let extra = if extended {
                format!(" group={:?}", self.wire.thread_group(id)?)
            } else {
                String::new()
            };
            writeln!(
                text,
                "\"{name}@{id}\" tid=0x{id:x}{extra}\n  java.lang.Thread.State: {state}"
            )?;
            let frames = self.wire.frame_count(id)? as usize;
            let length = frames.min(256).min(frames_budget);
            if length > 0 {
                for frame in self.wire.frames(id, 0, length as i32)? {
                    writeln!(text, "\tat {}", self.describe_location(frame.location)?)?;
                }
                frames_budget -= length;
            }
            if length < frames {
                writeln!(text, "\t... {} more", frames - length)?;
            }
            text.push('\n');
            items += 1;
            ensure!(text.len() < 16 * 1024 * 1024, "Thread dump exceeds 16 MiB");
        }
        Ok((text, threads.len(), items))
    }
}
