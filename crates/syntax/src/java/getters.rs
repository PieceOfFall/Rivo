//! Source shape only. Resolution must verify the returned identifier is a
//! non-volatile field before treating reads as repeatable.
use super::{Node, field};

pub(super) fn returned_member(method: Node<'_>) -> Option<u32> {
    let body = field(method, "body")?;
    let mut cursor = body.walk();
    let mut statements = body.named_children(&mut cursor).filter(|n| !n.is_extra());
    let statement = statements.next()?;
    if statement.kind() != "return_statement" || statements.next().is_some() {
        return None;
    }
    let value = statement
        .named_children(&mut statement.walk())
        .find(|n| !n.is_extra())?;
    let name = match value.kind() {
        "identifier" => value,
        "field_access" if field(value, "object")?.kind() == "this" => field(value, "field")?,
        _ => return None,
    };
    Some(name.start_byte() as u32)
}
