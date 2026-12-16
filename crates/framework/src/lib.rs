//! Source bindings for JVM frameworks, independent of the wire protocol.
mod cache;
mod java_beans;
pub mod mapstruct;
pub mod mybatis;

pub use rivo_java::annotations;
pub mod persistence;
pub mod spring;
