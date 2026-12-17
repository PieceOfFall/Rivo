//! Project declarations by local name and optional owner path. Binding
//! invocations and authorizing edits never use these navigation patterns.
mod calls;
mod contributors;
mod matcher;
mod ordering;
mod pattern;
mod prefilter;
mod ranking;
mod symbols;
pub use symbols::{SymbolPage, SymbolRank, SymbolSearch};

use crate::{Resolver, Snapshot};
use anyhow::Result;
pub use calls::CallPattern;
pub(crate) use calls::MAX_HITS;
pub use pattern::LocalRank;
use pattern::Query;
pub(super) use prefilter::Declarations;
use rivo_core::Budget;
