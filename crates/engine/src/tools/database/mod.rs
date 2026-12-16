//! Public tool bindings. Database-specific policy and I/O live in the domain.
mod connections;
mod exchange;
mod import;
mod metadata;
mod queries;
use super::{Invocation, Registry};
use crate::schema::{Access, Tool, string, tool};

fn db_tool(name: &'static str, desc: &'static str) -> Tool {
    tool(name, desc).access(Access::Database)
}

fn connection(spec: Tool) -> Tool {
    spec.req(
        "connectionId",
        string(),
        "Data source id returned by list_database_connections.",
    )
}

pub(super) fn register(registry: &mut Registry) {
    connections::register(registry);
    exchange::register(registry);
    import::register(registry);
    queries::register(registry);
    metadata::register(registry);
}
