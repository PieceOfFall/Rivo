//! Recognize javac's paired close calls for try-with-resources. An explicit
//! close in the body must remain a reference even on the same source line.
use super::{
    code::Instructions,
    view::{Details, Method},
};

type Op = (u16, u8, u16);

fn load((_, op, arg): Op) -> Option<u16> {
    match op {
        0x19 => Some(arg),
        0x2a..=0x2d => Some(u16::from(op - 0x2a)),
        _ => None,
    }
}
fn store((_, op, arg): Op) -> Option<u16> {
    match op {
        0x3a => Some(arg),
        0x4b..=0x4e => Some(u16::from(op - 0x4b)),
        _ => None,
    }
}

fn jump((pc, opcode, offset): Op, expected: u8, dest: u16) -> bool {
    opcode == expected && pc.checked_add_signed(offset as i16) == Some(dest)
}

#[derive(Clone, Copy)]
struct Handler {
    start: u16,
    end: u16,
    catch: u16,
}

pub(crate) fn implicit(method: &Method<'_>, pool: &Details<'_>) -> Vec<u16> {
    let mut handlers = Vec::new();
    for row in method.handlers.as_chunks::<8>().0 {
        let number = |at: usize| u16::from_be_bytes([row[at], row[at + 1]]);
        if pool.class(number(6)) == Some("java/lang/Throwable") {
            if handlers.len() == 256 {
                return Vec::new();
            }
            handlers.push(Handler {
                start: number(0),
                end: number(2),
                catch: number(4),
            });
        }
    }
    if handlers.is_empty() {
        return Vec::new();
    }
    let code = Instructions::new(method.code.unwrap_or_default())
        .raw()
        .collect::<Vec<_>>();
    let mut skip = vec![];
    for &h in &handlers {
        if let Some((a, b)) = pair(pool, &code, h, &handlers) {
            skip.extend([a, b]);
        }
    }
    skip.sort_unstable();
    skip
}

fn pair(pool: &Details<'_>, code: &[Op], h: Handler, handlers: &[Handler]) -> Option<(u16, u16)> {
    let i = code.binary_search_by_key(&h.catch, |op| op.0).ok()?;
    let before = code[..i].iter().rev();
    let (after, _) = code[i..].split_first_chunk::<6>()?;
    let [save, primary, secondary, suppress, next, last] = *after;
    let error = load(primary)?;
    let cause = load(secondary)?;
    if error == cause
        || store(save)? != cause
        || suppress.1 != 0xb6
        || pool.method(suppress.2)?
            != (
                "java/lang/Throwable",
                "addSuppressed",
                "(Ljava/lang/Throwable;)V",
            )
    {
        return None;
    }
    let mut stack = before.copied();
    let exit = stack.next()?;
    let close = stack.next()?;
    let receiver = stack.next()?;
    if receiver.0 != h.start
        || h.end != exit.0
        || exit.1 != 0xa7
        || !matches!(close.1, 0xb6 | 0xb9)
        || !matches!(pool.method(close.2)?, (_, "close", "()V"))
    {
        return None;
    }
    let slot = load(receiver)?;
    let duplicate = |op: Op| op.1 == close.1 && op.2 == close.2;

    if next.1 == 0xa7 {
        // JDK 8 tests the saved exception before choosing either close.
        let other = *code.get(i + 6)?;
        if !jump(stack.next()?, 0xc6, last.0)
            || load(stack.next()?)? != error
            || !jump(exit, 0xa7, next.0.checked_add_signed(next.2 as i16)?)
            || load(last)? != slot
            || !duplicate(other)
        {
            return None;
        }
        return Some((close.0, other.0));
    }

    // Newer javac puts the suppressed close in a handler and rethrows
    // the original exception. A definitely non-null resource skips guards.
    if !jump(exit, 0xa7, next.0) || load(next)? != error || last.1 != 0xbf {
        return None;
    }
    let mut original = stack.next()?;
    if jump(original, 0xc6, next.0) {
        if load(stack.next()?)? != slot {
            return None;
        }
        original = stack.next()?;
    }
    if store(original)? != error
        || !handlers.iter().any(|h| h.catch == original.0)
        || !jump(stack.next()?, 0xa7, code.get(i + 6)?.0)
    {
        return None;
    }
    let other = stack.next()?;
    if !duplicate(other) || load(stack.next()?)? != slot {
        return None;
    }
    Some((close.0, other.0))
}
