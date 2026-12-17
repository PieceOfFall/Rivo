use super::{Model, decorate, exact_suffix};
use std::{
    fs::File,
    io::{BufRead, BufReader},
};

#[test]
fn model_separators_and_exact_suffix() -> std::io::Result<()> {
    assert_eq!(Model::Class.short("p.Outer#member"), "Outer#member");
    assert_eq!(Model::Symbol.short("p.Outer#member"), "member");
    assert_eq!(Model::Symbol.short("p.Outer#member#"), "member#");
    assert_eq!(decorate(" \u{2002} "), " \u{2002} ");
    assert_eq!(decorate(" 𠀀 "), "* 𠀀 ");
    assert!(exact_suffix("p\0Foo", "of p\0Foo"));
    assert!(!exact_suffix("p\0Foo", "xp\0Foo"));
    assert!(!exact_suffix("p\0Foo", "₩p\0Foo"));
    let Some(path) = std::env::var_os("RIVO_TEST_PATTERNS") else {
        return Ok(());
    };
    // Direct probes use a separator-only model without marker removal.
    for row in BufReader::new(File::open(path)?).lines() {
        let row = row?;
        let fields: Vec<_> = row.split('\t').collect();
        let [
            model,
            raw,
            name,
            short,
            local,
            complete,
            full,
            exact,
            suffix,
        ] = fields[..]
        else {
            panic!("invalid pattern probe row {row:?}")
        };
        let model = match model {
            "class" => Model::Class,
            "symbol" => Model::Symbol,
            _ => panic!("unknown model {model}"),
        };
        assert_eq!(model.short(raw), short, "{row:?}");
        assert_eq!(decorate(short), local, "{row:?}");
        assert_eq!(decorate(raw), complete, "{row:?}");
        assert_eq!(model.full(raw).replace('\0', "\\0"), full, "{row:?}");
        let normalized = model.normalize_exact(raw);
        assert_eq!(
            normalized.as_deref().unwrap_or("-").replace('\0', "\\0"),
            exact,
            "{row:?}"
        );
        let target = name.replace(model.separators(), "\0");
        assert_eq!(
            normalized.is_some_and(|p| exact_suffix(&p, &target)),
            suffix == "true",
            "{row:?}"
        );
    }
    Ok(())
}
