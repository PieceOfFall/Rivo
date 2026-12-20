//! Nullability supplied by the nearest applicable Java annotation container.
use super::short;
use crate::{Resolver, SymbolId};
use rivo_syntax::Annotation;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NullDefault {
    Marked,
    Unmarked,
    NonNullApi,
    ParametersNonNull,
}

impl NullDefault {
    /// An explicit unknown stops the walk but supplies no non-null constraint.
    pub fn non_null_name(self, parameter: bool) -> Option<&'static str> {
        match self {
            Self::Marked => Some("NullMarked"),
            Self::NonNullApi => Some("NonNullApi"),
            Self::ParametersNonNull if parameter => Some("ParametersAreNonnullByDefault"),
            _ => None,
        }
    }
}

impl Resolver<'_> {
    /// Declaration, enclosing types, equivalent package directories in this
    /// module, and finally the module descriptor. Do not inherit parent packages.
    pub fn null_default(&self, id: SymbolId, known: &dyn Fn(&str) -> bool) -> Option<NullDefault> {
        let mut current = Some(id);
        while let Some(owner) = current {
            let symbol = self.db.symbol(owner);
            if let Some(value) =
                self.container_default(id.file, symbol.owner, &symbol.annotations, known)
            {
                return Some(value);
            }
            current = self.db.owner_type(owner);
        }
        self.db.source_containers(id.file).find_map(|file| {
            self.container_default(file, None, &self.db.unit(file).container_annotations, known)
        })
    }

    fn container_default(
        &self,
        file: u32,
        owner: Option<u32>,
        annotations: &[Annotation],
        known: &dyn Fn(&str) -> bool,
    ) -> Option<NullDefault> {
        use NullDefault::*;
        let mut marked = false;
        let mut unmarked = false;
        let mut other = None;
        for a in annotations {
            if !matches!(
                short(&a.name),
                "NullMarked" | "NullUnmarked" | "NonNullApi" | "ParametersAreNonnullByDefault"
            ) {
                continue;
            }
            match self.annotation_fqn(file, owner, &a.name, known).as_deref() {
                Some("org.jspecify.annotations.NullMarked") => marked = true,
                Some("org.jspecify.annotations.NullUnmarked") => unmarked = true,
                Some("org.springframework.lang.NonNullApi") => other = Some(NonNullApi),
                Some("javax.annotation.ParametersAreNonnullByDefault") => {
                    other = Some(ParametersNonNull)
                }
                _ => {}
            }
        }
        match (marked, unmarked) {
            (true, false) => Some(Marked),
            (false, true) => Some(Unmarked),
            _ => other,
        }
    }
}
