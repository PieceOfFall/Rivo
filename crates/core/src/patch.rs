//! Parse before touching the workspace. Evaluate operations on snapshots,
//! then pass only final changes through the project's guarded transaction.
mod batch;
mod codex;
mod hunks;
mod unified;

use crate::{Budget, Change, Project};
use anyhow::{Result, ensure};
use batch::Batch;
use hunks::Hunk;
use std::{iter::Peekable, path::PathBuf, str::Lines};

type Input<'a> = Peekable<Lines<'a>>;
const MAX_PATCH: usize = 4 << 20;
const MAX_OPS: usize = 4096;
const MAX_BATCH: usize = 128 << 20;
const BEGIN: &str = "*** Begin Patch";
const END: &str = "*** End Patch";

#[derive(Clone, Copy, Eq, PartialEq)]
enum Policy {
    Checked,
    Idea,
}

struct Operation<'a> {
    from: Option<PathBuf>,
    to: Option<PathBuf>,
    body: Body<'a>,
}

enum Body<'a> {
    Add(String),
    Delete,
    Edit(Vec<Hunk<'a>>),
}

impl Project {
    pub fn apply_patch(&self, patch: &str, budget: &Budget) -> Result<String> {
        let (ops, edits) = self.plan_patch(patch, budget)?;
        self.commit(&edits, budget)?;
        Ok(format!("{ops} out of {ops} operations applied."))
    }

    pub fn plan_patch(&self, patch: &str, budget: &Budget) -> Result<(usize, Vec<Change>)> {
        let operations = self.operations(patch, Policy::Checked, budget)?;
        let batch = Batch::evaluate(self, &operations, Policy::Checked, budget)?;
        Ok((operations.len(), batch.changes))
    }

    /// The compatibility API reports missing files, conflicts with existing
    /// destinations and stale hunks per operation. A malformed operation,
    /// ambiguous match or capability failure aborts the entire transaction.
    pub fn apply_idea_patch(&self, patch: &str, budget: &Budget) -> Result<String> {
        let operations = self.operations(patch, Policy::Idea, budget)?;
        let total = operations.len();
        let batch = Batch::evaluate(self, &operations, Policy::Idea, budget)?;
        self.commit(&batch.changes, budget)?;
        let failed = batch.errors.len();
        let mut result = format!("{} out of {total} operations applied.", total - failed);
        if failed != 0 {
            result.push_str(&format!(
                " {failed} operations failed to be applied due to errors:\n"
            ));
            result.push_str(&batch.errors.join("\n"));
        }
        Ok(result)
    }

    fn operations<'a>(
        &self,
        patch: &'a str,
        policy: Policy,
        budget: &Budget,
    ) -> Result<Vec<Operation<'a>>> {
        budget.check()?;
        ensure!(patch.len() <= MAX_PATCH, "Patch exceeds 4 MiB");
        // Bound vectors of slices even when the patch is almost all newlines.
        ensure!(
            patch.lines().nth(262_144).is_none(),
            "Patch exceeds 262144 lines"
        );
        let mut stream = patch.trim_start().lines().peekable();
        if stream.next_if_eq(&BEGIN).is_some() {
            codex::parse(self, stream, policy, budget)
        } else {
            if policy == Policy::Idea {
                ensure!(
                    stream
                        .peek()
                        .is_some_and(|s| s.starts_with("diff --git ") || s.starts_with("--- ")),
                    "patch must include *** Begin Patch"
                );
            }
            unified::parse(self, stream, budget)
        }
    }
}
