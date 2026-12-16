//! Format adapters for project-scoped data exchange.
pub use rivo_db_core::{Cell, Column, Row, Table};
pub mod duckdb;
pub mod input;
pub mod output;
