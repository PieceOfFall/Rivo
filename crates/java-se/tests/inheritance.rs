//! Compile-time reference conversions must not depend on the runtime JDK.
use rivo_java_se::reference_assignable as accepts;

#[test]
fn public_supertype_paths_and_negative_evidence_are_derived_per_release() {
    for v in 8..=25 {
        for (from, to, expected) in [
            ("java.lang.Integer", "java.lang.Number", true),
            ("java.lang.Integer", "java.io.Serializable", true),
            ("java.lang.Integer", "java.lang.Comparable", true),
            ("java.lang.Number", "java.lang.Comparable", false),
            ("java.lang.String", "java.lang.Number", false),
            ("java.lang.String", "java.lang.CharSequence", true),
            ("java.lang.StringBuilder", "java.lang.Comparable", v >= 11),
            ("java.util.LinkedHashMap", "java.util.Map", true),
            ("java.util.ArrayList", "java.util.List", true),
            ("java.util.List", "java.lang.Iterable", true),
            ("java.io.ByteArrayOutputStream", "java.io.Closeable", true),
            ("java.nio.file.Path", "java.lang.Comparable", true),
        ] {
            assert_eq!(
                accepts(from, to, Some(v)),
                Some(expected),
                "{v} {from} -> {to}"
            );
        }
    }
    assert_eq!(
        accepts("java.lang.StringBuilder", "java.lang.Comparable", None),
        None
    );
    assert_eq!(
        accepts("java.util.ArrayList", "java.util.Collection", None),
        Some(true)
    );
    assert_eq!(
        accepts("java.util.List", "java.util.SequencedCollection", Some(8)),
        None
    );
    assert_eq!(
        accepts("java.util.List", "java.util.SequencedCollection", Some(21)),
        Some(true)
    );
    assert_eq!(
        accepts("example.Unknown", "java.lang.Number", Some(8)),
        None
    );
    assert_eq!(
        accepts("java.lang.String", "java.lang.CharSequence", Some(7)),
        None
    );
}
