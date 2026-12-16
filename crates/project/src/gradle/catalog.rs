use anyhow::Result;
use std::collections::BTreeMap;
use toml::Value;
pub type Catalog = BTreeMap<String, String>;
pub(super) fn read(input: &str) -> Result<Catalog> {
    let table = toml::from_str::<Value>(input)?;
    let mut catalog = Catalog::new();
    if let Some(libs) = table.get("libraries").and_then(Value::as_table) {
        for (name, decl) in libs {
            let key = format!("libs.{}", name.replace(['-', '_'], "."));
            if let Some(coord) = decl.as_str() {
                catalog.insert(key, coord.into());
                continue;
            }
            let base = decl
                .get("module")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| {
                    Some(format!(
                        "{}:{}",
                        decl.get("group")?.as_str()?,
                        decl.get("name")?.as_str()?
                    ))
                });
            let Some(mut full) = base else { continue };
            if let Some(ver) = decl.get("version")
                && let Some(version) = ver.as_str().or_else(|| {
                    table
                        .get("versions")?
                        .get(ver.get("ref")?.as_str()?)?
                        .as_str()
                })
            {
                full.push(':');
                full.push_str(version);
            }
            catalog.insert(key, full);
        }
    }
    Ok(catalog)
}
