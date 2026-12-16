//! Read constant-pool operands at instruction boundaries (JVMS §6).
//! Code is never loaded or executed. Truncation ends the scan.
use super::view::Details;

pub(crate) struct Instructions<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Instructions<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn word(&self, i: usize) -> Option<i32> {
        Some(i32::from_be_bytes(
            self.bytes.get(i..i + 4)?.try_into().ok()?,
        ))
    }

    fn next_offset(&self, op: u8) -> Option<usize> {
        let pos = self.offset;
        let size = match op {
            0x10 | 0x12 | 0x15..=0x19 | 0x36..=0x3a | 0xa9 | 0xbc => 2,
            0x11
            | 0x13
            | 0x14
            | 0x84
            | 0x99..=0xa8
            | 0xb2..=0xb8
            | 0xbb
            | 0xbd
            | 0xc0
            | 0xc1
            | 0xc6
            | 0xc7 => 3,
            0xc5 => 4,
            0xb9 | 0xba | 0xc8 | 0xc9 => 5,
            0xc4 => match self.bytes.get(pos + 1)? {
                0x84 => 6,
                0x15..=0x19 | 0x36..=0x3a | 0xa9 => 4,
                _ => return None,
            },
            0xaa | 0xab => {
                // Padding is relative to the start of Code.code, followed by
                // the default jump and signed bounds or the number of pairs.
                let table = (pos + 1).next_multiple_of(4) + 4;
                let count = self.word(table)?;
                if op == 0xab {
                    return (table + 4).checked_add(usize::try_from(count).ok()?.checked_mul(8)?);
                }
                let high = self.word(table + 4)?;
                let slots = usize::try_from(high.checked_sub(count)?)
                    .ok()?
                    .checked_add(1)?;
                return (table + 8).checked_add(slots.checked_mul(4)?);
            }
            0xca.. => return None,
            _ => 1,
        };
        Some(pos + size)
    }

    /// Iterate all instructions for literal evaluation. Only the first
    /// operand is needed, as an unsigned byte or big-endian short.
    pub(super) fn raw(mut self) -> impl Iterator<Item = (u16, u8, u16)> + 'a {
        std::iter::from_fn(move || {
            let (start, op) = self.step()?;
            let operand = match self.bytes.get(start + 1..self.offset)? {
                [] => 0,
                [n] => u16::from(*n),
                [a, b, ..] => u16::from_be_bytes([*a, *b]),
            };
            Some((u16::try_from(start).ok()?, op, operand))
        })
    }

    #[inline]
    fn step(&mut self) -> Option<(usize, u8)> {
        let start = self.offset;
        let op = *self.bytes.get(start)?;
        self.offset = self.next_offset(op)?;
        (self.offset <= self.bytes.len()).then_some((start, op))
    }
}

impl Iterator for Instructions<'_> {
    type Item = (u16, u8, u16);
    fn next(&mut self) -> Option<Self::Item> {
        while let Some((start, op)) = self.step() {
            if matches!(op, 0xb6..=0xbb) {
                let index = u16::from_be_bytes([self.bytes[start + 1], self.bytes[start + 2]]);
                return Some((start as u16, op, index));
            }
        }
        None
    }
}

impl<'a> Details<'a> {
    /// Identify the constructor invoked on the current instance. Constructors
    /// used to evaluate arguments initialize different, newly created objects.
    pub fn delegate(
        &self,
        code: &[u8],
        owner: &str,
        parent: Option<&str>,
    ) -> Option<(bool, &'a str)> {
        let mut allocations = Vec::new();
        for (_, op, index) in Instructions::new(code) {
            if op == 0xbb {
                if allocations.len() >= 64 {
                    return None;
                }
                allocations.push(self.class(index)?);
            } else if op == 0xb7 {
                let (target, name, signature) = self.method(index)?;
                if name != "<init>" {
                    continue;
                }
                if let Some(allocated) = allocations.pop() {
                    if allocated != target {
                        return None;
                    }
                    continue;
                }
                return (target == owner || Some(target) == parent)
                    .then_some((target == owner, signature));
            }
        }
        None
    }
}
