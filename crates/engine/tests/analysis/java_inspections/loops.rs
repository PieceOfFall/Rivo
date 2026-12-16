//! Java 8 loop condition inspections share the method's bounded flow pass.
use super::{Result, Value, findings, workspace};

async fn inspect(methods: &str, id: &str) -> Result<Vec<Value>> {
    let source = format!("package tester;\npublic class Loops {{\n    {methods}\n}}");
    let (_root, engine) = workspace(&[("Loops.java", &source)])?;
    Ok(findings(&engine, "Loops", "warning")
        .await?
        .into_iter()
        .filter(|r| r["inspectionId"] == id)
        .collect())
}

#[tokio::test]
async fn unmodified_guards_need_a_real_back_edge_and_no_mutation_of_any_test_variable() -> Result<()>
{
    let source = r#"int count(int n,String[] values,boolean flag){
        while(n>0){ if(n==1)return n; }
        for(int i=0;n>1;i++){if(i==10)break;}
        for(int i=0;i<n;i++) System.err.print(i);
        while(n>0){n--;}
        while(--n>0) System.err.print(n);
        while(values.length>0){values[0]=""; }
        while(values.length>1){if(flag)break;}
        do { System.err.print(n); }while(n>1 && flag);
        while(n>0){return 1;}
        while(flag && n>0){flag=false;}
        //noinspection LoopConditionNotUpdatedInsideLoop
        while(flag)System.err.println(n);
        return n;
    }"#;
    let rows = inspect(source, "LoopConditionNotUpdatedInsideLoop").await?;
    assert_eq!(rows.len(), 5, "{rows:?}");
    for (row, (line, name)) in
        rows.iter()
            .zip([(4, "n"), (5, "n"), (10, "values"), (11, "n"), (11, "flag")])
    {
        assert_eq!(row["line"], line);
        assert_eq!(
            row["description"],
            format!("Variable '{name}' is not updated inside loop")
        );
    }
    Ok(())
}

#[tokio::test]
async fn calls_mutable_fields_and_array_elements_are_not_invariant_local_guards() -> Result<()> {
    let source = r#"volatile boolean running;
    int count(String[] values){
        while(running)System.err.print(values);
        while(values[0]!=null){System.out.print(values[0]);}
        while(values[0].isEmpty()){values[0]=values[1];}
        while(System.nanoTime()>0){System.err.print(values);}
        return 0;
    }"#;
    let rows = inspect(source, "LoopConditionNotUpdatedInsideLoop").await?;
    assert!(rows.is_empty(), "{rows:?}");
    Ok(())
}

#[tokio::test]
async fn constant_true_requires_an_explicit_test_and_no_reachable_break_or_method_return()
-> Result<()> {
    let source = r#"int forever(int n){while(true){if(n>2) throw new Error();}}
    int spin(){for(;true;){System.err.print(0);}}
    int spinDo(){do{System.err.print(0);}while(true);}
    int service(){for(;;){}}
    int canExit(int n){while(true){if(n==0)return n;}}
    int canBreak(int n){while(true){if(n>0)break;}return n;}
    int once(){do{System.err.print(1);}while(false);return 2;}
    int immediate(){while(true){break;}return 3;}"#;
    let rows = inspect(source, "InfiniteLoopStatement").await?;
    assert_eq!(rows.len(), 3, "{rows:?}");
    for (row, (line, name)) in rows.iter().zip([(3, "while"), (4, "for"), (5, "do")]) {
        assert_eq!(row["line"], line);
        assert_eq!(
            row["description"],
            format!("'{name}' statement cannot complete without throwing an exception")
        );
    }
    let constants = inspect(source, "ConstantValue").await?;
    assert_eq!(constants.len(), 1, "{constants:?}");
    assert_eq!(constants[0]["line"], 9);
    assert_eq!(constants[0]["description"], "Condition is always false");
    Ok(())
}
