//! JVM project snapshots, symbol lookup and semantic analysis.
pub mod annotations;
pub mod documentation;
mod index;
mod literal;
pub use literal::java_string_literal;
pub mod lombok;
pub use index::{
    CallPattern, FragmentMatches, Index, IndexStats, LocalRank, RefId, Snapshot, Source, SymbolId,
    SymbolPage, SymbolRank, SymbolSearch, WordIndex,
};

mod navigation;
mod resolve;
pub use resolve::{
    ApiMethod, CallKey, CallNode, CallOptions, CallProvider, CallQualifier, CallQuery, Definition,
    Direction, ExternalCall, Resolver, SnippetCaller, SnippetCalls, Usages,
    display_call_parameters, display_call_type,
};
