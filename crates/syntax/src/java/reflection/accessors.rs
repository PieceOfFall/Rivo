//! String-valued accessor names are metadata, separate from Java identifiers.
//! The inspection layer checks the helper's declaring class and the bean type.
use super::{compact, literal};
use crate::{
    LookupSite,
    parse::{Extractor, field},
};
use tree_sitter::Node;

pub(super) fn record(x: &mut Extractor<'_>, call: Node<'_>, setter: bool) {
    if call.has_error() || call.end_byte() - call.start_byte() > 8192 {
        return;
    }
    let Some(args) = field(call, "arguments") else {
        return;
    };
    let values = args
        .named_children(&mut args.walk())
        .filter(|v| !v.is_extra())
        .take(5)
        .collect::<Vec<_>>();
    if !matches!((setter, values.len()), (true, 3 | 4) | (false, 2)) {
        return;
    }
    let name = values[1];
    if name.kind() != "string_literal" {
        return;
    }
    let Some(name) = x
        .text(name)
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
    else {
        return;
    };
    if name.is_empty() || name.contains(['\\', '"']) {
        return;
    }
    let qualifier = field(call, "object").map(|n| compact(x, n));
    let parameter = values.get(3).and_then(|&ty| literal(x, ty));
    x.unit.lookups.push((
        (x.unit.refs.len() - 1) as u32,
        LookupSite::Accessor {
            qualifier,
            name: name.to_owned(),
            parameter,
        },
    ));
}
