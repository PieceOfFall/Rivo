use super::{Invocation, Registry};
use crate::schema::{Access, Tool, string, tool};
mod breakpoints;
mod inspect;
mod memory;
mod sessions;

fn scoped(name: &'static str, description: &'static str) -> Tool {
    tool(name, description)
        .opt(
            "sessionId",
            string(),
            "A debug session ID. Omit for a single active session.",
        )
        .access(Access::Execute)
}

pub(super) fn register(registry: &mut Registry) {
    breakpoints::register(registry);
    sessions::register(registry);
    memory::register(registry);
    inspect::register(registry);
}
