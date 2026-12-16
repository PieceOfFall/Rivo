//! Java 8 platform resolution through the public project index.
use anyhow::{Context, Result};
use rivo_core::{Budget, Project};
use rivo_java::{Index, RefId, Resolver, Snapshot};
use std::{fs, sync::Arc};

fn project(body: &str) -> Result<(tempfile::TempDir, Arc<Snapshot>)> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("pom.xml"),
        "<project><artifactId>probe</artifactId><properties><java.version>8</java.version></properties></project>",
    )?;
    fs::write(
        dir.path().join("Types.java"),
        format!(
            "class Types {{ void test(String[] args, int[] codes, double[] values, int[][] grid) {{ {body} }} }}"
        ),
    )?;
    let db = Index::new(Project::open(dir.path())?).refresh(&Budget::seconds(10))?;
    Ok((dir, db))
}

fn call(db: &Snapshot, name: &str, ordinal: usize) -> RefId {
    db.references_named(name)[ordinal]
}

#[test]
fn array_length_is_an_int_for_platform_and_source_overloads() -> Result<()> {
    let (_dir, db) =
        project("Math.abs(args.length);Math.min(args.length,2); Math.addExact(args.length,3);")?;
    let mut r = Resolver::new(&db);
    assert_eq!(
        r.inferred_type(call(&db, "length", 0)).as_deref(),
        Some("int")
    );
    for name in ["abs", "min", "addExact"] {
        let method = r.api_method(call(&db, name, 0), None).context(name)?;
        assert_eq!(method.owner, "java.lang.Math");
        assert!(
            method.params.iter().all(|p| p == "int"),
            "{name}: {:?}",
            method.params
        );
    }
    Ok(())
}

#[test]
fn array_factories_choose_reference_or_primitive_stream_before_typing_the_chain() -> Result<()> {
    let (_dir, db) = project(
        "java.util.Arrays.stream(args).count();java.util.Arrays.stream(codes).count();java.util.Arrays.stream(values,0,1).count();java.util.Arrays.stream(grid).count();",
    )?;
    let mut r = Resolver::new(&db);
    for (i, ty) in [
        "Stream<String>",
        "IntStream",
        "DoubleStream",
        "Stream<int[]>",
    ]
    .iter()
    .enumerate()
    {
        let wanted = format!("java.util.stream.{ty}");
        let actual = r.inferred_type(call(&db, "stream", i));
        assert_eq!(actual.as_ref(), Some(&wanted), "overload {i}");
        let method = r.api_method(call(&db, "count", i), None).context("count")?;
        assert_eq!(method.owner, wanted.split('<').next().unwrap());
    }
    Ok(())
}

#[test]
fn public_members_inherited_from_hidden_sdk_bases_keep_their_real_owner() -> Result<()> {
    let (_dir, db) =
        project("StringBuilder b=new StringBuilder();b.substring(1);b.length();b.append('x');")?;
    let mut r = Resolver::new(&db);
    for name in ["length", "substring"] {
        let method = r.api_method(call(&db, name, 0), None).context(name)?;
        assert_eq!(method.owner, "java.lang.AbstractStringBuilder");
    }
    assert_eq!(
        r.api_method(call(&db, "append", 0), None).unwrap().owner,
        "java.lang.StringBuilder"
    );
    Ok(())
}

#[test]
fn primitive_arrays_are_one_vararg_element_unless_the_component_is_an_array() -> Result<()> {
    let (_dir, db) = project(
        "java.util.Arrays.asList(codes);java.util.Arrays.asList(args);java.util.Arrays.asList(grid);",
    )?;
    let mut r = Resolver::new(&db);
    for (i, want) in [
        "java.util.List<int[]>",
        "java.util.List<String>",
        "java.util.List<int[]>",
    ]
    .iter()
    .enumerate()
    {
        let actual = r.inferred_type(call(&db, "asList", i));
        assert_eq!(actual.as_deref(), Some(*want), "arg {i}");
    }
    Ok(())
}

#[test]
fn a_primitive_array_cannot_bind_an_unboxed_component_to_a_type_variable() -> Result<()> {
    let (_dir, db) = project(
        "byte[] data=new byte[0]; java.util.Arrays.stream(data); java.util.Arrays.stream(args[0]); java.util.Arrays.asList(data);",
    )?;
    let mut r = Resolver::new(&db);
    for i in 0..2 {
        let site = call(&db, "stream", i);
        assert!(r.api_method(site, None).is_none(), "overload {i}");
        assert!(r.inferred_type(site).is_none(), "overload {i}");
    }
    assert!(r.api_method(call(&db, "asList", 0), None).is_some());
    Ok(())
}

#[test]
fn a_method_local_class_binds_only_after_declaration_in_the_same_block() -> Result<()> {
    let (_dir, db) = project(
        "Math.abs(1);
        { class Math { int abs(int n){return n;} }
          Math m=new Math(); m.abs(2); new Math().abs(3); java.lang.Math.abs(4); }
        { class Math { long abs(long n){return n;} }
          new Math().abs(5); }
        Math.abs(6);",
    )?;
    let mut r = Resolver::new(&db);
    for (i, line) in [
        (0, None),
        (1, Some(2)),
        (2, Some(2)),
        (3, None),
        (4, Some(4)),
        (5, None),
    ] {
        let site = call(&db, "abs", i);
        let owner = r.api_method(site, None).map(|m| m.owner);
        let target = r.definition(site).map(|d| db.symbol(d.symbol).at.line);
        assert_eq!(
            target,
            line,
            "call {i}: {owner:?}, {:?}",
            r.receiver_type(site)
        );
        assert_eq!(
            owner.as_deref(),
            line.is_none().then_some("java.lang.Math"),
            "call {i}"
        );
    }
    Ok(())
}

#[test]
fn captured_locals_and_parameters_yield_to_members_of_the_local_class() -> Result<()> {
    let (_dir, db) = project(
        "String[] words=args;
         class Capture {int read(){return args.length+words.length;}}
         class Own {String args;int read(){return args.length()+words.length;}}
         new Capture().read(); new Own().read();",
    )?;
    let mut r = Resolver::new(&db);
    for (name, i, line, parameter) in [
        ("args", 1, 1, Some(0)),
        ("words", 0, 1, None),
        ("args", 2, 3, None),
        ("words", 1, 1, None),
    ] {
        let site = call(&db, name, i);
        let def = r.definition(site).with_context(|| format!("{name} {i}"))?;
        assert_eq!(
            (db.symbol(def.symbol).at.line, def.parameter),
            (line, parameter),
            "{name} {i}"
        );
    }
    for i in 0..4 {
        assert_eq!(
            r.inferred_type(call(&db, "length", i)).as_deref(),
            Some("int"),
            "length {i}"
        );
    }
    Ok(())
}

#[test]
fn method_local_inheritance_uses_the_subclass_scope_in_each_sibling_block() -> Result<()> {
    let (_dir, db) = project(
        "{ class Base<T> { T value(){return null;} int size(){return 1;} }
           class Child extends Base<String> {}
           Child a = new Child(); a.value(); a.size(); }
         { class Base<T> { T value(){return null;} long size(){return 2L;} }
           class Child extends Base<Integer> {}
           Child b = new Child(); b.value(); b.size(); }",
    )?;
    let mut resolver = Resolver::new(&db);
    for (n, line, ty, size) in [(0, 1, "String", "int"), (1, 4, "Integer", "long")] {
        let site = call(&db, "value", n);
        let target = resolver
            .definition(site)
            .context("local superclass method")?;
        assert_eq!(db.symbol(target.symbol).at.line, line);
        let actual = resolver
            .inferred_type(site)
            .context("generic parent binding")?;
        assert_eq!(actual.strip_prefix("java.lang.").unwrap_or(&actual), ty);
        assert_eq!(
            resolver.inferred_type(call(&db, "size", n)).as_deref(),
            Some(size)
        );
    }
    Ok(())
}
