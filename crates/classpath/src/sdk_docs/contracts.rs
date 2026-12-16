//! Conservative inferred platform contracts for the read-only presentation.
//! Source declarations and the versioned external annotation index take
//! precedence. These hints never authorize a refactoring or suppress an error.
use super::Doc;
use rivo_syntax::Kind;

impl Doc<'_> {
    pub(super) fn contract(&self) -> Option<&'static str> {
        let symbol = self.symbol();
        if symbol.kind != Kind::Method {
            return None;
        }
        let name = symbol.name.as_str();
        match self.target.owner.as_str() {
            "java.lang.String" => match name {
                "equals" | "equalsIgnoreCase" => {
                    Some("Contract(value = \"null -> false\",\u{a0}pure = true)")
                }
                "length" | "isEmpty" | "charAt" | "codePointAt" | "codePointBefore"
                | "codePointCount" | "offsetByCodePoints" | "startsWith" | "endsWith"
                | "indexOf" | "lastIndexOf" | "substring" | "subSequence" | "isBlank" | "strip"
                | "stripLeading" | "stripTrailing" | "concat" | "trim" => {
                    Some("Contract(pure = true)")
                }
                _ => None,
            },
            "java.util.Collection" | "java.util.List" | "java.util.Set"
                if matches!(name, "size" | "isEmpty" | "get") =>
            {
                Some("Contract(pure = true)")
            }
            _ => None,
        }
    }

    pub(super) fn parameter_contract(&self, n: usize) -> Option<&'static str> {
        let symbol = self.symbol();
        if n != 0 {
            return None;
        }
        match (self.target.owner.as_str(), symbol.name.as_str()) {
            ("java.lang.String", "equals" | "equalsIgnoreCase")
            | ("java.util.Optional", "ofNullable") => Some("Nullable"),
            (
                "java.lang.Byte" | "java.lang.Short" | "java.lang.Integer" | "java.lang.Long"
                | "java.lang.Float" | "java.lang.Double",
                name,
            ) if (name.starts_with("parse") || name == "valueOf")
                && matches!(
                    symbol.params.first()?.ty.as_str(),
                    "String" | "java.lang.String"
                ) =>
            {
                Some("NotNull")
            }
            _ => None,
        }
    }
}
