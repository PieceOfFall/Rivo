//! Strict file-name discovery for a new project. Preserve the filesystem's
//! enumeration order when two names occupy the same Java hash bucket.
//! No second directory walk, permanent VFS or index of ignored files.
use super::{Budget, Project, Scope, Search, glob, search_result, slash};
use anyhow::{Result, ensure};
use serde_json::{Value, json};

/// Java String.hashCode and HashMap spread, including UTF-16 surrogate pairs.
/// Capacity starts at 16 and doubles when the load exceeds 3/4.
pub fn java_name_bucket(name: &str, count: usize) -> u32 {
    let hash = name
        .encode_utf16()
        .fold(0u32, |h, c| h.wrapping_mul(31).wrapping_add(u32::from(c)));
    let size = count.min(1 << 29);
    let capacity = (size * 4).div_ceil(3).next_power_of_two().max(16);
    (hash ^ (hash >> 16)) & (capacity as u32 - 1)
}

#[derive(Default)]
struct Folder {
    names: usize,
    paths: Vec<String>,
}

#[derive(Default)]
struct Results {
    folders: Vec<Folder>,
    pending_bytes: usize,
    hits: Vec<Value>,
}

impl Results {
    fn finish_to(&mut self, depth: usize, cap: usize) -> bool {
        while self.folders.len() > depth {
            let mut dir = self.folders.pop().unwrap();
            if dir.paths.len() > 1 {
                dir.paths.sort_by_cached_key(|path| {
                    let name = path.rsplit('/').next().unwrap_or(path);
                    java_name_bucket(name, dir.names)
                });
            }
            for path in dir.paths {
                self.pending_bytes -= path.len() + std::mem::size_of::<String>();
                self.hits.push(json!({"filePath":path}));
                if self.hits.len() > cap {
                    return true;
                }
            }
        }
        false
    }
}

impl Project {
    pub(super) fn strict_files(
        &self,
        request: &Search,
        scope: &Scope,
        cap: usize,
        budget: &Budget,
    ) -> Result<Value> {
        let pattern = glob(&request.q)?.compile_matcher();
        let mut out = Results::default();
        let mut reason = None;
        let all = request.include_excluded;
        for entry in self.walk_builder(all, !all).build() {
            ensure!(!budget.cancel.is_cancelled(), "Request cancelled");
            if budget.remaining().is_zero() {
                reason = Some("The search timed out. Narrow the query or pass paths.");
                break;
            }
            let Ok(entry) = entry else {
                reason = Some("Some paths could not be read");
                continue;
            };
            if out.finish_to(entry.depth(), cap) {
                return Ok(search_result(out.hits, cap, reason));
            }
            let Some(kind) = entry.file_type() else {
                continue;
            };
            if let Some(folder) = out.folders.last_mut() {
                folder.names += 1;
                if kind.is_file() {
                    let path = slash(entry.path().strip_prefix(self.root())?);
                    if scope.matches(&path) && pattern.is_match(&path) {
                        out.pending_bytes += path.len() + std::mem::size_of::<String>();
                        if out.pending_bytes > 16 << 20 {
                            reason = Some(
                                "Too many matching files in a directory. Narrow the query or pass paths.",
                            );
                            break;
                        }
                        folder.paths.push(path);
                    }
                }
            }
            if kind.is_dir() {
                out.folders.push(Folder::default())
            }
        }
        out.finish_to(0, cap);
        Ok(search_result(out.hits, cap, reason))
    }
}
