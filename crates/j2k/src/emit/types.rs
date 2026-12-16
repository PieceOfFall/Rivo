use super::*;

pub(super) fn implicit_import(path: &str) -> bool {
    matches!(
        path,
        "java.util.List"
            | "java.util.Map"
            | "java.util.Set"
            | "java.util.Collection"
            | "java.util.ArrayList"
            | "java.util.HashMap"
            | "java.util.HashSet"
            | "java.util.LinkedHashMap"
            | "java.util.LinkedHashSet"
            | "java.lang.String"
            | "java.lang.Integer"
            | "java.lang.Object"
            | "java.lang.Boolean"
            | "org.jetbrains.annotations.NotNull"
            | "org.jetbrains.annotations.Nullable"
            | "javax.annotation.Nonnull"
            | "javax.annotation.Nullable"
    )
}
pub(super) fn primitive(name: &str) -> bool {
    matches!(
        name,
        "int" | "short" | "long" | "float" | "double" | "boolean" | "char" | "byte" | "void"
    )
}
fn simple(name: &str) -> String {
    match name.strip_prefix("java.lang.").unwrap_or(name) {
        "int" | "Integer" => "Int".into(),
        "char" | "Character" => "Char".into(),
        "byte" => "Byte".into(),
        "long" => "Long".into(),
        "short" => "Short".into(),
        "boolean" => "Boolean".into(),
        "float" => "Float".into(),
        "double" => "Double".into(),
        "void" => "Unit".into(),
        "Object" => "Any".into(),
        "List" | "java.util.List" => "MutableList".into(),
        "Collection" | "java.util.Collection" => "MutableCollection".into(),
        "Map" | "java.util.Map" => "MutableMap".into(),
        "Set" | "java.util.Set" => "MutableSet".into(),
        t => qualified(t),
    }
}
pub(super) fn default_value(ty: &str) -> &'static str {
    match ty {
        "int" | "byte" | "short" => "0",
        "long" => "0L",
        "float" => "0.0f",
        "double" => "0.0",
        "boolean" => "false",
        "char" => "'\\u0000'",
        _ => "null",
    }
}
impl Writer<'_> {
    pub(super) fn ty(&self, node: Node<'_>, nullable: bool) -> Result<String> {
        let text = self.text(node);
        let mut out = match node.kind() {
            "type_identifier"
            | "scoped_type_identifier"
            | "integral_type"
            | "floating_point_type"
            | "boolean_type"
            | "void_type"
            | "identifier" => simple(text),
            "array_type" => {
                let t = field(node, "element")?;
                let mut array = self.ty(t, false)?;
                for i in 0..self.text(field(node, "dimensions")?).matches('[').count() {
                    if i == 0 && primitive(self.text(t)) {
                        array.push_str("Array")
                    } else {
                        array = format!("Array<{array}>")
                    }
                }
                array
            }
            "generic_type" => {
                let base = self.ty(first(node)?, false)?;
                let args = child(node, "type_arguments").context("Missing type arguments")?;
                let types = named(args)
                    .into_iter()
                    .map(|s| self.ty(s, false))
                    .collect::<Result<Vec<_>>>()?;
                if types.is_empty() {
                    base
                } else {
                    format!("{base}<{}>", types.join(", "))
                }
            }
            "wildcard" => {
                if let Some(t) = node
                    .named_children(&mut node.walk())
                    .find(|c| c.kind() != "super")
                {
                    let variance = if text.contains("super") { "in" } else { "out" };
                    format!("{variance} {}", self.ty(t, false)?)
                } else {
                    "*".to_owned()
                }
            }
            "annotated_type" => self.ty(
                named(node).into_iter().last().context("Missing type")?,
                false,
            )?,
            _ => return unsupported(node),
        };
        if nullable && !primitive(text) && !out.ends_with('?') && out != "*" {
            out.push('?')
        }
        Ok(out)
    }
    pub(super) fn params(&self, node: Node<'_>) -> Result<String> {
        let Some(list) = node.child_by_field_name("type_parameters") else {
            return Ok(String::new());
        };
        let mut params = Vec::new();
        for p in named(list) {
            let name = self.ty(first(p)?, false)?;
            if let Some(bound) = child(p, "type_bound") {
                ensure!(
                    bound.named_child_count() == 1,
                    "Multiple bounds require a Kotlin where clause"
                );
                params.push(format!("{name} : {}", self.ty(first(bound)?, false)?));
            } else {
                params.push(name)
            }
        }
        Ok(format!("<{}>", params.join(", ")))
    }
}
