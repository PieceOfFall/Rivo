//! Keep parser tests independent of a particular javac instruction layout.
use super::{Details, Literals, Target, is_lookup};

fn pool() -> Details<'static> {
    let mut pool = Details::default();
    pool.reserve(15);
    pool.names = vec![None; 15];
    for (index, tag, text) in [
        (1, 7, "example/Store"),
        (3, 8, "read"),
        (5, 7, "java/lang/Class"),
        (7, 7, "[Ljava/lang/String;"),
        (9, 7, "java/lang/Integer"),
    ] {
        pool.names[index + 1] = Some(text);
        pool.record(index, tag, &[0, (index + 1) as u8]);
    }
    pool.names[11] = Some("TYPE");
    pool.names[12] = Some("Ljava/lang/Class;");
    pool.record(13, 12, &[0, 11, 0, 12]);
    pool.record(14, 9, &[0, 9, 0, 13]);
    pool
}

fn lookup(code: &[u8]) -> Option<Target<'static>> {
    let pc = u16::try_from(code.len().checked_sub(3)?).ok()?;
    Literals::read(code)?.target(pc, "example/Caller", &pool())
}

const CALL: &[u8] = &[
    0x12, 1, 0x13, 0, 3, // Store.class, ldc_w "read"
    0x05, 0xbd, 0, 5, // new Class[2]
    0x59, 0x03, 0x12, 7, 0x53, // [0] = String[].class
    0x59, 0x04, 0xb2, 0, 14, 0x53, // [1] = Integer.TYPE
    0xb6, 0, 21, // invokevirtual
];

#[test]
fn literal_arrays_are_typed_and_ordered() {
    let item = lookup(CALL).unwrap();
    assert_eq!(item.owner, "example/Store");
    assert_eq!(item.name, "read");
    assert_eq!(item.parameters, "[Ljava/lang/String;I");
    let sig = "(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;";
    assert!(is_lookup("java/lang/Class", "getDeclaredMethod", sig));
    assert!(is_lookup("java/lang/Class", "getMethod", sig));
    assert!(!is_lookup("client/Class", "getMethod", sig));
    assert!(!is_lookup("java/lang/Class", "getMethod", "(I)V"));
}

#[test]
fn incomplete_or_computed_lookups_never_bind() {
    for end in 0..CALL.len() {
        assert!(lookup(&CALL[..end]).is_none(), "truncated at {end}");
    }
    // A jump from another receiver to the method name joins two values.
    let joined = [&[0xa7, 0, 5][..], CALL].concat();
    assert!(lookup(&joined).is_none());
    for (pos, value) in [
        (1, 255),
        (4, 7),
        (5, 6),
        (8, 9),
        (10, 4),
        (12, 3),
        (15, 3),
        (18, 13),
    ] {
        let mut changed = CALL.to_vec();
        changed[pos] = value;
        assert!(lookup(&changed).is_none(), "operand {pos}");
    }
    for op in [0x2a, 0x01, 0xaa, 0xb8, 0xfe] {
        let mut dynamic = CALL.to_vec();
        dynamic[0] = op;
        assert!(lookup(&dynamic).is_none(), "opcode {op}");
    }
}
