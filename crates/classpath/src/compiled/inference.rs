//! Infer only straight-line, closed dispatch results. Unrecognized opcodes,
//! handlers and virtual overrides leave the documentation unannotated.
use super::{Index, Member, Parsed, view};
use anyhow::Result;
use rivo_core::Budget;

#[derive(Default)]
pub(super) struct Inferred {
    pub nonnull: bool,
    pub contract: Option<&'static str>,
    pub accepts_null: bool,
}

fn harmless(index: &Index, mut name: String, budget: &Budget) -> Result<bool> {
    let mut total = 0;
    for _ in 0..16 {
        budget.check()?;
        if matches!(
            name.as_str(),
            "java/lang/Object"
                | "java/lang/Throwable"
                | "java/lang/Exception"
                | "java/lang/RuntimeException"
        ) {
            return Ok(true);
        }
        let Some(loc) = index.locate(&name.replace(['/', '$'], ".")) else {
            return Ok(false);
        };
        let bytes = index.archives.content(&loc, budget)?;
        total += bytes.len();
        if total > 2 << 20 {
            return Ok(false);
        }
        let (header, members, pool) = view::parse(&bytes)?;
        if header.name != name {
            return Ok(false);
        }
        let Some(i) = members
            .iter()
            .position(|m| m.name == "<init>" && m.descriptor == "()V")
        else {
            return Ok(false);
        };
        let Some([0x2a, 0xb7, hi, lo, 0xb1]) = pool.members[i].linear_code() else {
            return Ok(false);
        };
        let Some(parent) = pool.empty_constructor(u16::from_be_bytes([*hi, *lo])) else {
            return Ok(false);
        };
        if header.parents.first() != Some(&parent) {
            return Ok(false);
        }
        name = parent.to_owned();
    }
    Ok(false)
}

/// Straight-line arithmetic over local slots and numeric constants only.
/// Count logical values (a long/double is one) and require a primitive
/// return. Bail on stores, references, division, branches and invocations.
fn arithmetic(pool: &view::Details<'_>, mut code: &[u8]) -> bool {
    if code.len() > 512 {
        return false;
    }
    let mut depth = 0usize;
    while let Some((&op, rest)) = code.split_first() {
        code = rest;
        match op {
            0x02..=0x0f | 0x1a..=0x29 => depth += 1,
            0x10 | 0x15..=0x18 | 0x12 => {
                let Some((&n, tail)) = code.split_first() else {
                    return false;
                };
                if op == 0x12 && !pool.numeric(u16::from(n), false) {
                    return false;
                }
                code = tail;
                depth += 1;
            }
            0x11 | 0x13 | 0x14 => {
                let [hi, lo, tail @ ..] = code else {
                    return false;
                };
                if op != 0x11 && !pool.numeric(u16::from_be_bytes([*hi, *lo]), op == 0x14) {
                    return false;
                }
                code = tail;
                depth += 1;
            }
            0x60..=0x6b | 0x78..=0x83 | 0x94..=0x98 if depth >= 2 => depth -= 1,
            0x74..=0x77 | 0x85..=0x93 if depth >= 1 => {}
            0xac..=0xaf => return code.is_empty() && depth == 1,
            _ => return false,
        }
    }
    false
}

pub(super) fn analyze(
    parsed: &Parsed<'_>,
    m: &Member<'_>,
    index: &Index,
    budget: &Budget,
) -> Result<Inferred> {
    let mut out = Inferred::default();
    if !(m.constructor() || m.flags & (8 | 16 | 2) != 0 || parsed.class.flags & 16 != 0) {
        return Ok(out);
    }
    let Some(code) = m.code else { return Ok(out) };
    let pool = &parsed.details;
    let short = |a: &u8, b: &u8| u16::from_be_bytes([*a, *b]);
    let pure = "Contract(pure = true)";
    out.contract = match code {
        [0xb1] | [0x02..=0x0f, 0xac..=0xaf] | [0x10, _, 0xac] | [0x11, _, _, 0xac] => Some(pure),
        [0x12, n, 0xb0] if pool.is_string(*n as u16) => {
            out.nonnull = true;
            Some(pure)
        }
        [0x13, h, l, 0xb0] if pool.is_string(short(h, l)) => {
            out.nonnull = true;
            Some(pure)
        }
        [0x2a, 0xb7, hi, lo, 0xb1] if m.constructor() => {
            if let Some(parent) = pool.empty_constructor(short(hi, lo))
                && harmless(index, parent.to_owned(), budget)?
            {
                Some(pure)
            } else {
                None
            }
        }
        [0xbb, hi, lo, 0x59, 0xb7, mh, ml, 0xb0] => {
            if let Some(name) = pool.class(short(hi, lo))
                && pool.empty_constructor(short(mh, ml)) == Some(name)
                && harmless(index, name.to_owned(), budget)?
            {
                out.nonnull = true;
                Some("Contract(value = \"->new\",\u{a0}pure = true)")
            } else {
                None
            }
        }
        [0x2a, 0xbf] if m.flags & 8 != 0 && m.decl.symbol.params.len() == 1 => {
            Some("Contract(value = \"_->fail\",\u{a0}pure = true)")
        }
        _ if arithmetic(pool, code) => Some(pure),
        _ => None,
    };
    out.accepts_null = out.contract.is_some();
    Ok(out)
}
