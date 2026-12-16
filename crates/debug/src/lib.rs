//! Debugger domain shared by the service and editor adapters.
mod attach;
mod breakpoints;
mod dumps;
mod manager;
mod memory;
pub use memory::{FieldRead, MemoryQuery, SnapshotOptions};
mod runtime;
mod session;
mod values;
mod vm;
pub use breakpoints::{Breakpoints, View};
pub use manager::Manager;
pub use session::{Action, Control, Inspect, Session};
