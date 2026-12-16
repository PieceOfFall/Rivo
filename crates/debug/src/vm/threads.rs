use super::Vm;
use anyhow::{Result, ensure};
use rivo_jdwp::Location;
use serde_json::{Value, json};

pub(crate) fn thread_state(code: u32) -> &'static str {
    match code {
        0 => "ZOMBIE",
        1 => "RUNNING",
        2 => "SLEEPING",
        3 => "MONITOR",
        4 => "WAIT",
        _ => "UNKNOWN",
    }
}

impl Vm {
    fn thread_label(&mut self, id: u64, status: u32) -> Result<String> {
        let name = self.wire.thread_name(id)?;
        let group = self.wire.thread_group(id)?;
        let suffix = if group.is_empty() || group == "system" {
            String::new()
        } else {
            format!(" in group \"{group}\"")
        };
        Ok(format!("\"{name}\"@{id}{suffix}: {}", thread_state(status)))
    }

    fn ordered_threads(&mut self, current: Option<u64>) -> Result<Vec<u64>> {
        let mut ids = self.wire.threads()?;
        ids.sort_unstable_by_key(|id| (Some(*id) != current, *id));
        Ok(ids)
    }

    pub fn threads(
        &mut self,
        current: Option<u64>,
        offset: usize,
        limit: usize,
        enhanced: bool,
    ) -> Result<Value> {
        let limit = if enhanced { limit } else { limit.min(200) };
        ensure!(
            (1..=500).contains(&limit),
            "Thread limit must be between 1 and 500"
        );
        let mut ids = self.ordered_threads(current)?;
        // IDEA pins a focused row above the full table. Include that row in
        // the page cursor even when the selected thread is also in the table.
        if !enhanced
            && let Some(id) = current
            && ids.first() == Some(&id)
        {
            ids.insert(0, id);
        }
        let mut rows = vec![];
        for &id in ids.iter().skip(offset).take(limit) {
            let Ok((code, suspended)) = self.wire.thread_status(id) else {
                continue;
            };
            let Ok(name) = self.thread_label(id, code) else {
                continue;
            };
            let selected = Some(id) == current;
            let state = if selected && suspended {
                "paused"
            } else if suspended {
                "suspended"
            } else {
                "running"
            };
            let mut row = json!({"id":name,"name":name,"state":state,"isCurrent":selected});
            if suspended && let Ok(n) = self.wire.frame_count(id) {
                row["frameCount"] = json!(n);
            }
            rows.push(row);
        }
        Ok(json!({"threads":rows,"offset":offset,"limit":limit,"totalCount":ids.len()}))
    }
    pub fn position(&mut self, loc: Location) -> Result<Option<Value>> {
        let name = self.class_name(loc.class)?;
        let file = self
            .sources
            .uri(&name)
            .unwrap_or_else(|| format!("jvm:///{}", name.replace('.', "/")));
        // Native frames and libraries built without a line number table
        // cannot provide a valid IDE source position.
        Ok(self
            .line(loc)?
            .filter(|line| *line > 0)
            .map(|line| json!({"filePath":file,"line":line})))
    }

    fn describe(
        &mut self,
        loc: Location,
        index: u32,
        is_current: bool,
        ordinal: Option<usize>,
    ) -> Result<Value> {
        let name = self.class_name(loc.class)?;
        let method = self.method(loc)?.name;
        let (package, short) = name.rsplit_once('.').unwrap_or(("", &name));
        let origin = if package.is_empty() {
            String::new()
        } else {
            format!(" ({package})")
        };
        let line = self.line(loc)?;
        let number = line.map_or_else(|| "unknown".to_owned(), |line| line.to_string());
        let suffix = ordinal.map(|n| format!(" [{n}]")).unwrap_or_default();
        let mut frame = json!({"presentation":format!("{method}:{number}, {short}{origin}{suffix}"),"index":index,"isCurrent":is_current});
        if let Some(uri) = self.sources.uri(&name) {
            frame["file"] = json!(uri);
        }
        if let Some(n) = line {
            frame["line"] = json!(n);
        }
        Ok(frame)
    }

    fn select_thread(&mut self, current: u64, thread: &str, enhanced: bool) -> Result<u64> {
        let ids = self.ordered_threads(Some(current))?;
        if enhanced
            && thread.bytes().all(|b| b.is_ascii_digit())
            && let Ok(id) = thread.parse()
            && ids.contains(&id)
        {
            return Ok(id);
        }
        // The label is an opaque identifier. Use its number to avoid a JDWP
        // round trip per thread, but always verify the complete label.
        if let Some((_, tail)) = thread.rsplit_once("\"@")
            && let Some(digits) = tail.split([' ', ':']).next()
            && let Ok(id) = digits.parse()
            && ids.contains(&id)
            && let Ok((code, _)) = self.wire.thread_status(id)
            && self
                .thread_label(id, code)
                .is_ok_and(|label| label == thread)
        {
            return Ok(id);
        }
        let mut names = Vec::new();
        for id in ids.iter().take(200) {
            if let Ok((code, _)) = self.wire.thread_status(*id)
                && let Ok(name) = self.thread_label(*id, code)
            {
                if name == thread {
                    return Ok(*id);
                }
                names.push(name);
            }
        }
        if ids.len() > 200 {
            names.push("…".to_owned());
        }
        anyhow::bail!(
            "Thread '{thread}' not found. Available threads: [{}]",
            names.join(", ")
        )
    }

    pub fn stack(
        &mut self,
        current: u64,
        thread: Option<String>,
        offset: u32,
        limit: u32,
        enhanced: bool,
    ) -> Result<Value> {
        ensure!(limit > 0, "Limit must be positive.");
        // A thread page is capped at 200. A stack page merely defaults to
        // 200. Keep a separate response bound for very deep JVM stacks.
        let limit = limit.min(4096);
        let id = match &thread {
            Some(s) => self.select_thread(current, s, enhanced)?,
            None => current,
        };
        let (status, suspended) = self.wire.thread_status(id)?;
        ensure!(suspended, "Thread is running");
        let label = self.thread_label(id, status)?;
        let count = self.wire.frame_count(id)?;
        let length = count.saturating_sub(offset).min(limit);
        let mut frames = Vec::with_capacity(length as usize);
        if length > 0 {
            // Fetch frame locations once. Only the visible page needs method
            // names and source lines, but numbering the top method requires
            // the entire stack and must not restart at an offset.
            ensure!(count <= 100_000, "JVM stack exceeds the frame limit");
            let stack = self.wire.frames(id, 0, count as i32)?;
            let top = stack.first().map(|frame| frame.location);
            let same_method = |loc: Location| {
                top.is_some_and(|first| first.class == loc.class && first.method == loc.method)
            };
            let mut depth = stack.iter().filter(|f| same_method(f.location)).count();
            let recursive = depth > 1;
            for (i, frame) in stack
                .into_iter()
                .enumerate()
                .take((offset + length) as usize)
            {
                let index = i as u32;
                let ordinal = (recursive && same_method(frame.location)).then(|| {
                    let n = depth;
                    depth -= 1;
                    n
                });
                if index >= offset {
                    frames.push(self.describe(
                        frame.location,
                        index,
                        index == 0 && current == id,
                        ordinal,
                    )?);
                }
            }
        }
        Ok(json!({"frames":frames,"threadId":label,"totalFrames":count}))
    }
}
