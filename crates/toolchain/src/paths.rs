//! Ordered compiler inputs for a single module and source set.
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct SourceSet {
    pub module: String,
    pub tests: bool,
}

pub struct Paths {
    pub entries: Vec<PathBuf>,
    pub complete: bool,
    pub(crate) sources: Vec<PathBuf>,
    pub(crate) sets: Vec<SourceSet>,
}
