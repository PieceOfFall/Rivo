//! JVMS 4.7.15–21. Keep metadata borrowed until a declaration is requested.
mod contracts;
pub(crate) mod presentation;
mod targets;
pub(super) mod visits;
use super::Reader;
use anyhow::{Result, bail, ensure};

pub(super) enum Record<'a> {
    Deprecated,
    Declaration(&'a [u8]),
    Parameters(&'a [u8]),
    Types(&'a [u8]),
}

#[derive(Default)]
pub(super) struct Attributes<'a> {
    pub preview: bool,
    pub constant: Option<usize>,
    pub annotations: Vec<Record<'a>>,
    pub source: Option<&'a str>,
    pub signature: Option<&'a str>,
    pub exceptions: Option<&'a [u8]>,
    pub parameters: Option<&'a [u8]>,
    pub code: Option<&'a [u8]>,
    pub enclosing: Option<u16>,
    pub nested: Option<&'a [u8]>,
    pub bootstrap: Option<&'a [u8]>,
    pub annotation_default: Option<&'a [u8]>,
}

impl<'a> Reader<'a> {
    pub(super) fn attributes(
        &mut self,
        names: &[Option<&'a str>],
        stable: bool,
        capture: bool,
    ) -> Result<Attributes<'a>> {
        let mut result = Attributes::default();
        for _ in 0..self.short()? {
            let key = self.short()?;
            let size = self.int()?;
            let value = self.take(size)?;
            if size == 2 && matches!(names.get(key), Some(Some("Signature"))) {
                result.signature = names.get(Reader(value).short()?).copied().flatten();
            }
            match names.get(key).copied().flatten() {
                Some("SourceFile") if size == 2 => {
                    result.source = names.get(Reader(value).short()?).copied().flatten()
                }
                Some("ConstantValue") if size == 2 => {
                    result.constant = Some(Reader(value).short()?);
                }
                Some("Exceptions") => result.exceptions = Some(value),
                Some("Code") => result.code = Some(value),
                Some("MethodParameters") => result.parameters = Some(value),
                Some("EnclosingMethod") if size == 4 => {
                    result.enclosing = Some(Reader(value).short()? as u16);
                }
                Some("InnerClasses") => result.nested = Some(value),
                Some("BootstrapMethods") => result.bootstrap = Some(value),
                Some("AnnotationDefault") if capture => result.annotation_default = Some(value),
                Some("Deprecated") if capture && size == 0 => {
                    result.annotations.push(Record::Deprecated)
                }
                Some("RuntimeInvisibleAnnotations" | "RuntimeVisibleAnnotations") if capture => {
                    result.annotations.push(Record::Declaration(value))
                }
                Some(
                    "RuntimeInvisibleParameterAnnotations" | "RuntimeVisibleParameterAnnotations",
                ) if capture => result.annotations.push(Record::Parameters(value)),
                Some("RuntimeInvisibleTypeAnnotations" | "RuntimeVisibleTypeAnnotations")
                    if capture =>
                {
                    result.annotations.push(Record::Types(value))
                }
                _ => {}
            }
            if stable
                && matches!(
                    names.get(key),
                    Some(Some(
                        "RuntimeInvisibleAnnotations" | "RuntimeVisibleAnnotations"
                    ))
                )
            {
                let mut attr = Reader(value);
                for _ in 0..attr.short()? {
                    let ty = attr.annotation(0)?;
                    result.preview |= matches!(
                        names.get(ty),
                        Some(Some(
                            "Ljdk/internal/PreviewFeature+Annotation;"
                                | "Ljdk/internal/PreviewFeature;"
                                | "Ljdk/internal/javac/PreviewFeature;"
                        ))
                    );
                }
            }
        }
        Ok(result)
    }

    fn annotation(&mut self, depth: u8) -> Result<usize> {
        let ty = self.short()?;
        for _ in 0..self.short()? {
            self.short()?;
            self.value(depth)?;
        }
        Ok(ty)
    }

    fn value(&mut self, depth: u8) -> Result<()> {
        ensure!(depth < 64, "Annotation exceeds nesting limit");
        match self.take(1)?[0] {
            b'e' => {
                self.take(4)?;
            }
            b'@' => {
                self.annotation(depth + 1)?;
            }
            b'[' => {
                for _ in 0..self.short()? {
                    self.value(depth + 1)?;
                }
            }
            b'B' | b'C' | b'D' | b'F' | b'I' | b'J' | b'S' | b'Z' | b's' | b'c' => {
                self.short()?;
            }
            tag => bail!("Unknown annotation element {tag}"),
        }
        Ok(())
    }
}
