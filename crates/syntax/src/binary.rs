//! Adapt classfile annotation targets to the same sparse tables used by source.
use crate::{Annotation, Unit};

impl Unit {
    pub fn binary_method(&self, local: u32) -> Option<&crate::BinaryMethod> {
        let i = self
            .binary_methods
            .binary_search_by_key(&local, |m| m.local)
            .ok()?;
        self.binary_methods.get(i)
    }

    /// Classfile declarations have zero-width locations. The high bit reserves
    /// a disjoint namespace for formal parameters (up to 255 per descriptor).
    /// A type-use depth counts array components, starting at the outer array.
    pub fn record_classfile_annotation(
        &mut self,
        local: u32,
        parameter: Option<u8>,
        depth: Option<u8>,
        mut attr: Annotation,
    ) {
        let symbol = &mut self.symbols[local as usize];
        debug_assert_eq!(symbol.at.line, 0);
        let (at, ty) = if let Some(i) = parameter {
            let Some(param) = symbol.params.get_mut(i as usize) else {
                return;
            };
            debug_assert!(local < 1 << 23);
            let key = (1 << 31) | (local << 8) | u32::from(i);
            param.at.start = key;
            param.at.end = key;
            (param.at, &param.ty)
        } else {
            (symbol.at, &symbol.ty)
        };
        attr.at = at;
        if let Some(depth) = depth {
            let shape = self.type_attrs.entry(at.start).or_insert_with(|| {
                // Generic arguments may themselves contain array types.
                let stem = ty.strip_suffix("...").unwrap_or(ty);
                let suffix = stem.len() - stem.trim_end_matches("[]").len();
                crate::TypeAnnotations {
                    dimensions: (suffix / 2 + usize::from(stem.len() != ty.len())) as u16,
                    ..Default::default()
                }
            });
            if u16::from(depth) <= shape.dimensions {
                shape.explicit.push((depth.into(), attr));
            }
        } else if parameter.is_some() {
            self.parameter_attrs.entry(at.start).or_default().push(attr);
        } else {
            symbol.annotations.push(attr);
        }
    }
}
