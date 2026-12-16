use super::spring::open;
use anyhow::Result;
use serde_json::json;
use std::fs;

const TOOL: &str = "find_persistence_mappings";

fn sample() -> Result<tempfile::TempDir> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Catalog.java"),
        r#"package demo;
import javax.persistence.*;
import org.springframework.data.jpa.repository.JpaRepository;
import org.springframework.data.jpa.repository.Query;
@MappedSuperclass class Row {
    @Id @Column(name="pk") @GeneratedValue private Long id;
    transient String discarded;
}
@Entity(name="Stock") @Table(schema="shop", name="products")
class Product extends Row {
    @Column(name="item_sku") String sku;
    String description;
    @ManyToOne @JoinColumn(name="brand_id") Brand brand;
    @Transient String scratch;
    static String global;
}
@Entity @Table(name="brands") class Brand {
    @Id long id;
    @OneToMany(mappedBy="brand") java.util.Set<Product> products;
}
interface Catalog extends JpaRepository<Product, Long> {
    @Query("select p from Stock p where p.sku = :sku") Product lookup(String sku);
    Product findBySku(String sku);
}"#,
    )?;
    Ok(dir)
}

#[tokio::test]
async fn java8_entities_inherit_columns_keep_joins_and_locate_the_repository() -> Result<()> {
    let dir = sample()?;
    let e = open(dir.path())?;
    let r = e
        .call(TOOL, json!({"entity":"Stock"}), Default::default())
        .await?;
    assert_eq!(r["total"], 1, "{r}");
    let row = &r["items"][0];
    assert_eq!(row["symbol"], "demo.Product");
    assert_eq!(row["table"], "shop.products");
    assert_eq!(row["framework"], "jpa");
    let columns = row["columns"].as_array().unwrap();
    assert_eq!(columns.len(), 3, "{r}");
    let id = columns.iter().find(|v| v["property"] == "id").unwrap();
    assert_eq!(id["column"], "pk");
    assert_eq!(id["id"], true);
    assert_eq!(id["generated"], true);
    assert_eq!(id["declaredBy"], "demo.Row");
    assert!(
        columns
            .iter()
            .any(|v| v["column"] == "item_sku" && v["property"] == "sku")
    );
    assert!(
        columns
            .iter()
            .any(|v| v["column"].is_null() && v["property"] == "description")
    );
    assert_eq!(row["relations"][0]["target"], "demo.Brand");
    assert_eq!(row["relations"][0]["joinColumn"], "brand_id");
    assert_eq!(row["repositories"][0]["symbol"], "demo.Catalog");
    let reverse = e
        .call(TOOL, json!({"table":"brands"}), Default::default())
        .await?;
    assert_eq!(
        reverse["items"][0]["relations"][0]["target"],
        "demo.Product"
    );
    assert_eq!(reverse["items"][0]["relations"][0]["mappedBy"], "brand");
    let by_column = e
        .call(TOOL, json!({"column":"item_sku"}), Default::default())
        .await?;
    assert_eq!(by_column["total"], 1);
    assert_eq!(by_column["items"][0]["entity"], "Stock");
    Ok(())
}

#[tokio::test]
async fn only_source_proven_unambiguous_jpql_entities_resolve_to_physical_tables() -> Result<()> {
    let dir = sample()?;
    let e = open(dir.path())?;
    let r = e
        .call(
            "trace_sql",
            json!({"table":"shop.products"}),
            Default::default(),
        )
        .await?;
    assert_eq!(r["total"], 1, "{r}");
    assert_eq!(r["items"][0]["entities"], json!(["Stock"]));
    assert_eq!(r["items"][0]["tables"], json!(["shop.products"]));
    fs::write(
        dir.path().join("Other.java"),
        r#"package other;
import jakarta.persistence.*;
@Entity(name="Stock") @Table(name="other_table") class Other {}
"#,
    )?;
    // An external writer just added a file. Reconcile before an asynchronous watcher event.
    e.call("index_project", json!({}), Default::default())
        .await?;
    let r = e
        .call(
            "trace_sql",
            json!({"symbolFqn":"demo.Catalog"}),
            Default::default(),
        )
        .await?;
    assert_eq!(r["items"][0]["tables"], json!([]), "{r}");
    assert_eq!(r["items"][0]["unresolvedEntities"], json!(["Stock"]));
    Ok(())
}

#[tokio::test]
async fn mybatis_plus_distinguishes_explicit_names_from_excluded_and_implicit_fields() -> Result<()>
{
    let dir = sample()?;
    fs::write(
        dir.path().join("Person.java"),
        r#"package demo;
import com.baomidou.mybatisplus.annotation.*;
import com.baomidou.mybatisplus.core.mapper.BaseMapper;
@TableName(value="people", schema="crm") class Person {
  @TableId(value="key_id") Long id;
  @TableField("full_name") String fullName;
  @TableField(exist=false) String temporary;
  String alias;
}
interface PersonMapper extends BaseMapper<Person> {}
"#,
    )?;
    let e = open(dir.path())?;
    let r = e
        .call(TOOL, json!({"table":"people"}), Default::default())
        .await?;
    let row = &r["items"][0];
    assert_eq!(row["framework"], "mybatis-plus", "{r}");
    assert_eq!(row["table"], "crm.people");
    assert_eq!(row["columns"].as_array().unwrap().len(), 3);
    assert_eq!(row["columns"][0]["id"], true);
    assert_eq!(row["columns"][0]["column"], "key_id");
    assert_eq!(row["columns"][1]["column"], "full_name");
    assert_eq!(row["repositories"][0]["symbol"], "demo.PersonMapper");
    let page = e.call(TOOL, json!({"limit":1}), Default::default()).await?;
    assert_eq!(page["total"], 3);
    assert_eq!(page["nextOffset"], 1);
    for args in [
        json!({"entity":""}),
        json!({"table":" "}),
        json!({"limit":0}),
    ] {
        assert!(e.call(TOOL, args, Default::default()).await.is_err());
    }
    Ok(())
}

#[tokio::test]
async fn jpa_method_access_uses_properties_and_excludes_private_backing_fields() -> Result<()> {
    let dir = sample()?;
    fs::write(
        dir.path().join("Account.java"),
        r#"package demo;
import javax.persistence.*;
@Entity @Table(name="accounts") class Account {
    private long internalId;
    private String name;
    @Id @Column(name="account_id") public long getId() {return internalId;}
    @Column(name="public_name") public String getName() {return name;}
    public boolean isEnabled() {return true;}
    public String getURL() {return "";}
    @Transient public String getTemp() {return null;}
    public long getId(String source) {return internalId;}
    public void getNothing() {}
    public String apply() {return "";}
    public static String getClassName() {return "";}
}
"#,
    )?;
    let e = open(dir.path())?;
    let r = e
        .call(TOOL, json!({"table":"accounts"}), Default::default())
        .await?;
    let fields = r["items"][0]["columns"].as_array().unwrap();
    let props = fields
        .iter()
        .map(|v| v["property"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(props, vec!["id", "name", "enabled", "URL"], "{r}");
    assert_eq!(fields[0]["column"], "account_id");
    assert_eq!(fields[0]["id"], true);
    Ok(())
}

#[tokio::test]
async fn kotlin_jakarta_constructor_properties_and_indirect_repositories() -> Result<()> {
    let dir = sample()?;
    fs::write(
        dir.path().join("Payment.kt"),
        r#"package demo
import jakarta.persistence.*
import org.springframework.data.jpa.repository.JpaRepository
import org.springframework.data.repository.NoRepositoryBean
@Entity
@Table(name="payments")
class Payment(@Id val id: Long, @Column(name="net_total") var amount: Int)
@NoRepositoryBean
interface Parent<T>: JpaRepository<T, Long>
interface Payments: Parent<Payment>
"#,
    )?;
    let e = open(dir.path())?;
    let r = e
        .call(TOOL, json!({"entity":"demo.Payment"}), Default::default())
        .await?;
    let row = &r["items"][0];
    assert_eq!(row["columns"][1]["column"], "net_total", "{r}");
    assert_eq!(row["columns"][0]["id"], true);
    assert_eq!(row["repositories"][0]["symbol"], "demo.Payments", "{r}");
    assert_eq!(row["repositories"].as_array().unwrap().len(), 1);
    Ok(())
}

#[tokio::test]
async fn spring_data_derived_methods_resolve_existing_properties_and_keep_unknown_terms_visible()
-> Result<()> {
    let dir = sample()?;
    fs::write(
        dir.path().join("Lookup.java"),
        r#"package demo;
import org.springframework.data.repository.CrudRepository;
import org.springframework.data.jpa.repository.Query;
interface Lookup extends CrudRepository<Product, Long> {
  Product findFirstBySkuStartingWithIgnoreCaseAndIdGreaterThanOrderBySkuDesc(String prefix, Long min);
  boolean existsBySkuOrDescriptionIsNull(String sku);
  int countByMissingName(String name);
  @Query("select p from Stock p") Product findByCustomQuery();
}
"#,
    )?;
    let e = open(dir.path())?;
    let r = e
        .call(TOOL, json!({"entity":"Stock"}), Default::default())
        .await?;
    let repo = r["items"][0]["repositories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "Lookup")
        .unwrap();
    let methods = repo["derivedQueries"].as_array().expect("derived queries");
    assert_eq!(methods.len(), 3, "{repo}");
    let q = &methods[0];
    assert_eq!(q["operation"], "find");
    assert_eq!(q["predicates"][0]["property"], "sku", "{q}");
    assert_eq!(q["predicates"][0]["column"], "item_sku");
    assert_eq!(q["predicates"][0]["operator"], "StartingWith");
    assert_eq!(q["predicates"][0]["ignoreCase"], true);
    assert_eq!(q["predicates"][1]["property"], "id");
    assert_eq!(q["predicates"][1]["operator"], "GreaterThan");
    assert_eq!(q["predicates"][1]["join"], "And");
    assert_eq!(q["orderBy"][0]["direction"], "DESC");
    assert_eq!(q["orderBy"][0]["property"], "sku");
    assert_eq!(methods[1]["predicates"][1]["join"], "Or");
    assert_eq!(methods[1]["predicates"][1]["operator"], "IsNull");
    assert_eq!(methods[2]["unresolved"], json!(["MissingName"]));
    Ok(())
}
