//! Join load-balanced URIs to explicitly declared application names.
//! A shared handler name or a matching path is insufficient evidence.
use super::{
    configuration::{Application, Registry},
    id,
};
use serde_json::{Value, json};

fn strip_mount<'a>(path: &'a str, mount: &str) -> Option<&'a str> {
    let prefix = mount.trim_end_matches('/');
    if prefix.is_empty() {
        return Some(path);
    }
    let tail = path.strip_prefix(prefix)?;
    if tail.is_empty() {
        Some("/")
    } else {
        tail.starts_with('/').then_some(tail)
    }
}

fn mapped_path<'a>(app: &Application, path: &'a str) -> Option<&'a str> {
    let reactive = app.reactive.exact()?;
    let servlet = app.context.exact()?;
    let mvc = app.mvc.exact()?;
    if !reactive.is_empty() && (!servlet.is_empty() || !mvc.is_empty()) {
        return None;
    }
    let tail = strip_mount(path, servlet)?;
    strip_mount(strip_mount(tail, mvc)?, reactive)
}

pub(super) fn resolve(
    registry: &Registry<'_>,
    uri: &str,
    path: Option<&str>,
    item: &mut Value,
) -> &'static str {
    let Some((scheme, rest)) = uri.split_once("://") else {
        return "unknownDestination";
    };
    if !scheme.eq_ignore_ascii_case("lb") {
        return if matches!(scheme, "http" | "https" | "ws" | "wss") {
            "external"
        } else {
            "unknownDestination"
        };
    }
    let service = rest.trim_end_matches('/');
    if !id(service) {
        return "unknownDestination";
    }
    item["service"] = json!(service);
    let mut found = registry.apps.iter().filter(|(_, app)| {
        app.name
            .exact()
            .is_some_and(|name| name.eq_ignore_ascii_case(service))
    });
    let Some((module, app)) = found.next() else {
        return "serviceNotFound";
    };
    if found.next().is_some() {
        return "ambiguousService";
    }
    item["targetModule"] = json!(module);
    let Some(path) = path else {
        return "unknownPath";
    };
    let Some(local) = mapped_path(app, path) else {
        return "unresolvedBasePath";
    };
    item["handlerPath"] = json!(local);
    "local"
}
