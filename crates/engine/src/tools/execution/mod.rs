use super::{Invocation, Registry};
mod build;
mod coverage;
mod debug;
mod gradle;
mod idea;
mod profiling;
mod project;
mod run;
pub(super) fn register(registry: &mut Registry) {
    build::register(registry);
    coverage::register(registry);
    debug::register(registry);
    gradle::register(registry);
    profiling::register(registry);
    project::register(registry);
    run::register(registry);
}
