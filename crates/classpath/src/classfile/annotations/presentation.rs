//! Decode displayable annotation values only for explicit navigation.
//! Keep inspection costs independent of arbitrary user annotation payloads.
use super::{Reader, targets::Target};
use crate::classfile::view::Details;
use anyhow::{Context, Result, bail, ensure};
use rivo_java_se::descriptor;
use rivo_syntax::Kind;

pub(crate) struct Argument {
    pub name: String,
    pub value: String,
    pub tag: u8,
    /// Element `(tag, value)` pairs when `tag == b'['`.
    pub elements: Vec<(u8, String)>,
}

pub(crate) struct Attribute {
    pub name: String,
    pub args: Vec<Argument>,
}

impl Attribute {
    pub fn shown_key(&self, arg: &Argument) -> bool {
        self.args.len() != 1 || arg.name != "value"
    }

    pub fn java(&self) -> String {
        let mut text = format!("@{}", self.name);
        if !self.args.is_empty() {
            text.push('(');
            for (i, arg) in self.args.iter().enumerate() {
                if i > 0 {
                    text.push_str(", ")
                }
                if self.shown_key(arg) {
                    text.push_str(&arg.name);
                    text.push_str(" = ")
                }
                text.push_str(&arg.value);
            }
            text.push(')');
        }
        text
    }
}

#[derive(Default)]
pub(crate) struct Attributes<'a> {
    pub deprecated: bool,
    pub items: Vec<(Target<'a>, Attribute)>,
}

impl Attributes<'_> {
    pub fn declarations(&self, parameter: Option<u8>) -> impl Iterator<Item = &Attribute> {
        self.items.iter().filter_map(move |(target, attr)| {
            (target.parameter == parameter && target.path.is_none()).then_some(attr)
        })
    }
}

impl<'a> Details<'a> {
    pub(crate) fn is_documented(&self) -> Result<bool> {
        let mut documented = false;
        self.visit_annotations(None, Kind::Annotation, 0, |target, r| {
            let key = r.annotation(0)?;
            documented |= target.path.is_none()
                && self.names.get(key) == Some(&Some("Ljava/lang/annotation/Documented;"));
            Ok(())
        })?;
        Ok(documented)
    }

    pub(crate) fn display_default(&self, bytes: &[u8]) -> Result<String> {
        let mut expanded = 0usize;
        self.display_argument(&mut Reader(bytes), 0, &mut expanded)
    }

    pub(crate) fn presentation(
        &self,
        member: Option<usize>,
        kind: Kind,
        count: usize,
        expanded: &mut usize,
    ) -> Result<Attributes<'a>> {
        let mut items = Vec::new();
        let deprecated = self.visit_annotations(member, kind, count, |target, r| {
            let attr = self.display_annotation(r, 0, expanded)?;
            items.push((target, attr));
            Ok(())
        })?;
        Ok(Attributes { deprecated, items })
    }

    fn utf8(&self, r: &mut Reader<'_>) -> Result<&'a str> {
        self.names
            .get(r.short()?)
            .copied()
            .flatten()
            .context("Invalid annotation name index")
    }

    fn type_name(&self, r: &mut Reader<'_>) -> Result<String> {
        descriptor::decode(self.utf8(r)?).context("Invalid annotation descriptor")
    }

    fn display_annotation(
        &self,
        r: &mut Reader<'_>,
        depth: u8,
        expanded: &mut usize,
    ) -> Result<Attribute> {
        let name = self.type_name(r)?;
        charge(expanded, 96 + name.len())?;
        let mut args = Vec::new();
        for _ in 0..r.short()? {
            let key = self.utf8(r)?;
            charge(expanded, 64 + key.len())?;
            let tag = *r.0.first().context("Missing annotation element")?;
            let (value, elements) = self.display_argument_with_elements(r, depth, expanded)?;
            args.push(Argument {
                name: key.into(),
                value,
                tag,
                elements,
            });
        }
        Ok(Attribute { name, args })
    }

    fn display_argument_with_elements(
        &self,
        r: &mut Reader<'_>,
        depth: u8,
        expanded: &mut usize,
    ) -> Result<(String, Vec<(u8, String)>)> {
        ensure!(depth < 64, "Annotation exceeds nesting limit");
        if *r.0.first().context("Missing annotation element")? == b'[' {
            let _ = r.take(1)?;
            let mut text = String::from("{");
            let mut elements = Vec::new();
            for i in 0..r.short()? {
                if i > 0 {
                    text.push_str(", ")
                }
                let elem_tag = *r.0.first().context("Missing annotation array element")?;
                let elem_val = self.display_argument(r, depth + 1, expanded)?;
                text.push_str(&elem_val);
                elements.push((elem_tag, elem_val));
            }
            text.push('}');
            charge(expanded, 4 + text.len())?;
            return Ok((text, elements));
        }
        Ok((self.display_argument(r, depth, expanded)?, Vec::new()))
    }

    fn display_argument(
        &self,
        r: &mut Reader<'_>,
        depth: u8,
        expanded: &mut usize,
    ) -> Result<String> {
        ensure!(depth < 64, "Annotation exceeds nesting limit");
        let value = match r.take(1)?[0] {
            b'e' => format!("{}.{}", self.type_name(r)?, self.utf8(r)?),
            b'c' => format!("{}.class", self.type_name(r)?),
            b'@' => self.display_annotation(r, depth + 1, expanded)?.java(),
            b'[' => {
                let mut text = String::from("{");
                for i in 0..r.short()? {
                    if i > 0 {
                        text.push_str(", ")
                    }
                    text.push_str(&self.display_argument(r, depth + 1, expanded)?);
                }
                text.push('}');
                text
            }
            tag @ (b'B' | b'C' | b'D' | b'F' | b'I' | b'J' | b'S' | b'Z' | b's') => self
                .literal(r.short()?, tag)
                .context("Invalid annotation literal")?,
            tag => bail!("Unknown annotation element {tag}"),
        };
        charge(expanded, 4 + value.len())?;
        Ok(value)
    }
}

fn charge(expanded: &mut usize, n: usize) -> Result<()> {
    *expanded += n;
    ensure!(*expanded <= 1_048_576, "Annotation view exceeds 1 MiB");
    Ok(())
}
