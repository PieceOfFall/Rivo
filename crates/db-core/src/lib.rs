//! Shared driver contracts. Connection secrets never appear in serialized catalogs.
mod endpoint;
pub use endpoint::{Dbms, Endpoint, Login};
mod request;
mod table;
pub use request::{Request, identifier};
pub use table::{Cell, Column, MAX_COLUMNS, MAX_ROWS, MAX_TABLE_BYTES, Row, Table};
mod metadata;
pub use metadata::{Field, Namespace, Object, Schema};
