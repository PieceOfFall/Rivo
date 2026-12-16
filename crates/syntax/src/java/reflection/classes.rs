//! A Class.forName string is a binary name. Validate the complete path
//! during binding before exposing any of its components for a rename.
use super::direct_target;
use crate::{
    LookupClass, LookupSite, Reference, UseKind,
    parse::{Extractor, field},
};
use tree_sitter::Node;

pub(super) fn record(x: &mut Extractor<'_>, call: Node<'_>, owner_id: u32) {
    if call.has_error() || call.end_byte() - call.start_byte() > 8192 {
        return;
    }
    let Some(LookupClass::ForName { owner, binary }) = direct_target(x, call) else {
        return;
    };
    let Some(value) = field(call, "arguments").and_then(|args| {
        args.named_children(&mut args.walk())
            .find(|n| !n.is_extra())
    }) else {
        return;
    };
    let name = binary.rsplit('.').next().unwrap_or_default();
    let parts = name.split('$').count();
    if parts > 32
        || name
            .split('$')
            .any(|p| p.is_empty() || p.starts_with(char::is_numeric))
    {
        return;
    }
    let mut offset = binary.len() - name.len();
    let start = x.at(value);
    let full: arcstr::ArcStr = binary.as_str().into();
    for (i, part) in name.split('$').enumerate() {
        let mut at = start;
        at.start += 1 + offset as u32;
        at.end = at.start + part.len() as u32;
        at.column += 1 + binary[..offset].encode_utf16().count() as u32;
        x.unit.lookups.push((
            x.unit.refs.len() as u32,
            LookupSite::Class {
                binary: full.clone(),
                qualified: owner == "java.lang.Class",
                levels: (parts - i - 1) as u8,
            },
        ));
        x.unit.refs.push(Reference {
            name: part.into(),
            at,
            owner_id,
            kind: UseKind::ClassLookup,
            receiver: Default::default(),
            args: Default::default(),
        });
        offset += part.len() + 1;
    }
}
