//! Anonymous classes have lexical scope and an immediate supertype, but
//! no source identifier. The opening brace is never an editable name.
use crate::{
    Kind,
    parse::{Extractor, field},
};
use tree_sitter::Node;

pub(crate) fn type_token(creation: Node<'_>) -> Option<Node<'_>> {
    terminal_type(field(creation, "type")?)
}

pub(super) fn terminal_type(mut ty: Node<'_>) -> Option<Node<'_>> {
    for _ in 0..32 {
        ty = match ty.kind() {
            "type_identifier" | "identifier" => return Some(ty),
            "field_access" => field(ty, "field")?,
            "generic_type" => ty.named_child(0)?,
            "scoped_type_identifier" | "annotated_type" => {
                ty.named_child(ty.named_child_count().checked_sub(1)? as u32)?
            }
            _ => return None,
        };
    }
    None
}

pub(super) fn declare(x: &mut Extractor<'_>, body: Node<'_>, owner: Option<u32>) -> Option<u32> {
    let parent = body.parent()?;
    let (base, call) = match parent.kind() {
        "object_creation_expression" => {
            let ty = field(parent, "type")?;
            (super::type_annotations::spelling(x, ty), type_token(parent))
        }
        "enum_constant" => (x.unit.fqn(x.unit.enclosing_type(owner)?), None),
        _ => return None,
    };
    let brace = body.child(0).filter(|t| t.kind() == "{")?;
    let mut class = x.symbol(Kind::Class, body, brace, owner);
    // Use an identifier that no named Java class can declare. Each
    // implementation retains its own fields, captures and override edges.
    class.name = format!("anonymous@{}", class.at.start);
    class.at.end = class.at.start;
    class.flags.push("anonymous".into());
    class.parents.push(base);
    let id = x.add(class);
    x.unit.local_types.push((id, body.end_byte() as u32));
    if let Some(token) = call {
        x.unit.anonymous_sites.insert(token.start_byte() as u32, id);
    }
    Some(id)
}
