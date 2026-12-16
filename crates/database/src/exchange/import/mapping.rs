use super::{Import, conversion::Conversion};
use anyhow::{Context, Result, ensure};
use rivo_core::Budget;
use rivo_db_core::{Column, Dbms, Field, Object, Table};
use rivo_db_sql::import::Batch;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

struct Pair<'a> {
    source: usize,
    target: &'a Field,
    conversion: Conversion,
}
pub(super) struct Plan<'a> {
    table: &'a str,
    locked: bool,
    pairs: Vec<Pair<'a>>,
    pub report: Vec<Value>,
}

impl<'a> Plan<'a> {
    pub fn new(args: &Import, columns: &[Column], table: &'a Object, kind: Dbms) -> Result<Self> {
        let mut source: HashMap<_, _> = columns
            .iter()
            .enumerate()
            .map(|(i, c)| (c.name.as_str(), i))
            .collect();
        let mut target: HashMap<_, _> = table.fields.iter().map(|f| (f.name.as_str(), f)).collect();
        let mut pairs = Vec::new();
        let mut report = Vec::new();
        let mut blanks = HashSet::new();
        for name in &args.excluded_source_columns {
            ensure!(
                source.remove(name.as_str()).is_some(),
                "Unknown or duplicate exclusion: {name}"
            );
            report.push(json!({"sourceColumn":name,"targetColumn":null}));
        }
        for m in &args.column_mappings {
            let to = m
                .target_column
                .as_deref()
                .context("Use excludedSourceColumns for omitted source columns")?;
            let Some(from) = m.source_column.as_deref() else {
                ensure!(
                    target.contains_key(to) && blanks.insert(to),
                    "Unknown or duplicate target: {to}"
                );
                continue;
            };
            ensure!(!blanks.contains(to), "Duplicate target: {to}");
            let index = source
                .remove(from)
                .with_context(|| format!("Unknown, excluded or duplicate source: {from}"))?;
            let field = target
                .remove(to)
                .with_context(|| format!("Unknown or duplicate target: {to}"))?;
            ensure!(
                !field.generated,
                "Cannot insert into generated column: {to}"
            );
            let conversion =
                Conversion::new(kind, field, args.options.insert_inconvertible_as_null);
            let mut entry =
                json!({"sourceColumn":from,"targetColumn":to,"inferredTargetType":field.sql_type});
            if conversion.risky(&columns[index].type_name) {
                entry["mismatch"] = json!({"kind":"TYPE_NOT_CONVERTIBLE","level":"WARNING",
                    "sourceType":columns[index].type_name,"targetType":field.sql_type});
            }
            pairs.push(Pair {
                source: index,
                target: field,
                conversion,
            });
            report.push(entry);
        }
        ensure!(source.is_empty(), "Map or exclude every source column");
        ensure!(!pairs.is_empty(), "At least one mapped column is required");
        for field in &table.fields {
            if target.contains_key(field.name.as_str()) {
                ensure!(
                    field.nullable || field.default.is_some() || field.generated,
                    "An unmapped required column has no default: {}",
                    field.name
                );
                report.push(json!({"sourceColumn":null,"targetColumn":field.name,"inferredTargetType":field.sql_type,
                    "mismatch":{"kind":"UNMAPPED_TARGET_COLUMN","level":"WARNING"}}));
            }
        }
        Ok(Self {
            table: &table.name,
            locked: args.options.disable_constraints_and_lock_table,
            pairs,
            report,
        })
    }

    pub fn batch(&self, source: &Table, first_line: usize, budget: &Budget) -> Result<Batch> {
        let columns = self.pairs.iter().map(|p| p.target.name.clone()).collect();
        let mut rows = Vec::with_capacity(source.rows.len());
        for row in &source.rows {
            budget.check()?;
            rows.push(
                self.pairs
                    .iter()
                    .map(|p| p.conversion.value(&row[p.source]))
                    .collect(),
            );
        }
        Ok(Batch {
            table: self.table.to_owned(),
            locked: self.locked,
            columns,
            rows,
            first_line,
        })
    }
}
