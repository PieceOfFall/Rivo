//! Project contract metadata into the ordinary source model. Decode only
//! known annotation values, never load the declaring class or its processors.
use super::Reader;
use crate::classfile::view::Details;
use anyhow::{Result, ensure};
use rivo_syntax::{Annotation, Unit};

impl Details<'_> {
    pub(crate) fn apply_annotations(
        &self,
        member: Option<usize>,
        unit: &mut Unit,
        local: u32,
        expanded: &mut usize,
    ) -> Result<()> {
        let symbol = &unit.symbols[local as usize];
        let (kind, count) = (symbol.kind, symbol.params.len());
        let mut declared = false;
        let mut save = |param, depth, attr: Annotation| -> Result<()> {
            *expanded += 96 + attr.name.len() + attr.args.len();
            ensure!(
                *expanded <= 1_048_576,
                "Class annotation table is too large"
            );
            unit.record_classfile_annotation(local, param, depth, attr);
            Ok(())
        };
        let flag = self.visit_annotations(member, kind, count, |target, r| {
            // Wildcards, generic arguments and nested types are not contracts
            // on their containers. Only array depth is modeled by data flow.
            if target.path.is_some_and(|path| path.iter().any(|&b| b != 0)) {
                r.annotation(0)?;
            } else if let Some(attr) = self.contract(
                r,
                kind == rivo_syntax::Kind::Annotation && target.path.is_none(),
            )? {
                declared |= attr.name == "java.lang.Deprecated";
                save(
                    target.parameter,
                    target.path.map(|p| (p.len() / 2) as u8),
                    attr,
                )?;
            }
            Ok(())
        })?;
        if flag && !declared {
            save(
                None,
                None,
                annotation("java.lang.Deprecated", String::new()),
            )?;
        }
        Ok(())
    }

    fn contract(&self, r: &mut Reader<'_>, meta: bool) -> Result<Option<Annotation>> {
        let string = |index| self.names.get(index).copied().flatten();
        let ty = string(r.short()?).unwrap_or_default();
        let pairs = r.short()?;
        let keep = matches!(
            ty,
            "Ljava/lang/Deprecated;"
                | "Ljavax/annotation/CheckReturnValue;"
                | "Lcom/google/errorprone/annotations/CheckReturnValue;"
                | "Lcom/google/errorprone/annotations/CanIgnoreReturnValue;"
                | "Lorg/assertj/core/util/CanIgnoreReturnValue;"
                | "Lorg/assertj/core/annotation/CanIgnoreReturnValue;"
                | "Lorg/jetbrains/annotations/CheckReturnValue;"
                | "Lorg/jetbrains/annotations/Nullable;"
                | "Lorg/jetbrains/annotations/NotNull;"
                | "Lorg/springframework/lang/Nullable;"
                | "Lorg/springframework/lang/NonNull;"
                | "Lorg/jspecify/annotations/Nullable;"
                | "Lorg/jspecify/annotations/NonNull;"
                | "Lorg/jspecify/annotations/NullMarked;"
                | "Lorg/jspecify/annotations/NullUnmarked;"
                | "Lorg/springframework/lang/NonNullApi;"
                | "Ljavax/annotation/ParametersAreNonnullByDefault;"
                | "Ljavax/annotation/Nullable;"
                | "Ljavax/annotation/CheckForNull;"
                | "Ljakarta/annotation/Nullable;"
                | "Ljakarta/annotation/Nonnull;"
        ) || (ty == "Ljavax/annotation/Nonnull;" && pairs == 0);
        let contract = matches!(
            ty,
            "Lorg/jetbrains/annotations/Contract;" | "Lorg/springframework/lang/Contract;"
        );
        let (mut value, mut pure) = (None, None);
        for _ in 0..pairs {
            let key = string(r.short()?);
            match (contract, key, r.0.first()) {
                (true, Some("value"), Some(b's')) => {
                    r.take(1)?;
                    value = string(r.short()?).filter(|s| s.len() <= 4096);
                }
                (true, Some("pure"), Some(b'Z')) => {
                    r.take(1)?;
                    pure = self.boolean(r.short()?);
                }
                _ => r.value(0)?,
            }
        }
        // A user-defined meta-annotation can be an intermediate step to a
        // registered entry point. Preserve its name, not arbitrary values.
        if !contract && !keep && !meta {
            return Ok(None);
        }
        let Some(name) = ty
            .strip_prefix('L')
            .and_then(|t| t.strip_suffix(';'))
            .filter(|s| !s.is_empty() && !s.contains([';', '[', '.']))
        else {
            return Ok(None);
        };
        let mut args = String::new();
        if let Some(s) = value {
            args = format!("value={}", serde_json::to_string(s)?);
        }
        if let Some(flag) = pure {
            if !args.is_empty() {
                args.push_str(", ");
            }
            args.push_str(if flag { "pure=true" } else { "pure=false" });
        }
        Ok(Some(annotation(&name.replace(['/', '$'], "."), args)))
    }
}

fn annotation(name: &str, args: String) -> Annotation {
    Annotation {
        name: name.into(),
        args,
        at: Default::default(),
    }
}
