//! OS-neutral path canonicalization and root-alias matching.
//! Keep security-critical containment rules in one Layer 0 module so Linux,
//! macOS (/var -> /private/var) and Windows (verbatim \\?\ and drive casing)
//! share the same invariants without scattering platform branches.
use std::{
    env, io,
    path::{Component, Path, PathBuf},
};

const MAX_ALIAS_DEPTH: usize = 64;

/// Canonicalize a filesystem path while avoiding unnecessary Windows verbatim
/// (`\\?\`) prefixes that break `cap-std`, file URIs and external JVM tools.
pub fn canonical_path(path: &Path) -> io::Result<PathBuf> {
    let canonical = path.canonicalize()?;
    Ok(normalize_canonical(canonical))
}

pub(crate) fn normalize_canonical(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(simplified) = simplify_windows_verbatim(&path) {
            return simplified;
        }
    }
    path
}

#[cfg(any(windows, test))]
fn simplify_windows_verbatim(path: &Path) -> Option<PathBuf> {
    let raw = path.to_str()?;
    let stripped = if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        let rest = raw.strip_prefix(r"\\?\")?;
        let bytes = rest.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            rest.to_owned()
        } else {
            return None;
        }
    };
    if stripped.len() >= 248 {
        return None;
    }
    // Keep verbatim form when any component has a trailing dot/space.
    if stripped
        .split(['\\', '/'])
        .any(|part| !part.is_empty() && part != "." && part != ".." && part.ends_with([' ', '.']))
    {
        return None;
    }
    Some(PathBuf::from(stripped))
}

/// Produce a lexically clean absolute path without following symlinks.
/// Used to remember the caller's original project-root alias (for example
/// `/var/folders/...` on macOS when `canonical_path` yields `/private/var/...`).
pub(crate) fn lexical_absolute(path: &Path) -> Option<PathBuf> {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        env::current_dir().ok()?.join(path)
    };
    let mut out = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                // Only pop normal segments; never guess across symlinked parents.
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                } else {
                    return None;
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    Some(out)
}

/// Strip a known prefix path, handling platform-specific path equality rules.
pub(crate) fn strip_prefix_os<'a>(path: &'a Path, prefix: &Path) -> Option<&'a Path> {
    if let Ok(rest) = path.strip_prefix(prefix) {
        return Some(rest);
    }
    #[cfg(windows)]
    {
        let mut p_it = path.components();
        let mut pre_it = prefix.components();
        for pre in pre_it.by_ref() {
            let cur = p_it.next()?;
            match (cur, pre) {
                (Component::Prefix(a), Component::Prefix(b)) => {
                    if !a
                        .as_os_str()
                        .to_string_lossy()
                        .eq_ignore_ascii_case(&b.as_os_str().to_string_lossy())
                    {
                        return None;
                    }
                }
                (a, b) if a == b => {}
                _ => return None,
            }
        }
        return Some(p_it.as_path());
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Locate the shallowest ancestor of `path` that canonicalizes to `root` and
/// return the uncanonicalized remainder beneath it.
///
/// Stopping at the shallowest match preserves containment: any symlink inside
/// the project remains in the returned relative path and is still checked by
/// `cap-std`.
pub(crate) fn strip_canonical_root<'a>(path: &'a Path, root: &Path) -> Option<&'a Path> {
    let mut prefix = PathBuf::new();
    let mut depth = 0usize;
    let mut components = path.components();
    while let Some(component) = components.next() {
        match component {
            Component::ParentDir => return None,
            Component::CurDir => continue,
            other => prefix.push(other.as_os_str()),
        }
        depth += 1;
        if depth > MAX_ALIAS_DEPTH {
            return None;
        }
        if matches!(component, Component::Normal(_) | Component::RootDir)
            && canonical_path(&prefix).ok().as_deref() == Some(root)
        {
            return Some(components.as_path());
        }
    }
    None
}

/// Detect whether the filesystem backing `dir` treats entry names as
/// case-sensitive, matching IDEA's `RefreshWorker.adjustCaseSensitivity`
/// without writing to disk or using `unsafe`.
pub(crate) fn is_case_sensitive(dir: &Path) -> bool {
    if let Some(sensitive) = probe_dir_entries(dir) {
        return sensitive;
    }
    for ancestor in dir.ancestors() {
        let (Some(parent), Some(name)) = (ancestor.parent(), ancestor.file_name()) else {
            break;
        };
        if let Some(sensitive) = probe_entry(parent, name) {
            return sensitive;
        }
    }
    #[cfg(target_os = "linux")]
    {
        true
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

fn probe_dir_entries(dir: &Path) -> Option<bool> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten().take(32) {
        if let Some(sensitive) = probe_entry(dir, &entry.file_name()) {
            return Some(sensitive);
        }
    }
    None
}

fn probe_entry(parent: &Path, name: &std::ffi::OsStr) -> Option<bool> {
    let raw = name.to_str()?;
    let flipped = flip_first_ascii_letter(raw)?;
    let orig_meta = std::fs::symlink_metadata(parent.join(raw)).ok()?;
    match std::fs::symlink_metadata(parent.join(&flipped)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Some(true),
        Ok(flip_meta) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                Some(orig_meta.dev() != flip_meta.dev() || orig_meta.ino() != flip_meta.ino())
            }
            #[cfg(not(unix))]
            {
                let _ = (orig_meta, flip_meta);
                Some(false)
            }
        }
        Err(_) => None,
    }
}

fn flip_first_ascii_letter(name: &str) -> Option<String> {
    let mut bytes = name.as_bytes().to_vec();
    for b in &mut bytes {
        if b.is_ascii_lowercase() {
            *b = b.to_ascii_uppercase();
            return String::from_utf8(bytes).ok();
        }
        if b.is_ascii_uppercase() {
            *b = b.to_ascii_lowercase();
            return String::from_utf8(bytes).ok();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_verbatim_simplification_preserves_long_and_trailing_dot_paths() {
        assert_eq!(
            simplify_windows_verbatim(Path::new(r"\\?\C:\Users\dev\app")),
            Some(PathBuf::from(r"C:\Users\dev\app"))
        );
        assert_eq!(
            simplify_windows_verbatim(Path::new(r"\\?\UNC\server\share\repo")),
            Some(PathBuf::from(r"\\server\share\repo"))
        );
        assert_eq!(
            simplify_windows_verbatim(Path::new(r"\\?\C:\Users\dev\trailing.")),
            None
        );
        assert_eq!(
            simplify_windows_verbatim(Path::new(r"\\?\Volume{1234}\repo")),
            None
        );
    }
}
