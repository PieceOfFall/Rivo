/// Number of source arguments in a JVM method descriptor. Longs and doubles
/// occupy two local slots but each contributes one argument, as do arrays.
pub fn arity(descriptor: &str) -> Option<usize> {
    let mut input = parameters(descriptor)?;
    let mut n = 0;
    while !input.is_empty() {
        take_type(&mut input)?;
        n += 1;
    }
    Some(n)
}

pub fn parameters(descriptor: &str) -> Option<&str> {
    Some(descriptor.strip_prefix('(')?.split_once(')')?.0)
}
pub fn take_type<'a>(input: &mut &'a str) -> Option<&'a str> {
    let original = *input;
    let ty = original.trim_start_matches('[');
    *input = match ty.as_bytes().first()? {
        b'L' => ty.split_once(';')?.1,
        b'B' | b'C' | b'D' | b'F' | b'I' | b'J' | b'S' | b'Z' => &ty[1..],
        _ => return None,
    };
    Some(&original[..original.len() - input.len()])
}

/// Decode one erased JVM type, including arrays, into Java source notation.
pub fn decode(raw: &str) -> Option<String> {
    let base = raw.trim_start_matches('[');
    let dims = raw.len() - base.len();
    if dims > 255 || base.len() > 4096 {
        return None;
    }
    let name = match base {
        "V" => "void",
        "B" => "byte",
        "C" => "char",
        "S" => "short",
        "I" => "int",
        "J" => "long",
        "F" => "float",
        "D" => "double",
        "Z" => "boolean",
        other => other.strip_prefix('L')?.strip_suffix(';')?,
    };
    Some(name.replace(['/', '$'], ".") + &"[]".repeat(dims))
}

/// An erased Java primitive value type (void is not a value).
pub fn primitive(name: &str) -> Option<&'static str> {
    Some(match name {
        "boolean" => "Z",
        "byte" => "B",
        "short" => "S",
        "char" => "C",
        "int" => "I",
        "long" => "J",
        "float" => "F",
        "double" => "D",
        _ => return None,
    })
}

/// Strict widening among primitive descriptors, without boxing (JLS 5.1.2).
pub fn widens(from: &str, to: &str) -> bool {
    let wider = match from {
        "B" => "SIJFD",
        "S" | "C" => "IJFD",
        "I" => "JFD",
        "J" => "FD",
        "F" => "D",
        _ => return false,
    };
    to.len() == 1 && wider.contains(to)
}

/// Compact set of supported argument counts. Calls of 63 or more arguments
/// share a slot, so the prefilter can only retain extra candidates. The
/// overload resolver still decides applicability, conversions and visibility.
#[derive(Default, Copy, Clone, Debug, Eq, PartialEq)]
pub struct ArgumentCounts(pub u64);

impl ArgumentCounts {
    pub fn insert(&mut self, parameters: usize, varargs: bool) {
        if varargs {
            let fixed = parameters.saturating_sub(1);
            self.0 |= u64::MAX << fixed.min(63);
        } else {
            self.0 |= 1 << parameters.min(63);
        }
    }

    pub fn contains(self, arguments: usize) -> bool {
        self.0 & (1 << arguments.min(63)) != 0
    }
}
