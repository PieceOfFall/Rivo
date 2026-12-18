//! A declaration view shows all available annotations. Java quick
//! documentation displays annotations whose type carries @Documented.
use super::{Attributes, Index, view};
use crate::classfile::annotations::presentation::{Argument, Attribute};
use anyhow::Result;
use rivo_core::Budget;
use rivo_java::{
    annotations::short,
    documentation::{NBSP, type_link},
};
use std::collections::HashSet;

pub(super) struct Visible<'a> {
    attrs: &'a Attributes<'a>,
    names: HashSet<&'a str>,
}

impl<'a> Visible<'a> {
    pub fn read(
        attrs: &'a Attributes<'a>,
        index: &Index,
        budget: &Budget,
        inferred: &super::inference::Inferred,
    ) -> Result<Self> {
        let mut names = HashSet::new();
        let mut checked = HashSet::new();
        let mut bytes = 0;
        let declared = attrs
            .items
            .iter()
            .filter(|(target, _)| target.path.is_none())
            .map(|(_, attr)| attr.name.as_str());
        let suggested = [
            inferred
                .contract
                .map(|_| "org.jetbrains.annotations.Contract"),
            inferred
                .nonnull
                .then_some("org.jetbrains.annotations.NotNull"),
            inferred
                .accepts_null
                .then_some("org.jetbrains.annotations.Nullable"),
        ];
        for name in suggested.into_iter().flatten().chain(declared) {
            if !checked.insert(name) {
                continue;
            }
            if matches!(
                name,
                "java.lang.Deprecated"
                    | "java.lang.FunctionalInterface"
                    | "java.lang.SafeVarargs"
                    | "java.lang.annotation.Documented"
                    | "java.lang.annotation.Inherited"
                    | "java.lang.annotation.Repeatable"
                    | "java.lang.annotation.Retention"
                    | "java.lang.annotation.Target"
            ) {
                names.insert(name);
            } else if checked.len() <= 32
                && bytes < 2 << 20
                && let Some(loc) = index.locate(name)
            {
                budget.check()?;
                let data = index.archives.content(&loc, budget)?;
                bytes += data.len();
                if bytes <= 2 << 20 {
                    let (header, _, details) = view::parse(&data)?;
                    if header.flags & 0x2000 != 0
                        && header.name.replace(['/', '$'], ".") == name
                        && details.is_documented()?
                    {
                        names.insert(name);
                    }
                }
            } else if suggested.contains(&Some(name)) && index.locate(name).is_none() {
                // When an annotation library is absent IDEA supplies a virtual
                // type for inference. A present type's @Documented wins.
                names.insert(name);
            }
        }
        Ok(Self { attrs, names })
    }

    pub fn show_inferred(&self, name: &str, param: Option<u8>) -> bool {
        self.names.contains(name)
            && !self.attrs.items.iter().any(|(target, attr)| {
                target.parameter == param
                    && target.path.is_none_or(<[u8]>::is_empty)
                    && (attr.name == name
                        || (name != "org.jetbrains.annotations.Contract"
                            && matches!(
                                short(&attr.name),
                                "Nullable" | "CheckForNull" | "NonNull" | "NotNull" | "Nonnull"
                            )))
            })
    }

    pub fn write(&self, doc: &mut String, parameter: Option<u8>) {
        for attr in self
            .attrs
            .declarations(parameter)
            .filter(|a| self.names.contains(a.name.as_str()))
        {
            annotation(doc, attr);
            doc.push(NBSP);
            if parameter.is_none() {
                doc.push('\n')
            }
        }
    }
}

fn annotation(out: &mut String, attr: &Attribute) {
    out.push('@');
    out.push_str(&type_link(short(&attr.name), &attr.name));
    if attr.args.is_empty() {
        return;
    }
    out.push('(');
    for (i, arg) in attr.args.iter().enumerate() {
        if i > 0 {
            out.push(',');
            out.push(NBSP)
        }
        if attr.shown_key(arg) {
            out.push_str(&arg.name);
            out.push_str(" = ")
        }
        argument(out, arg);
    }
    out.push(')');
}

fn argument(out: &mut String, arg: &Argument) {
    if arg.tag == b'[' {
        out.push('{');
        for (i, (tag, value)) in arg.elements.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            scalar_argument(out, *tag, value);
        }
        out.push('}');
    } else {
        scalar_argument(out, arg.tag, &arg.value);
    }
}

fn scalar_argument(out: &mut String, tag: u8, value: &str) {
    if tag == b'e'
        && let Some((ty, item)) = value.rsplit_once('.')
    {
        out.push_str(&type_link(
            &format!("{}.{item}", short(ty)),
            &format!("{ty}#{item}"),
        ));
    } else {
        out.push_str(value);
    }
}
