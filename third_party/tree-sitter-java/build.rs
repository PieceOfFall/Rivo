#![forbid(unsafe_code)]

use std::{env, error::Error, path::PathBuf};
use tree_sitter_generate::{generate_parser_in_directory, OptLevel};

// Keep the language ABI of tree-sitter-java 0.23.5.
const LANGUAGE_ABI: usize = 14;

fn main() -> Result<(), Box<dyn Error>> {
    const GRAMMAR: &str = "src/grammar.json";
    println!("cargo:rerun-if-changed={GRAMMAR}");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo must set OUT_DIR"));
    generate_parser_in_directory(
        ".",
        Some(out.as_path()),
        Some(GRAMMAR),
        LANGUAGE_ABI,
        None,
        None,
        true,
        OptLevel::default(),
    )?;

    let mut build = cc::Build::new();
    build.std("c11").include(&out).file(out.join("parser.c"));
    if matches!(env::var("CARGO_CFG_TARGET_ENV").as_deref(), Ok("msvc")) {
        build.flag("-utf-8");
    }
    build.compile("tree-sitter-java");
    Ok(())
}
