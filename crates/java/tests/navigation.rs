use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_java::{Direction, Index, Resolver};
use std::fs;

#[test]
fn interface_overrides_and_qualified_usages_keep_overloads_separate() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Api.java"),
        r#"package x;
interface Api<T> { int count(T item); }
class C implements Api<String> {
 public int count(String name) { return name.length(); }
 public int count(int n) { return n; }
}
class Later extends C {
 public int count(String item) { return super.count(item); }
}
class Use {
 int call(Api<String> api, C c) { return api.count("x") + c.count(1) + c.count("ok") + c.count("z"); }
}
"#,
    )?;
    let budget = Budget::seconds(5);
    let db = Index::new(Project::open(dir.path())?).snapshot(&budget)?;
    let mut resolver = Resolver::new(&db);
    let method = db.lookup("x.Api.count(T)")?;
    let c = db.lookup("x.C.count(String)")?;
    let later = db.lookup("x.Later.count(String)")?;
    let caller = db.lookup("x.Use.call")?;
    let impls = resolver.implementations(method, &budget)?;
    assert_eq!(impls, [c, later]);
    assert_eq!(
        resolver.implementations(db.lookup("x.Api")?, &budget)?,
        [db.lookup("C")?, db.lookup("Later")?]
    );
    let matches = resolver.usages(c.into(), &budget)?;
    assert_eq!(matches.references.len(), 3);
    assert_eq!(resolver.usages(method.into(), &budget)?.references.len(), 1);
    let calls = resolver.calls(c, Direction::Incoming, &budget)?;
    assert_eq!(calls[&later].len(), 1);
    assert_eq!(calls[&caller].len(), 2);
    assert_eq!(
        resolver.calls(caller, Direction::Outgoing, &budget)?.len(),
        3
    );
    Ok(())
}
