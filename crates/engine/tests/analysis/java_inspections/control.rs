//! Exercise Java control-flow inspections through lint_files on a Java 8 project.
use super::{findings, workspace};
use anyhow::Result;
use serde_json::Value;

async fn warnings(code: &str) -> Result<Vec<Value>> {
    let source = format!("package tester;\npublic class Control {{\n    {code}\n}}");
    let (_root, engine) = workspace(&[("Control.java", &source)])?;
    findings(&engine, "Control", "warning").await
}

fn rule<'a>(rows: &'a [Value], id: &str) -> Vec<&'a Value> {
    rows.iter()
        .filter(|row| row["inspectionId"] == id)
        .collect()
}

#[tokio::test]
async fn switch_labels_are_counted_in_their_own_block_including_stacked_cases() -> Result<()> {
    let rows = warnings(
        r#"int run(int n) {
        switch(n){case 1:case 2:break;default:break;}
        switch(n){default:break;}
        switch(n){ /* fall through */ }
        switch(n){
        case 1:
            switch(n+1){case 2:break;}
            break;
        default:break;
        }
        switch(n){default: break;case 1:break;case 2:break;}
        //noinspection SwitchStatementWithTooFewBranches
        switch(n){case 1: break;}
        return n;
    }"#,
    )
    .await?;
    let cases = rule(&rows, "SwitchStatementWithTooFewBranches");
    assert_eq!(cases.len(), 3, "{rows:?}");
    assert_eq!(cases[0]["line"], 5);
    assert_eq!(
        cases[0]["description"],
        "'switch' statement has only 'default' case"
    );
    assert_eq!(cases[1]["line"], 7);
    assert_eq!(cases[2]["line"], 9);
    assert_eq!(
        cases[2]["description"],
        "'switch' statement has too few case labels (1), and should probably be replaced with an 'if' statement"
    );
    let empty = rule(&rows, "EmptyStatementBody");
    assert_eq!(empty.len(), 1);
    assert_eq!(empty[0]["description"], "'switch' statement has empty body");
    let order = rule(&rows, "DefaultNotLastCaseInSwitch");
    assert_eq!(order.len(), 1);
    assert_eq!(order[0]["line"], 13);
    assert_eq!(order[0]["column"], 19);
    Ok(())
}

#[tokio::test]
async fn loops_with_no_back_edge_are_distinct_from_conditional_and_labelled_continue() -> Result<()>
{
    let rows = warnings(
        r#"int run(String[] args) {
        while(args.length>0){ if(args[0]==null)return 0;else break; }
        for(int i=0;i<args.length;i++)return i;
        do { break; } while(false);
        while(args.length==1){ if(args[0]==null)break; }
        for(String s:args)return s.length();
        outer: for(int i=0;i<args.length;i++){
            if(args[i]==null)continue outer;
            break;
        }
        //noinspection LoopStatementsThatDontLoop
        while(true){break;}
        return 2;
    }"#,
    )
    .await?;
    let got = rule(&rows, "LoopStatementsThatDontLoop");
    assert_eq!(got.len(), 3, "{rows:?}");
    for (row, (line, kw)) in got.into_iter().zip([(4, "while"), (5, "for"), (6, "do")]) {
        assert_eq!(row["line"], line);
        assert_eq!(
            row["description"],
            format!("'{kw}' statement does not loop")
        );
    }
    Ok(())
}

#[tokio::test]
async fn empty_blocks_use_their_own_keyword_as_the_highlight() -> Result<()> {
    let rows = warnings(
        r#"int run(int n) {
        if(n==0){}
        if(n==1)return n;else{}
        while(n<0){}
        return n;
    }"#,
    )
    .await?;
    let got = rule(&rows, "EmptyStatementBody");
    assert_eq!(got.len(), 3, "{rows:?}");
    for (row, (line, col, kw)) in
        got.into_iter()
            .zip([(4, 9, "if"), (5, 26, "else"), (6, 9, "while")])
    {
        assert_eq!(row["line"], line);
        assert_eq!(row["column"], col);
        assert_eq!(
            row["description"],
            format!("'{kw}' statement has empty body")
        );
    }
    Ok(())
}

#[tokio::test]
async fn equivalent_guards_are_reported_at_both_sites_and_respect_exit_and_write_paths()
-> Result<()> {
    let rows = warnings(
        r#"int run(int[] data) {
        if(data.length==1)return 1;
        if(data.length==2)return 2;
        if(1 == data.length)return 3;
        int n=data.length;
        if(n<42)throw new IllegalStateException();
        if(42>n)return 4;
        n++;
        if(n<42)return 5;
        if(data.length>10){if(data.length>10)return 6;}
        return n;
    }"#,
    )
    .await?;
    let duplicates = rule(&rows, "DuplicateCondition");
    assert_eq!(duplicates.len(), 6, "{rows:?}");
    for (row, line) in duplicates.iter().zip([4, 6, 8, 9, 12, 12]) {
        assert_eq!(row["line"], line);
    }
    assert_eq!(
        duplicates[1]["description"],
        "Duplicate condition '1 == data.length'"
    );
    let known = rule(&rows, "ConstantValue");
    assert_eq!(known.len(), 3, "{rows:?}");
    assert_eq!(
        known[0]["description"],
        "Condition '1 == data.length' is always 'false'"
    );
    assert_eq!(
        known[2]["description"],
        "Condition 'data.length>10' is always 'true'"
    );
    Ok(())
}

#[tokio::test]
async fn conditions_use_stable_bindings_and_ignore_unproven_calls_and_mutations() -> Result<()> {
    let rows = warnings(
        r#"boolean read(){return System.nanoTime()>0;}
    volatile int field;
    int run(String s, int i) {
        if(read()) return 1;
        if(read()) return 2;
        if(field>1)return 3;
        if(field>1)return 4;
        if(i++>1)return 5;
        if(i++>1)return 6;
        if(i==1)s="data";
        if(i==1)return 7;
        if(s==null)return 8;
        s=System.getProperty("test");
        if(s==null)return 9;
        if(s.length()==4)return 10;
        else if(s.length()==4)return 11;
        return 12;
    }"#,
    )
    .await?;
    let duplicates = rule(&rows, "DuplicateCondition");
    assert_eq!(duplicates.len(), 2, "{rows:?}");
    assert!(
        duplicates
            .iter()
            .all(|d| d["description"] == "Duplicate condition 's.length()==4'")
    );
    Ok(())
}

#[tokio::test]
async fn duplicate_warning_suppression_is_independent_of_known_truth_and_null_refinements()
-> Result<()> {
    let rows = warnings(
        r#"int run(Object value, boolean test){
        //noinspection DuplicateCondition
        if(value==null)return 1; if(null==value)return 2;
        if(!test)return 3;
        if(!test)return 4;
        return 5;
    }"#,
    )
    .await?;
    let duplicates = rule(&rows, "DuplicateCondition");
    assert_eq!(duplicates.len(), 3, "{rows:?}");
    assert_eq!(
        duplicates[0]["description"],
        "Duplicate condition 'null==value'"
    );
    assert_eq!(duplicates[1]["description"], "Duplicate condition 'test'");
    let known = rule(&rows, "ConstantValue");
    assert_eq!(known.len(), 2, "{rows:?}");
    assert_eq!(
        known[1]["description"],
        "Condition '!test' is always 'false'"
    );
    Ok(())
}

#[tokio::test]
async fn stable_length_survives_an_intervening_call_but_mutable_array_cells_do_not() -> Result<()> {
    let rows = warnings(
        r#"int run(String[] data) {
        if(data.length==1)return 1;
        System.out.println(data);
        if(data.length==1)return 2;
        if(data[0]==null)return 3;
        java.util.Arrays.fill(data,null);
        if(data[0]==null)return 4;
        if(data[0].endsWith("x"))return 5;
        if(data[0].endsWith("x"))return 6;
        return 7;
    }"#,
    )
    .await?;
    let duplicates = rule(&rows, "DuplicateCondition");
    assert_eq!(duplicates.len(), 2, "{rows:?}");
    assert_eq!(duplicates[0]["line"], 10);
    let known = rule(&rows, "ConstantValue");
    assert_eq!(known.len(), 1, "{rows:?}");
    assert_eq!(known[0]["line"], 6);
    Ok(())
}

#[tokio::test]
async fn suppressions_and_empty_statements_use_idea_rule_aliases_and_owning_blocks() -> Result<()> {
    let rows = warnings(
        r#"int run(int n) {
        //noinspection StatementWithEmptyBody
        if(n==0){}
        //noinspection EmptyStatementBody
        if(n==1){}
        if(n==2){}else{}
        if(n==3);
        if(n==4){;}
        synchronized(Control.class){ /* guard */ }
        synchronized(Control.class){;}
        for(;n<5;n++);
        return n;
    }"#,
    )
    .await?;
    let got = rule(&rows, "EmptyStatementBody");
    assert_eq!(got.len(), 5, "{rows:?}");
    for (row, line) in got.iter().zip([7, 8, 9, 10, 13]) {
        assert_eq!(row["line"], line);
    }
    assert_eq!(rule(&rows, "UnnecessarySemicolon").len(), 2);
    let sync = rule(&rows, "EmptySynchronizedStatement");
    assert_eq!(sync.len(), 1);
    assert_eq!(sync[0]["line"], 11);
    Ok(())
}

#[tokio::test]
async fn jump_redundancy_depends_on_the_nearest_loop_and_switch_target() -> Result<()> {
    let rows = warnings(
        r#"int run(String[] data){
        label:{ if(data.length==1)break label; }
        here:while(data.length==1){break here;}
        outer:for(String s:data){
            if(s==null)continue outer;
            for(int i=0;i<s.length();i++){if(i==0)continue outer;}
            switch(s){case "skip":continue outer; default:break;}
            if(s.isEmpty())continue;
        }
        return 0;
    }"#,
    )
    .await?;
    let labels = rule(&rows, "UnnecessaryLabelOnContinueStatement");
    assert_eq!(labels.len(), 2, "{rows:?}");
    assert_eq!(labels[0]["line"], 7);
    assert_eq!(labels[1]["line"], 9);
    let unnecessary = rule(&rows, "UnnecessaryContinue");
    assert_eq!(unnecessary.len(), 1);
    assert_eq!(unnecessary[0]["line"], 10);
    assert_eq!(rule(&rows, "UnnecessaryLabelOnBreakStatement").len(), 1);
    let breaks = rule(&rows, "UnnecessaryBreak");
    assert_eq!(breaks.len(), 1);
    assert_eq!(breaks[0]["line"], 4);
    Ok(())
}
