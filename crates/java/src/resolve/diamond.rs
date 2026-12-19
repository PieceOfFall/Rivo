//! Re-infer the type of a class instance creation with an empty argument
//! list at the type level. Only report a replacement when the selected
//! constructor and the inferred arguments are known in this snapshot.
mod constraints;
mod context;

use super::{Bindings, Resolver, SymbolId, Ty, functional::platform, types::Identity};
use constraints::Constraints;
use rivo_java_se::generics::{self, Variance};
use rivo_syntax::{Kind, UseKind};
use tree_sitter::Node;

struct Constructor {
    parameters: Vec<Ty>,
    upper: Vec<Vec<Ty>>,
}

fn variables<'a>(names: impl Iterator<Item = &'a str>, template: &Ty) -> Bindings {
    names
        .map(str::to_owned)
        .zip(template.args.iter().cloned())
        .collect()
}

impl Resolver<'_> {
    pub fn can_collapse_diamond(&mut self, file: u32, creation: Node<'_>, source: &str) -> bool {
        self.infer_diamond(file, creation, source).unwrap_or(false)
    }

    fn infer_diamond(&mut self, file: u32, creation: Node<'_>, source: &str) -> Option<bool> {
        if creation.child_by_field_name("type_arguments").is_some() {
            return None;
        }
        let at = rivo_syntax::creation_type_token(creation)?.start_byte() as u32;
        let site = self.db.reference_at(file, at)?;
        let reference = self.db.reference(site);
        if reference.kind != UseKind::New {
            return None;
        }
        let owner = reference.owner();
        let unit = self.db.unit(file);
        let anonymous = unit.anonymous_at(at);
        if let Some(class) = anonymous {
            for (local, member) in unit.symbols.iter().enumerate() {
                if member.owner == Some(class)
                    && member.kind == Kind::Method
                    && !member.has_flag("private")
                    && !self.has_super_signature(
                        SymbolId {
                            file,
                            local: local as u32,
                        },
                        |_| true,
                    )
                {
                    return None;
                }
            }
        }
        let ty = creation.child_by_field_name("type")?;
        let written = self
            .checked_ty_at(file, owner, source.get(ty.byte_range())?, at)
            .ok()?;
        if !(1..=64).contains(&written.args.len())
            || written
                .args
                .iter()
                .any(|arg| arg.unknown() || arg.variance != Variance::Exact || arg.primitive())
        {
            return None;
        }
        let mut template = written.clone();
        for (i, arg) in template.args.iter_mut().enumerate() {
            *arg = Ty {
                identity: Identity::MethodParameter(i as u32),
                ..Ty::default()
            };
        }
        let actuals = self.arguments(file, reference);
        let release = self.db.release(file);
        let constructor = if let Some(class) = self.class(&written) {
            let selected = self.select_constructor(file, &written, &actuals, &reference.args)?;
            self.source_constructor(class, selected, &template, actuals.len())?
        } else {
            self.platform_constructor(release, &written, &template, &actuals, anonymous.is_some())?
        };
        let expected = self.diamond_target(file, owner, creation, source);
        let mut bounds = Constraints::new(written.args.len(), release);
        if let Some(target) = expected
            && !target.args.is_empty()
        {
            bounds.target(self, &template, &target)?;
        }
        for (formal, actual) in constructor.parameters.iter().zip(&actuals) {
            bounds.argument(self, formal, actual)?;
        }
        Some(bounds.equivalent(self, &written.args, &constructor.upper))
    }

    fn source_constructor(
        &self,
        class: SymbolId,
        ctor: SymbolId,
        template: &Ty,
        arity: usize,
    ) -> Option<Constructor> {
        let decl = self.db.symbol(class);
        if decl.type_params.len() != template.args.len() {
            return None;
        }
        let map = self.class_params(class, template);
        let unit = self.db.unit(class.file);
        let upper = decl
            .type_params
            .iter()
            .map(|name| {
                unit.upper_bounds(decl, name)
                    .map(|text| self.ty(class.file, Some(class.local), text, &map))
                    .collect()
            })
            .collect();
        let method = self.db.symbol(ctor);
        let parameters = if ctor == class && decl.kind != Kind::Record {
            Vec::new()
        } else {
            if method.kind == Kind::Constructor && !method.type_params.is_empty() {
                return None;
            }
            let mut types: Vec<_> = method
                .params
                .iter()
                .map(|p| self.ty(ctor.file, Some(ctor.local), &p.ty, &map))
                .collect();
            if method.params.last().is_some_and(|p| p.ty.ends_with("...")) && arity != types.len() {
                let mut last = types.pop()?;
                last.dims = last.dims.checked_sub(1)?;
                types.resize(arity, last);
            }
            types
        };
        (parameters.len() == arity).then_some(Constructor { parameters, upper })
    }

    fn platform_constructor(
        &self,
        release: Option<u16>,
        written: &Ty,
        template: &Ty,
        args: &[Ty],
        anonymous: bool,
    ) -> Option<Constructor> {
        let class = generics::class(&written.name, release)?;
        if class.parameters.len() != template.args.len() {
            return None;
        }
        let names = || class.parameters.iter().map(|p| p.name.as_str());
        let map = variables(names(), template);
        let explicit = variables(names(), written);
        let mut found = (class.interface && anonymous && args.is_empty()).then(Vec::new);
        for method in class.methods("<init>") {
            let sig = method.signature()?;
            if sig.inputs.len() != args.len() || !sig.parameters.is_empty() {
                continue;
            }
            if !sig.inputs.iter().zip(args).all(|(formal, actual)| {
                platform::expand(formal, &explicit).is_some_and(|ty| {
                    !ty.unknown() && self.conversion_at(actual, &ty, release).is_some()
                })
            }) {
                continue;
            }
            if found.is_some() {
                return None;
            }
            found = Some(
                sig.inputs
                    .iter()
                    .map(|p| platform::signature_type(p, &map))
                    .collect::<Option<_>>()?,
            );
        }
        let upper = class
            .parameters
            .iter()
            .map(|p| {
                p.bounds
                    .iter()
                    .map(|t| platform::signature_type(t, &map))
                    .collect::<Option<_>>()
            })
            .collect::<Option<_>>()?;
        Some(Constructor {
            parameters: found?,
            upper,
        })
    }
}
