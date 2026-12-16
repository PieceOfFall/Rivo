use super::spring::open;
use anyhow::Result;
use serde_json::json;
use std::fs;

#[tokio::test]
async fn spring_8_trace_uses_the_injected_service_and_the_correct_mapper_namespace() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(
        root.join("Http.java"),
        r#"package sample;
import org.springframework.web.bind.annotation.*;
import org.springframework.stereotype.Service;
import org.springframework.beans.factory.annotation.*;
import org.apache.ibatis.annotations.Mapper;
@RestController @RequestMapping(path={"/shop","/v1"})
class Api {
    @Autowired @Qualifier("db") Catalog catalog;
    @GetMapping(value="/items/{code:\\d+}", produces="application/json")
    public String item(@PathVariable("code") int id, @RequestParam(required=false) String lang){
        return catalog.load(id);
    }
    @PostMapping("/items") public void save(@RequestBody String data){}
}
interface Catalog { String load(int id); }
@Service("db") class Database implements Catalog {
    @Autowired StoreMapper mapper;
    public String load(int id){ return mapper.get(id); }
}
@Service("test") class Fake implements Catalog {
    public String load(int id){ return "no"; }
}
@Mapper interface StoreMapper { String get(int id); }
"#,
    )?;
    fs::write(
        root.join("StoreMapper.xml"),
        r#"<mapper namespace="sample.StoreMapper">
<sql id="fields">id, title</sql>
<select id="get">select <include refid="fields"/> from shop_item where id=#{id} <if test="active != null">and active=1</if></select>
</mapper>"#,
    )?;
    fs::write(
        root.join("Other.xml"),
        r#"<mapper namespace="wrong.StoreMapper"><select id="get">select * from wrong_table</select></mapper>"#,
    )?;
    let e = open(root)?;
    let query = json!({"httpMethod":"get","path":"/shop/items/42?lang=en"});
    let r = e
        .call("trace_http_endpoint", query.clone(), Default::default())
        .await?;
    assert_eq!(r["total"], 1, "{r}");
    let item = &r["items"][0];
    assert_eq!(item["handler"]["symbol"], "sample.Api.item(int,String)");
    assert_eq!(item["parameters"][0]["name"], "code");
    assert_eq!(item["parameters"][0]["binding"], "PathVariable");
    assert_eq!(item["parameters"][1]["required"], false);
    assert_eq!(item["produces"], json!(["application/json"]));
    let graph = item["calls"].to_string();
    assert!(
        graph.contains("sample.Database.load(int)") && !graph.contains("sample.Fake.load"),
        "{r}"
    );
    let sql = &item["sql"][0];
    assert_eq!(sql["symbol"], "sample.StoreMapper.get(int)");
    assert_eq!(sql["filePath"], "StoreMapper.xml");
    assert_eq!(sql["line"], 3);
    assert!(
        sql["text"]
            .as_str()
            .unwrap()
            .contains("id, title from shop_item")
    );
    assert_eq!(sql["dynamic"], true);
    assert!(!r.to_string().contains("wrong_table"));
    for path in ["/shop/items/abc", "/shop/items/", "/shop/items/2/more"] {
        let no = e
            .call(
                "trace_http_endpoint",
                json!({"path":path,"httpMethod":"GET"}),
                Default::default(),
            )
            .await?;
        assert_eq!(no["total"], 0, "{no}");
    }
    let alternate = e
        .call(
            "trace_http_endpoint",
            json!({"symbolFqn":"sample.Api.item","depth":0}),
            Default::default(),
        )
        .await?;
    assert_eq!(alternate["total"], 2);
    assert_eq!(alternate["items"][0]["calls"], json!([]));
    let trimmed = e
        .call(
            "trace_http_endpoint",
            json!({"path":"/v1/items/5","maxNodes":1}),
            Default::default(),
        )
        .await?;
    assert_eq!(trimmed["items"][0]["truncated"], true);
    // Resource changes do not invalidate code symbols. They must still be visible.
    fs::write(
        root.join("StoreMapper.xml"),
        r#"<mapper namespace="sample.StoreMapper"><select id="get">select title from renamed_items</select></mapper>"#,
    )?;
    let updated = e
        .call("trace_http_endpoint", query, Default::default())
        .await?;
    assert!(
        updated["items"][0]["sql"][0]["text"]
            .as_str()
            .unwrap()
            .contains("renamed_items")
    );
    Ok(())
}

#[tokio::test]
async fn inherited_request_mapping_kotlin_paths_and_feign_are_distinguished() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Api.java"),
        r#"package app;
import org.springframework.web.bind.annotation.*;
import org.springframework.cloud.openfeign.FeignClient;
import org.springframework.beans.factory.annotation.Autowired;
interface Contract {
    @RequestMapping(value="/hello",method={RequestMethod.GET,RequestMethod.HEAD})
    String say();
}
@FeignClient(name="users",path="/people") interface Users {
    @GetMapping("/current") String current();
}
@RestController class Greeter implements Contract {
    @Autowired Users users;
    @Override public String say(){return users.current();}
}
"#,
    )?;
    fs::write(
        dir.path().join("Mixed.kt"),
        r#"package app
import org.springframework.web.bind.annotation.*
@RestController
@RequestMapping("/kotlin")
class Mixed {
    @GetMapping(path=["/one","/two"])
    fun one() : String = "ok"
}
"#,
    )?;
    let e = open(dir.path())?;
    let all = e
        .call("trace_http_endpoint", json!({}), Default::default())
        .await?;
    assert_eq!(all["total"], 4, "{all}");
    let r = e
        .call(
            "trace_http_endpoint",
            json!({"path":"/hello","httpMethod":"HEAD"}),
            Default::default(),
        )
        .await?;
    let item = &r["items"][0];
    assert_eq!(item["handler"]["symbol"], "app.Greeter.say()");
    assert_eq!(item["clients"][0]["service"], "users");
    assert_eq!(item["clients"][0]["path"], "/people/current");
    let kt = e
        .call(
            "trace_http_endpoint",
            json!({"path":"/kotlin/two"}),
            Default::default(),
        )
        .await?;
    assert_eq!(kt["items"][0]["handler"]["filePath"], "Mixed.kt");
    Ok(())
}

#[tokio::test]
async fn concrete_requests_prefer_literal_paths_and_keep_same_specificity_ambiguity() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Api.java"),
        r#"package lab;
import org.springframework.web.bind.annotation.*;
@RestController @RequestMapping("/account")
class Api {
  @GetMapping("/list") void list(){}
  @GetMapping("/{id}") void account(){}
  @GetMapping("/{user}") void alias(){}
  @GetMapping("/**") void any(){}
}
"#,
    )?;
    let e = open(dir.path())?;
    for (path, count) in [
        ("/account/list", 1),
        ("/account/17", 2),
        ("/account/17/details", 1),
    ] {
        let r = e
            .call(
                "trace_http_endpoint",
                json!({"path":path,"httpMethod":"GET"}),
                Default::default(),
            )
            .await?;
        assert_eq!(r["total"], count, "{r}");
        if path.ends_with("list") {
            assert_eq!(r["items"][0]["handler"]["symbol"], "lab.Api.list()");
            assert_eq!(r["lessSpecificMatches"], 3);
        }
    }
    Ok(())
}
