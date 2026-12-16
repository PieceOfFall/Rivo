//! Metadata and credentials have distinct lifetimes. The catalog can be
//! reopened by the CLI. Inline credentials only live in this server process.
mod idea;
mod secrets;
use anyhow::{Context, Result, ensure};
use parking_lot::Mutex;
use rivo_core::Project;
use rivo_db_core::{Dbms, Endpoint, Login};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::Write,
};
use uuid::Uuid;

const UNKNOWN: &str = "Couldn't find connection with specified id";
const MAX_CONNECTIONS: usize = 128;

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    id: String,
    name: String,
    dbms: Dbms,
    url: String,
    read_only: bool,
    #[serde(default)]
    revision: String,
}

#[derive(Clone)]
pub struct Connection {
    pub id: String,
    pub name: String,
    pub endpoint: Endpoint,
    pub login: Login,
    pub read_only: bool,
    pub revision: String,
}

pub struct Catalog {
    project: Project,
    logins: Mutex<HashMap<String, (String, Login)>>,
}

impl Catalog {
    pub fn new(project: Project) -> Self {
        Self {
            project,
            logins: Mutex::default(),
        }
    }

    fn entries(&self) -> Result<Vec<Entry>> {
        let path = self.project.cache_dir()?.join("data-sources.json");
        let mut entries: Vec<Entry> = match fs::symlink_metadata(&path) {
            Ok(m) => {
                ensure!(
                    m.is_file() && m.len() <= 2_097_152,
                    "Invalid database catalog"
                );
                serde_json::from_reader(File::open(path)?)
                    .context("Cannot read database catalog")?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        for entry in idea::read(&self.project)? {
            if !entries
                .iter()
                .any(|r| r.id == entry.id || r.name == entry.name)
            {
                entries.push(entry);
            }
        }
        ensure!(
            entries.len() <= MAX_CONNECTIONS,
            "Too many database connections"
        );
        for entry in &entries {
            let (ep, login) = Endpoint::parse(entry.dbms, &entry.url)?;
            ensure!(
                login.is_empty() && ep.public_url == entry.url,
                "Invalid database catalog URL"
            );
        }
        Ok(entries)
    }

    pub fn list(&self, write: bool) -> Result<Value> {
        let connections = self
            .entries()?
            .into_iter()
            .map(|r| {
                json!({
                    "id":r.id,"name":r.name,"dbms":r.dbms,"driverName":r.dbms.name(),
                    "isDDL":false,"readOnly":r.read_only||!write,"jdbcUrl":r.url
                })
            })
            .collect::<Vec<_>>();
        Ok(json!({"connections":connections}))
    }

    /// Re-read the registry after taking the interprocess writer lock. An edit
    /// changes the revision even when only the credentials were changed.
    pub fn configure(
        &self,
        name: Option<&str>,
        id: Option<&str>,
        kind: Dbms,
        raw: &str,
    ) -> Result<String> {
        let (endpoint, login) = Endpoint::parse(kind, raw)?;
        let dir = self.project.cache_dir()?;
        let _lock = rivo_core::ExclusiveLock::open_or_busy(
            dir.join("data-sources.lock"),
            "Database configuration is busy",
        )?;
        let mut entries = self.entries()?;
        let revision = Uuid::new_v4().to_string();
        let id = if let Some(id) = id {
            let row = entries.iter_mut().find(|r| r.id == id).context(UNKNOWN)?;
            row.dbms = kind;
            row.url = endpoint.public_url;
            row.revision = revision.clone();
            id.to_owned()
        } else {
            let name = name.context("Missing data source name")?.trim();
            ensure!(
                !name.is_empty() && name.len() <= 256 && !name.chars().any(char::is_control),
                "Invalid data source name"
            );
            ensure!(
                entries.len() < MAX_CONNECTIONS,
                "Too many database connections"
            );
            ensure!(
                !entries.iter().any(|r| r.name == name),
                "Datasource with name '{name}' already exists"
            );
            let id = Uuid::new_v4().to_string();
            entries.push(Entry {
                id: id.clone(),
                name: name.to_owned(),
                dbms: kind,
                url: endpoint.public_url,
                read_only: false,
                revision: revision.clone(),
            });
            id
        };
        let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
        serde_json::to_writer(&mut tmp, &entries)?;
        tmp.flush()?;
        tmp.as_file().sync_data()?;
        let mut secrets = self.logins.lock();
        tmp.persist(dir.join("data-sources.json"))?;
        if login.is_empty() {
            secrets.remove(&id);
        } else {
            secrets.insert(id.clone(), (revision, login));
        }
        Ok(id)
    }

    pub(crate) fn read_by_name(&self, name: &str) -> Result<Connection> {
        let row = self
            .entries()?
            .into_iter()
            .find(|r| r.name == name)
            .context("Couldn't find connection with specified name")?;
        let conn = self.resolve(&row.id, false)?;
        ensure!(
            conn.name == name && conn.revision == row.revision,
            "Connection changed"
        );
        Ok(conn)
    }

    pub fn resolve(&self, id: &str, write: bool) -> Result<Connection> {
        let row = self
            .entries()?
            .into_iter()
            .find(|r| r.id == id)
            .context(UNKNOWN)?;
        let (endpoint, _) = Endpoint::parse(row.dbms, &row.url)?;
        let inline = self
            .logins
            .lock()
            .get(id)
            .filter(|(rev, _)| rev == &row.revision)
            .map(|(_, l)| l.clone());
        let login = match inline {
            Some(l) => l,
            None => secrets::read(&self.project, &row)?,
        };
        Ok(Connection {
            id: row.id,
            name: row.name,
            endpoint,
            login,
            read_only: row.read_only || !write,
            revision: row.revision,
        })
    }
}
