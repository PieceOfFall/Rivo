//! Track edits between immutable snapshots. An overflow or an incomplete
//! directory map requires a new listener and full content reconciliation.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub(super) use linux::Listener;
#[cfg(not(target_os = "linux"))]
mod portable;
#[cfg(not(target_os = "linux"))]
pub(super) use portable::Listener;
use rivo_core::slash;
use rivo_syntax::Lang;
use std::{collections::HashSet, path::Path};

#[derive(Default)]
pub(super) struct Dirty {
    pub scan: bool,
    pub words: bool,
    pub paths: HashSet<String>,
}
impl Dirty {
    pub fn mark(&mut self, path: &Path) {
        self.words = true;
        if self.scan {
            return;
        }
        if self.paths.len() > 1024
            || super::releases::descriptor(path)
            || path
                .file_name()
                .is_some_and(|name| name == ".gitignore" || name == ".ignore")
        {
            self.scan = true;
            self.paths.clear();
        } else if Lang::for_path(path).is_some() {
            self.paths.insert(slash(path));
        }
    }
}
