use super::{
    model::{Options, Owner, Site},
    source,
    store::Catalog,
};
use anyhow::{Context, Result, bail, ensure};
use rivo_core::{Budget, Project, slash};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Selector {
    breakpoint_id: Option<String>,
    file_path: Option<String>,
    line: Option<u32>,
    owner: Owner,
}

pub(super) fn options(args: &Value) -> Result<Options> {
    let mut opt: Options = serde_json::from_value(args.clone())?;
    for expr in [&mut opt.condition, &mut opt.log_expression] {
        if expr.as_deref().is_some_and(|s| s.trim().is_empty()) {
            *expr = None;
        }
        ensure!(
            expr.as_ref().is_none_or(|s| s.len() <= 16 * 1024),
            "Breakpoint expression is too long"
        );
    }
    Ok(opt)
}

pub(super) fn set(
    p: &Project,
    catalog: &mut Catalog,
    args: &Value,
    budget: &Budget,
) -> Result<Value> {
    ensure!(args.is_object(), "Expected a breakpoint object");
    let selector: Selector = serde_json::from_value(args.clone())?;
    let opt = options(args)?;
    let id = selector.breakpoint_id.as_deref();
    let existing = if let Some(id) = id {
        Some(
            catalog
                .entries
                .iter()
                .find(|e| e.id == id)
                .with_context(|| format!("Breakpoint '{id}' not found."))?
                .site
                .clone(),
        )
    } else {
        None
    };
    let mut ignored = false;
    let mut line_text = None;
    let site = match existing {
        Some(site) if !matches!(site, Site::Line { .. }) => {
            ignored = selector.file_path.is_some() || selector.line.is_some();
            site
        }
        other => {
            let (path, line) = match other.as_ref() {
                Some(Site::Line { path, line, .. }) => (
                    selector.file_path.as_ref().unwrap_or(path),
                    selector.line.unwrap_or(*line),
                ),
                _ => match (selector.file_path.as_ref(), selector.line) {
                    (Some(path), Some(line)) => (path, line),
                    _ => {
                        bail!("Provide filePath+line in location mode, or breakpointId in ID mode.")
                    }
                },
            };
            let (site, text) = source::line_site(p, path, line, budget)?;
            line_text = Some(text);
            site
        }
    };
    let (entry, created) = catalog.upsert(id, site, opt)?;
    let message = if ignored {
        "Updated existing breakpoint. Location fields ignored for this breakpoint type."
    } else if created {
        "Breakpoint created."
    } else {
        "Updated existing breakpoint."
    };
    let mut row = json!({"success":true,"breakpointId":entry.id,"added":entry.render(false,0),"message":message});
    if let Some(text) = line_text {
        row["lineText"] = text.into();
    }
    Ok(row)
}

pub(super) fn remove(p: &Project, catalog: &mut Catalog, args: &Value) -> Result<Value> {
    ensure!(args.is_object(), "Expected a breakpoint selector");
    let selector: Selector = serde_json::from_value(args.clone())?;
    let location = match (&selector.file_path, selector.line) {
        (Some(path), Some(line)) => {
            ensure!(line > 0, "Line must be positive.");
            Some((slash(&p.resolve_uri(path)?), line))
        }
        (None, None) => None,
        _ => bail!("Provide both filePath and line together."),
    };
    let mut removed = 0;
    let mut disabled = 0;
    catalog.entries.retain_mut(|entry| {
        if selector.owner != entry.owner
            || selector
                .breakpoint_id
                .as_ref()
                .is_some_and(|id| *id != entry.id)
        {
            return true;
        }
        if let Some((file, n)) = &location
            && !matches!(&entry.site,Site::Line{path,line,..} if path==file&&line==n)
        {
            return true;
        }
        if entry.site.is_default() {
            entry.options.enabled = false;
            disabled += 1;
            return true;
        }
        removed += 1;
        false
    });
    let owner = if selector.owner == Owner::Agent {
        "agent"
    } else {
        "user"
    };
    let message = if disabled > 0 {
        format!("Removed {removed} breakpoint(s). Disabled {disabled} default breakpoint(s).")
    } else if removed == 0 {
        format!("No matching breakpoint found for owner={owner}.")
    } else {
        format!("Removed {removed} breakpoint(s).")
    };
    let mut row =
        json!({"success":true,"removed":removed>0,"removedCount":removed,"message":message});
    if let Some(id) = selector.breakpoint_id {
        row["breakpointId"] = id.into();
    }
    Ok(row)
}

pub(super) fn special_site(args: &Value, method: bool) -> Result<Site> {
    let name = |key: &str| {
        args[key]
            .as_str()
            .filter(|v| !v.is_empty() && v.len() <= 1024)
            .with_context(|| format!("Provide {key}."))
    };
    let flag = |key: &str, default| args[key].as_bool().unwrap_or(default);
    if method {
        let class = name("classPattern")?;
        let method = name("methodName")?;
        ensure!(
            class.trim_matches('*').chars().all(identifier)
                && method
                    .chars()
                    .all(|c| identifier(c) || matches!(c, '<' | '>' | '*')),
            "Invalid class or method pattern"
        );
        let entry = flag("watchEntry", true);
        let exit = flag("watchExit", false);
        ensure!(entry || exit, "Enable watchEntry, watchExit or both.");
        Ok(Site::Method {
            class: class.into(),
            method: method.into(),
            entry,
            exit,
        })
    } else {
        let class = name("exceptionClass")?;
        ensure!(
            class.chars().all(identifier) && !class.split('.').any(str::is_empty),
            "Invalid exception class name"
        );
        let caught = flag("notifyCaught", true);
        let uncaught = flag("notifyUncaught", true);
        ensure!(
            caught || uncaught,
            "Enable notifyCaught, notifyUncaught or both."
        );
        Ok(Site::Exception {
            class: Some(class.into()),
            caught,
            uncaught,
        })
    }
}
fn identifier(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '$' | '.')
}
