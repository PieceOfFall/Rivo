//! Compact, language-neutral source facts for headless JVM tooling.
//! Parse trees only live for the duration of extraction.
mod binary;
mod compact;
pub use compact::Names;
mod entry;
mod integral;
pub use integral::{Integral, long_literal};
mod java;
mod java_identifiers;
pub mod javadoc;
pub use java_identifiers::{
    identifier_escapes, java_identifier, java_identifier_start, java_keyword,
};
mod model;
mod operation;
pub use operation::{Operation, Operator, Promotion};
mod parse;
mod recovery;
mod result_context;
pub use result_context::{ResultContext, switch_statement};

pub use entry::is_main;
pub use java::anonymous::type_token as creation_type_token;
pub use java::duplicates::Fragment as JavaFragment;
pub use java::visits::OWNER_VISIT_LIMIT;
pub use model::*;
pub use parse::{
    parse, parse_call_source, parse_java_mirror, parse_library, parse_project,
    parse_qualifier_source, syntax_tree,
};
mod kotlin;
mod kotlin_recovery;
mod uses;
pub use uses::expression;
