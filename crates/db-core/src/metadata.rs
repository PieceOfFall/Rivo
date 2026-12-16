//! Introspected names are used for both descriptions and validated previews.
use anyhow::{Result, ensure};
use serde::Serialize;
use std::fmt::Write;

#[derive(Clone, Hash, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Namespace {
    pub database_name: String,
    pub schema_name: String,
}

impl Namespace {
    pub fn new(database: impl Into<String>, schema: impl Into<String>) -> Self {
        Self {
            database_name: database.into(),
            schema_name: schema.into(),
        }
    }
}

#[derive(Clone)]
pub struct Field {
    pub name: String,
    pub sql_type: String,
    pub nullable: bool,
    pub default: Option<String>,
    pub generated: bool,
}

#[derive(Default)]
pub struct Object {
    pub name: String,
    pub kind: String,
    pub fields: Vec<Field>,
    pub constraints: Vec<String>,
    pub indexes: Vec<String>,
    pub notes: String,
}

impl Object {
    pub fn named(kind: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind: kind.into(),
            ..Self::default()
        }
    }
    pub fn tabular(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "table" | "view" | "materialized-view" | "foreign-table" | "collection" | "key"
        )
    }
    pub fn definition(&self) -> String {
        let mut s = format!("{} {}", self.kind, self.name);
        if !self.notes.is_empty() {
            let _ = write!(s, "\n  {}", self.notes);
        }
        if !self.fields.is_empty() {
            s.push_str("\n  columns");
        }
        for c in &self.fields {
            let _ = write!(s, "\n    {} {}", c.name, c.sql_type);
            if !c.nullable {
                s.push_str(" NOT NULL");
            }
            if let Some(v) = &c.default {
                let _ = write!(s, " DEFAULT {v}");
            }
            if c.generated {
                s.push_str(" GENERATED");
            }
        }
        for (label, entries) in [
            ("constraints", &self.constraints),
            ("indexes", &self.indexes),
        ] {
            if !entries.is_empty() {
                let _ = write!(s, "\n  {label}");
            }
            for entry in entries {
                let _ = write!(s, "\n    {entry}");
            }
        }
        s
    }
}

pub struct Schema {
    pub objects: Vec<Object>,
    pub size: usize,
}

impl Schema {
    pub fn new(mut objects: Vec<Object>) -> Result<Self> {
        ensure!(objects.len() <= 10_000, "Schema exceeds 10000 objects");
        let size = objects
            .iter()
            .map(|o| {
                size_of::<Object>() + o.definition().len() + o.fields.len() * size_of::<Field>()
            })
            .sum::<usize>();
        ensure!(size <= 24 * 1024 * 1024, "Schema metadata exceeds 24 MiB");
        objects.sort_by(|a, b| (&a.name, &a.kind).cmp(&(&b.name, &b.kind)));
        Ok(Self { objects, size })
    }
}
