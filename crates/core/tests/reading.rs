use rivo_core::ReadOptions;
use serde_json::{Value, json};

const SAMPLE: &str = "a😀中文\r\nbeta\r\nlast";
fn read(q: Value) -> anyhow::Result<String> {
    serde_json::from_value::<ReadOptions>(q)?.render(SAMPLE)
}
#[test]
fn ranges_are_one_based_in_utf16_columns_and_zero_based_in_offsets() -> anyhow::Result<()> {
    assert_eq!(
        read(json!({"mode":"line_columns","start_line":1,"start_column":4,"end_column":6}))?,
        "L1: 中文"
    );
    assert_eq!(
        read(json!({"mode":"offsets","start_offset":1,"end_offset":8}))?,
        "L1: 😀中文\nL2: be"
    );
    assert!(read(json!({"mode":"offsets","start_offset":2,"end_offset":5})).is_err());
    assert_eq!(
        read(json!({"offset":1,"limit":2}))?,
        "L1: a😀中文\n…1 lines truncated…\nL3: last"
    );
    assert_eq!(
        read(json!({"mode":"slice","start_line":2,"max_lines":1}))?,
        "L2: beta"
    );
    assert_eq!(
        read(json!({"mode":"lines","start_line":2,"end_line":2,"context_lines":1}))?,
        "L1: a😀中文\nL2: beta\nL3: last"
    );
    for q in [
        json!({"max_lines":0}),
        json!({"start_line":0}),
        json!({"mode":"bad"}),
        json!({"mode":"lines","end_line":0}),
    ] {
        assert!(read(q).is_err());
    }
    Ok(())
}
#[test]
fn indentation_can_return_an_annotated_block() -> anyhow::Result<()> {
    let src = "class A {\n  @Override\n  void f() {\n    call();\n  }\n  void g() {}\n}";
    let opts: ReadOptions = serde_json::from_value(
        json!({"mode":"indentation","start_line":3,"max_levels":0,"include_header":true}),
    )?;
    assert_eq!(
        opts.render(src)?,
        "L2:   @Override\nL3:   void f() {\nL4:     call();\nL5:   }"
    );
    Ok(())
}
