//! Shared Java SE member selection. Checking a call may use a throws list
//! common to multiple overloads. Navigation needs one declaration identity.
mod fields;
use super::{
    Resolver, Ty,
    applicability::{Phase, SourceArguments},
    functional::platform,
};
use crate::RefId;
use rivo_java_se::generics::Method;
use rivo_syntax::{Expr, UseKind};

#[derive(PartialEq, Eq)]
pub struct ApiMethod {
    pub owner: String,
    pub name: String,
    pub params: Vec<String>,
    pub is_static: bool,
    pub varargs: bool,
}

impl ApiMethod {
    /// JDK external annotations are keyed by the declaration's original
    /// parameter types, including generic names and varargs as arrays.
    pub fn annotation_key(&self) -> String {
        format!("{}#{}({})", self.owner, self.name, self.params.join(","))
    }
}

fn declaration(owner: &str, item: &Method) -> Option<ApiMethod> {
    Some(ApiMethod {
        owner: owner.to_owned(),
        name: item.name.to_string(),
        is_static: item.is_static,
        varargs: item.varargs,
        params: item
            .signature()?
            .inputs
            .iter()
            .map(|t| format!("{}{}", t.name, "[]".repeat(t.dimensions)))
            .collect(),
    })
}

/// Keep the invocation expressions when overload selection starts from
/// a source call. Projected argument types alone erase lambda arity.
#[derive(Clone, Copy)]
pub(super) struct PlatformArguments<'a> {
    types: &'a [Ty],
    source: Option<SourceArguments<'a>>,
}

impl<'a> PlatformArguments<'a> {
    pub(super) fn invocation(file: u32, site: &'a rivo_syntax::Reference, types: &'a [Ty]) -> Self {
        Self {
            types,
            source: Some(SourceArguments::invocation(file, site)),
        }
    }
}
impl<'a> From<&'a [Ty]> for PlatformArguments<'a> {
    fn from(types: &'a [Ty]) -> Self {
        Self {
            types,
            source: None,
        }
    }
}

impl Resolver<'_> {
    /// Look up an alternative zero-argument instance method on the receiver
    /// at a call site. Consult the project's Java release, including default
    /// interface methods added after Java 8, and reject unavailable overloads.
    pub fn no_arg_instance_result(&mut self, id: RefId, name: &str) -> Option<String> {
        let site = self.db.reference(id);
        if site.kind != UseKind::Call || !site.args.is_empty() || site.receiver == Expr::Unqualified
        {
            return None;
        }
        let receiver = self.receiver(id.file, site);
        if receiver.unknown() || receiver.dims != 0 || receiver.primitive() {
            return None;
        }
        if self.platform_type(&receiver) {
            return self.select_api(
                self.db.release(id.file),
                &receiver,
                name,
                &[],
                Some(false),
                |_, method| {
                    let signature = method.signature()?;
                    signature
                        .inputs
                        .is_empty()
                        .then(|| signature.output.to_string())
                },
            );
        }
        let mut alternative = site.clone();
        alternative.name = name.into();
        let bound = self.member(id.file, &receiver, &alternative, &[]);
        let target = bound.def?.symbol;
        let symbol = self.db.symbol(target);
        if !symbol.params.is_empty()
            || symbol.has_flag("static")
            || symbol.has_flag("private") && id.file != target.file
            || (!symbol.has_flag("public")
                && self.db.unit(id.file).package != self.db.unit(target.file).package)
        {
            return None;
        }
        (!bound.ty.unknown()).then(|| bound.ty.display())
    }

    /// Return the original declaring type and formal parameters, without
    /// replacing declaration variables by the caller's actual type arguments.
    pub fn api_method(&mut self, id: RefId, sdk: Option<u16>) -> Option<ApiMethod> {
        self.select_declaration(id, sdk, declaration)
    }

    /// Project a fact on the original signature before any call-site
    /// substitution. This uses the very same overload as navigation.
    pub(crate) fn api_method_with<T: PartialEq>(
        &mut self,
        id: RefId,
        fact: impl Fn(&rivo_java_se::generics::Signature) -> T + Copy,
    ) -> Option<(ApiMethod, T)> {
        self.select_declaration(id, None, |owner, method| {
            Some((declaration(owner, method)?, fact(method.signature()?)))
        })
    }

    fn select_declaration<T: PartialEq>(
        &mut self,
        id: RefId,
        sdk: Option<u16>,
        select: impl Fn(&str, &Method) -> Option<T> + Copy,
    ) -> Option<T> {
        let r = self.db.reference(id);
        let release = self.db.release(id.file).or(sdk);
        let (mut receiver, name, statics) = match r.kind {
            UseKind::New => {
                let ty = if let Expr::Typed(ty) = &r.receiver {
                    ty.as_str()
                } else {
                    r.name.as_str()
                };
                (
                    self.ty_at(id.file, r.owner(), ty, r.at.start),
                    "<init>",
                    Some(false),
                )
            }
            UseKind::Call if r.receiver == Expr::Unqualified => {
                let mut candidates = self
                    .db
                    .unit(id.file)
                    .imports
                    .iter()
                    .filter(|i| i.is_static)
                    .filter_map(|i| i.path.rsplit_once('.'))
                    .filter(|(_, short)| *short == "*" || *short == r.name.as_str());
                let owner = candidates.next()?.0;
                if candidates.next().is_some() {
                    return None;
                }
                (Ty::named(owner), r.name.as_str(), Some(true))
            }
            UseKind::Call | UseKind::MethodRef => {
                (self.receiver(id.file, r), r.name.as_str(), None)
            }
            _ => return None,
        };
        // A new expression with a class body has a distinct source type.
        // Its one direct supertype supplies inherited SDK members, unless
        // the body declares a competing source method with this name.
        if r.kind == UseKind::Call
            && receiver.dims == 0
            && let super::types::Identity::Declared(class) = receiver.identity
            && self.db.symbol(class).is_anonymous()
        {
            if self.db.unit(class.file).symbols.iter().any(|member| {
                member.owner == Some(class.local)
                    && member.kind == rivo_syntax::Kind::Method
                    && member.name == name
            }) {
                return None;
            }
            let [parent] = self.immediate_parents(class, &receiver).try_into().ok()?;
            receiver = parent;
        }
        if receiver.dims != 0 || receiver.unknown() || !self.platform_type(&receiver) {
            return None;
        }
        if r.kind == UseKind::MethodRef {
            let args = self.functional_inputs(id.file, r.owner(), r.at.start)?;
            let qualifier = match r.receiver {
                Expr::Typed(_) => true,
                Expr::Ref(start) => self.db.reference_at(id.file, start).is_some_and(|at| {
                    let prefix = self.db.reference(at);
                    self.definition(at).is_none()
                        && receiver.name.rsplit('.').next() == Some(prefix.name.as_str())
                }),
                _ => false,
            };
            let direct = self.select_api(release, &receiver, name, &args, Some(qualifier), select);
            if !qualifier {
                return direct;
            }
            let bound = args.split_first().and_then(|(head, tail)| {
                self.conversion_at(head, &receiver, release)?;
                self.select_api(release, &receiver, name, tail, Some(false), select)
            });
            return match (direct, bound) {
                (Some(_), Some(_)) => None,
                (left, right) => left.or(right),
            };
        }
        let args = self.arguments(id.file, r);
        self.select_platform(
            release,
            &receiver,
            name,
            PlatformArguments::invocation(id.file, r, &args),
            statics,
            |view, index| select(&view.name, &view.decl.declarations[index]),
        )
    }

    /// A same-arity family can have several outputs. Try the applicable
    /// overloads before giving up on a chain such as builder.append(s).append(t).
    /// Only a concrete, non-generic result can be used without target typing.
    pub(super) fn fixed_api_result(
        &self,
        file: u32,
        receiver: &Ty,
        name: &str,
        args: &[Ty],
    ) -> Option<Ty> {
        if receiver.dims != 0
            || !rivo_java_se::is_platform_type(&receiver.name)
            || args.iter().any(|t| t.unknown() || t.name == "<lambda>")
            || !self.platform_type(receiver)
        {
            return None;
        }
        self.select_api(
            self.db.release(file),
            receiver,
            name,
            args,
            None,
            |_, method| {
                let sig = method.signature()?;
                if !sig.parameters.is_empty()
                    || sig.output.variable
                    || !sig.output.arguments.is_empty()
                {
                    return None;
                }
                platform::expand(&sig.output, &Default::default())
            },
        )
    }

    pub(super) fn select_api<T: PartialEq>(
        &self,
        release: Option<u16>,
        receiver: &Ty,
        name: &str,
        args: &[Ty],
        static_only: Option<bool>,
        select: impl Fn(&str, &Method) -> Option<T>,
    ) -> Option<T> {
        self.select_platform(
            release,
            receiver,
            name,
            args.into(),
            static_only,
            |view, index| select(&view.name, &view.decl.declarations[index]),
        )
    }

    /// JLS 15.12.2 considers fixed arity before boxing and varargs.
    /// In particular List<Integer>.remove(Integer) selects remove(Object)
    /// without unboxing, while remove(int) deletes by position.
    fn platform_phase(
        &self,
        release: Option<u16>,
        view: &platform::View,
        method: &Method,
        arguments: PlatformArguments<'_>,
    ) -> Option<(Phase, bool)> {
        let args = arguments.types;
        let params = &method.signature()?.inputs;
        let applicable = |expand: bool| {
            let mut phase = if expand {
                Phase::Variable
            } else {
                Phase::Strict
            };
            let mut exact = true;
            for (i, arg) in args.iter().enumerate() {
                let param = params.get(i).or_else(|| params.last())?;
                let mut expected = platform::expand(param, &view.args)?;
                let tail = expand && i + 1 >= params.len();
                if tail && !expected.unknown() {
                    expected.dims = expected.dims.checked_sub(1)?;
                }
                // T[] can bind int[][] (T = int[]), but cannot bind int[].
                if param.variable && expected.unknown() && !arg.unknown() && arg.name != "<null>" {
                    let rank = param.dimensions.checked_sub(usize::from(tail))?;
                    if rank > 0 && (arg.dims < rank || arg.dims == rank && arg.primitive_element())
                    {
                        return None;
                    }
                }
                if arg.name == "<lambda>"
                    && let Some(source) = arguments.source
                    && !self.accepts_functional_argument(source, i, &expected, release)
                {
                    return None;
                }
                if arg.unknown() || expected.unknown() || arg.name == "<lambda>" {
                    exact = false;
                    continue;
                }
                self.conversion_at(arg, &expected, release)?;
                if arg.primitive() != expected.primitive() {
                    phase = phase.max(Phase::Loose);
                }
                exact &= arg.name == expected.name && arg.dims == expected.dims;
            }
            Some((phase, exact))
        };
        if args.len() == params.len()
            && let Some(fixed) = applicable(false)
        {
            return Some(fixed);
        }
        if method.varargs && args.len() + 1 >= params.len() {
            return applicable(true);
        }
        None
    }

    /// The same selection serves API navigation, exception checking and
    /// generic result projection. Only the projected evidence can be merged
    /// when multiple declarations remain applicable.
    pub(super) fn select_platform<T: PartialEq>(
        &self,
        release: Option<u16>,
        receiver: &Ty,
        name: &str,
        args: PlatformArguments<'_>,
        static_only: Option<bool>,
        select: impl Fn(&platform::View, usize) -> Option<T>,
    ) -> Option<T> {
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
        enum Origin {
            Member,
            Interface,
            Object,
        }
        let mut best = (Phase::Variable, true, Origin::Object, usize::MAX);
        let mut interface_receiver = false;
        let mut result = None;
        for view in platform::member_views(receiver, release) {
            if view.level == 0 {
                interface_receiver = view.decl.interface;
            }
            if (matches!(best, (Phase::Strict, false, Origin::Member, _)) && view.level > best.3)
                || view.level > 0 && name == "<init>"
            {
                break;
            }
            for (declaration, method) in view
                .decl
                .declarations
                .iter()
                .enumerate()
                .filter(|(_, m)| m.name.as_ref() == name)
            {
                if static_only.is_some_and(|expected| expected != method.is_static)
                    || (view.level > 0 && view.decl.interface && method.is_static)
                {
                    continue;
                }
                let Some((phase, exact)) = self.platform_phase(release, &view, method, args) else {
                    continue;
                };
                // A superclass implementation can be farther away than
                // the interface it implements. An interface-typed receiver
                // still resolves to its own declaration (JLS 8.4.8).
                // The generic signature of an interface also points to
                // Object. That edge is not a shortcut to an overridden
                // toString/equals/hashCode in a concrete superclass.
                let origin = if view.level > 0 && view.name == "java.lang.Object" {
                    Origin::Object
                } else if !interface_receiver && view.decl.interface {
                    Origin::Interface
                } else {
                    Origin::Member
                };
                let rank = (phase, !exact, origin, view.level);
                if rank > best {
                    continue;
                }
                let selected = select(&view, declaration);
                if rank < best {
                    best = rank;
                    result = selected;
                } else if result != selected {
                    result = None;
                }
            }
        }
        result
    }
}

impl Resolver<'_> {
    /// Label a resolved static access. The caller must establish that the
    /// qualifier is an expression, not a class or a package name.
    pub fn static_member_label(&mut self, id: RefId) -> Option<String> {
        let site = self.db.reference(id);
        if let Some(d) = self.definition(id) {
            let s = self.db.symbol(d.symbol);
            if d.parameter.is_some() || !s.has_flag("static") {
                return None;
            }
            let class = self.db.fqn(self.db.owner_type(d.symbol)?);
            let mut label = format!("{class}.{}", s.name);
            if site.kind == UseKind::Call {
                let params = s
                    .params
                    .iter()
                    .map(|p| super::display_call_type(&p.ty))
                    .collect::<Vec<_>>()
                    .join(", ");
                label.push_str(&format!("({params})"));
            }
            return Some(label);
        }
        match site.kind {
            UseKind::Call => {
                let api = self.api_method(id, None)?;
                api.is_static
                    .then(|| format!("{}.{}({})", api.owner, api.name, api.params.join(", ")))
            }
            UseKind::Value => {
                let (owner, is_static) = self.api_field(id, None)?;
                is_static.then(|| format!("{owner}.{}", site.name))
            }
            _ => None,
        }
    }
}
