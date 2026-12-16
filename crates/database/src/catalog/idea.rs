use super::{Dbms, Endpoint, Entry, MAX_CONNECTIONS, Project, Uuid};
use anyhow::{Result, ensure};

pub(super) fn read(project: &Project) -> Result<Vec<Entry>> {
    let Some(text) = project.snapshot(".idea/dataSources.xml")? else {
        return Ok(Vec::new());
    };
    ensure!(
        text.len() <= 2_097_152,
        "IDEA data source configuration is too large"
    );
    let doc = roxmltree::Document::parse(&text)?;
    let mut list = Vec::new();
    for node in doc.descendants().filter(|n| n.has_tag_name("data-source")) {
        let value = |key: &str| {
            node.children()
                .find(|n| n.has_tag_name(key))
                .and_then(|n| n.text())
        };
        let (Some(name), Some(id), Some(url)) = (
            node.attribute("name"),
            node.attribute("uuid"),
            value("jdbc-url"),
        ) else {
            continue;
        };
        if Uuid::parse_str(id).is_err() || name.len() > 256 || name.is_empty() {
            continue;
        }
        let Some((ep, _)) = [
            Dbms::Postgres,
            Dbms::MySql,
            Dbms::Oracle,
            Dbms::Mongo,
            Dbms::Redis,
        ]
        .into_iter()
        .find_map(|kind| Endpoint::parse(kind, url).ok()) else {
            continue;
        };
        let read_only =
            node.attribute("read-only") == Some("true") || value("read-only") == Some("true");
        list.push(Entry {
            name: name.into(),
            id: id.into(),
            dbms: ep.kind,
            url: ep.public_url.clone(),
            read_only,
            revision: blake3::hash(ep.public_url.as_bytes()).to_hex().to_string(),
        });
        ensure!(list.len() <= MAX_CONNECTIONS, "Too many IDEA data sources");
    }
    Ok(list)
}
