//! Presentation rules shared by the compact declaration and linked text.
use super::{Class, Member};

pub(super) fn generics(
    params: &[String],
    bounds: &[(String, String)],
    ty: impl Fn(&str) -> String,
) -> String {
    if params.is_empty() {
        return String::new();
    }
    let mut items = vec![];
    for name in params {
        let mut item = name.clone();
        let limits = bounds
            .iter()
            .filter(|(p, t)| p == name && t != "java.lang.Object")
            .map(|(_, t)| ty(t))
            .collect::<Vec<_>>();
        if !limits.is_empty() {
            item.push_str(" extends ");
            item.push_str(&limits.join(" & "));
        }
        items.push(item);
    }
    format!("<{}>", items.join(", "))
}

fn modifiers(flags: usize, possible: &[(usize, &str)]) -> String {
    possible
        .iter()
        .filter_map(|&(mask, word)| (flags & mask != 0).then_some(word))
        .collect::<Vec<_>>()
        .join(" ")
}

impl Class {
    pub(super) fn prefix(&self) -> String {
        let mut flags = self.flags;
        if self.interface() {
            flags &= !0x400;
        }
        let mut text = modifiers(
            flags,
            &[
                (1, "public"),
                (4, "protected"),
                (2, "private"),
                (0x400, "abstract"),
                (8, "static"),
                (16, "final"),
            ],
        );
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(if flags & 0x2000 != 0 {
            "@interface"
        } else if self.interface() {
            "interface"
        } else if flags & 0x4000 != 0 {
            "enum"
        } else {
            "class"
        });
        text
    }

    pub(super) fn inherits(&self, separator: &str, ty: impl Fn(&str) -> String) -> String {
        self.inherits_with(separator, ", ", false, ty)
    }

    pub(super) fn inherits_doc(&self, ty: impl Fn(&str) -> String) -> String {
        self.inherits_with("\n", ",\u{a0}", true, ty)
    }

    fn inherits_with(
        &self,
        separator: &str,
        list_sep: &str,
        include_annotation_super: bool,
        ty: impl Fn(&str) -> String,
    ) -> String {
        let mut out = String::new();
        if let Some(base) = self.parents.first()
            && base != "java.lang.Object"
            && !self.interface()
            && self.flags & 0x4000 == 0
        {
            out += separator;
            out += "extends ";
            out += &ty(base);
        }
        if self.parents.len() > 1 && (include_annotation_super || self.flags & 0x2000 == 0) {
            out += separator;
            out += if self.interface() {
                "extends "
            } else {
                "implements "
            };
            out += &self.parents[1..]
                .iter()
                .map(|p| ty(p))
                .collect::<Vec<_>>()
                .join(list_sep);
        }
        out
    }
}

impl Member<'_> {
    pub(super) fn prefix(&self, class: &Class) -> String {
        let mut flags = self.flags;
        if class.interface() {
            flags &= !(1 | 0x400);
            if self.field() {
                flags &= !(8 | 16);
            }
        }
        if self.field() {
            modifiers(
                flags,
                &[
                    (1, "public"),
                    (4, "protected"),
                    (2, "private"),
                    (8, "static"),
                    (16, "final"),
                    (0x80, "transient"),
                    (0x40, "volatile"),
                ],
            )
        } else {
            let mut words = modifiers(
                flags,
                &[
                    (1, "public"),
                    (4, "protected"),
                    (2, "private"),
                    (0x400, "abstract"),
                    (8, "static"),
                    (16, "final"),
                    (0x20, "synchronized"),
                    (0x100, "native"),
                    (0x800, "strictfp"),
                ],
            );
            if class.interface() && self.flags & (0x400 | 8 | 2) == 0 {
                if !words.is_empty() {
                    words.push(' ');
                }
                words += "default";
            }
            words
        }
    }
}
