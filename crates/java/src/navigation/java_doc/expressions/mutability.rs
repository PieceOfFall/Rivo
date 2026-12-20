//! The result of a call and the declared return type of the method
//! containing it have distinct roles in JavaSourceInference.findMutability.
use super::{Doc, is_primitive_type};
use crate::{SymbolId, annotations};
use anyhow::Result;
use rivo_java_se::generics::Signature;
use rivo_syntax::Kind;
use std::collections::HashSet;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::navigation::java_doc) enum Mutability {
    #[default]
    Unknown,
    Unmodifiable,
    View,
}

impl Mutability {
    pub(super) fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::Unknown, _) | (_, Self::Unknown) => Self::Unknown,
            (Self::View, _) | (_, Self::View) => Self::View,
            _ => Self::Unmodifiable,
        }
    }

    pub(in crate::navigation::java_doc) fn annotation(self) -> Option<&'static str> {
        match self {
            Self::Unknown => None,
            Self::Unmodifiable => Some("Unmodifiable"),
            Self::View => Some("UnmodifiableView"),
        }
    }

    pub(super) fn platform(sig: &Signature) -> Self {
        let ty = &sig.output;
        if ty.dimensions == 0 && !ty.variable && immutable_name(&ty.name) {
            Self::Unmodifiable
        } else {
            Self::Unknown
        }
    }
}

impl Doc<'_> {
    pub(super) fn declared_mutability(&self, id: SymbolId) -> Mutability {
        let sym = self.db.symbol(id);
        let outer = self
            .db
            .unit(id.file)
            .type_annotations(sym.at)
            .into_iter()
            .flat_map(|a| &a.explicit)
            .filter_map(|(depth, a)| (*depth == 0).then_some(a));
        for ann in sym.annotations.iter().chain(outer) {
            if !matches!(
                annotations::short(&ann.name),
                "Unmodifiable" | "UnmodifiableView"
            ) {
                continue;
            }
            let name = self
                .resolver
                .annotation_fqn(id.file, Some(id.local), &ann.name, &|name| {
                    (self.annotation_style)(name).is_some()
                });
            match name.as_deref() {
                Some("org.jetbrains.annotations.Unmodifiable") => return Mutability::Unmodifiable,
                Some("org.jetbrains.annotations.UnmodifiableView") => return Mutability::View,
                _ => {}
            }
        }
        Mutability::Unknown
    }

    /// Mutability.getMutability checks Unmodifiable first. Inferred
    /// annotations for either key share one provider, while explicit
    /// annotations and SDK external annotations are looked up by their key.
    pub(super) fn delegate_mutability(
        &self,
        id: SymbolId,
        inferred: Mutability,
    ) -> Result<Mutability> {
        if inferred != Mutability::Unknown || self.immutable_result(id)? {
            return Ok(Mutability::Unmodifiable);
        }
        Ok(self.declared_mutability(id))
    }

    pub(super) fn immutable_result(&self, id: SymbolId) -> Result<bool> {
        let raw = &self.db.symbol(id).ty;
        if raw.is_empty() || raw.ends_with("[]") || raw.ends_with("...") {
            return Ok(false);
        }
        if is_primitive_type(raw) {
            return Ok(true);
        }
        let canonical = self.resolver.java_type_text(id, raw);
        let ty = canonical
            .split_once('<')
            .map_or(canonical.as_str(), |(base, _)| base);
        if immutable_name(ty) {
            return Ok(true);
        }
        let [class] = self.db.types_named(ty) else {
            return Ok(false);
        };
        let sym = self.db.symbol(*class);
        if sym.kind == Kind::Record {
            return Ok(true);
        }
        if !sym.has_flag("final") {
            return Ok(false);
        }
        let mut seen = HashSet::new();
        let mut stack = vec![*class];
        while let Some(owner) = stack.pop() {
            self.budget.check()?;
            if !seen.insert(owner) {
                continue;
            }
            for (index, field) in self.db.unit(owner.file).symbols.iter().enumerate() {
                if field.owner != Some(owner.local) || field.kind != Kind::Field {
                    continue;
                }
                let member = SymbolId {
                    file: owner.file,
                    local: index as u32,
                };
                if field.has_flag("static")
                    || !field.has_flag("final")
                    || (!is_primitive_type(&field.ty)
                        && (field.ty.ends_with("[]")
                            || !immutable_scalar(&self.resolver.java_type_text(member, &field.ty))))
                {
                    return Ok(false);
                }
            }
            for (name, parent) in self.resolver.direct_super_types(owner) {
                if let Some(parent) = parent {
                    stack.push(parent);
                } else if name != "java.lang.Object" {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
}

fn immutable_name(name: &str) -> bool {
    immutable_scalar(name)
        || (name.starts_with("com.google.common.collect.Immutable") && !name.ends_with("Builder"))
}

// ClassUtils.isImmutable(type, false) uses the same set for a field's
// declared scalar type, without recursively checking the field's fields.
fn immutable_scalar(name: &str) -> bool {
    matches!(
        name,
        "java.lang.Boolean"
            | "java.lang.Character"
            | "java.lang.Short"
            | "java.lang.Integer"
            | "java.lang.Long"
            | "java.lang.Float"
            | "java.lang.Double"
            | "java.lang.Byte"
            | "java.lang.String"
            | "java.awt.Font"
            | "java.awt.BasicStroke"
            | "java.awt.Color"
            | "java.awt.Cursor"
            | "java.math.BigDecimal"
            | "java.math.BigInteger"
            | "java.math.MathContext"
            | "java.nio.channels.FileLock"
            | "java.nio.charset.Charset"
            | "java.io.File"
            | "java.net.Inet4Address"
            | "java.net.Inet6Address"
            | "java.net.InetSocketAddress"
            | "java.net.URI"
            | "java.net.URL"
            | "java.util.Locale"
            | "java.util.UUID"
            | "java.util.regex.Pattern"
            | "java.time.ZoneOffset"
    )
}
