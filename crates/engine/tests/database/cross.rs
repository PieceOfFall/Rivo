use super::*;

#[tokio::test]
async fn duckdb_cross_connection_join_accepts_quoted_filters_and_named_search_paths() -> Result<()>
{
    if std::env::var_os("RIVO_DUCKDB").is_none() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let e = open(root.path(), true)?;
    let Some(_) = configure(&e, "PostgreSQL", "POSTGRES").await? else {
        return Ok(());
    };
    let Some(_) = configure(&e, "MySQL", "MYSQL").await? else {
        return Ok(());
    };
    let query = "select p.name, m.score from dg_cross('PostgreSQL', 'select id,name from people where name = ''Ada''', search_path := 'rivolab.demo') p join dg_cross('MySQL', 'select id,score from people') m on p.id = m.id order by p.name";
    let joined = call(&e, "execute_cross_db_query", json!({"queryText":query})).await?;
    let data = joined["text"].as_str().unwrap_or_default();
    assert!(data.starts_with("name,score\nAda,98.1"), "{joined}");
    assert_eq!(data.lines().count(), 2);
    let page = call(
        &e,
        "fetch_query_result",
        json!({"resultSetId":joined["resultSetId"],"offset":0}),
    )
    .await?;
    assert_eq!(page["text"], data);
    Ok(())
}

#[tokio::test]
async fn cross_database_queries_reject_nonliteral_reads_and_side_effects() -> Result<()> {
    let root = tempfile::tempdir()?;
    let e = open(root.path(), true)?;
    for sql in [
        "select * from dg_cross('missing', 'select 1' || 'more')",
        "select * from dg_cross('missing', $$select 1$$)",
        "select * from dg_cross('missing', 'select 1'); select 2",
        "select * from query('select 1')",
        "select * from read_csv('sample.csv')",
        "select * from query_table('temp')",
        "delete from people",
    ] {
        let denied = call(&e, "execute_cross_db_query", json!({"queryText":sql})).await?;
        assert!(
            denied["errorMessage"].is_string() && denied["text"].is_null(),
            "{denied}"
        );
        assert!(
            !denied["errorMessage"]
                .as_str()
                .unwrap()
                .contains("Couldn't find connection"),
            "{denied}"
        );
    }
    if configure(&e, "PostgreSQL", "POSTGRES").await?.is_some()
        && configure(&e, "MySQL", "MYSQL").await?.is_some()
    {
        let sql = "select * from dg_cross('PostgreSQL','delete from demo.people where false') p, dg_cross('MySQL','select 1') m";
        let denied = call(&e, "execute_cross_db_query", json!({"queryText":sql})).await?;
        assert!(
            denied["errorMessage"]
                .as_str()
                .unwrap()
                .contains("read-only"),
            "{denied}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn empty_ctes_keep_column_types_and_quoted_text_keeps_leading_zeroes() -> Result<()> {
    if std::env::var_os("RIVO_DUCKDB").is_none() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let e = open(root.path(), false)?;
    let Some(_) = configure(&e, "PostgreSQL", "POSTGRES").await? else {
        return Ok(());
    };
    let Some(_) = configure(&e, "MySQL", "MYSQL").await? else {
        return Ok(());
    };
    let sql = "with a as (select * from dg_cross('PostgreSQL', 'select ''001'' as code, '''' as empty_text')) select a.code, a.empty_text, b.price from a left join dg_cross('MySQL', 'select 0.1 as price where false') b on true";
    let o = call(&e, "execute_cross_db_query", json!({"queryText":sql})).await?;
    assert_eq!(o["text"], "code,empty_text,price\n001,,NULL", "{o}");
    let export=call(&e,"export_query_result",json!({"resultSetId":o["resultSetId"],"extractorName":"CSV","exportConfig":{},"fileName":"joined"})).await?;
    assert_eq!(export["rowCount"], 1);
    Ok(())
}
