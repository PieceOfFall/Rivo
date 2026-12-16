//! Shared Java SE member selection. Checking a call may use a throws list
//! common to multiple overloads. Navigation needs one declaration identity.
use super::{Resolver, Ty, functional::platform};
use crate::RefId;
use rivo_java_se::generics::Method;
use rivo_syntax::{Expr, UseKind};

#[derive(PartialEq, Eq)]
pub struct ApiMethod {
    pub owner: String,
    pub name: String,
    pub params: Vec<String>,
    pub is_static: bool,
}

fn declaration(owner: &str, item: &Method) -> Option<ApiMethod> {
    Some(ApiMethod {
        owner: owner.to_owned(),
        name: item.name.to_string(),
        is_static: item.is_static,
        params: item
            .signature()?
            .inputs
            .iter()
            .map(|t| format!("{}{}", t.name, "[]".repeat(t.dimensions)))
            .collect(),
    })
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

    /// A source binding takes precedence over a platform field. For SDK
    /// fields, stay within the selected release and reject ambiguous owners.
    pub fn api_field(&mut self, id: RefId, sdk: Option<u16>) -> Option<(String, bool)> {
        let r = self.db.reference(id);
        if r.kind != UseKind::Value || r.receiver == Expr::Unqualified {
            return None;
        }
        let ty = self.receiver(id.file, r);
        if ty.dims != 0 || ty.unknown() || !self.platform_type(&ty) {
            return None;
        }
        let mut selected = None;
        let mut limit = usize::MAX;
        for view in platform::member_views(&ty, self.db.release(id.file).or(sdk)) {
            if view.level > limit {
                break;
            }
            if let Some(is_static) = view.decl.field_is_static(&r.name) {
                if selected.is_some() {
                    return None;
                }
                selected = Some((view.name, is_static));
                limit = view.level;
            }
        }
        selected
    }

    /// Return the original declaring type and formal parameters, without
    /// replacing declaration variables by the caller's actual type arguments.
    pub fn api_method(&mut self, id: RefId, sdk: Option<u16>) -> Option<ApiMethod> {
        let r = self.db.reference(id);
        let release = self.db.release(id.file).or(sdk);
        let (receiver, name, statics) = match r.kind {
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
            let direct = self.select_api(
                release,
                &receiver,
                name,
                &args,
                Some(qualifier),
                declaration,
            );
            if !qualifier {
                return direct;
            }
            let bound = args.split_first().and_then(|(head, tail)| {
                self.conversion_at(head, &receiver, release)?;
                self.select_api(release, &receiver, name, tail, Some(false), declaration)
            });
            return match (direct, bound) {
                (Some(_), Some(_)) => None,
                (left, right) => left.or(right),
            };
        }
        let args = self.arguments(id.file, r);
        self.select_api(release, &receiver, name, &args, statics, declaration)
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
        self.select_platform(release, receiver, name, args, static_only, |view, index| {
            select(&view.name, &view.decl.declarations[index])
        })
    }

    /// The same selection serves API navigation, exception checking and
    /// generic result projection. Only the projected evidence can be merged
    /// when multiple declarations remain applicable.
    pub(super) fn select_platform<T: PartialEq>(
        &self,
        release: Option<u16>,
        receiver: &Ty,
        name: &str,
        args: &[Ty],
        static_only: Option<bool>,
        select: impl Fn(&platform::View, usize) -> Option<T>,
    ) -> Option<T> {
        let mut best = (usize::MAX, true, true, true);
        let mut result = None;
        for view in platform::member_views(receiver, release) {
            if view.level > best.0 || view.level > 0 && name == "<init>" {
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
                let params = &method.signature()?.inputs;
                if args.len() != params.len() && !(method.varargs && args.len() + 1 >= params.len())
                {
                    continue;
                }
                let mut exact = true;
                let mut applicable = true;
                for (index, arg) in args.iter().enumerate() {
                    let param = params.get(index).or_else(|| params.last())?;
                    let mut expected = platform::expand(param, &view.args)?;
                    if method.varargs && index + 1 >= params.len() && arg.dims < expected.dims {
                        expected.dims -= 1;
                    }
                    // An unbound method parameter still constrains array
                    // rank. T[] accepts int[][] (T = int[]), but not int[].
                    // In a variable arity invocation one dimension is optional.
                    if param.variable
                        && expected.unknown()
                        && !arg.unknown()
                        && arg.name != "<null>"
                    {
                        let rank = param.dimensions.saturating_sub(usize::from(
                            method.varargs && index + 1 >= params.len(),
                        ));
                        if rank > 0
                            && (arg.dims < rank || arg.dims == rank && arg.primitive_element())
                        {
                            applicable = false;
                            break;
                        }
                    }
                    if arg.unknown() || expected.unknown() || arg.name == "<lambda>" {
                        exact = false;
                        continue;
                    }
                    if self.conversion_at(arg, &expected, release).is_none() {
                        applicable = false;
                        break;
                    }
                    exact &= arg.name == expected.name && arg.dims == expected.dims;
                }
                if !applicable {
                    continue;
                }
                // An inherited class implementation takes precedence over
                // an otherwise matching abstract interface declaration.
                let rank = (view.level, method.varargs, !exact, view.decl.interface);
                if rank > best {
                    continue;
                }
                let selected = select(&view, declaration)?;
                if rank < best {
                    best = rank;
                    result = Some(selected);
                } else if result.as_ref() != Some(&selected) {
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
