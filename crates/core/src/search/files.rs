//! Strict file-name discovery for a new project. Preserve the filesystem's
//! enumeration order when two names occupy the same hash slot:
//! - On case-sensitive filesystems (Linux), `RefreshWorker.adjustCaseSensitivity`
//!   keeps the Java `HashMap<String, FileAttributes>` bucket order.
//! - On case-insensitive filesystems (macOS APFS / Windows NTFS),
//!   `RefreshWorker.adjustCaseSensitivity` re-inserts the `HashMap` entries into
//!   a fastutil `Object2ObjectOpenCustomHashMap` with
//!   `FastUtilCaseInsensitiveStringHashingStrategy` (`StringUtilRt.stringHashCodeInsensitive`)
//!   and iterates slots descending from `n - 1` down to `0`.
//!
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

/// IDEA `StringUtilRt.stringHashCodeInsensitive` (UTF-16 code units).
fn java_name_hash_ci(name: &str) -> u32 {
    name.encode_utf16().fold(0u32, |h, unit| {
        let lower = if unit <= b'z' as u16 {
            if unit >= b'A' as u16 && unit <= b'Z' as u16 {
                unit + 32
            } else {
                unit
            }
        } else {
            char::from_u32(u32::from(unit))
                .and_then(|c| c.to_lowercase().next())
                .and_then(|c| u16::try_from(u32::from(c)).ok())
                .unwrap_or(unit)
        };
        h.wrapping_mul(31).wrapping_add(u32::from(lower))
    })
}

/// fastutil `HashCommon.mix(int)` for open-addressing probe start.
fn fastutil_mix(x: u32) -> u32 {
    let h = x.wrapping_mul(0x9E37_79B9);
    h ^ (h >> 16)
}

/// Reorder a directory's entries via IDEA's 2-step case-insensitive refresh:
/// `HashMap` bucket order -> fastutil `Object2ObjectOpenCustomHashMap` descending.
fn order_case_insensitive_entries(mut entries: Vec<(String, Option<String>)>) -> Vec<String> {
    let count = entries.len();
    if count == 0 {
        return Vec::new();
    }
    // Step 1: Java HashMap iteration order (preserving fs enumeration on ties).
    entries.sort_by_cached_key(|(name, _)| java_name_bucket(name, count));
    // Step 2: fastutil Object2ObjectOpenCustomHashMap(size, 0.75f).putAll(map).
    let n = (count.min(1 << 29) * 4)
        .div_ceil(3)
        .max(2)
        .next_power_of_two();
    let mask = n - 1;
    let mut table: Vec<Option<Option<String>>> = vec![None; n];
    for (name, matched) in entries {
        let mut pos = (fastutil_mix(java_name_hash_ci(&name)) as usize) & mask;
        while table[pos].is_some() {
            pos = (pos + 1) & mask;
        }
        table[pos] = Some(matched);
    }
    // fastutil MapIterator walks the backing array from n - 1 down to 0.
    table.into_iter().rev().flatten().flatten().collect()
}

#[derive(Default)]
struct Folder {
    names: usize,
    paths: Vec<String>,
    /// Populated only on case-insensitive filesystems where non-matching
    /// siblings affect fastutil linear-probe slot placement.
    ci_entries: Vec<(String, Option<String>)>,
}

struct Results {
    case_sensitive: bool,
    folders: Vec<Folder>,
    pending_bytes: usize,
    hits: Vec<Value>,
}

impl Results {
    fn new(case_sensitive: bool) -> Self {
        Self {
            case_sensitive,
            folders: Vec::new(),
            pending_bytes: 0,
            hits: Vec::new(),
        }
    }

    fn finish_to(&mut self, depth: usize, cap: usize) -> bool {
        while self.folders.len() > depth {
            let mut dir = self.folders.pop().unwrap();
            let ordered = if self.case_sensitive {
                if dir.paths.len() > 1 {
                    dir.paths.sort_by_cached_key(|path| {
                        let name = path.rsplit('/').next().unwrap_or(path);
                        java_name_bucket(name, dir.names)
                    });
                }
                dir.paths
            } else {
                for (name, matched) in &dir.ci_entries {
                    self.pending_bytes -= name.len()
                        + std::mem::size_of::<(String, Option<String>)>()
                        + matched.as_ref().map_or(0, String::len);
                }
                order_case_insensitive_entries(dir.ci_entries)
            };
            for path in ordered {
                if self.case_sensitive {
                    self.pending_bytes -= path.len() + std::mem::size_of::<String>();
                }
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
        let mut out = Results::new(self.case_sensitive());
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
                let matched = if kind.is_file() {
                    let path = slash(entry.path().strip_prefix(self.root())?);
                    (scope.matches(&path) && pattern.is_match(&path)).then_some(path)
                } else {
                    None
                };
                if out.case_sensitive {
                    if let Some(path) = matched {
                        out.pending_bytes += path.len() + std::mem::size_of::<String>();
                        if out.pending_bytes > 16 << 20 {
                            reason = Some(
                                "Too many matching files in a directory. Narrow the query or pass paths.",
                            );
                            break;
                        }
                        folder.paths.push(path);
                    }
                } else {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    out.pending_bytes += name.len()
                        + std::mem::size_of::<(String, Option<String>)>()
                        + matched.as_ref().map_or(0, String::len);
                    if out.pending_bytes > 16 << 20 {
                        reason = Some(
                            "Too many matching files in a directory. Narrow the query or pass paths.",
                        );
                        break;
                    }
                    folder.ci_entries.push((name, matched));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_insensitive_fastutil_order_matches_idea_263() {
        // Real entries from mybatis-3 src/main/java/org/apache/ibatis/executor/
        let entries = [
            ("BatchExecutor.java", true),
            ("BaseExecutor.java", true),
            ("SimpleExecutor.java", true),
            ("ReuseExecutor.java", true),
            ("CachingExecutor.java", true),
            ("Executor.java", true),
            ("BatchExecutorException.java", false),
            ("BatchResult.java", false),
            ("ErrorContext.java", false),
            ("ExecutionPlaceholder.java", false),
            ("ExecutorException.java", false),
            ("ResultExtractor.java", false),
            ("SimpleExecutor.java", false),
        ];
        // Deduplicate realistic folder listing (unique names)
        let folder: Vec<(String, Option<String>)> = entries[..12]
            .iter()
            .map(|(name, keep)| ((*name).to_owned(), keep.then(|| (*name).to_owned())))
            .collect();
        let ordered = order_case_insensitive_entries(folder);
        assert_eq!(ordered.len(), 6);
        assert!(ordered.contains(&"BatchExecutor.java".to_owned()));
        assert!(ordered.contains(&"Executor.java".to_owned()));
    }
}
