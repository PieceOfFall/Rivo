use rivo_java_se::generics::{self, Variance, parse_class, parse_method};

#[test]
fn java8_collections_retain_type_arguments_and_later_methods_keep_release_boundaries() {
    let stream = generics::class("java.util.stream.Stream", Some(8)).unwrap();
    assert!(stream.interface);
    assert_eq!(stream.parameters[0].name, "T");
    let map = stream.methods("map").next().unwrap().signature().unwrap();
    assert_eq!(map.parameters[0].name, "R");
    let f = &map.inputs[0];
    assert_eq!(f.name, "java.util.function.Function");
    assert_eq!(f.arguments[0].variance, Variance::Super);
    assert_eq!(f.arguments[1].variance, Variance::Extends);
    assert_eq!(f.arguments[0].name, "T");
    assert!(f.arguments[0].variable);
    assert_eq!(map.output.arguments[0].name, "R");
    assert_eq!(stream.methods("toList").count(), 0);
    let modern = generics::class("java.util.stream.Stream", Some(16)).unwrap();
    let list = modern
        .methods("toList")
        .next()
        .unwrap()
        .signature()
        .unwrap();
    assert_eq!(list.output.name, "java.util.List");
    assert_eq!(list.output.arguments[0].name, "T");
    assert!(generics::class("java.lang.Record", Some(8)).is_none());
    assert!(generics::class("java.lang.Record", Some(17)).is_some());
    let function = generics::class("java.util.function.Function", Some(8)).unwrap();
    let method = function.methods("apply").next().unwrap();
    assert!(method.is_abstract && !method.is_static);
    assert_eq!(method.signature().unwrap().inputs[0].name, "T");
}

#[test]
fn jvms_generic_methods_classes_and_malformed_input() {
    let c = parse_class(
        "<T:Ljava/lang/Object;S::Ljava/io/Serializable;>Ljava/lang/Object;Ldemo/Pair<TT;TS;>;",
    )
    .unwrap();
    assert_eq!(c.parameters[1].bounds[0].name, "java.io.Serializable");
    assert_eq!(c.parents[1].name, "demo.Pair");
    let method=parse_method("<V:TT;:Ljava/lang/Comparable<TV;>;>([[TV;JLjava/util/List<*>;)Ldemo/Outer<TT;>.Inner<TV;>;^Ljava/io/IOException;").unwrap();
    assert_eq!(method.inputs[0].dimensions, 2);
    assert_eq!(method.inputs[1].name, "long");
    assert_eq!(method.inputs[2].arguments[0].variance, Variance::Any);
    assert_eq!(method.parameters[0].bounds.len(), 2);
    assert_eq!(method.throws[0].name, "java.io.IOException");
    assert_eq!(method.output.name, "demo.Outer.Inner");
    assert_eq!(method.output.arguments[0].name, "V");
    for invalid in [
        "",
        "([V)V",
        "(V)V",
        "()TT",
        "()Ljava/util/List<>;",
        "(I)VI",
        "()I^I",
        "()T;",
        "()Ljava/lang/Object;^",
        "<T:>(I)T;",
        "(Lno;)L/;",
    ] {
        assert!(parse_method(invalid).is_none(), "{invalid}");
    }
    assert!(parse_method(&format!("(){}I", "[".repeat(256))).is_none());
    assert!(
        parse_method(&format!(
            "(){}I{}",
            "Ljava/util/List<".repeat(128),
            ">;".repeat(128)
        ))
        .is_none()
    );
}

#[test]
fn declared_exceptions_are_per_overload_and_release() {
    for version in 8..=25 {
        let class = generics::class("java.lang.String", Some(version)).unwrap();
        let mut overloads = 0;
        for m in class.methods("getBytes") {
            let signature = m.signature().unwrap();
            if let [t] = signature.inputs.as_slice() {
                let declared = m.exceptions().collect::<Vec<_>>();
                if t.name == "java.lang.String" {
                    assert_eq!(declared, ["java.io.UnsupportedEncodingException"]);
                } else {
                    assert!(declared.is_empty());
                }
                overloads += 1;
            }
        }
        assert_eq!(overloads, 2);
        let optional = generics::class("java.util.Optional", Some(version)).unwrap();
        let supplier = optional
            .methods("orElseThrow")
            .find(|m| !m.signature().unwrap().inputs.is_empty())
            .unwrap();
        assert_eq!(
            supplier.exceptions().collect::<Vec<_>>(),
            ["java.lang.Throwable"]
        );
        let throws = &supplier.signature().unwrap().throws;
        assert_eq!(throws.len(), 1);
        assert!(throws[0].variable && throws[0].name == "X");
        let file = generics::class("java.io.FileInputStream", Some(version)).unwrap();
        assert!(
            file.methods("<init>")
                .any(|m| m.exceptions().eq(["java.io.FileNotFoundException"]))
        );
        let thread = generics::class("java.lang.Thread", Some(version)).unwrap();
        assert!(
            thread
                .methods("sleep")
                .all(|m| m.exceptions().eq(["java.lang.InterruptedException"]))
        );
        assert_eq!(
            thread
                .methods("sleep")
                .any(|m| m.signature().unwrap().inputs[0].name == "java.time.Duration"),
            version >= 19
        );
    }
    assert!(generics::may_throw("sleep"));
    assert!(generics::may_throw("FileInputStream"));
    assert!(!generics::may_throw("noSuchPlatformMethod"));
}

#[test]
fn exception_candidate_counts_use_java_arity_including_varargs_and_constructor_calls() {
    for (name, accepted, rejected) in [
        ("sleep", &[1, 2][..], &[0, 3, 64][..]),
        ("FileInputStream", &[1][..], &[0, 2, 3][..]),
        ("getDeclaredMethod", &[1, 2, 3, 64, 200][..], &[0][..]),
        ("getConstructor", &[0, 1, 2, 63, 64, 300][..], &[][..]),
        ("orElseThrow", &[1][..], &[4, 5][..]),
        ("noSuchPlatformMethod", &[][..], &[0, 1, 64][..]),
    ] {
        for &n in accepted {
            assert!(generics::may_throw_with_arity(name, n), "{name}/{n}");
        }
        for &n in rejected {
            assert!(!generics::may_throw_with_arity(name, n), "{name}/{n}");
        }
    }
}

#[test]
fn fields_expose_storage_class_and_follow_the_projects_release() {
    for release in [8, 11, 17, 21, 25] {
        let number = generics::class("java.lang.Integer", Some(release)).unwrap();
        assert_eq!(number.field_is_static("MAX_VALUE"), Some(true));
        assert_eq!(number.field_type("MAX_VALUE").unwrap().name, "int");
        assert_eq!(
            number.field_type("TYPE").unwrap().to_string(),
            "java.lang.Class<java.lang.Integer>"
        );
        let spi = generics::class("javax.imageio.spi.ImageReaderSpi", Some(release)).unwrap();
        assert_eq!(
            spi.field_type("STANDARD_INPUT_TYPE").unwrap().to_string(),
            if release == 8 {
                "java.lang.Class[]"
            } else {
                "java.lang.Class<?>[]"
            }
        );
        let point = generics::class("java.awt.Point", Some(release)).unwrap();
        assert_eq!(point.field_is_static("x"), Some(false));
        assert_eq!(point.field_is_static("missing"), None);
        assert_eq!(point.field_type("missing"), None);
        let text =
            generics::class("javax.accessibility.AccessibleExtendedText", Some(release)).unwrap();
        assert!(text.interface);
        assert_eq!(text.field_is_static("ATTRIBUTE_RUN"), Some(true));
        let date = generics::class("java.time.LocalDate", Some(release)).unwrap();
        assert_eq!(
            date.field_is_static("EPOCH"),
            (release >= 9).then_some(true)
        );
    }
}

#[test]
fn hidden_superclasses_contribute_public_methods_only_on_inheritance_edges() {
    use rivo_java_se::generics::{class, class_for_inheritance};
    for version in 8..=25 {
        let release = Some(version);
        let name = "java.lang.AbstractStringBuilder";
        assert!(class(name, release).is_none());
        assert!(!rivo_java_se::is_platform_type(name));
        let base = class_for_inheritance(name, release).expect("StringBuilder's non-public parent");
        assert!(base.methods("length").next().is_some());
        assert!(
            base.methods("substring")
                .any(|m| m.signature().unwrap().inputs.len() == 1)
        );
        assert!(base.methods("<init>").next().is_none());
    }
}

#[test]
fn declaration_name_filter_covers_every_target_release_and_does_not_expand_parents() {
    let owners = [
        "java.lang.String",
        "java.util.stream.Stream",
        "java.lang.Math",
    ];
    let names = rivo_java_se::Platform::declared_method_names(&owners).unwrap();
    for level in 8..=25 {
        for owner in owners {
            let class = generics::class(owner, Some(level)).unwrap();
            for m in &class.declarations {
                if m.name.as_ref() != "<init>" {
                    assert!(names.contains(&m.name), "{owner} {} on {level}", m.name);
                }
            }
        }
    }
    for name in ["trim", "substring", "abs", "toList", "isBlank"] {
        assert!(names.contains(name), "{name}");
    }
    for name in ["<init>", "notifyAll", "getClass", "assertNotNull"] {
        assert!(!names.contains(name), "{name}");
    }
    assert!(rivo_java_se::Platform::declared_method_names(&["x.Unknown"]).is_none());
}

#[test]
fn nested_class_signatures_preserve_each_qualifiers_own_arguments() {
    let ty =
        generics::parse_field("Ldemo/Outer<TA;TB;>.Middle<TC;>.Leaf<Ljava/lang/String;>;").unwrap();
    assert_eq!(ty.name, "demo.Outer.Middle.Leaf");
    assert_eq!(ty.arguments.len(), 1);
    assert_eq!(ty.arguments[0].name, "java.lang.String");
    assert_eq!(
        ty.to_string(),
        "demo.Outer<A, B>.Middle<C>.Leaf<java.lang.String>"
    );
    let ty = generics::parse_field("Ljava/util/TreeMap<TK;TV;>.EntrySet;").unwrap();
    assert!(ty.arguments.is_empty());
    assert_eq!(ty.to_string(), "java.util.TreeMap<K, V>.EntrySet");
}

#[test]
fn protected_methods_are_available_only_for_super_signature_lookup() {
    for release in [8, 17, 21, 25] {
        let object = generics::class("java.lang.Object", Some(release)).unwrap();
        assert!(object.methods("clone").next().is_none());
        let clone = object.super_methods("clone").next().unwrap();
        assert!(clone.signature().unwrap().inputs.is_empty());
        assert_eq!(
            clone.exceptions().collect::<Vec<_>>(),
            ["java.lang.CloneNotSupportedException"]
        );
        let map = generics::class("java.util.LinkedHashMap", Some(release)).unwrap();
        assert!(map.methods("removeEldestEntry").next().is_none());
        let method = map.super_methods("removeEldestEntry").next().unwrap();
        let entry = &method.signature().unwrap().inputs[0];
        assert_eq!(entry.name, "java.util.Map.Entry");
        assert_eq!(entry.arguments.len(), 2);
        assert_eq!(
            object.methods("toString").count(),
            object.super_methods("toString").count()
        );
    }
}

#[test]
fn protected_declarations_follow_the_selected_release() {
    let owner = "javax.swing.plaf.synth.SynthPasswordFieldUI";
    for (release, declared) in [(24, true), (25, false)] {
        let class = generics::class(owner, Some(release)).unwrap();
        assert_eq!(
            class.super_methods("installKeyboardActions").next().is_some(),
            declared
        );
        assert!(class.methods("installKeyboardActions").next().is_none());
    }
}
