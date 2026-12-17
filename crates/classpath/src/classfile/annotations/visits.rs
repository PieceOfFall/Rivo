//! Declaration annotations in the compiled child tree. Retain structure
//! directly from element_value, including nested annotations and enum
//! references. An annotation on a type path is not a modifier child.
use super::Reader;
use crate::classfile::view::Details;
use anyhow::{Context, Result, bail, ensure};
use rivo_syntax::{Kind, OWNER_VISIT_LIMIT};

type Nodes = Vec<&'static str>;

pub(in crate::classfile) struct Attributes {
    pub deprecated: bool,
    pub annotations: Vec<(Option<u8>, Nodes)>,
}

impl Details<'_> {
    pub(in crate::classfile) fn owner_attributes(
        &self,
        member: Option<usize>,
        kind: Kind,
        parameters: usize,
        expanded: &mut usize,
    ) -> Result<Attributes> {
        let mut annotations = Vec::new();
        let deprecated = self.visit_annotations(member, kind, parameters, |target, r| {
            if target.path.is_some() {
                r.annotation(0)?;
                return Ok(());
            }
            let mut nodes = Vec::new();
            self.annotation_nodes(r, 0, &mut nodes)?;
            *expanded += nodes.len() * std::mem::size_of::<&str>();
            ensure!(*expanded <= 1_048_576, "Annotation view exceeds 1 MiB");
            annotations.push((target.parameter, nodes));
            Ok(())
        })?;
        Ok(Attributes {
            deprecated,
            annotations,
        })
    }

    fn annotation_nodes(&self, r: &mut Reader<'_>, depth: u8, out: &mut Nodes) -> Result<()> {
        r.short()?;
        out.push(if depth == 0 {
            "Annotation"
        } else {
            "AnnotationValue"
        });
        out.extend(["JavaCodeReferenceElement", "AnnotationParameterList"]);
        let count = r.short()?;
        for _ in 0..count {
            out.push("NameValuePair");
            let key = self
                .names
                .get(r.short()?)
                .copied()
                .flatten()
                .context("Missing annotation key")?;
            if count != 1 || key != "value" {
                out.push("Identifier");
            }
            self.value_nodes(r, depth, out)?;
        }
        Ok(())
    }

    fn value_nodes(&self, r: &mut Reader<'_>, depth: u8, out: &mut Nodes) -> Result<()> {
        ensure!(depth < 64, "Annotation exceeds nesting limit");
        if out.len() >= OWNER_VISIT_LIMIT as usize {
            return r.value(depth);
        }
        match r.take(1)?[0] {
            b'@' => self.annotation_nodes(r, depth + 1, out)?,
            b'[' => {
                out.push("ArrayInitializerMemberValue");
                for _ in 0..r.short()? {
                    self.value_nodes(r, depth + 1, out)?;
                }
            }
            b'e' => {
                let descriptor = self
                    .names
                    .get(r.short()?)
                    .copied()
                    .flatten()
                    .context("Missing enum type")?;
                r.short()?;
                // ClsReferenceExpressionImpl visits the qualifier before
                // its identifier, all the way out to the first package.
                let parts = 2 + descriptor.matches(['/', '$']).count();
                let count = parts.min(OWNER_VISIT_LIMIT as usize);
                out.extend(std::iter::repeat_n("ReferenceExpression", count));
                out.extend(std::iter::repeat_n("Identifier", count));
            }
            b'c' => {
                let descriptor = self
                    .names
                    .get(r.short()?)
                    .copied()
                    .flatten()
                    .context("Missing class literal")?;
                out.extend(["ClassObjectAccessExpression", "TypeElement"]);
                if descriptor.starts_with('[') {
                    out.push("TypeElement");
                }
                if descriptor.trim_start_matches('[').starts_with('L') {
                    out.push("JavaCodeReferenceElement");
                }
            }
            tag @ (b'B' | b'C' | b'D' | b'F' | b'I' | b'J' | b'S' | b'Z' | b's') => {
                let index = r.short()?;
                if matches!(tag, b'B' | b'D' | b'F' | b'I' | b'J' | b'S')
                    && self.literal(index, tag).is_some_and(|s| s.starts_with('-'))
                {
                    out.extend(["PrefixExpression", "JavaToken"]);
                }
                out.push("LiteralExpression");
            }
            tag => bail!("Unknown annotation element {tag}"),
        }
        Ok(())
    }
}
