use super::Session;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::VecDeque;
use tokio::io::AsyncReadExt;

impl Session {
    /// Preserve complete lines and stable absolute offsets while dropping
    /// older content from the returned window. The supervisor bounds the log.
    pub async fn output(&self, start: Option<usize>, limit: usize) -> Result<Value> {
        ensure!(
            (1..=10_000).contains(&limit),
            "maxLines must be between 1 and 10000."
        );
        let run = self
            .process
            .as_ref()
            .context("Process output is unavailable for an attached session")?;
        let mut file = tokio::fs::File::open(&run.path).await?;
        let mut lines = VecDeque::new();
        let mut current = Vec::new();
        let mut total = 0;
        let mut first = 0usize;
        let mut block = [0u8; 32768];
        loop {
            let n = file.read(&mut block).await?;
            if n == 0 {
                break;
            }
            for piece in block[..n].split_inclusive(|b| *b == b'\n') {
                if current.len() <= 4_000_000 {
                    current.extend_from_slice(piece);
                }
                if !piece.ends_with(b"\n") {
                    continue;
                }
                let text = String::from_utf8_lossy(&current).replace("\r\n", "\n");
                current.clear();
                let size = text.chars().count();
                total += size;
                lines.push_back((text, size));
                while total > 1_000_000 {
                    let Some((_, length)) = lines.pop_front() else {
                        break;
                    };
                    total -= length;
                    first += 1;
                }
            }
        }
        if !current.is_empty() && run.code().is_some() {
            let text = String::from_utf8_lossy(&current)
                .chars()
                .take(1_000_000)
                .collect::<String>();
            let size = text.chars().count();
            total += size;
            while total > 1_000_000 {
                let Some((_, len)) = lines.pop_front() else {
                    break;
                };
                first += 1;
                total -= len;
            }
            lines.push_back((text, size));
        }
        let end = first + lines.len();
        let offset = start.unwrap_or(first);
        ensure!(
            (first..=end).contains(&offset),
            "startLine {offset} is outside the available line range {first}..{end}."
        );
        let last = (offset + limit).min(end);
        let output = lines
            .range(offset - first..last - first)
            .map(|(s, _)| s.as_str())
            .collect::<String>();
        let mut result = json!({"sessionId":self.id,"output":output,"startLine":offset,"endLine":last,"availableStartLine":first,"availableEndLine":end,"isRunning":run.code().is_none()});
        if let Some(code) = run.code() {
            result["exitCode"] = code.into();
        }
        Ok(result)
    }
}
