//! Provider-neutral call trees and the IDEA wire representation.
mod traversal;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::fmt::Write;
pub use traversal::{CallKey, CallProvider, ExternalCall};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CallOptions {
    #[serde(skip)]
    pub idea_compat: bool,
    pub depth: usize,
    pub max_nodes: usize,
    pub max_children: usize,
    pub tree_path: Vec<String>,
    pub child_offset: usize,
}
impl Default for CallOptions {
    fn default() -> Self {
        Self {
            idea_compat: false,
            depth: 5,
            max_nodes: 1000,
            max_children: 50,
            tree_path: vec![],
            child_offset: 0,
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CallNode {
    pub symbol: String,
    pub file_path: String,
    pub line: u32,
    pub usages: usize,
    pub tree_path: Vec<String>,
    pub children: Vec<CallNode>,
    pub total_children: Option<usize>,
    pub child_offset: usize,
    pub recursive: bool,
}

/// A parameter list can belong to the parent of a local class. Keep only
/// the current node's parameters when rendering and sorting its label.
fn display_name(signature: &str) -> &str {
    let base = if signature.ends_with(')') {
        signature
            .rsplit_once('(')
            .map_or(signature, |(name, _)| name)
    } else {
        signature
    };
    &signature[base.rfind('.').map_or(0, |dot| dot + 1)..]
}

impl CallNode {
    pub fn render(&self) -> Result<String> {
        let mut text = String::new();
        self.line(&mut text, "", true)?;
        text.pop();
        Ok(text)
    }
    fn line(&self, out: &mut String, prefix: &str, last: bool) -> Result<()> {
        let connector = if last { "└─" } else { "├─" };
        let expand = if self.total_children != Some(0) {
            "+ "
        } else {
            ""
        };
        let usage = if self.usages > 1 {
            format!("{} usages, ", self.usages)
        } else {
            String::new()
        };
        let path = serde_json::to_string(&self.tree_path)?;
        let file = serde_json::to_string(&self.file_path)?;
        let label = display_name(&self.symbol);
        writeln!(
            out,
            "{prefix}{connector} {expand}{label} [{usage}filePath={file}, treePath={path}]"
        )?;
        let Some(total) = self.total_children else {
            return Ok(());
        };
        let prefix = format!("{prefix}{}", if last { "   " } else { "│  " });
        let offset = self.child_offset + self.children.len();
        for (i, child) in self.children.iter().enumerate() {
            child.line(
                out,
                &prefix,
                i + 1 == self.children.len() && offset >= total,
            )?;
        }
        if offset < total {
            writeln!(
                out,
                "{prefix}└─ … and {} more [treePath={path}, childOffset={offset}]",
                total - offset
            )?;
        } else if self.child_offset > 0 && self.child_offset >= total {
            writeln!(
                out,
                "{prefix}└─ … no more children [treePath={path}, childOffset={offset}, totalChildren={total}]"
            )?;
        }
        Ok(())
    }
}
