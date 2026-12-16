use super::{FieldRead, Memory};
use crate::vm::{Vm, type_name};
use anyhow::{Context, Result, bail, ensure};
use rivo_jdwp::Value;
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;

impl Memory {
    pub(super) fn type_hints(vm: &mut Vm, class: u64) -> Result<Json> {
        let mut fields = if vm.class_name(class)?.ends_with("[]") {
            vec![]
        } else {
            vm.field_hierarchy(class)?
        };
        fields.sort_by(|a, b| a.1.name.cmp(&b.1.name));
        let truncated = fields.len() > 128;
        let mut rows = vec![];
        for (declaring, field) in fields.into_iter().take(128) {
            rows.push(json!({"name":field.name,"typeName":type_name(&field.signature),"declaringTypeName":vm.class_name(declaring)?,"isStatic":field.is_static()}));
        }
        Ok(json!({"fieldHints":rows,"fieldHintsTruncated":truncated}))
    }

    fn field_value(&self, vm: &mut Vm, read: &FieldRead) -> Result<Value> {
        let mut value = match (&read.handle, &read.type_handle) {
            (Some(token), None) => {
                ensure!(
                    token
                        .strip_prefix('@')
                        .is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())),
                    "handle must be an object handle such as `@123`."
                );
                Some(self.resolve(token)?)
            }
            (None, Some(_)) => None,
            _ => bail!("Provide exactly one of handle and typeHandle."),
        };
        if let Some(path) = &read.field_path {
            ensure!(path.split('.').count() <= 24, "Field path too deep");
            for name in path.split('.') {
                ensure!(
                    !name.is_empty()
                        && name
                            .chars()
                            .all(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '$')),
                    "Only direct field paths are supported."
                );
                let (class, receiver) = if let Some(parent) = value {
                    let id = parent
                        .object()
                        .context("Cannot follow a field on a null or primitive value.")?;
                    (vm.wire.object_type(id)?.1, Some(id))
                } else {
                    (
                        self.resolve_type(read.type_handle.as_deref().unwrap())?,
                        None,
                    )
                };
                let label = vm.class_name(class)?;
                ensure!(
                    !label.ends_with("[]"),
                    "Field '{name}' not found in {label}."
                );
                let (declaring, field) = vm
                    .field_hierarchy(class)?
                    .into_iter()
                    .find(|(_, f)| f.name == name)
                    .with_context(|| format!("Field '{name}' not found in {label}."))?;
                value = Some(if field.is_static() {
                    vm.wire.static_fields(declaring, &[field.id])?[0]
                } else {
                    vm.wire.object_fields(
                        receiver.context("A non-static field requires an object handle.")?,
                        &[field.id],
                    )?[0]
                });
            }
        }
        value.context("Static reads require a fieldPath.")
    }
    fn present(&mut self, vm: &mut Vm, value: Value) -> Result<(String, Option<String>)> {
        let Some(id) = value.object() else {
            return Ok((vm.display(value)?, None));
        };
        let handle = self.issue(vm, value)?;
        let (kind, class) = vm.wire.object_type(id)?;
        let name = vm.class_name(class)?;
        let text = if kind == 3 {
            format!("{name} length={} {handle}", vm.wire.array_length(id)?)
        } else if value.tag() == b's' {
            vm.display(value)?
        } else {
            format!("{name} {handle}")
        };
        Ok((text, Some(handle)))
    }

    pub(super) fn read(
        &mut self,
        vm: &mut Vm,
        reads: Vec<FieldRead>,
        groups: Vec<String>,
    ) -> Result<Json> {
        ensure!(
            (1..=512).contains(&reads.len()),
            "Supply from 1 to 512 field reads"
        );
        ensure!(groups.len() <= 16, "Too many grouping fields");
        let mut entries = Vec::new();
        let mut grouping = BTreeMap::<String, BTreeMap<String, String>>::new();
        for read in reads {
            let key = read
                .handle
                .as_ref()
                .or(read.type_handle.as_ref())
                .map_or("", String::as_str);
            let label = read.label.clone().unwrap_or_else(|| {
                read.field_path
                    .as_ref()
                    .map_or_else(|| key.to_string(), |f| format!("{key}.{f}"))
            });
            let mut row = json!({"label":label});
            if let Some(token) = &read.handle {
                row["handle"] = json!(token);
            }
            if let Some(token) = &read.type_handle {
                row["typeHandle"] = json!(token);
            }
            if let Some(field) = &read.field_path {
                row["fieldPath"] = json!(field);
            }
            match self
                .field_value(vm, &read)
                .and_then(|v| self.present(vm, v))
            {
                Ok((text, handle)) => {
                    if let (Some(token), Some(field)) = (&read.handle, &read.field_path)
                        && groups.contains(field)
                    {
                        grouping
                            .entry(token.clone())
                            .or_default()
                            .insert(field.clone(), text.clone());
                    }
                    row["value"] = json!(text);
                    if let Some(handle) = handle {
                        row["objectHandle"] = json!(handle);
                    }
                }
                Err(err) => row["error"] = json!(err.to_string()),
            }
            entries.push(row);
        }
        let mut result = json!({"entries":entries});
        if !groups.is_empty() {
            let mut bins = BTreeMap::<Vec<String>, Vec<String>>::new();
            for (token, fields) in grouping {
                if let Some(values) = groups
                    .iter()
                    .map(|field| fields.get(field).cloned())
                    .collect::<Option<Vec<_>>>()
                {
                    bins.entry(values).or_default().push(token);
                }
            }
            let rows = bins
                .into_iter()
                .map(|(values, handles)| {
                    let key = groups
                        .iter()
                        .zip(&values)
                        .map(|(field, s)| format!("{field}={s}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let cells = groups
                        .iter()
                        .zip(values)
                        .map(|(field, s)| json!({"fieldPath":field,"value":s}))
                        .collect::<Vec<_>>();
                    json!({"key":key,"values":cells,"handles":handles,"count":handles.len()})
                })
                .collect::<Vec<_>>();
            result["groups"] = rows.into();
        }
        Ok(result)
    }
}
