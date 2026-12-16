//! Optional workflows. These bindings never enter the strict catalog.
use super::{Invocation, Registry};
mod advice;
mod affected;
mod autoconfigure;
mod config;
mod context;
mod failure;
mod flow;
mod gateway;
mod generated;
mod http;
mod impact;
mod mapping;
mod mapstruct;
mod spring;
mod sql;
mod validation;

pub(super) fn register(r: &mut Registry, config: &crate::Config) {
    advice::register(r);
    autoconfigure::register(r);
    context::register(r);
    config::register(r);
    spring::register(r);
    sql::register(r);
    mapping::register(r);
    mapstruct::register(r);
    http::register(r);
    gateway::register(r);
    impact::register(r);
    affected::register(r);
    failure::register(r);
    flow::register(r);
    generated::register(r);
    validation::register(r, config);
}
