//! Native discovery. Redis databases expose keys, MongoDB exposes collections.
//! Loading a catalog must not materialize every document or every key's value.
use crate::{document, keyspace};
use anyhow::{Context, Result, bail, ensure};
use futures_util::TryStreamExt;
use rivo_db_core::{Dbms, Namespace, Object, Request, Schema};
use serde_json::json;
use std::collections::BTreeSet;
use std::fmt::Write;

pub async fn namespaces(req: &Request) -> Result<Vec<Namespace>> {
    req.budget.check()?;
    match req.endpoint.kind {
        Dbms::Redis => {
            let mut db = keyspace::connect(&req.endpoint, &req.login).await?;
            let mut names = BTreeSet::new();
            names.insert(if req.endpoint.database.is_empty() {
                "0".into()
            } else {
                req.endpoint.database.clone()
            });
            let info: redis::RedisResult<String> = redis::cmd("INFO")
                .arg("keyspace")
                .query_async(&mut db)
                .await;
            if let Ok(text) = info {
                for line in text.lines() {
                    if let Some((n, _)) = line.strip_prefix("db").and_then(|s| s.split_once(':'))
                        && n.parse::<u32>().is_ok()
                    {
                        names.insert(n.to_string());
                    }
                }
            }
            Ok(names
                .into_iter()
                .map(|name| Namespace::new(name, ""))
                .collect())
        }
        Dbms::Mongo => {
            let client = document::connect(&req.endpoint, &req.login).await?;
            let names = client.list_database_names().await?;
            Ok(names
                .into_iter()
                .map(|name| Namespace::new(name, ""))
                .collect())
        }
        _ => bail!("Expected a non-relational data source"),
    }
}

pub async fn introspect(req: &Request) -> Result<Schema> {
    let mut objects = Vec::new();
    match req.endpoint.kind {
        Dbms::Mongo => {
            let client = document::connect(&req.endpoint, &req.login).await?;
            let db = client.database(&req.endpoint.database);
            let mut list = db.list_collections().await?;
            while let Some(item) = list.try_next().await? {
                req.budget.check()?;
                ensure!(objects.len() < 10_000, "Too many collections to enumerate");
                let kind = if item.collection_type == mongodb::results::CollectionType::View {
                    "view"
                } else {
                    "collection"
                };
                objects.push(Object::named(kind, item.name));
            }
        }
        Dbms::Redis => {
            let mut db = keyspace::connect(&req.endpoint, &req.login).await?;
            let mut names = BTreeSet::new();
            let mut cursor = 0u64;
            let mut bytes = 0;
            loop {
                req.budget.check()?;
                let (next, keys): (u64, Vec<String>) = redis::cmd("SCAN")
                    .arg(cursor)
                    .arg("COUNT")
                    .arg(500)
                    .query_async(&mut db)
                    .await?;
                for key in keys {
                    bytes += key.len();
                    ensure!(
                        bytes < 8 * 1024 * 1024 && names.len() < 10_000,
                        "Redis catalog too large. Use SCAN with MATCH."
                    );
                    names.insert(key);
                }
                cursor = next;
                if cursor == 0 {
                    break;
                }
            }
            objects.extend(names.into_iter().map(|name| Object::named("key", name)));
        }
        _ => bail!("Expected a non-relational data source"),
    }
    Schema::new(objects)
}

async fn redis_type(req: &Request, name: &str) -> Result<String> {
    let mut db = keyspace::connect(&req.endpoint, &req.login).await?;
    Ok(redis::cmd("TYPE").arg(name).query_async(&mut db).await?)
}

pub async fn preview(req: &Request, name: &str) -> Result<String> {
    if req.endpoint.kind == Dbms::Mongo {
        return Ok(json!({"find":name,"filter":{},"limit":10000}).to_string());
    }
    let kind = redis_type(req, name).await?;
    let cmd = match kind.as_str() {
        "string" => json!(["GET", name]),
        "hash" => json!(["HGETALL", name]),
        "list" => json!(["LRANGE", name, "0", "9999"]),
        "set" => json!(["SMEMBERS", name]),
        "zset" => json!(["ZRANGE", name, "0", "9999", "WITHSCORES"]),
        "stream" => json!(["XRANGE", name, "-", "+", "COUNT", "10000"]),
        "none" => bail!("Redis key no longer exists"),
        _ => bail!("Unsupported Redis type {kind}"),
    };
    Ok(cmd.to_string())
}

pub async fn describe(req: &Request, obj: &Object) -> Result<String> {
    let mut description = obj.definition();
    if req.endpoint.kind == Dbms::Redis {
        let kind = redis_type(req, &obj.name).await?;
        write!(description, "\n  type {kind}")?;
        if kind == "hash" {
            let mut db = keyspace::connect(&req.endpoint, &req.login).await?;
            let (_, fields): (u64, Vec<Vec<u8>>) = redis::cmd("HSCAN")
                .arg(&obj.name)
                .arg(0)
                .arg("COUNT")
                .arg(100)
                .query_async(&mut db)
                .await?;
            description.push_str("\n  sampled fields");
            for pair in fields.as_chunks::<2>().0.iter().take(100) {
                write!(description, "\n    {}", String::from_utf8_lossy(&pair[0]))?;
            }
        }
    } else {
        let mut sample = req.clone();
        sample.text = json!({"find":obj.name,"filter":{},"limit":20}).to_string();
        let table = document::execute(&sample)
            .await
            .context("Cannot sample collection fields")?;
        description.push_str("\n  sampled fields");
        for c in &table.columns {
            write!(description, "\n    {} {}", c.name, c.type_name)?;
        }
        if obj.kind == "collection" {
            sample.text = json!({"listIndexes":obj.name}).to_string();
            let table = document::execute(&sample).await?;
            let index = table.columns.iter().position(|f| f.name == "name");
            let key = table.columns.iter().position(|f| f.name == "key");
            if let (Some(i), Some(k)) = (index, key) {
                description.push_str("\n  indexes");
                for item in table.rows {
                    write!(
                        description,
                        "\n    {} {}",
                        item[i].as_deref().unwrap_or_default(),
                        item[k].as_deref().unwrap_or_default()
                    )?;
                }
            }
        }
    }
    ensure!(
        description.len() <= 1024 * 1024,
        "Object description exceeds 1 MiB"
    );
    Ok(description)
}
