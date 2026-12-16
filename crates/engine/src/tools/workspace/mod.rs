use super::{Invocation, Registry};
mod changelists;
mod files;
mod search;
mod terminal;
mod vcs;
pub(super) fn register(registry: &mut Registry) {
    changelists::register(registry);
    files::register(registry);
    search::register(registry);
    vcs::register(registry);
    terminal::register(registry);
}
