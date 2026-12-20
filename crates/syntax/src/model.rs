use serde::{Deserialize, Serialize};
use std::{ops::Range, path::Path};

#[derive(Debug, Serialize, Deserialize, Clone, Copy, Eq, PartialEq)]
pub enum Lang {
    Java,
    Kotlin,
}
impl Lang {
    pub fn for_path(path: impl AsRef<Path>) -> Option<Self> {
        match path.as_ref().extension()?.to_str()? {
            "java" => Some(Self::Java),
            "kt" | "kts" => Some(Self::Kotlin),
            _ => None,
        }
    }
}

/// Resolve these source facts in the caller's snapshot. A dependency edit
/// can change a target's type without changing this file.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum FunctionalKind {
    Lambda(u16),
    MethodRef {
        type_qualifier: bool,
    },
    /// Terminal type token in a named constructor reference (Type::new).
    ConstructorRef {
        token: u32,
    },
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct FunctionalSite {
    pub kind: FunctionalKind,
    pub target: FunctionalTarget,
    pub result: Expr,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum FunctionalTarget {
    Declared(String),
    Argument { call: u32, index: u16 },
    Outer(u32),
    Assigned(u32),
    Unknown,
}

impl FunctionalSite {
    pub fn accepts_arity(&self, count: usize) -> bool {
        match self.kind {
            FunctionalKind::Lambda(n) => n as usize == count,
            FunctionalKind::MethodRef { .. } | FunctionalKind::ConstructorRef { .. } => true,
        }
    }
}

/// Byte range in the original UTF-8 buffer plus 1-based IDE coordinates.
#[derive(Debug, Serialize, Deserialize, Clone, Copy, Eq, PartialEq, Default, Hash)]
pub struct Span {
    pub start: u32,
    pub end: u32,
    pub line: u32,
    pub column: u32,
}
impl Span {
    pub fn range(&self) -> Range<usize> {
        self.start as usize..self.end as usize
    }
    pub fn contains(&self, byte: usize) -> bool {
        self.range().contains(&byte)
    }
}
#[derive(Debug, Serialize, Deserialize, Clone, Copy, Eq, PartialEq)]
pub enum Kind {
    Class,
    Interface,
    Record,
    Enum,
    Annotation,
    Object,
    Method,
    Constructor,
    Field,
    Constant,
    Local,
}
impl Kind {
    pub fn is_type(self) -> bool {
        matches!(
            self,
            Self::Class
                | Self::Interface
                | Self::Record
                | Self::Enum
                | Self::Annotation
                | Self::Object
        )
    }
    pub fn callable(self) -> bool {
        matches!(self, Self::Method | Self::Constructor)
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Annotation {
    pub name: String,
    pub args: String,
    pub at: Span,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Parameter {
    pub name: String,
    pub ty: String,
    pub at: Span,
}

/// Protocol locations include any documentation directly attached to a declaration.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeclarationRange {
    pub start_line: u32,
    pub start_column: u32,
    pub end_line: u32,
    pub end_column: u32,
}

/// A declaration with a file-local parent id. Only source facts are cached so that
/// changes in another module never leave a stale resolved target on disk.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Symbol {
    pub name: String,
    pub kind: Kind,
    pub at: Span,
    pub extent: Range<u32>,
    pub declaration: DeclarationRange,
    pub owner: Option<u32>,
    pub ty: String,
    pub params: Vec<Parameter>,
    pub parents: Vec<String>,
    pub type_params: Vec<String>,
    pub annotations: Vec<Annotation>,
    /// A top-level @deprecated tag on the bound documentation comment.
    /// This is independent of any annotation with a similar name.
    pub doc_deprecated: bool,
    pub flags: Vec<String>,
    pub value: Expr,
}
impl Symbol {
    pub fn is_anonymous(&self) -> bool {
        self.kind == Kind::Class && self.has_flag("anonymous")
    }
    pub fn annotated(&self, name: &str) -> Option<&Annotation> {
        self.annotations
            .iter()
            .find(|a| a.name.rsplit('.').next() == Some(name))
    }
    pub fn has_flag(&self, name: &str) -> bool {
        self.flags.iter().any(|f| f == name)
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Import {
    pub path: String,
    pub is_static: bool,
    pub alias: Option<String>,
    pub at: Span,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Diagnostic {
    pub at: Span,
    pub message: String,
}

/// A this(...) or super(...) invocation in a Java constructor. This has
/// no editable identifier and must never become a class rename occurrence.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum ConstructorCall {
    Source {
        current: bool,
        arguments: Box<[Expr]>,
    },
    /// Both descriptors are erased. A missing invocation means unknown,
    /// never a reason to assume a no-argument parent constructor.
    Binary {
        descriptor: Box<str>,
        delegate: Option<(bool, Box<str>)>,
    },
}

/// Explicit type uses on an array path. Depth zero is the array itself
/// and the final depth is the leaf type. Prefix annotations remain in
/// their original declaration lists until their @Target is resolved.
#[derive(Debug, Default, Serialize, Deserialize, Clone)]
pub struct TypeAnnotations {
    pub dimensions: u16,
    pub postfix: u16,
    pub explicit: Vec<(u16, Annotation)>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum LookupClass {
    Literal(String),
    ForName { owner: String, binary: String },
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum LookupSite {
    Method(MethodLookup),
    Accessor {
        qualifier: Option<String>,
        name: String,
        parameter: Option<String>,
    },
    Class {
        binary: arcstr::ArcStr,
        qualified: bool,
        levels: u8,
    },
}

/// A named reflective method reference. Only resolved Java factories qualify.
/// An unknown parameter list cannot establish a runtime method binding.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct MethodLookup {
    pub class: LookupClass,
    pub factory: MethodFactory,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum MethodFactory {
    Class {
        declared: bool,
        parameters: Option<Box<[String]>>,
    },
    Handle {
        call: u32,
        signature: Option<HandleSignature>,
    },
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct HandleSignature {
    pub factories: Box<[u32]>,
    pub result: String,
    pub parameters: Box<[String]>,
}

/// Java primitive value types. Arrays, wrappers and void are excluded.
pub fn java_primitive(ty: &str) -> bool {
    matches!(
        ty,
        "boolean" | "byte" | "char" | "short" | "int" | "long" | "float" | "double"
    )
}

/// Compact shapes for single-purpose Java methods. Identifier offsets are
/// file-local references, never conclusions about a resolved declaration.
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
pub enum SimpleBody {
    ReturnsMember(u32),
    ReturnsLiteral,
    Computes {
        left: Option<u32>,
        right: Option<u32>,
    },
    Updates {
        field: u32,
        input: Option<u32>,
        returns_this: bool,
    },
    EmptyConstructor,
    UnverifiedInitializer,
}

/// JVMS §4.1. Keep the raw version pair for consumers that distinguish
/// preview classes from regular classes produced by the same compiler.
#[derive(Debug, Default, Clone, Copy)]
pub struct ClassVersion {
    pub minor: u16,
    pub major: u16,
}

/// Per-method navigation data of a transient JVM declaration. The binary
/// signature remains authoritative even when the display location changes.
#[derive(Debug, Clone)]
pub struct BinaryMethod {
    pub local: u32,
    pub descriptor: Box<str>,
    /// Positions without a MethodParameters or LocalVariableTable name.
    pub inferred: Box<[u8]>,
    /// Declaration in the matching SourceFile, if its erasure agrees.
    pub source: Option<u32>,
}

/// Non-code spans that need different word boundaries from Java identifiers.
/// Offsets refer to the original bytes, including delimiters.
#[derive(Debug, Serialize, Deserialize, Clone, Copy, Eq, PartialEq)]
pub enum JavaText {
    Comment,
    String,
    TextBlock,
    Character,
}

/// Source names only. Resolving service types depends on the current set
/// of project classes and the imports of this descriptor.
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct JavaModule {
    pub name: String,
    pub exports: std::collections::BTreeSet<String>,
    pub services: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Unit {
    pub lang: Lang,
    pub hash: [u8; 32],
    pub package: String,
    /// Direct annotations on a Java package or module declaration.
    pub container_annotations: Box<[Annotation]>,
    pub module: Option<Box<JavaModule>>,
    pub imports: Vec<Import>,
    pub symbols: Vec<Symbol>,
    /// The ABI omits private fields and methods, but a class containing
    /// instance state is not a static utility class. Binary units are transient.
    #[serde(skip)]
    pub hidden_instance_members: bool,
    /// Named member classes declared by this class file (JVMS 4.7.6).
    /// Separate binary units retain their original paths and local IDs.
    #[serde(skip)]
    pub binary_inners: Box<[String]>,
    /// Primary type name inferred from the package and SourceFile attribute.
    #[serde(skip)]
    pub binary_source: Option<Box<str>>,
    #[serde(skip)]
    pub binary_version: Option<ClassVersion>,
    /// Visible JVM descriptors for read-only call candidates, indexed by
    /// declaration id. The source index never persists library signatures.
    #[serde(skip)]
    pub binary_methods: Vec<BinaryMethod>,
    /// Structural method-body signatures in a project source file.
    pub java_fragments: Box<[crate::JavaFragment]>,
    pub doc_references: Vec<crate::javadoc::DocReference>,
    // Sparse call metadata keyed by identifier offsets in traversal order.
    pub(crate) result_contexts: Vec<(u32, crate::ResultContext)>,
    pub(crate) method_arguments: Vec<(u32, Box<[String]>)>,
    pub(crate) java_text: Vec<(Range<u32>, JavaText)>,
    pub(crate) owner_positions: Box<[(u32, u32)]>,
    pub(crate) type_attrs: std::collections::BTreeMap<u32, TypeAnnotations>,
    pub(crate) parameter_attrs: std::collections::BTreeMap<u32, Vec<Annotation>>,
    pub(crate) type_bounds: std::collections::BTreeMap<u32, Vec<(String, String)>>,
    /// Declaration and exclusive end of the enclosing block (JLS 6.3).
    pub(crate) local_types: Vec<(u32, u32)>,
    /// Disjoint regions where the result of a Java pattern is known.
    /// Even a declaration with no reachable uses needs an empty entry.
    pub(crate) pattern_scopes: std::collections::BTreeMap<u32, Box<[Range<u32>]>>,
    /// Terminal type identifier of a Java anonymous creation -> local type.
    pub(crate) anonymous_sites: std::collections::BTreeMap<u32, u32>,
    /// Target contexts are stored only for files containing functional expressions.
    pub(crate) functions: Vec<(u32, FunctionalSite)>,
    pub(crate) exceptions: Vec<(u32, Box<[String]>)>,
    pub(crate) delegates: Vec<(u32, ConstructorCall)>,
    pub(crate) lookups: Vec<(u32, LookupSite)>,
    pub(crate) simple_bodies: Vec<(u32, SimpleBody)>,
    /// Non-overridable source methods inferred `@Nullable` by `MethodReturnInferenceVisitor`
    /// (explicit `return null` or nullable-local return). Sorted by local symbol ID.
    pub(crate) inferred_nullable: Vec<u32>,
    /// Sorted local symbol IDs whose final initializer is a negative hex
    /// int literal. The folded value alone cannot identify its spelling.
    pub(crate) negative_hex_initializers: Vec<u32>,
    pub refs: Vec<Reference>,
    pub diagnostics: Vec<Diagnostic>,
}
impl Unit {
    pub fn java_text(&self) -> &[(Range<u32>, JavaText)] {
        &self.java_text
    }

    /// Local class names have no canonical name. Sibling blocks may
    /// legally declare classes with identical enclosing names and members.
    pub fn local_type_at(&self, name: &str, at: u32) -> Option<u32> {
        let before = self
            .local_types
            .partition_point(|(id, _)| self.symbols[*id as usize].at.start <= at);
        self.local_types[..before]
            .iter()
            .rev()
            .find_map(|&(id, end)| {
                (at < end && self.symbols[id as usize].name == name).then_some(id)
            })
    }

    pub fn is_inferred_nullable(&self, local: u32) -> bool {
        self.inferred_nullable.binary_search(&local).is_ok()
    }

    pub fn negative_hex_initializers(&self) -> &[u32] {
        &self.negative_hex_initializers
    }

    pub fn anonymous_at(&self, type_start: u32) -> Option<u32> {
        self.anonymous_sites.get(&type_start).copied()
    }

    /// The base type and arguments are children of the anonymous class
    /// in Java PSI, even though the arguments resolve in the outer scope.
    pub fn in_anonymous_header(&self, owner: u32, offset: u32) -> bool {
        if self.anonymous_sites.is_empty() {
            return false;
        }
        // An argument can itself construct another anonymous class. Its
        // body has a different owner and cannot hide a later argument.
        let start = self.symbols[owner as usize].at.start.min(offset);
        self.anonymous_sites
            .range(start..=offset)
            .rev()
            .any(|(_, &id)| {
                let class = &self.symbols[id as usize];
                class.at.start > offset && class.owner == Some(owner)
            })
    }

    pub fn is_pattern_variable(&self, id: u32) -> bool {
        self.pattern_scopes.contains_key(&id)
    }

    pub fn pattern_variable_at(&self, at: u32) -> Option<u32> {
        self.pattern_scopes
            .keys()
            .copied()
            .find(|&id| self.symbols[id as usize].at.start == at)
    }

    /// Test lexical or flow scope at the reference, after name and owner match.
    pub fn local_visible(&self, id: u32, at: u32) -> bool {
        if let Some(regions) = self.pattern_scopes.get(&id) {
            regions.iter().any(|region| region.contains(&at))
        } else {
            self.symbols[id as usize].extent.contains(&at)
        }
    }

    pub fn is_local_type(&self, id: u32) -> bool {
        self.local_types
            .binary_search_by_key(&id, |&(local, _)| local)
            .is_ok()
    }

    /// Classfile declarations have no project text, reference sites, or
    /// parser diagnostics. Hash the actual bytes used to read their ABI.
    pub fn from_classfile(package: String, bytes: &[u8], symbols: Vec<Symbol>) -> Self {
        Self {
            lang: Lang::Java,
            hash: *blake3::hash(bytes).as_bytes(),
            package,
            container_annotations: Box::default(),
            module: None,
            symbols,
            hidden_instance_members: false,
            binary_inners: Box::default(),
            binary_source: None,
            binary_version: None,
            binary_methods: Vec::new(),
            java_fragments: Box::default(),
            doc_references: Vec::new(),
            result_contexts: Vec::new(),
            method_arguments: Vec::new(),
            java_text: Vec::new(),
            owner_positions: Box::default(),
            type_attrs: Default::default(),
            parameter_attrs: Default::default(),
            type_bounds: Default::default(),
            local_types: Vec::new(),
            pattern_scopes: Default::default(),
            anonymous_sites: Default::default(),
            imports: vec![],
            functions: Default::default(),
            exceptions: Vec::new(),
            delegates: Vec::new(),
            lookups: Vec::new(),
            simple_bodies: Vec::new(),
            inferred_nullable: Vec::new(),
            negative_hex_initializers: Vec::new(),
            refs: vec![],
            diagnostics: vec![],
        }
    }

    /// The bound table normally uses the declaration's byte offset.
    /// Classfiles have no source span. Assign each binary symbol a unique
    /// zero-width slot so a method's type variables can shadow its owner's.
    pub fn record_classfile_bounds(&mut self, local: u32, bounds: Vec<(String, String)>) {
        let symbol = &mut self.symbols[local as usize];
        debug_assert_eq!(symbol.at.line, 0);
        symbol.at.start = local;
        symbol.at.end = local;
        if !bounds.is_empty() {
            self.type_bounds.insert(local, bounds);
        }
    }

    /// Source methods and binary signatures use the same sparse throws table.
    /// Record rows in local declaration order, independent of source offsets.
    pub fn record_exceptions(&mut self, local: u32, names: Vec<String>) {
        if !names.is_empty() {
            debug_assert!(self.exceptions.last().is_none_or(|(id, _)| *id < local));
            self.exceptions.push((local, names.into_boxed_slice()));
        }
    }

    pub fn record_binary_constructor(
        &mut self,
        local: u32,
        descriptor: &str,
        delegate: Option<(bool, &str)>,
    ) {
        debug_assert!(self.delegates.last().is_none_or(|(id, _)| *id < local));
        self.delegates.push((
            local,
            ConstructorCall::Binary {
                descriptor: descriptor.into(),
                delegate: delegate.map(|(current, name)| (current, name.into())),
            },
        ));
    }

    pub fn constructor_call(&self, local: u32) -> Option<&ConstructorCall> {
        self.delegates
            .binary_search_by_key(&local, |(id, _)| *id)
            .ok()
            .map(|i| &self.delegates[i].1)
    }

    pub fn declared_exceptions(&self, local: u32) -> &[String] {
        self.exceptions
            .binary_search_by_key(&local, |(key, _)| *key)
            .map_or(&[], |i| self.exceptions[i].1.as_ref())
    }

    /// For a named constructor reference, the target descriptor belongs
    /// to the new keyword, not the type token used for lookup and rename.
    pub fn constructor_reference_at(&self, token: u32) -> Option<u32> {
        let i = self.functions.partition_point(|(at, _)| *at < token);
        let (offset, site) = self.functions.get(i)?;
        matches!(site.kind, FunctionalKind::ConstructorRef {token: start} if token == start)
            .then_some(*offset)
    }

    /// Functional sites form a sparse, ordered index in source byte coordinates.
    pub fn functional_site(&self, offset: u32) -> Option<&FunctionalSite> {
        let i = self
            .functions
            .binary_search_by_key(&offset, |&(key, _)| key)
            .ok()?;
        Some(&self.functions[i].1)
    }

    /// Reference offset in a zero-argument method whose only statement
    /// returns a simple name or a member of this instance.
    pub fn returned_member(&self, method: u32) -> Option<u32> {
        if let SimpleBody::ReturnsMember(at) = self.simple_body(method)?
            && self.symbols.get(method as usize)?.params.is_empty()
        {
            return Some(at);
        }
        None
    }

    pub fn simple_body(&self, method: u32) -> Option<SimpleBody> {
        let i = self
            .simple_bodies
            .binary_search_by_key(&method, |&(id, _)| id)
            .ok()?;
        Some(self.simple_bodies[i].1)
    }

    pub fn lookup_site(&self, reference: u32) -> Option<&LookupSite> {
        self.lookups
            .binary_search_by_key(&reference, |(id, _)| *id)
            .ok()
            .map(|n| &self.lookups[n].1)
    }

    /// The syntactic context is immutable within a source snapshot. The
    /// target interface of a lambda or reference is still resolved per use.
    pub fn result_context(&self, reference: &Reference) -> crate::ResultContext {
        use crate::ResultContext;
        match reference.kind {
            UseKind::MethodRef => ResultContext::Functional(reference.at.start),
            UseKind::Call => self
                .result_contexts
                .binary_search_by_key(&reference.at.start, |entry| entry.0)
                .map(|i| self.result_contexts[i].1)
                .unwrap_or(ResultContext::Value),
            _ => ResultContext::Value,
        }
    }

    /// Explicit method type arguments belong to the invocation site, with
    /// its own imports and lexical scope, independently of the receiver.
    pub fn method_type_arguments(&self, at: u32) -> &[String] {
        self.method_arguments
            .binary_search_by_key(&at, |entry| entry.0)
            .map(|i| self.method_arguments[i].1.as_ref())
            .unwrap_or_default()
    }

    /// Keep declarations without internal calls or project-only inspection data.
    pub fn discard_references(&mut self) {
        self.refs = Vec::new();
        self.java_fragments = Box::default();
        self.doc_references = Vec::new();
        self.result_contexts = Vec::new();
        self.method_arguments = Vec::new();
        self.lookups = Vec::new();
        self.simple_bodies = Vec::new();
        self.functions = Vec::new();
        self.delegates
            .retain(|(_, call)| matches!(call, ConstructorCall::Binary { .. }));
    }

    /// Ordered intersection bounds on a type or method declaration.
    pub fn upper_bounds<'a>(&'a self, s: &Symbol, name: &'a str) -> impl Iterator<Item = &'a str> {
        self.type_bounds
            .get(&s.at.start)
            .into_iter()
            .flatten()
            .filter(move |(n, _)| n == name)
            .map(|(_, ty)| ty.as_str())
    }

    /// The leftmost upper bound determines the erasure of a Java type
    /// variable. Omit empty bounds to keep ordinary declarations small.
    pub fn first_bound(&self, s: &Symbol, name: &str) -> Option<&str> {
        self.type_bounds
            .get(&s.at.start)?
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, ty)| ty.as_str())
    }

    /// Indexed only for annotated result and parameter types. Use the
    /// span of the declaration name, including for postfix dimensions.
    pub fn type_annotations(&self, at: Span) -> Option<&TypeAnnotations> {
        self.type_attrs.get(&at.start)
    }

    /// Annotations are uncommon on parameters. Keep only the populated entries,
    /// keyed by the byte offset of the parameter name in this compilation unit.
    pub fn parameter_annotations(&self, param: &Parameter) -> &[Annotation] {
        self.parameter_attrs
            .get(&param.at.start)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
    pub fn fqn(&self, id: usize) -> String {
        let mut components = vec![];
        let mut current = Some(id as u32);
        while let Some(index) = current {
            let Some(sym) = self.symbols.get(index as usize) else {
                break;
            };
            components.push(sym.name.as_str());
            current = sym.owner.filter(|n| *n < index);
        }
        if !self.package.is_empty() {
            components.push(&self.package)
        }
        components.reverse();
        components.join(".")
    }
    pub fn signature(&self, id: usize) -> String {
        let mut out = self.fqn(id);
        if let Some(sym) = self.symbols.get(id).filter(|s| s.kind.callable()) {
            out.push('(');
            for (i, p) in sym.params.iter().enumerate() {
                if i > 0 {
                    out.push(',')
                }
                out.push_str(&p.ty);
            }
            out.push(')');
        }
        out
    }
    pub fn enclosing_type(&self, mut owner: Option<u32>) -> Option<usize> {
        while let Some(index) = owner {
            let s = self.symbols.get(index as usize)?;
            if s.kind.is_type() {
                return Some(index as usize);
            }
            owner = s.owner.filter(|n| *n < index);
        }
        None
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
pub enum Expr {
    #[default]
    Unknown,
    Unqualified,
    ArrayItem(u32, u16),
    Typed(arcstr::ArcStr),
    Ref(u32),
    This,
    Super,
    Null,
    Functional(u32),
    LambdaInput(u32, u16),
    Integral(crate::Integral),
    Operation(Box<crate::Operation>),
    /// A Java qualified this expression (JLS 15.8.4).
    EnclosingThis(arcstr::ArcStr),
    /// An immediate superinterface or the enclosing class whose parent
    /// is selected. Keep the super dispatch distinct from a type name.
    QualifiedSuper(arcstr::ArcStr),
}

impl Expr {
    pub fn is_super(&self) -> bool {
        matches!(self, Self::Super | Self::QualifiedSuper(_))
    }
}
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
pub enum UseKind {
    Type,
    Value,
    Call,
    New,
    MethodRef,
    MethodLookup,
    ClassLookup,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Reference {
    pub name: arcstr::ArcStr,
    pub at: Span,
    // One-based declaration index with zero for a top-level reference. A file
    // fits in MAX_FILE_BYTES, so every local symbol id has a successor.
    pub(crate) owner_id: u32,
    pub kind: UseKind,
    pub receiver: Expr,
    pub args: Box<[Expr]>,
}

impl Reference {
    /// Return the zero-based local declaration containing this reference.
    pub fn owner(&self) -> Option<u32> {
        self.owner_id.checked_sub(1)
    }
}
