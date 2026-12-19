use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::{Lang, parse, syntax_tree};

#[test]
fn java_type_use_annotations_on_varargs_preserve_parameter_locations() -> Result<()> {
    let java = "interface Beans {\n  void set(int n, @Nullable Object @org.example.Nullable ... args);\n  void names(String @NonNull... names);\n  void other(String @α ... 数据);\n}";
    let budget = Budget::seconds(3);
    let unit = parse(Lang::Java, java, &budget)?;
    assert!(
        unit.diagnostics.is_empty(),
        "{:?}, {}",
        unit.diagnostics,
        syntax_tree(Lang::Java, java, &budget)?
            .root_node()
            .to_sexp()
    );
    for (i, signature) in [
        (1, "Beans.set(int,Object...)"),
        (2, "Beans.names(String...)"),
        (3, "Beans.other(String...)"),
    ] {
        assert_eq!(unit.signature(i), signature);
        let p = unit.symbols[i].params.last().unwrap();
        assert_eq!(&java[p.at.range()], p.name);
        assert_eq!(p.at.line, i as u32 + 1);
    }
    assert!(
        !parse(
            Lang::Java,
            "interface Bad { void f( @A ... args); }",
            &budget
        )?
        .diagnostics
        .is_empty()
    );
    Ok(())
}

#[test]
fn kotlin_empty_annotation_default_is_a_legal_collection_literal() -> Result<()> {
    let kotlin = "annotation class People(vararg val friends: Person = [])";
    let budget = Budget::seconds(3);
    let unit = parse(Lang::Kotlin, kotlin, &budget)?;
    assert!(
        unit.diagnostics.is_empty(),
        "{:?}, {}",
        unit.diagnostics,
        syntax_tree(Lang::Kotlin, kotlin, &budget)?
            .root_node()
            .to_sexp()
    );
    Ok(())
}

#[test]
fn kotlin_inline_local_class_does_not_consume_the_rest_of_the_file() -> Result<()> {
    let kotlin = "class Test {\n @Test\n fun sample() {\n class C { @Async fun value(): Unit? = null }\n val x = Factory.mock<Method>()\n given(x.method).willReturn(C::class.java.getDeclaredMethod(\"value\"))\n Assertions.assertThat(x.invoke(x)).isNull()\n }\n}";
    let budget = Budget::seconds(3);
    let unit = parse(Lang::Kotlin, kotlin, &budget)?;
    assert!(
        unit.diagnostics.is_empty(),
        "{:?}, {}",
        unit.diagnostics,
        syntax_tree(Lang::Kotlin, kotlin, &budget)?
            .root_node()
            .to_sexp()
    );
    assert!(unit.symbols.iter().any(|s| s.name == "value"));
    Ok(())
}

#[test]
fn kotlin_stacked_annotations_do_not_swallow_classes_as_infix_arguments() -> Result<()> {
    let budget = Budget::seconds(5);
    for suffix in ["", " {}", " {\n  val count = 1\n}"] {
        let src = format!(
            r#"package app
@Foo(exclude=[Skip::class])
@Bar(classes=[Extra::class])
class Main{suffix}
class Skip
class Local
@Needs(Local::class)
class Extra
@Check("keep this untouched")
class Uncertain
"#
        );
        let tree = syntax_tree(Lang::Kotlin, &src, &budget)?;
        let unit = parse(Lang::Kotlin, &src, &budget)?;
        assert!(unit.diagnostics.is_empty(), "{:?}", unit.diagnostics);
        let types = unit
            .symbols
            .iter()
            .filter(|s| s.kind.is_type())
            .collect::<Vec<_>>();
        assert_eq!(
            types.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            ["Main", "Skip", "Local", "Extra", "Uncertain"],
            "{}",
            tree.root_node().to_sexp()
        );
        assert_eq!(types[0].annotations[1].args, "classes=[Extra::class]");
        assert_eq!(types[4].annotations[0].args, "\"keep this untouched\"");
        for sym in &unit.symbols {
            let range = sym.at.start as usize..sym.at.end as usize;
            assert_eq!(src.get(range), Some(sym.name.as_str()));
        }
        let mut stack = vec![tree.root_node()];
        while let Some(node) = stack.pop() {
            let start = node.start_position();
            let prefix = &src[..node.start_byte()];
            assert_eq!(start.row, prefix.bytes().filter(|&b| b == b'\n').count());
            assert_eq!(start.column, prefix.rsplit('\n').next().unwrap().len());
            assert!(src.get(node.byte_range()).is_some());
            stack.extend(node.children(&mut node.walk()));
        }
    }
    Ok(())
}

#[test]
fn kotlin_unicode_declarations_keep_character_and_byte_positions() -> Result<()> {
    let src = r#"package 业务.接口

class Api用户서비스 {
    val 符号 = '汉'
    fun 查询(内容: String): String = "姓名" + 内容
    fun 调用(): String = 查询("参数")
}
class 𠀀查询
"#;
    let unit = parse(Lang::Kotlin, src, &Budget::seconds(4))?;
    assert!(unit.diagnostics.is_empty(), "{:?}", unit.diagnostics);
    assert_eq!(unit.package, "业务.接口");
    for expected in ["Api用户서비스", "符号", "查询", "调用", "𠀀查询"] {
        let sym = unit
            .symbols
            .iter()
            .find(|s| s.name == expected)
            .unwrap_or_else(|| panic!("missing {expected}"));
        assert_eq!(&src[sym.at.range()], expected);
    }
    let method = unit.symbols.iter().find(|s| s.name == "查询").unwrap();
    assert_eq!(method.params[0].name, "内容");
    assert_eq!(method.params[0].at.column, 12);
    let call = unit.refs.iter().find(|r| r.name == "查询").unwrap();
    assert_eq!(&src[call.at.range()], "查询");
    assert_eq!(call.at.line, 6);
    assert_eq!(call.at.column, 24);
    assert_eq!(unit.hash, *blake3::hash(src.as_bytes()).as_bytes());
    Ok(())
}

#[test]
fn java_parenthesized_assignment_preserves_variable_ranges_and_invalid_targets() -> Result<()> {
    let budget = Budget::seconds(3);
    for expression in [
        "(δ) = null",
        "((δ)) = null",
        "(this.δ) = null",
        "(a[0]) = null",
    ] {
        let src = format!("class A {{void f() {{String s = \"(v) = null\";\n {expression}; }} }}");
        let tree = syntax_tree(Lang::Java, &src, &budget)?;
        assert!(
            !tree.root_node().has_error(),
            "{expression} {}",
            tree.root_node().to_sexp()
        );
        let pos = src.rfind('=').unwrap();
        let op = tree
            .root_node()
            .descendant_for_byte_range(pos, pos + 1)
            .unwrap();
        let assign = op.parent().unwrap();
        assert_eq!(assign.kind(), "assignment_expression");
        let lhs = assign.child_by_field_name("left").unwrap();
        assert_eq!(lhs.start_position().row, 1);
        assert_eq!(
            &src[lhs.byte_range()],
            expression
                .split_once(" =")
                .unwrap()
                .0
                .trim_matches(['(', ')'])
        );
    }
    for expr in ["(a,b) = x", "(a+b) = null", "(f()) = null", "(a) = "] {
        let src = format!("class A {{void f() {{ {expr}; }} }}");
        assert!(
            syntax_tree(Lang::Java, &src, &budget)?
                .root_node()
                .has_error(),
            "{expr}"
        );
    }
    Ok(())
}
