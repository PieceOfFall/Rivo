//! A one-way filter for source archives. Ordinary explicit constructor
//! calls already have the correct binary identity. Only the Java resolver
//! may add or change a row. Uncertain input always goes to that resolver.
use memchr::{memchr2, memmem};

#[derive(Clone, Copy, PartialEq)]
enum Scope {
    Members,
    Initializer,
    Covered,
}

/// Decide whether a name may occur outside a known method body. A static
/// block alone already maps to the class, unless we must combine its uses
/// with those of an instance initializer in the same file.
pub(in super::super) fn candidate(text: &str, name: &str, instance: bool) -> bool {
    let mut input = text.as_bytes();
    let target = name.as_bytes();
    if memmem::find(input, br"\u").is_some() {
        return true;
    }
    let mut stack = Vec::new();
    let mut scope = Scope::Members;
    let mut previous: &[u8] = b"";
    let mut declaration = false;
    let word = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'$' | b'_') || !c.is_ascii();
    while let Some((&first, rest)) = input.split_first() {
        let original = input;
        input = rest;
        match first {
            b if b.is_ascii_whitespace() => continue,
            b'/' if rest.starts_with(b"/") => {
                input = &rest[memchr2(b'\r', b'\n', rest).unwrap_or(rest.len())..];
                continue;
            }
            b'/' if rest.starts_with(b"*") => {
                let Some(end) = memmem::find(&rest[1..], b"*/") else {
                    return true;
                };
                input = &rest[end + 3..];
                continue;
            }
            b'"' | b'\'' => {
                if original.starts_with(b"\"\"\"") {
                    return true;
                }
                loop {
                    let Some(end) = memchr2(first, b'\\', input) else {
                        return true;
                    };
                    if input[end] == first {
                        input = &input[end + 1..];
                        break;
                    }
                    let Some(tail) = input.get(end + 2..) else {
                        return true;
                    };
                    input = tail;
                }
            }
            b'{' => {
                if stack.len() >= 256 {
                    return true;
                }
                stack.push(scope);
                scope = if declaration {
                    Scope::Members
                } else if scope == Scope::Covered
                    || (scope == Scope::Members
                        && (previous == b")" || (!instance && previous == b"static")))
                {
                    Scope::Covered
                } else {
                    Scope::Initializer
                };
                declaration = false;
            }
            b'}' => {
                let Some(outer) = stack.pop() else {
                    return true;
                };
                scope = outer;
                declaration = false;
            }
            b';' => declaration = false,
            b if word(b) => {
                let len = rest.iter().take_while(|&&c| word(c)).count();
                input = &rest[len..];
                let token = &original[..1 + len];
                if scope != Scope::Covered && token == target {
                    return true;
                }
                if previous != b"."
                    && matches!(token, b"class" | b"interface" | b"enum" | b"record")
                {
                    declaration = true;
                }
            }
            _ => {}
        }
        previous = &original[..original.len() - input.len()];
    }
    !stack.is_empty()
}

#[cfg(test)]
mod tests {
    use super::candidate;

    #[test]
    fn constructor_only_calls_keep_their_existing_binary_path() {
        for body in [
            r#"class A { A() { api.take(); } }"#,
            r#"class A { A(int n) /* } */ { if (n == 1) { api.take (); } } }"#,
            r#"class A { void f(){ String s = "}"; api.take(); } }"#,
            r#"class A { static { api.take(); } }"#,
            r#"class A { int n = api.takeMore(); /* api.take() */ }"#,
        ] {
            assert!(!candidate(body, "take", false), "{body}");
        }
    }

    #[test]
    fn keep_possible_field_and_block_calls_for_the_java_resolver() {
        for body in [
            "class A { int a = api.take(); }",
            "class A { int[] a = {api.take()}; }",
            "class A { int a = 0, b = take /*x*/ (1); }",
            "class A { int a = ((IntSupplier)api::take).getAsInt(); }",
            "interface A { int VALUE = api.take(); }",
            "enum A { VALUE(api.take()) }",
            "class A { { if (ok) {api.take();} } }",
            "class A { public void f() {class L { int x = api.take(); }} }",
            "class A { static { api.take(); } int count = api.take(); }",
            "class A { int y = '\\''; // }\n static int x = api.take(); }",
            r#"class A { Supplier<Integer> x = () -> {return api.take();}; }"#,
            r#"class A { static int z = api.t\u0061ke(); }"#,
        ] {
            assert!(candidate(body, "take", true), "{body}");
        }
        assert!(candidate(
            "class A { static int x = api.take(); }",
            "take",
            false
        ));
    }
}
