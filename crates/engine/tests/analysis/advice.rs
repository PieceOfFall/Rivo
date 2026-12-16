use super::spring::open;
use anyhow::Result;
use serde_json::json;
use std::fs;

const TOOL: &str = "trace_spring_advice";

fn sample() -> Result<tempfile::TempDir> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Orders.java"),
        r#"package shop;
import org.springframework.stereotype.*;
import org.springframework.web.bind.annotation.*;
import org.springframework.transaction.annotation.Transactional;
import org.springframework.security.access.prepost.PreAuthorize;
import org.aspectj.lang.annotation.*;
import org.springframework.core.annotation.Order;
@interface Audit {}
@interface Admin {}
@Service @Transactional(readOnly=true)
class Orders {
    @Audit @PreAuthorize("hasRole('seller')")
    @Transactional(readOnly=false)
    public String save(int id){return "ok";}
    public String save(String id){return "other";}
    public String reload(int id){return this.save(id);}
    @Audit private void internal(){}
}
@Aspect @Component @Order(5)
class AuditTrail {
    @Pointcut("@annotation(shop.Audit)" + " || @within(shop.Admin)") void requiresAudit(){}
    @Around("requiresAudit() && execution(public * shop..Orders.*(..))")
    Object record(){return null;}
    @Before("@annotation(flag)") void check(Audit flag){}
    @AfterReturning(pointcut="execution(* shop.Orders.save(int))") void succeeded(){}
    @AfterThrowing("within(shop..*) && !@annotation(shop.Audit)") void error(){}
    @Before("args(account)") void dynamic(Object account){}
}
@RestController class Web {
    private Orders orders;
    @PostMapping("/save") String post(int id){return orders.save(id);}
}"#,
    )?;
    Ok(dir)
}

#[tokio::test]
async fn named_and_bound_pointcuts_trace_only_matching_overloads_and_class_defaults() -> Result<()>
{
    let dir = sample()?;
    let e = open(dir.path())?;
    let r = e
        .call(
            TOOL,
            json!({"symbolFqn":"shop.Orders.save(int)"}),
            Default::default(),
        )
        .await?;
    let row = &r["items"][0];
    assert_eq!(row["target"]["symbol"], "shop.Orders.save(int)", "{r}");
    let advice = row["advice"].as_array().unwrap();
    assert_eq!(advice.len(), 3, "{r}");
    let around = advice.iter().find(|v| v["kind"] == "Around").unwrap();
    assert_eq!(around["method"]["symbol"], "shop.AuditTrail.record()");
    assert_eq!(around["order"], 5);
    assert!(advice.iter().any(|v| v["method"]["name"] == "check"));
    assert!(advice.iter().any(|v| v["method"]["name"] == "succeeded"));
    assert!(
        r["unsupported"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["method"]["name"] == "dynamic")
    );
    let policies = row["policies"].as_array().unwrap();
    assert_eq!(policies.len(), 2);
    let tx = policies
        .iter()
        .find(|p| p["kind"] == "Transactional")
        .unwrap();
    assert_eq!(tx["scope"], "method");
    assert_eq!(tx["readOnly"], false);
    assert!(policies.iter().any(|p| p["kind"] == "PreAuthorize"));
    let other = e
        .call(
            TOOL,
            json!({"symbolFqn":"shop.Orders.save(String)"}),
            Default::default(),
        )
        .await?;
    let row = &other["items"][0];
    assert_eq!(row["advice"].as_array().unwrap().len(), 1, "{other}");
    assert_eq!(row["advice"][0]["method"]["name"], "error");
    assert_eq!(row["policies"][0]["scope"], "type");
    assert_eq!(row["policies"][0]["readOnly"], true);
    Ok(())
}

#[tokio::test]
async fn spring_proxy_limits_and_reverse_lookup_preserve_evidence() -> Result<()> {
    let dir = sample()?;
    let e = open(dir.path())?;
    let r = e
        .call(
            TOOL,
            json!({"adviceFqn":"shop.AuditTrail.check(Audit)"}),
            Default::default(),
        )
        .await?;
    let items = r["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{r}");
    let private = items
        .iter()
        .find(|v| v["target"]["name"] == "internal")
        .unwrap();
    assert!(
        private["proxyLimitations"]
            .as_array()
            .unwrap()
            .contains(&json!("private"))
    );
    let save = items
        .iter()
        .find(|v| v["target"]["name"] == "save")
        .unwrap();
    assert_eq!(
        save["selfInvocations"][0]["caller"],
        "shop.Orders.reload(int)"
    );
    for args in [
        json!({}),
        json!({"adviceFqn":"shop.Orders.reload(int)"}),
        json!({"symbolFqn":"shop.Orders","limit":0}),
    ] {
        assert!(e.call(TOOL, args, Default::default()).await.is_err());
    }
    Ok(())
}

#[tokio::test]
async fn http_trace_can_show_source_advice_without_treating_dynamic_calls_as_certain() -> Result<()>
{
    let dir = sample()?;
    let e = open(dir.path())?;
    let r = e
        .call(
            "trace_http_endpoint",
            json!({"path":"/save","includeAdvice":true}),
            Default::default(),
        )
        .await?;
    let row = &r["items"][0];
    let advice = row["interceptors"]
        .as_array()
        .expect("interceptors")
        .iter()
        .find(|a| a["target"]["name"] == "save")
        .unwrap();
    assert_eq!(advice["advice"].as_array().unwrap().len(), 3, "{r}");
    assert_eq!(advice["policies"].as_array().unwrap().len(), 2);
    Ok(())
}
