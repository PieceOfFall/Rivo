use super::{Result, findings_at_level};

#[tokio::test]
async fn unused_methods_render_declared_parameter_types_and_the_seven_argument_limit() -> Result<()>
{
    let code = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/inspections/declarations/Labels.java"
    ));
    let rows = findings_at_level("Labels", code, "JDK_17").await?;
    let mut methods = rows
        .iter()
        .filter(|d| d["inspectionId"] == "unused")
        .filter_map(|d| d["description"].as_str())
        .filter(|s| s.contains("ethod '"))
        .collect::<Vec<_>>();
    methods.sort_unstable();
    assert_eq!(
        methods,
        [
            "Method 'arityEight(int, byte, char, java.lang.String, double, float, T, ...)' is never used",
            "Method 'aritySeven(int, byte, char, java.lang.String, double, float, T)' is never used",
            "Method 'matrix(java.util.Map<java.lang.String,java.util.List<? super T>>[], java.util.List<?>...)' is never used",
            "Method 'named(T, java.util.AbstractMap.SimpleEntry<T,java.lang.String>)' is never used",
            "Method 'shadow(String, java.lang.String)' is never used",
            "Private method 'upper(java.util.List<? extends java.lang.Object>, java.util.Map<?,?>)' is never used",
        ]
    );
    Ok(())
}
