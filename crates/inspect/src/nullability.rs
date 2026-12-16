//! Shared recognition of Java nullability annotations. Type contracts are
//! not evidence of reflective usage or a framework entry point.
use rivo_java::annotations;
use rivo_syntax::{Annotation, Unit};

#[derive(Clone, Copy)]
pub(super) enum Nullability {
    Nullable,
    NonNull,
}

pub(super) fn declared(unit: &Unit, attr: &Annotation) -> Option<Nullability> {
    match annotations::imported(unit, &attr.name) {
        "org.jetbrains.annotations.Nullable"
        | "org.springframework.lang.Nullable"
        | "org.jspecify.annotations.Nullable"
        | "javax.annotation.Nullable"
        | "javax.annotation.CheckForNull"
        | "jakarta.annotation.Nullable" => Some(Nullability::Nullable),
        "org.jetbrains.annotations.NotNull"
        | "org.springframework.lang.NonNull"
        | "org.jspecify.annotations.NonNull"
        | "jakarta.annotation.Nonnull" => Some(Nullability::NonNull),
        "javax.annotation.Nonnull" if attr.args.trim().is_empty() => Some(Nullability::NonNull),
        _ => None,
    }
}
