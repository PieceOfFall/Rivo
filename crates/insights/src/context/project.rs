//! A project map with source evidence. No wrapper, class loader or container.
use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_framework::spring::Spring;
use rivo_java::{Snapshot, SymbolId};
use rivo_project::ProjectModel;
use rivo_syntax::Lang;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Default)]
struct Counts {
    source: usize,
    tests: usize,
    methods: usize,
    packages: BTreeSet<String>,
}

const FRAMEWORKS: &[(&str, &str)] = &[
    ("org.springframework.boot.", "Spring Boot"),
    ("org.springframework.web.", "Spring Web"),
    ("org.springframework.cloud.openfeign.", "OpenFeign"),
    ("org.springframework.cloud.", "Spring Cloud"),
    ("org.springframework.data.", "Spring Data"),
    ("org.springframework.aop.", "Spring AOP"),
    ("org.aspectj.", "AspectJ"),
    ("org.springframework.", "Spring"),
    ("org.apache.ibatis.", "MyBatis"),
    ("org.mybatis.", "MyBatis"),
    ("com.baomidou.mybatisplus.", "MyBatis-Plus"),
    ("jakarta.persistence.", "Jakarta Persistence"),
    ("javax.persistence.", "JPA"),
    ("org.hibernate.", "Hibernate"),
    ("lombok.", "Lombok"),
    ("org.mapstruct.", "MapStruct"),
    ("org.junit.jupiter.", "JUnit Jupiter"),
    ("org.junit.", "JUnit"),
    ("org.testng.", "TestNG"),
    ("io.kotest.", "Kotest"),
    ("io.micronaut.", "Micronaut"),
    ("io.quarkus.", "Quarkus"),
    ("io.netty.", "Netty"),
    ("jakarta.ws.rs.", "Jakarta REST"),
    ("javax.ws.rs.", "JAX-RS"),
];

pub fn project(
    model: &ProjectModel,
    db: &Snapshot,
    spring: &Spring,
    module: Option<&str>,
    limit: usize,
    budget: &Budget,
) -> Result<Value> {
    ensure!((1..=250).contains(&limit), "limit must be in 1..=250");
    let selected = module.map(|n| model.by_name(n)).transpose()?;
    let mut totals = BTreeMap::<&str, Counts>::new();
    let mut evidence = BTreeMap::<&str, Vec<Value>>::new();
    let mut main = Vec::new();
    let (mut java, mut kotlin, mut entries, mut test_methods, mut errors) = (0, 0, 0, 0, 0);
    let mut included = BTreeSet::new();
    let sdk = rivo_toolchain::jdk::java_home().and_then(|h| rivo_toolchain::jdk::major(&h));
    for (n, file) in db.files.iter().enumerate() {
        budget.check()?;
        let path = Path::new(&file.path);
        let Some(owner) = model.module_for(path) else {
            continue;
        };
        if selected.is_some_and(|m| m.dir != owner.dir) {
            continue;
        }
        let file_id = n as u32;
        let level = owner
            .java_version
            .as_deref()
            .and_then(rivo_toolchain::jdk::version)
            .or(sdk);
        included.insert(file_id);
        let counter = totals.entry(&owner.dir).or_default();
        let is_test = owner.is_test_path(path);
        if is_test {
            counter.tests += 1;
        } else {
            counter.source += 1;
        }
        match file.unit.lang {
            Lang::Java => java += 1,
            Lang::Kotlin => kotlin += 1,
        }
        counter.packages.insert(file.unit.package.clone());
        errors += file.unit.diagnostics.len();
        for import in &file.unit.imports {
            let Some((_, framework)) = FRAMEWORKS
                .iter()
                .find(|(prefix, _)| import.path.starts_with(prefix))
            else {
                continue;
            };
            let examples = evidence.entry(framework).or_default();
            if examples.len() < 3 && examples.last().is_none_or(|v| v["filePath"] != file.path) {
                examples
                    .push(json!({"filePath":file.path,"line":import.at.line,"import":import.path}));
            }
        }
        for (local, symbol) in file.unit.symbols.iter().enumerate() {
            if rivo_run::is_test(symbol) {
                test_methods += 1;
                counter.methods += 1;
            }
            if !is_test && rivo_run::is_main(symbol, file.unit.lang, level) {
                entries += 1;
                if main.len() < limit {
                    let mut item = db.describe(SymbolId {
                        file: file_id,
                        local: local as u32,
                    });
                    item["module"] = json!(owner.name);
                    main.push(item);
                }
            }
        }
    }
    let modules = model
        .modules
        .iter()
        .filter(|m| selected.is_none_or(|s| s.dir == m.dir))
        .collect::<Vec<_>>();
    let rows=modules.iter().take(limit).map(|m|{
        let c=totals.entry(&m.dir).or_default();
        json!({"name":m.name,"directory":m.dir,"buildFile":m.build_file,"javaVersion":m.java_version,
            "dependencies":m.dependencies.len(),"requires":m.requires.iter().take(limit).collect::<Vec<_>>(),
            "sourceFiles":c.source,"testFiles":c.tests,"testMethods":c.methods,"packages":c.packages.len()})
    }).collect::<Vec<_>>();
    let frameworks = evidence
        .into_iter()
        .map(|(name, items)| json!({"name":name,"evidence":items}))
        .collect::<Vec<_>>();
    let routes = spring
        .routes
        .iter()
        .filter(|r| included.contains(&r.handler.file))
        .count();
    let beans = spring
        .beans
        .iter()
        .filter(|b| included.contains(&b.id.file))
        .count();
    let clients = spring
        .clients
        .keys()
        .filter(|id| included.contains(&id.file))
        .count();
    let warnings = model
        .warnings
        .iter()
        .chain(&db.stats.warnings)
        .take(50)
        .collect::<Vec<_>>();
    let report = json!({"system":model.system,"moduleCount":modules.len(),"modules":rows,
        "languages":{"java":java,"kotlin":kotlin},"testMethods":test_methods,"syntaxErrors":errors,
        "entryPoints":main,"entryPointCount":entries,"frameworks":frameworks,"springBeans":beans,
        "httpEndpoints":routes,"clientMethods":clients,"warnings":warnings,
        "truncated":entries>limit || modules.len()>limit || modules.iter().any(|m|m.requires.len()>limit)});
    ensure!(
        serde_json::to_vec(&report)?.len() <= 2 * 1024 * 1024,
        "Use a smaller limit or specify a module"
    );
    Ok(report)
}
