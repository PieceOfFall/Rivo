//! Conservative subset of IDEA's bytecode effect analysis. A constructor
//! may initialize the fresh receiver, but it must not mutate other objects.
//! Unknown calls, aliases and volatile reads prevent a proof.
use super::{Member, code::Instructions, view};
use anyhow::Result;
use rivo_core::Budget;
use rivo_java::ApiMethod;
use rivo_java_se::descriptor;

const MAX_CLASSES: usize = 24;
const MAX_INSTRUCTIONS: usize = 4096;

/// Follow resolved constructor descriptors through the class hierarchy.
/// Ambiguous overloads, unavailable Code and partial hierarchies stay unknown.
pub(crate) fn proves_pure(
    api: &ApiMethod,
    budget: &Budget,
    mut read: impl FnMut(&str) -> Result<Option<Vec<u8>>>,
) -> Result<bool> {
    let mut owner = api.owner.clone();
    let mut descriptor = None;
    let mut remaining = MAX_INSTRUCTIONS;
    for _ in 0..MAX_CLASSES {
        budget.check()?;
        let Some(bytes) = read(&owner)? else {
            return Ok(false);
        };
        let Ok((header, members, details)) = view::parse(&bytes) else {
            return Ok(false);
        };
        if header.name.replace(['/', '$'], ".") != owner {
            return Ok(false);
        }
        let mut matches = members.iter().enumerate().filter(|(_, m)| {
            m.name == api.name
                && m.flags & 0x0040 == 0
                && (m.flags & 0x0008 != 0) == api.is_static
                && match &descriptor {
                    Some(d) => m.descriptor == d,
                    None => parameters_match(m, &api.params),
                }
        });
        let Some((index, _)) = matches.next() else {
            return Ok(false);
        };
        if matches.next().is_some() {
            return Ok(false);
        }
        let Some(code) = details.members.get(index).and_then(|m| m.linear_code()) else {
            return Ok(false);
        };
        match effects(
            code,
            header.name,
            &members,
            &details,
            api.name == "<init>",
            &mut remaining,
        ) {
            Some(Effect::Pure) => return Ok(true),
            Some(Effect::Delegate(parent, desc)) => {
                if parent != header.name && header.parents.first().copied() != Some(parent) {
                    return Ok(false);
                }
                owner = parent.replace(['/', '$'], ".");
                descriptor = Some(desc.to_owned());
            }
            None => return Ok(false),
        }
    }
    Ok(false)
}

fn parameters_match(method: &Member<'_>, params: &[String]) -> bool {
    let Some(mut input) = descriptor::parameters(method.descriptor) else {
        return false;
    };
    for param in params {
        if descriptor::take_type(&mut input)
            .and_then(descriptor::decode)
            .as_ref()
            != Some(param)
        {
            return false;
        }
    }
    input.is_empty()
}

enum Effect<'a> {
    Pure,
    Delegate(&'a str, &'a str),
}

// A value is either the original receiver (aload_0), or untracked. Only
// straight-line paths can use receiver identity. For ordinary arithmetic
// methods all paths must be free of instructions with observable effects.
fn effects<'a>(
    code: &[u8],
    owner: &str,
    members: &[Member<'a>],
    details: &view::Details<'a>,
    constructor: bool,
    remaining: &mut usize,
) -> Option<Effect<'a>> {
    let mut delegate = None;
    let mut stack = Vec::new();
    let mut last = None;
    for (pc, op, index) in Instructions::new(code).raw() {
        *remaining = remaining.checked_sub(1)?;
        last = Some((pc as usize, op));
        match op {
            0xb2 | 0xb4 | 0xb5 => {
                let (class, name, desc) = details.field(index)?;
                if class != owner
                    || !members
                        .iter()
                        .any(|m| m.name == name && m.descriptor == desc && m.flags & 0x0040 == 0)
                {
                    return None;
                }
                if op == 0xb5 {
                    stack.pop()?;
                    if !constructor || !stack.pop()? {
                        return None;
                    }
                } else if constructor {
                    if op == 0xb4 {
                        stack.pop()?;
                    }
                    stack.push(false);
                }
            }
            0xb6 | 0xb7 if constructor => {
                let (class, name, desc) = details.method(index)?;
                let arity = descriptor::arity(desc)?;
                stack.truncate(stack.len().checked_sub(arity)?);
                if !stack.pop()? {
                    return None;
                }
                match (op, class, name, desc) {
                    (0xb7, _, "<init>", _) if delegate.is_none() => {
                        delegate = Some(Effect::Delegate(class, desc))
                    }
                    // HardCodedPurity.thisChangingMethods
                    (
                        0xb6,
                        "java/lang/Throwable",
                        "fillInStackTrace",
                        "()Ljava/lang/Throwable;",
                    ) => stack.push(false),
                    _ => return None,
                }
            }
            // Do not accept stores through an array, static writes, unknown
            // calls, monitor operations, jsr/ret or unmodelled wide operations.
            0x4f..=0x56 | 0xa8..=0xa9 | 0xb3 | 0xb6..=0xbb | 0xc2..=0xc5 | 0xc9 => return None,
            _ if constructor => match op {
                0x00 => {}
                0x2a => stack.push(true),
                0x01..=0x11 | 0x15..=0x29 | 0x2b..=0x2d => stack.push(false),
                0x12..=0x14 if details.is_string(index) || details.numeric(index, op == 0x14) => {
                    stack.push(false)
                }
                0x57 => {
                    stack.pop()?;
                }
                0xb1 if pc as usize + 1 == code.len() && stack.is_empty() => {}
                _ => return None,
            },
            0x12..=0x14 if !details.is_string(index) && !details.numeric(index, op == 0x14) => {
                return None;
            }
            _ => {}
        }
    }
    let (pc, op) = last?;
    if pc + 1 != code.len() || !matches!(op, 0xac..=0xb1 | 0xbf) {
        return None;
    }
    if constructor && delegate.is_none() && owner != "java/lang/Object" {
        return None;
    }
    Some(delegate.unwrap_or(Effect::Pure))
}
