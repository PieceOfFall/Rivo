use super::spring::open;
use anyhow::Result;
use serde_json::json;
use std::fs;

fn sample() -> Result<tempfile::TempDir> {
    let tmp = tempfile::tempdir()?;
    fs::write(
        tmp.path().join("Api.java"),
        r#"package demo;
import org.springframework.web.bind.annotation.*;
import org.apache.ibatis.annotations.*;
@Mapper interface Records {
    String get(int id);
    @Update("update shop.orders set status = #{state} where id = #{id}")
    int mark(@Param("state") String state, @Param("id") int id);
    @Select("with current_orders as (select * from shop.orders) select * from current_orders join shop.products p on p.id = current_orders.id")
    String recent();
}
@RestController class Api {
    Records records;
    @GetMapping("/orders") String list(int id) { return records.get(id); }
    @PostMapping("/orders/mark") int change(int id) { return records.mark("done",id); }
}"#,
    )?;
    fs::write(
        tmp.path().join("Records.xml"),
        r#"<mapper namespace="demo.Records">
<sql id="base">select o.id, 'from fake' as note from shop.orders o join shop.clients c on c.id=o.owner</sql>
<select id="get" resultType="string">
 <include refid="base"/>
 where o.id=#{id,jdbcType=INTEGER}
 <if test="filter.active != null">and o.active=#{filter.active}</if>
 and 100 &gt; 2
 order by ${sort.column}
</select></mapper>"#,
    )?;
    Ok(tmp)
}
const TOOL: &str = "trace_sql";

#[tokio::test]
async fn a_controller_reaches_sql_and_dynamic_bindings_without_evaluating_expressions() -> Result<()>
{
    let tmp = sample()?;
    let e = open(tmp.path())?;
    let trace = e
        .call(
            TOOL,
            json!({"symbolFqn":"demo.Api.list(int)"}),
            Default::default(),
        )
        .await?;
    assert_eq!(trace["total"], 1, "{trace}");
    let item = &trace["items"][0];
    assert_eq!(item["symbol"], "demo.Records.get(int)");
    assert_eq!(item["operation"], "select");
    assert_eq!(
        item["tables"],
        json!(["shop.clients", "shop.orders"]),
        "{trace}"
    );
    assert_eq!(item["conditions"], json!(["filter.active != null"]));
    assert_eq!(item["boundParameters"], json!(["filter.active", "id"]));
    assert_eq!(item["substitutions"], json!(["sort.column"]));
    assert_eq!(item["dynamic"], true);
    assert_eq!(item["filePath"], "Records.xml");
    assert!(item["text"].as_str().unwrap().contains("shop.orders"));
    assert_eq!(trace["truncated"], false);
    Ok(())
}

#[tokio::test]
async fn reverse_table_lookup_can_identify_endpoints_and_exclude_derived_aliases() -> Result<()> {
    let tmp = sample()?;
    let e = open(tmp.path())?;
    let trace = e
        .call(
            TOOL,
            json!({"table":"orders","includeEndpoints":true}),
            Default::default(),
        )
        .await?;
    assert_eq!(trace["total"], 3, "{trace}");
    let items = trace["items"].as_array().unwrap();
    let write = items.iter().find(|s| s["operation"] == "update").unwrap();
    assert_eq!(write["endpoints"][0]["path"], "/orders/mark");
    assert_eq!(write["endpoints"][0]["method"], "POST");
    let cte = items
        .iter()
        .find(|s| s["symbol"] == "demo.Records.recent()")
        .unwrap();
    assert_eq!(cte["tables"], json!(["shop.orders", "shop.products"]));
    for table in ["fake", "current_orders", "wrong.orders", "orders_archived"] {
        let none = e
            .call(TOOL, json!({"table":table}), Default::default())
            .await?;
        assert_eq!(none["total"], 0, "{none}");
    }
    let short = e
        .call(
            TOOL,
            json!({"table":"shop.orders","limit":1,"maxSqlChars":10}),
            Default::default(),
        )
        .await?;
    assert_eq!(short["nextOffset"], 1);
    assert_eq!(short["items"][0]["truncated"], true);
    assert_eq!(
        short["items"][0]["text"].as_str().unwrap().chars().count(),
        10
    );
    Ok(())
}
#[tokio::test]
async fn annotation_queries_support_kotlin_named_parameters_and_do_not_execute_sql() -> Result<()> {
    let tmp = sample()?;
    fs::write(
        tmp.path().join("Repo.kt"),
        r#"package demo
import org.springframework.data.jpa.repository.Query
interface Repo {
    @Query(value = "select * from audit.history where name = :name and value = ':ignored' /* from nowhere */", nativeQuery = true)
    fun byName(name: String): String
}
"#,
    )?;
    let e = open(tmp.path())?;
    let trace = e
        .call(
            TOOL,
            json!({"symbolFqn":"demo.Repo.byName(String)"}),
            Default::default(),
        )
        .await?;
    assert_eq!(trace["total"], 1, "{trace}");
    let q = &trace["items"][0];
    assert_eq!(q["boundParameters"], json!(["name"]), "{q}");
    assert_eq!(q["tables"], json!(["audit.history"]));
    for invalid in [
        json!({}),
        json!({"table":""}),
        json!({"table":"orders","limit":0}),
        json!({"symbolFqn":"does.not.exist"}),
    ] {
        assert!(e.call(TOOL, invalid, Default::default()).await.is_err());
    }
    Ok(())
}

#[tokio::test]
async fn starting_on_an_interface_lists_its_own_queries_and_distinguishes_jpql_entities()
-> Result<()> {
    let dir = sample()?;
    fs::write(
        dir.path().join("Catalog.java"),
        r#"package demo;
import org.springframework.data.jpa.repository.Query;
interface Catalog {
    @Query("select p from Product p where p.sku = :sku") Product lookup(String sku);
    @Query(value="select * from inventory where sku = :sku", nativeQuery = true) Product nativeFind(String sku);
}
"#,
    )?;
    let e = open(dir.path())?;
    let r = e
        .call(
            TOOL,
            json!({"symbolFqn":"demo.Catalog"}),
            Default::default(),
        )
        .await?;
    assert_eq!(r["total"], 2, "{r}");
    assert_eq!(r["items"][0]["language"], "jpql");
    assert_eq!(r["items"][0]["operation"], "select");
    assert_eq!(r["items"][0]["entities"], json!(["Product"]));
    assert_eq!(r["items"][0]["tables"], json!([]));
    assert_eq!(r["items"][1]["tables"], json!(["inventory"]));
    let a = e
        .call(
            TOOL,
            json!({"symbolFqn":"demo.Records"}),
            Default::default(),
        )
        .await?;
    assert_eq!(a["total"], 3);
    Ok(())
}

#[tokio::test]
async fn quoted_substitutions_are_reported_but_literal_sql_parameters_are_ignored() -> Result<()> {
    let dir = sample()?;
    fs::write(
        dir.path().join("Search.java"),
        r#"package demo;
import org.apache.ibatis.annotations.Select;
interface Search {
    @Select("select * from `${partition}` where label like '%${term}%' and exact = #{expected} and info = ':notSql'")
    String lookup(String term, String expected);
}"#,
    )?;
    let e = open(dir.path())?;
    let r = e
        .call(TOOL, json!({"symbolFqn":"demo.Search"}), Default::default())
        .await?;
    let item = &r["items"][0];
    assert_eq!(
        item["substitutions"],
        json!(["partition", "term"]),
        "{item}"
    );
    assert_eq!(item["boundParameters"], json!(["expected"]));
    assert_eq!(item["tables"], json!([]));
    assert_eq!(item["analysis"], "partial");
    Ok(())
}
