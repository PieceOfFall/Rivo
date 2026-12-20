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
    // Each proof concerns a precise constructor overload. Include nested
    // fresh allocations in the same class and instruction budgets as super.
    let mut pending: Vec<(String, Option<String>)> = vec![(api.owner.clone(), None)];
    let mut remaining = MAX_INSTRUCTIONS;
    for _ in 0..MAX_CLASSES {
        let Some((owner, descriptor)) = pending.pop() else {
            return Ok(true);
        };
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
                    None => {
                        (api.name != "<init>" || m.flags & 0x0005 != 0)
                            && parameters_match(m, &api.params)
                    }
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
        let Some(calls) = effects(
            code,
            header.name,
            &members,
            &details,
            api.name == "<init>",
            &mut remaining,
        ) else {
            return Ok(false);
        };
        if calls.parent.is_some_and(|(parent, _)| {
            parent != header.name && header.parents.first().copied() != Some(parent)
        }) {
            return Ok(false);
        }
        for (class, desc) in calls.parent.into_iter().chain(calls.local) {
            if pending.len() >= MAX_CLASSES {
                return Ok(false);
            }
            pending.push((class.replace(['/', '$'], "."), Some(desc.to_owned())));
        }
    }
    Ok(pending.is_empty())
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

#[derive(Default)]
struct Calls<'a> {
    parent: Option<(&'a str, &'a str)>,
    local: Vec<(&'a str, &'a str)>,
}

#[derive(Clone, Copy)]
enum Receiver<'a> {
    This,
    Local(&'a str),
    Unknown,
}

// Only straight-line paths can use receiver identity. An invokespecial
// on a NEW value must target that exact class, and its own effects must
// still be checked. This follows DataInterpreter and PuritySolver.
fn effects<'a>(
    code: &[u8],
    owner: &str,
    members: &[Member<'a>],
    details: &view::Details<'a>,
    constructor: bool,
    remaining: &mut usize,
) -> Option<Calls<'a>> {
    let mut calls = Calls::default();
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
                    if !constructor || !matches!(stack.pop()?, Receiver::This) {
                        return None;
                    }
                } else if constructor {
                    if op == 0xb4 {
                        stack.pop()?;
                    }
                    stack.push(Receiver::Unknown);
                }
            }
            0xb6 | 0xb7 if constructor => {
                let (class, name, desc) = details.method(index)?;
                let arity = descriptor::arity(desc)?;
                stack.truncate(stack.len().checked_sub(arity)?);
                match (stack.pop()?, op, class, name, desc) {
                    (Receiver::This, 0xb7, _, "<init>", _) if calls.parent.is_none() => {
                        calls.parent = Some((class, desc));
                    }
                    (Receiver::Local(allocated), 0xb7, _, "<init>", _)
                        if allocated == class && calls.local.len() < MAX_CLASSES =>
                    {
                        calls.local.push((class, desc));
                    }
                    // HardCodedPurity.thisChangingMethods
                    (
                        Receiver::This,
                        0xb6,
                        "java/lang/Throwable",
                        "fillInStackTrace",
                        "()Ljava/lang/Throwable;",
                    ) => stack.push(Receiver::Unknown),
                    _ => return None,
                }
            }
            0xbb if constructor => stack.push(Receiver::Local(details.class(index)?)),
            0x59 if constructor => stack.push(*stack.last()?),
            // Do not accept stores through an array, static writes, unknown
            // calls, monitor operations, jsr/ret or unmodelled wide operations.
            0x4f..=0x56 | 0xa8..=0xa9 | 0xb3 | 0xb6..=0xbb | 0xc2..=0xc5 | 0xc9 => return None,
            _ if constructor => match op {
                0x00 => {}
                0x2a => stack.push(Receiver::This),
                0x01..=0x11 | 0x15..=0x29 | 0x2b..=0x2d => stack.push(Receiver::Unknown),
                0x12..=0x14 if details.is_string(index) || details.numeric(index, op == 0x14) => {
                    stack.push(Receiver::Unknown)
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
    if constructor && calls.parent.is_none() && owner != "java/lang/Object" {
        return None;
    }
    Some(calls)
}
