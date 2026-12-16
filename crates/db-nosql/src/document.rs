use anyhow::Result;
use mongodb::{
    Client,
    bson::doc,
    options::{ClientOptions, Credential},
};
use rivo_db_core::{Endpoint, Login};
use std::time::Duration;

pub(super) async fn connect(e: &Endpoint, l: &Login) -> Result<Client> {
    let url = format!(
        "mongodb://{}/?directConnection=true&tls={}",
        e.server(),
        e.tls
    );
    let mut options = ClientOptions::parse(&url).await?;
    options.app_name = Some("Rivo".into());
    options.server_selection_timeout = Some(Duration::from_secs(8));
    options.connect_timeout = Some(Duration::from_secs(6));
    options.max_pool_size = Some(2);
    options.retry_writes = Some(false);
    if !l.is_empty() {
        let mut credentials = Credential::default();
        credentials.username = Some(l.user().to_owned());
        credentials.password = Some(l.password().to_owned());
        credentials.source = e
            .auth_source
            .clone()
            .or_else(|| (!e.database.is_empty()).then(|| e.database.clone()));
        options.credential = Some(credentials);
    }
    Ok(Client::with_options(options)?)
}

pub(super) async fn version(e: &Endpoint, l: &Login) -> Result<String> {
    let client = connect(e, l).await?;
    let admin = client.database("admin");
    admin.run_command(doc! {"ping":1}).await?;
    let build = admin.run_command(doc! {"buildInfo":1}).await;
    Ok(build
        .ok()
        .as_ref()
        .and_then(|r| r.get_str("version").ok())
        .unwrap_or("ping succeeded")
        .to_owned())
}

use anyhow::{Context, ensure};
use futures_util::TryStreamExt;
use mongodb::bson::{Bson, Document};
use rivo_db_core::{Column, Request, Table};
use std::collections::HashMap;

fn safe(b: &Bson) -> bool {
    match b {
        Bson::Document(doc) => doc.iter().all(|(k, v)| {
            !matches!(
                k.as_str(),
                "$out"
                    | "$merge"
                    | "$where"
                    | "$function"
                    | "$accumulator"
                    | "$eval"
                    | "$currentOp"
                    | "$listSessions"
                    | "$changeStream"
                    | "$collStats"
            ) && safe(v)
        }),
        Bson::Array(a) => a.iter().all(safe),
        Bson::JavaScriptCode(_) | Bson::JavaScriptCodeWithScope(_) => false,
        _ => true,
    }
}

fn command(req: &Request) -> Result<(Document, bool, bool)> {
    let mut doc: Document = serde_json::from_str(&req.text)
        .context("Unsupported MongoDB input. Use a JSON command document")?;
    let names = [
        "find",
        "aggregate",
        "count",
        "distinct",
        "listCollections",
        "listIndexes",
        "collStats",
        "insert",
        "update",
        "delete",
    ];
    let mut keys = names.iter().filter(|k| doc.contains_key(**k));
    let key = *keys.next().context("Unsupported MongoDB command")?;
    ensure!(keys.next().is_none(), "Send a single MongoDB command");
    let read = !matches!(key, "insert" | "update" | "delete");
    ensure!(read || !req.read_only, "MongoDB connection is read-only");
    ensure!(
        doc.iter().all(|(k, v)| !matches!(
            k.as_str(),
            "$db"
                | "writeConcern"
                | "lsid"
                | "txnNumber"
                | "autocommit"
                | "bypassDocumentValidation"
                | "startTransaction"
        ) && safe(v)),
        "Unsupported MongoDB command option or stage"
    );
    let mut normalized = Document::new();
    normalized.insert(key, doc.remove(key).unwrap());
    if key == "aggregate" {
        doc.insert("cursor", doc! {});
    }
    if matches!(key, "find" | "aggregate" | "count" | "distinct") {
        doc.insert(
            "maxTimeMS",
            req.budget.remaining().as_millis().clamp(1, 3_600_000) as i64,
        );
    }
    normalized.extend(doc);
    Ok((
        normalized,
        read,
        matches!(
            key,
            "find" | "aggregate" | "listCollections" | "listIndexes"
        ),
    ))
}

struct Rows {
    columns: HashMap<String, usize>,
    table: Table,
}
impl Rows {
    fn push(&mut self, doc: Document) -> Result<()> {
        let mut row = vec![None; self.table.columns.len()];
        for (name, value) in doc {
            let i = if let Some(&index) = self.columns.get(&name) {
                index
            } else {
                let index = self.table.add_column(Column::new(
                    name.clone(),
                    format!("{:?}", value.element_type()),
                ))?;
                self.columns.insert(name, index);
                row.push(None);
                index
            };
            row[i] = match value {
                Bson::Null => None,
                Bson::String(s) => Some(s),
                Bson::ObjectId(id) => Some(id.to_hex()),
                other => Some(serde_json::to_string(&other)?),
            };
        }
        self.table.push(row)
    }
}

pub(super) async fn execute(req: &Request) -> Result<Table> {
    let (cmd, read, cursor) = command(req)?;
    let name = &req.endpoint.database;
    ensure!(!name.is_empty(), "Specify a MongoDB database");
    let client = connect(&req.endpoint, &req.login).await?;
    let db = client.database(name);
    req.budget.check()?;
    let mut rows = Rows {
        columns: HashMap::new(),
        table: Table::new(vec![])?,
    };
    rows.table.read_only = read;
    if cursor {
        let mut result = db.run_cursor_command(cmd).await?;
        while let Some(doc) = result.try_next().await? {
            req.budget.check()?;
            rows.push(doc)?;
        }
    } else {
        let mut result = db.run_command(cmd).await?;
        ensure!(
            !result.contains_key("writeErrors") && !result.contains_key("writeConcernError"),
            "MongoDB reported write errors. Check the target before retrying."
        );
        result.remove("$clusterTime");
        result.remove("operationTime");
        rows.push(result)?;
    }
    Ok(rows.table)
}
