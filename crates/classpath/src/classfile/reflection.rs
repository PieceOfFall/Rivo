//! Recognize javac's literal Class.get[Declared]Method call sites without
//! evaluating user code, dynamic constants or computed strings.
#[cfg(test)]
mod tests;
use super::{code::Instructions, view::Details};
use rivo_java_se::descriptor;

const CLASS: &str = "Ljava/lang/Class;";
const MAX_PARAMS: usize = 32;
type Op = (u16, u8, u16);

pub(crate) fn is_lookup(owner: &str, name: &str, descriptor: &str) -> bool {
    owner == "java/lang/Class"
        && matches!(name, "getMethod" | "getDeclaredMethod")
        && descriptor == "(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;"
}

pub(crate) struct Target<'a> {
    pub owner: String,
    pub name: &'a str,
    pub parameters: String,
}

/// Created only for methods containing a lookup. Validate instruction
/// boundaries once, even for generated stubs with many adjacent lookups.
pub(crate) struct Literals {
    ops: Vec<Op>,
    jumps: Vec<u16>,
}

impl Literals {
    pub fn read(code: &[u8]) -> Option<Self> {
        if code.len() > u16::MAX as usize {
            return None;
        }
        let mut ops = Vec::new();
        let mut jumps = Vec::new();
        for op @ (pc, opcode, operand) in Instructions::new(code).raw() {
            match opcode {
                0x99..=0xa7 | 0xc6 | 0xc7 => jumps.push(pc.checked_add_signed(operand as i16)?),
                // Do not infer through subroutines, switches or wide jumps.
                0xa8..=0xab | 0xc8..=0xc9 => return None,
                _ => {}
            }
            ops.push(op);
        }
        jumps.sort_unstable();
        Some(Self { ops, jumps })
    }

    pub fn target<'a>(&self, pc: u16, owner: &str, pool: &Details<'a>) -> Option<Target<'a>> {
        let end = self.ops.binary_search_by_key(&pc, |op| op.0).ok()?;
        let mut input = Input {
            pool,
            owner,
            ops: &self.ops[..end],
            legacy: 0,
        };
        let mut args = Vec::new();
        // Walk backwards through dup, index, class literal, aastore.
        while input.ops.last()?.1 == 0x53 {
            if args.len() >= MAX_PARAMS {
                return None;
            }
            input.take()?;
            let ty = input.class()?;
            let index = integer(input.take()?)?;
            if input.take()?.1 != 0x59 {
                return None;
            }
            args.push((index, ty));
        }
        let (_, 0xbd, array) = input.take()? else {
            return None;
        };
        if pool.class(array)? != "java/lang/Class" || integer(input.take()?)? != args.len() {
            return None;
        }
        let (_, 0x12 | 0x13, literal) = input.take()? else {
            return None;
        };
        let name = pool.string(literal)?;
        let receiver = input.receiver()?;
        let start = self.ops[input.ops.len()].0;
        let incoming = self.jumps.partition_point(|&dest| dest <= pc)
            - self.jumps.partition_point(|&dest| dest <= start);
        // A conditional value on the operand stack (e.g. one of two
        // possible receivers) must not be mistaken for the last literal.
        if incoming != input.legacy * 2 {
            return None;
        }
        let mut parameters = String::new();
        for (expected, (slot, ty)) in args.into_iter().rev().enumerate() {
            if expected != slot || parameters.len() + ty.len() > u16::MAX as usize {
                return None;
            }
            parameters.push_str(&ty);
        }
        Some(Target {
            owner: receiver.strip_prefix('L')?.strip_suffix(';')?.to_owned(),
            name,
            parameters,
        })
    }
}

fn integer((_, op, n): Op) -> Option<usize> {
    match op {
        0x03..=0x08 => Some((op - 3) as usize),
        0x10 | 0x11 if n as usize <= MAX_PARAMS => Some(n as usize),
        _ => None,
    }
}

struct Input<'a, 'b> {
    pool: &'b Details<'a>,
    owner: &'b str,
    ops: &'b [Op],
    legacy: usize,
}

impl Input<'_, '_> {
    fn take(&mut self) -> Option<Op> {
        let (&op, rest) = self.ops.split_last()?;
        self.ops = rest;
        Some(op)
    }

    /// Trace a Class-valued receiver only within the same straight-line
    /// block. The caller also checks that no jump enters this span.
    fn receiver(&mut self) -> Option<String> {
        let &(_, op, index) = self.ops.last()?;
        let slot = match op {
            0x19 => Some(index),
            0x2a..=0x2d => Some((op - 0x2a) as u16),
            _ => None,
        };
        if let Some(slot) = slot {
            self.take()?;
            self.local(slot)?;
        }
        if self.ops.last()?.1 != 0xb8 {
            return self.class();
        }
        let (_, _, method) = self.take()?;
        if self.pool.method(method)?
            != (
                "java/lang/Class",
                "forName",
                "(Ljava/lang/String;)Ljava/lang/Class;",
            )
        {
            return None;
        }
        let (_, 0x12 | 0x13, key) = self.take()? else {
            return None;
        };
        let name = self.pool.string(key)?;
        if name.len() > 4096 || name.contains(['/', '[', ';']) || name.split('.').any(str::is_empty)
        {
            return None;
        }
        Some(format!("L{};", name.replace('.', "/")))
    }

    fn local(&mut self, slot: u16) -> Option<()> {
        for _ in 0..64 {
            let (_, op, n) = self.take()?;
            match op {
                0x3a if n == slot => return Some(()),
                0x4b..=0x4e if (op - 0x4b) as u16 == slot => return Some(()),
                // Branches, returns, exception transfers, and wide local
                // operations prevent proving the value at the use site.
                0x99..=0xb1 | 0xbf | 0xc4 | 0xc6..=0xc9 => return None,
                _ => {}
            }
        }
        None
    }

    fn class(&mut self) -> Option<String> {
        let (pc, code, index) = self.take()?;
        let name = match code {
            0x12 | 0x13 => self.pool.class(index)?.to_owned(),
            0xb2 => {
                let (wrapper, "TYPE", CLASS) = self.pool.field(index)? else {
                    return None;
                };
                return Some(
                    match wrapper {
                        "java/lang/Boolean" => "Z",
                        "java/lang/Byte" => "B",
                        "java/lang/Character" => "C",
                        "java/lang/Short" => "S",
                        "java/lang/Integer" => "I",
                        "java/lang/Long" => "J",
                        "java/lang/Float" => "F",
                        "java/lang/Double" => "D",
                        _ => return None,
                    }
                    .to_owned(),
                );
            }
            0xb3 => self.cached_class(index, pc.checked_add(3)?)?,
            _ => return None,
        };
        if name.len() > 4096 || name.is_empty() || name.contains('.') {
            return None;
        }
        if name.starts_with('[') {
            let mut rest = name.as_str();
            descriptor::take_type(&mut rest)?;
            return rest.is_empty().then_some(name);
        }
        (!name.contains(['[', ';'])).then(|| format!("L{name};"))
    }

    /// Pre-Java-5 class literals still occur in JDK 8 generated stubs.
    /// Verify both arms, both branch destinations and the cache field.
    fn cached_class(&mut self, field: u16, end: u16) -> Option<String> {
        let (class, cache, CLASS) = self.pool.field(field)? else {
            return None;
        };
        if self.owner != class || self.take()?.1 != 0x59 {
            return None;
        }
        let (_, 0xb8, helper) = self.take()? else {
            return None;
        };
        if self.pool.method(helper)? != (class, "class$", "(Ljava/lang/String;)Ljava/lang/Class;") {
            return None;
        }
        let (load, 0x12 | 0x13, literal) = self.take()? else {
            return None;
        };
        let raw = self.pool.string(literal)?;
        let (jump, 0xa7, a) = self.take()? else {
            return None;
        };
        let (_, 0xb2, x) = self.take()? else {
            return None;
        };
        let (test, 0xc6, b) = self.take()? else {
            return None;
        };
        let (_, 0xb2, y) = self.take()? else {
            return None;
        };
        if x != field
            || y != field
            || jump.checked_add(a)? != end
            || test.checked_add(b)? != load
            || raw.len() > 4096
        {
            return None;
        }
        let generated = if let Some(array) = raw.strip_prefix('[') {
            "array$".to_owned() + &array.trim_end_matches(';').replace(['.', '['], "$")
        } else {
            "class$".to_owned() + &raw.replace('.', "$")
        };
        if generated != cache {
            return None;
        }
        self.legacy += 1;
        Some(raw.replace('.', "/"))
    }
}
