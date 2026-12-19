//! Pure-Rust port of IDEA's `NonNullInAnalysis` (`bytecodeAnalysis`): bounded
//! symbolic stack/local CFG analysis over JVMS §6 bytecode to prove when passing
//! `null` for reference parameter `k` unconditionally triggers a
//! `NullPointerException` or explicit null-guard exception (`athrow`), including
//! bounded interprocedural delegation across library `.class` files.
use super::{
    Member,
    code::Instructions,
    view::{Details, Method},
};
use std::collections::HashSet;

const MAX_STATES: usize = 256;
const MAX_STACK: usize = 60;
const MAX_DEPTH: u8 = 8;

/// Bitmask-backed symbolic state: `(insn_index, took_null_branch, stack_param_bits, stack_len, local_param_bits)`.
/// Every stack/local slot is 1 bit (`1` = parameter under test, `0` = anything else).
type State = (usize, bool, u64, u8, u64);

#[derive(Clone, Copy)]
struct Insn {
    pc: u16,
    op: u8,
    operand: u16,
    next_pc: u16,
}

/// Prove whether parameter `param_idx` (0-based logical parameter index) of
/// `member` (`info`) unconditionally fails when `null` is passed.
pub(crate) fn is_param_not_null(
    member: &Member<'_>,
    info: &Method<'_>,
    details: &Details<'_>,
    param_idx: usize,
    depth: u8,
    resolve_callee: &mut dyn FnMut(&str, &str, &str, usize, u8) -> bool,
) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    let Some(code) = info.code else {
        return false;
    };
    if code.is_empty() || code.len() > 16_384 {
        return false;
    }
    let is_static = member.flags & 0x0008 != 0;
    let Some((slot, is_ref)) = param_local_slot(is_static, member.descriptor, param_idx) else {
        return false;
    };
    if !is_ref || slot >= 64 {
        return false;
    }
    let insns = decode_insns(code);
    if insns.is_empty() {
        return false;
    }
    let handlers = decode_handlers(info.handlers, details);
    let init_locals = 1u64 << slot;
    let mut worklist: Vec<State> = vec![(0, false, 0u64, 0u8, init_locals)];
    let mut visited: HashSet<State> = HashSet::new();
    let mut saw_fail = false;

    while let Some(state) = worklist.pop() {
        if !visited.insert(state) {
            continue;
        }
        if visited.len() > MAX_STATES {
            return false;
        }
        let (idx, taken, mut sbits, mut slen, mut locals) = state;
        let Some(&insn) = insns.get(idx) else {
            return false;
        };
        let mut push_fail = |pc: u16, locals_now: u64| -> bool {
            // Check if a catch handler covers `pc` for NPE / general exception.
            let mut caught = false;
            for &(start, end, handler_pc) in &handlers {
                if start <= pc && pc < end {
                    let Some(h_idx) = find_pc(&insns, handler_pc) else {
                        return false;
                    };
                    worklist.push((h_idx, true, 0u64, 1u8, locals_now));
                    caught = true;
                    break;
                }
            }
            if !caught {
                saw_fail = true;
            }
            true
        };
        let next_idx = idx + 1;
        match insn.op {
            // nop
            0x00 => {
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // Constants pushing 1 slot (`Other`): aconst_null, iconst_*, fconst_*, bipush, sipush, ldc, ldc_w
            0x01..=0x08 | 0x0b..=0x0d | 0x10..=0x13 => {
                if !push_slot(&mut sbits, &mut slen, false) {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // Constants pushing 2 slots (`Other`): lconst_*, dconst_*, ldc2_w
            0x09 | 0x0a | 0x0e | 0x0f | 0x14 => {
                if !push_slot(&mut sbits, &mut slen, false)
                    || !push_slot(&mut sbits, &mut slen, false)
                {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // Primitive 1-slot loads: iload, fload, iload_0..3, fload_0..3
            0x15 | 0x17 | 0x1a..=0x1d | 0x22..=0x25 => {
                if !push_slot(&mut sbits, &mut slen, false) {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // Primitive 2-slot loads: lload, dload, lload_0..3, dload_0..3
            0x16 | 0x18 | 0x1e..=0x21 | 0x26..=0x29 => {
                if !push_slot(&mut sbits, &mut slen, false)
                    || !push_slot(&mut sbits, &mut slen, false)
                {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // aload n / aload_0..3
            0x19 | 0x2a..=0x2d => {
                let local_i = if insn.op == 0x19 {
                    insn.operand as usize
                } else {
                    (insn.op - 0x2a) as usize
                };
                let is_param = local_i < 64 && (locals & (1u64 << local_i)) != 0;
                if !push_slot(&mut sbits, &mut slen, is_param) {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // Array loads: iaload, faload, aaload, baload, caload, saload (pop index, arrayref; push 1 Other)
            0x2e | 0x30 | 0x32 | 0x33 | 0x34 | 0x35 => {
                let Some(_) = pop_slot(&mut sbits, &mut slen) else {
                    return false;
                };
                let Some(arr_is_param) = pop_slot(&mut sbits, &mut slen) else {
                    return false;
                };
                if arr_is_param {
                    if !push_fail(insn.pc, locals) {
                        return false;
                    }
                } else {
                    if !push_slot(&mut sbits, &mut slen, false) {
                        return false;
                    }
                    worklist.push((next_idx, taken, sbits, slen, locals));
                }
            }
            // Wide array loads: laload, daload (pop index, arrayref; push 2 Other)
            0x2f | 0x31 => {
                let Some(_) = pop_slot(&mut sbits, &mut slen) else {
                    return false;
                };
                let Some(arr_is_param) = pop_slot(&mut sbits, &mut slen) else {
                    return false;
                };
                if arr_is_param {
                    if !push_fail(insn.pc, locals) {
                        return false;
                    }
                } else {
                    if !push_slot(&mut sbits, &mut slen, false)
                        || !push_slot(&mut sbits, &mut slen, false)
                    {
                        return false;
                    }
                    worklist.push((next_idx, taken, sbits, slen, locals));
                }
            }
            // Primitive 1-slot stores: istore, fstore, istore_0..3, fstore_0..3
            0x36 | 0x38 | 0x3b..=0x3e | 0x43..=0x46 => {
                let local_i = match insn.op {
                    0x36 | 0x38 => insn.operand as usize,
                    0x3b..=0x3e => (insn.op - 0x3b) as usize,
                    _ => (insn.op - 0x43) as usize,
                };
                if pop_slot(&mut sbits, &mut slen).is_none() {
                    return false;
                }
                if local_i < 64 {
                    locals &= !(1u64 << local_i);
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // Primitive 2-slot stores: lstore, dstore, lstore_0..3, dstore_0..3
            0x37 | 0x39 | 0x3f..=0x42 | 0x47..=0x4a => {
                let local_i = match insn.op {
                    0x37 | 0x39 => insn.operand as usize,
                    0x3f..=0x42 => (insn.op - 0x3f) as usize,
                    _ => (insn.op - 0x47) as usize,
                };
                if pop_slot(&mut sbits, &mut slen).is_none()
                    || pop_slot(&mut sbits, &mut slen).is_none()
                {
                    return false;
                }
                if local_i < 64 {
                    locals &= !(1u64 << local_i);
                }
                if local_i + 1 < 64 {
                    locals &= !(1u64 << (local_i + 1));
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // astore n / astore_0..3
            0x3a | 0x4b..=0x4e => {
                let local_i = if insn.op == 0x3a {
                    insn.operand as usize
                } else {
                    (insn.op - 0x4b) as usize
                };
                let Some(val) = pop_slot(&mut sbits, &mut slen) else {
                    return false;
                };
                if local_i < 64 {
                    if val {
                        locals |= 1u64 << local_i;
                    } else {
                        locals &= !(1u64 << local_i);
                    }
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // Array stores (1-slot val): iastore, fastore, aastore, bastore, castore, sastore
            0x4f | 0x51 | 0x53..=0x56 => {
                if pop_slot(&mut sbits, &mut slen).is_none()
                    || pop_slot(&mut sbits, &mut slen).is_none()
                {
                    return false;
                }
                let Some(arr_is_param) = pop_slot(&mut sbits, &mut slen) else {
                    return false;
                };
                if arr_is_param {
                    if !push_fail(insn.pc, locals) {
                        return false;
                    }
                } else {
                    worklist.push((next_idx, taken, sbits, slen, locals));
                }
            }
            // Array stores (2-slot val): lastore, dastore
            0x50 | 0x52 => {
                if pop_slot(&mut sbits, &mut slen).is_none()
                    || pop_slot(&mut sbits, &mut slen).is_none()
                    || pop_slot(&mut sbits, &mut slen).is_none()
                {
                    return false;
                }
                let Some(arr_is_param) = pop_slot(&mut sbits, &mut slen) else {
                    return false;
                };
                if arr_is_param {
                    if !push_fail(insn.pc, locals) {
                        return false;
                    }
                } else {
                    worklist.push((next_idx, taken, sbits, slen, locals));
                }
            }
            // Stack ops: pop, pop2, dup, dup_x1, dup_x2, dup2, swap
            0x57 => {
                if pop_slot(&mut sbits, &mut slen).is_none() {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            0x58 => {
                if pop_slot(&mut sbits, &mut slen).is_none()
                    || pop_slot(&mut sbits, &mut slen).is_none()
                {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            0x59 => {
                let Some(v) = peek_slot(sbits, slen) else {
                    return false;
                };
                if !push_slot(&mut sbits, &mut slen, v) {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            0x5a => {
                let (Some(v1), Some(v2)) = (
                    pop_slot(&mut sbits, &mut slen),
                    pop_slot(&mut sbits, &mut slen),
                ) else {
                    return false;
                };
                if !push_slot(&mut sbits, &mut slen, v1)
                    || !push_slot(&mut sbits, &mut slen, v2)
                    || !push_slot(&mut sbits, &mut slen, v1)
                {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            0x5c => {
                let (Some(v1), Some(v2)) = (
                    pop_slot(&mut sbits, &mut slen),
                    pop_slot(&mut sbits, &mut slen),
                ) else {
                    return false;
                };
                if !push_slot(&mut sbits, &mut slen, v2)
                    || !push_slot(&mut sbits, &mut slen, v1)
                    || !push_slot(&mut sbits, &mut slen, v2)
                    || !push_slot(&mut sbits, &mut slen, v1)
                {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            0x5f => {
                let (Some(v1), Some(v2)) = (
                    pop_slot(&mut sbits, &mut slen),
                    pop_slot(&mut sbits, &mut slen),
                ) else {
                    return false;
                };
                if !push_slot(&mut sbits, &mut slen, v1) || !push_slot(&mut sbits, &mut slen, v2) {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // Binary 1-slot arithmetic/bitwise (pop 2, push 1)
            0x60 | 0x62 | 0x64 | 0x66 | 0x68 | 0x6a | 0x6c | 0x6e | 0x70 | 0x72 | 0x78 | 0x7a
            | 0x7c | 0x7e | 0x80 | 0x82 => {
                if pop_slot(&mut sbits, &mut slen).is_none()
                    || pop_slot(&mut sbits, &mut slen).is_none()
                    || !push_slot(&mut sbits, &mut slen, false)
                {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // Binary 2-slot arithmetic/bitwise (pop 4, push 2)
            0x61 | 0x63 | 0x65 | 0x67 | 0x69 | 0x6b | 0x6d | 0x6f | 0x71 | 0x73 | 0x7f | 0x81
            | 0x83 => {
                for _ in 0..4 {
                    if pop_slot(&mut sbits, &mut slen).is_none() {
                        return false;
                    }
                }
                if !push_slot(&mut sbits, &mut slen, false)
                    || !push_slot(&mut sbits, &mut slen, false)
                {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // Long shift ops (pop 1 int + 2 long = 3, push 2 long)
            0x79 | 0x7b | 0x7d => {
                for _ in 0..3 {
                    if pop_slot(&mut sbits, &mut slen).is_none() {
                        return false;
                    }
                }
                if !push_slot(&mut sbits, &mut slen, false)
                    || !push_slot(&mut sbits, &mut slen, false)
                {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // Unary negations & iinc & 1->1 conversions
            0x74..=0x77 | 0x84 | 0x86 | 0x8b | 0x91..=0x93 => {
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // 1->2 conversions: i2l, i2d, f2l, f2d
            0x85 | 0x87 | 0x8c | 0x8d => {
                if !push_slot(&mut sbits, &mut slen, false) {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // 2->1 conversions: l2i, l2f, d2i, d2f
            0x88 | 0x89 | 0x8e | 0x8f => {
                if pop_slot(&mut sbits, &mut slen).is_none() {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // 2->2 conversions: l2d, d2l
            0x8a | 0x90 => {
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // Comparisons: lcmp, dcmpl, dcmpg (pop 4, push 1)
            0x94 | 0x97 | 0x98 => {
                for _ in 0..4 {
                    if pop_slot(&mut sbits, &mut slen).is_none() {
                        return false;
                    }
                }
                if !push_slot(&mut sbits, &mut slen, false) {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // fcmpl, fcmpg (pop 2, push 1)
            0x95 | 0x96 => {
                if pop_slot(&mut sbits, &mut slen).is_none()
                    || pop_slot(&mut sbits, &mut slen).is_none()
                    || !push_slot(&mut sbits, &mut slen, false)
                {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // Unary int branches: ifeq..ifle (pop 1)
            0x99..=0x9e => {
                if pop_slot(&mut sbits, &mut slen).is_none() {
                    return false;
                }
                let target_pc = branch_target(insn.pc, insn.operand);
                let Some(t_idx) = find_pc(&insns, target_pc) else {
                    return false;
                };
                worklist.push((next_idx, taken, sbits, slen, locals));
                worklist.push((t_idx, taken, sbits, slen, locals));
            }
            // Binary int/ref branches: if_icmpeq..if_acmpne (pop 2)
            0x9f..=0xa6 => {
                if pop_slot(&mut sbits, &mut slen).is_none()
                    || pop_slot(&mut sbits, &mut slen).is_none()
                {
                    return false;
                }
                let target_pc = branch_target(insn.pc, insn.operand);
                let Some(t_idx) = find_pc(&insns, target_pc) else {
                    return false;
                };
                worklist.push((next_idx, taken, sbits, slen, locals));
                worklist.push((t_idx, taken, sbits, slen, locals));
            }
            // goto
            0xa7 => {
                let target_pc = branch_target(insn.pc, insn.operand);
                let Some(t_idx) = find_pc(&insns, target_pc) else {
                    return false;
                };
                worklist.push((t_idx, taken, sbits, slen, locals));
            }
            // ifnull (0xc6) / ifnonnull (0xc7)
            0xc6 | 0xc7 => {
                let Some(is_param) = pop_slot(&mut sbits, &mut slen) else {
                    return false;
                };
                let target_pc = branch_target(insn.pc, insn.operand);
                let Some(t_idx) = find_pc(&insns, target_pc) else {
                    return false;
                };
                if is_param {
                    // Param == null: `ifnull` always jumps; `ifnonnull` always falls through.
                    let only = if insn.op == 0xc6 { t_idx } else { next_idx };
                    worklist.push((only, true, sbits, slen, locals));
                } else {
                    worklist.push((next_idx, taken, sbits, slen, locals));
                    worklist.push((t_idx, taken, sbits, slen, locals));
                }
            }
            // Return instructions: null parameter reached a normal return -> NOT `@NotNull`.
            0xac..=0xb1 => return false,
            // getstatic
            0xb2 => {
                let Some((_, _, desc)) = details.field(insn.operand) else {
                    return false;
                };
                for _ in 0..field_slots(desc) {
                    if !push_slot(&mut sbits, &mut slen, false) {
                        return false;
                    }
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // putstatic
            0xb3 => {
                let Some((_, _, desc)) = details.field(insn.operand) else {
                    return false;
                };
                for _ in 0..field_slots(desc) {
                    if pop_slot(&mut sbits, &mut slen).is_none() {
                        return false;
                    }
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // getfield
            0xb4 => {
                let Some((_, _, desc)) = details.field(insn.operand) else {
                    return false;
                };
                let Some(obj_is_param) = pop_slot(&mut sbits, &mut slen) else {
                    return false;
                };
                if obj_is_param {
                    if !push_fail(insn.pc, locals) {
                        return false;
                    }
                } else {
                    for _ in 0..field_slots(desc) {
                        if !push_slot(&mut sbits, &mut slen, false) {
                            return false;
                        }
                    }
                    worklist.push((next_idx, taken, sbits, slen, locals));
                }
            }
            // putfield
            0xb5 => {
                let Some((_, _, desc)) = details.field(insn.operand) else {
                    return false;
                };
                for _ in 0..field_slots(desc) {
                    if pop_slot(&mut sbits, &mut slen).is_none() {
                        return false;
                    }
                }
                let Some(obj_is_param) = pop_slot(&mut sbits, &mut slen) else {
                    return false;
                };
                if obj_is_param {
                    if !push_fail(insn.pc, locals) {
                        return false;
                    }
                } else {
                    worklist.push((next_idx, taken, sbits, slen, locals));
                }
            }
            // invokevirtual (0xb6), invokespecial (0xb7), invokestatic (0xb8), invokeinterface (0xb9)
            0xb6..=0xb9 => {
                let Some((owner, name, desc)) = details.method(insn.operand) else {
                    return false;
                };
                let Some((arg_slots, ret_slots)) = method_slot_layout(desc) else {
                    return false;
                };
                let mut param_args = Vec::new();
                for (arg_i, &slots) in arg_slots.iter().enumerate().rev() {
                    if slots == 2 {
                        if pop_slot(&mut sbits, &mut slen).is_none()
                            || pop_slot(&mut sbits, &mut slen).is_none()
                        {
                            return false;
                        }
                    } else {
                        let Some(is_p) = pop_slot(&mut sbits, &mut slen) else {
                            return false;
                        };
                        if is_p {
                            param_args.push(arg_i);
                        }
                    }
                }
                let recv_is_param = if insn.op != 0xb8 {
                    let Some(r) = pop_slot(&mut sbits, &mut slen) else {
                        return false;
                    };
                    r
                } else {
                    false
                };
                let mut fails = recv_is_param;
                if !fails {
                    for &arg_i in &param_args {
                        if is_known_nonnull_callee(owner, name, arg_i)
                            || (insn.op != 0xb9
                                && resolve_callee(owner, name, desc, arg_i, depth + 1))
                        {
                            fails = true;
                            break;
                        }
                    }
                }
                if fails {
                    if !push_fail(insn.pc, locals) {
                        return false;
                    }
                } else {
                    for _ in 0..ret_slots {
                        if !push_slot(&mut sbits, &mut slen, false) {
                            return false;
                        }
                    }
                    worklist.push((next_idx, taken, sbits, slen, locals));
                }
            }
            // new (push 1 Other)
            0xbb => {
                if !push_slot(&mut sbits, &mut slen, false) {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // newarray / anewarray (pop count, push arrayref)
            0xbc | 0xbd => {
                if pop_slot(&mut sbits, &mut slen).is_none()
                    || !push_slot(&mut sbits, &mut slen, false)
                {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // arraylength
            0xbe => {
                let Some(arr_is_param) = pop_slot(&mut sbits, &mut slen) else {
                    return false;
                };
                if arr_is_param {
                    if !push_fail(insn.pc, locals) {
                        return false;
                    }
                } else {
                    if !push_slot(&mut sbits, &mut slen, false) {
                        return false;
                    }
                    worklist.push((next_idx, taken, sbits, slen, locals));
                }
            }
            // athrow
            0xbf => {
                let Some(ex_is_param) = pop_slot(&mut sbits, &mut slen) else {
                    return false;
                };
                if ex_is_param || taken {
                    if !push_fail(insn.pc, locals) {
                        return false;
                    }
                } else {
                    // Unconditional throw independent of param (e.g. unsupported op) is not
                    // null-specific, though if ALL paths fail we still don't return normally.
                    saw_fail = true;
                }
            }
            // checkcast: preserves `Param` identity (`(Foo) null` is still `null`).
            0xc0 => {
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // instanceof: pops ref, pushes int `Other` (note: `null instanceof X` is false).
            0xc1 => {
                if pop_slot(&mut sbits, &mut slen).is_none()
                    || !push_slot(&mut sbits, &mut slen, false)
                {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // monitorenter
            0xc2 => {
                let Some(obj_is_param) = pop_slot(&mut sbits, &mut slen) else {
                    return false;
                };
                if obj_is_param {
                    if !push_fail(insn.pc, locals) {
                        return false;
                    }
                } else {
                    worklist.push((next_idx, taken, sbits, slen, locals));
                }
            }
            // monitorexit
            0xc3 => {
                if pop_slot(&mut sbits, &mut slen).is_none() {
                    return false;
                }
                worklist.push((next_idx, taken, sbits, slen, locals));
            }
            // Any unsupported opcode (invokedynamic, switches, multianewarray, etc.): bail safely.
            _ => return false,
        }
        let _ = insn.next_pc;
    }

    saw_fail
}

fn is_known_nonnull_callee(owner: &str, name: &str, arg_idx: usize) -> bool {
    (owner == "java/util/Objects" && name == "requireNonNull" && arg_idx == 0)
        || (owner == "java/util/Arrays"
            && matches!(
                name,
                "copyOf" | "copyOfRange" | "fill" | "binarySearch" | "stream" | "spliterator"
            )
            && arg_idx == 0)
}

fn push_slot(sbits: &mut u64, slen: &mut u8, is_param: bool) -> bool {
    let idx = *slen as usize;
    if idx >= MAX_STACK {
        return false;
    }
    if is_param {
        *sbits |= 1u64 << idx;
    } else {
        *sbits &= !(1u64 << idx);
    }
    *slen += 1;
    true
}

fn pop_slot(sbits: &mut u64, slen: &mut u8) -> Option<bool> {
    if *slen == 0 {
        return None;
    }
    *slen -= 1;
    let idx = *slen as usize;
    let bit = (*sbits & (1u64 << idx)) != 0;
    *sbits &= !(1u64 << idx);
    Some(bit)
}

fn peek_slot(sbits: u64, slen: u8) -> Option<bool> {
    if slen == 0 {
        return None;
    }
    Some((sbits & (1u64 << (slen - 1))) != 0)
}

fn branch_target(pc: u16, operand: u16) -> u16 {
    let rel = operand as i16 as i32;
    (pc as i32 + rel).clamp(0, u16::MAX as i32) as u16
}

fn find_pc(insns: &[Insn], pc: u16) -> Option<usize> {
    insns.binary_search_by_key(&pc, |i| i.pc).ok()
}

fn decode_insns(code: &[u8]) -> Vec<Insn> {
    let raw: Vec<(u16, u8, u16)> = Instructions::new(code).raw().collect();
    let mut out = Vec::with_capacity(raw.len());
    for i in 0..raw.len() {
        let (pc, op, operand) = raw[i];
        let next_pc = raw
            .get(i + 1)
            .map_or(code.len().min(u16::MAX as usize) as u16, |&(p, _, _)| p);
        out.push(Insn {
            pc,
            op,
            operand,
            next_pc,
        });
    }
    out
}

fn decode_handlers(handlers: &[u8], details: &Details<'_>) -> Vec<(u16, u16, u16)> {
    let mut out = Vec::new();
    for entry in handlers.as_chunks::<8>().0 {
        let start = u16::from_be_bytes([entry[0], entry[1]]);
        let end = u16::from_be_bytes([entry[2], entry[3]]);
        let handler = u16::from_be_bytes([entry[4], entry[5]]);
        let catch_type = u16::from_be_bytes([entry[6], entry[7]]);
        let catches_npe = catch_type == 0
            || details.class(catch_type).is_none_or(|cls| {
                matches!(
                    cls,
                    "java/lang/Throwable"
                        | "java/lang/Exception"
                        | "java/lang/RuntimeException"
                        | "java/lang/NullPointerException"
                )
            });
        if catches_npe {
            out.push((start, end, handler));
        }
    }
    out
}

fn field_slots(desc: &str) -> usize {
    match desc.as_bytes().first() {
        Some(b'J' | b'D') => 2,
        _ => 1,
    }
}

fn param_local_slot(is_static: bool, desc: &str, target_idx: usize) -> Option<(usize, bool)> {
    let mut s = desc.strip_prefix('(')?;
    let mut slot = usize::from(!is_static);
    let mut idx = 0usize;
    while !s.starts_with(')') {
        let (is_ref, width, rest) = take_desc_type(s)?;
        if idx == target_idx {
            return Some((slot, is_ref));
        }
        slot += width;
        idx += 1;
        s = rest;
    }
    None
}

fn method_slot_layout(desc: &str) -> Option<(Vec<usize>, usize)> {
    let mut s = desc.strip_prefix('(')?;
    let mut args = Vec::new();
    while !s.starts_with(')') {
        let (_, width, rest) = take_desc_type(s)?;
        args.push(width);
        s = rest;
    }
    let ret = s.strip_prefix(')')?;
    let ret_slots = match ret.as_bytes().first()? {
        b'V' => 0,
        b'J' | b'D' => 2,
        _ => 1,
    };
    Some((args, ret_slots))
}

fn take_desc_type(s: &str) -> Option<(bool, usize, &str)> {
    let b = *s.as_bytes().first()?;
    match b {
        b'J' | b'D' => Some((false, 2, &s[1..])),
        b'B' | b'C' | b'F' | b'I' | b'S' | b'Z' => Some((false, 1, &s[1..])),
        b'L' => {
            let end = s.find(';')?;
            Some((true, 1, &s[end + 1..]))
        }
        b'[' => {
            let mut rest = s;
            while let Some(r) = rest.strip_prefix('[') {
                rest = r;
            }
            let (_, _, after) = take_desc_type(rest)?;
            Some((true, 1, after))
        }
        _ => None,
    }
}
