//! Display the selected SDK declaration. Keep authored, external and
//! inferred annotations distinct so a user can inspect their provenance.
use super::Doc;
use rivo_java::documentation::{NBSP, code_link, external, inferred, type_link};
use rivo_java_se::{
    annotations::{self, Annotation},
    generics,
};
use rivo_syntax::{Kind, Symbol};

fn external_text(a: &Annotation) -> String {
    let pairs = a
        .attributes()
        .map(|(key, v)| {
            if let Some((owner, field)) = v.rsplit_once('.')
                && owner.starts_with("java.lang.")
            {
                let label = v.trim_start_matches("java.lang.");
                let link = type_link(label, &format!("{owner}#{field}"));
                return format!("{key} = {link}");
            }
            format!("{key} = {v}")
        })
        .collect::<Vec<_>>();
    if pairs.is_empty() {
        external(a.name)
    } else {
        external(&format!("{}({})", a.name, pairs.join(",\u{a0}")))
    }
}

impl Doc<'_> {
    fn flags(&self, s: &Symbol) -> String {
        let interface = self.class().kind == Kind::Interface;
        let mut words = vec![];
        for flag in [
            "public",
            "protected",
            "private",
            "abstract",
            "static",
            "final",
            "transient",
            "volatile",
            "synchronized",
            "native",
            "strictfp",
        ] {
            let implicit = match flag {
                "public" => interface && !s.has_flag("private"),
                "abstract" => {
                    interface
                        && s.kind == Kind::Method
                        && !s.has_flag("static")
                        && !s.has_flag("default")
                        && !s.has_flag("private")
                }
                "static" => s.kind.is_type() && s.owner.is_some() && interface,
                _ => false,
            };
            if implicit || s.has_flag(flag) {
                words.push(flag);
            }
        }
        words.join(" ")
    }

    fn type_header(&self) -> String {
        let s = self.class();
        let package = &self.file.unit.package;
        let mut text = code_link(package, package) + "\n";
        for ann in &s.annotations {
            if self.resolve(&ann.name).is_some() {
                text += &format!("@{}{NBSP}\n", self.ty(&ann.name));
            }
        }
        let flags = self.flags(s);
        if !flags.is_empty() {
            text += &flags;
            text.push(' ');
        }
        let name = self
            .target
            .owner
            .strip_prefix(package)
            .unwrap_or(&self.target.owner)
            .trim_start_matches('.');
        let kind = match s.kind {
            Kind::Interface => "interface",
            Kind::Record => "record",
            Kind::Enum => "enum",
            Kind::Annotation => "@interface",
            _ => "class",
        };
        text += &format!("{kind} {name}{}", self.variables(s));
        let mut extends = Vec::new();
        let mut implements = Vec::new();
        for base in &s.parents {
            let interface = self
                .resolve(base.split('<').next().unwrap_or(base))
                .and_then(|n| generics::class(&n, self.release))
                .is_some_and(|t| t.interface);
            if s.kind != Kind::Interface && interface {
                implements.push(self.ty(base));
            } else {
                extends.push(self.ty(base));
            }
        }
        for (kind, parents) in [("extends", extends), ("implements", implements)] {
            if parents.is_empty() {
                continue;
            }
            let sep = if parents.len() > 3 {
                format!(",\n{}", NBSP.to_string().repeat(kind.len() + 1))
            } else {
                format!(",{NBSP}")
            };
            text += &format!("\n{kind} {}", parents.join(&sep));
        }
        text
    }

    pub(super) fn header(&self) -> String {
        let s = self.symbol();
        let full = &self.target.owner;
        if s.kind.is_type() && !self.implicit() {
            return self.type_header();
        }
        let name = format!("{}{}", full, self.variables(self.class()));
        let mut text = if name.contains("[](") {
            format!("[\u{60}{name}\u{60}]()\n")
        } else {
            code_link(&name, full) + "\n"
        };
        if self.implicit() {
            let contract = inferred("Contract(pure = true)");
            return text + &format!("{contract}{NBSP}\n{}{NBSP}{}()", self.flags(s), s.name);
        }
        let flags = self.flags(s);
        if !s.kind.callable() {
            return text + &format!("{flags} {} {}", self.ty(&s.ty), s.name);
        }
        let annotations = annotations::lookup(&self.key).collect::<Vec<_>>();
        let mut returns = String::new();
        let mut contract = false;
        for a in annotations.iter().filter(|a| a.slot == "-") {
            if matches!(a.name, "Contract" | "NonNls" | "Nls") {
                text += &external_text(a);
                text.push(NBSP);
                text.push('\n');
                contract |= a.name == "Contract";
            } else {
                returns += &external_text(a);
                returns.push(NBSP);
            }
        }
        if !contract && let Some(derived) = self.contract() {
            text += &inferred(derived);
            text.push(NBSP);
            text.push('\n');
        }
        for part in [flags, self.variables(s), returns + &self.ty(&s.ty)] {
            if !part.is_empty() {
                text += &part;
                text.push(NBSP);
            }
        }
        text += &s.name;
        text.push('(');
        for (n, p) in s.params.iter().enumerate() {
            if n > 0 {
                text.push(',');
            }
            text += "\n    ";
            let mut explicit = false;
            for a in annotations
                .iter()
                .filter(|a| a.slot.parse::<usize>() == Ok(n))
            {
                text += &external_text(a);
                text.push(NBSP);
                explicit |= matches!(a.name, "Nullable" | "NotNull" | "UnknownNullability");
            }
            if !explicit && let Some(derived) = self.parameter_contract(n) {
                text += &inferred(derived);
                text.push(NBSP);
            }
            text += &self.ty(&p.ty);
            text.push(NBSP);
            text += &p.name;
        }
        if !s.params.is_empty() {
            text.push('\n');
        }
        text.push(')');
        let exceptions = self.file.unit.declared_exceptions(self.local);
        if !exceptions.is_empty() {
            text += &format!("\nthrows{NBSP}");
            text += &exceptions
                .iter()
                .map(|e| self.ty(e))
                .collect::<Vec<_>>()
                .join(",\u{a0}");
        }
        text
    }
}
