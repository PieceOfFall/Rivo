use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Owner {
    User,
    #[default]
    Agent,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Suspend {
    #[default]
    All,
    Thread,
    None,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Options {
    pub enabled: bool,
    pub condition: Option<String>,
    pub log_expression: Option<String>,
    pub is_log_message: bool,
    pub is_log_stack: bool,
    pub is_capture_thread_dump: bool,
    pub temporary: bool,
    pub suspend_policy: Suspend,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            enabled: true,
            condition: None,
            log_expression: None,
            is_log_message: false,
            is_log_stack: false,
            is_capture_thread_dump: false,
            temporary: false,
            suspend_policy: Suspend::All,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Site {
    Line {
        path: String,
        uri: String,
        line: u32,
        kotlin: bool,
    },
    Method {
        class: String,
        method: String,
        entry: bool,
        exit: bool,
    },
    Exception {
        class: Option<String>,
        caught: bool,
        uncaught: bool,
    },
    JavaScriptException,
}
impl Site {
    pub fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Line {
                    path: a, line: x, ..
                },
                Self::Line {
                    path: b, line: y, ..
                },
            ) => a == b && x == y,
            (
                Self::Method {
                    class: a,
                    method: x,
                    ..
                },
                Self::Method {
                    class: b,
                    method: y,
                    ..
                },
            ) => a == b && x == y,
            (Self::Exception { class: a, .. }, Self::Exception { class: b, .. }) => a == b,
            (Self::JavaScriptException, Self::JavaScriptException) => true,
            _ => false,
        }
    }
    pub fn is_default(&self) -> bool {
        matches!(
            self,
            Self::Exception { class: None, .. } | Self::JavaScriptException
        )
    }
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Line { kotlin: true, .. } => "kotlin-line",
            Self::Line { .. } => "java-line",
            Self::Exception { .. } => "java-exception",
            Self::Method { .. } => "java-wildcard-method",
            Self::JavaScriptException => "javascript-exception",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub site: Site,
    pub owner: Owner,
    pub options: Options,
}
impl Entry {
    pub fn render(&self, specialized: bool, hits: u64) -> Value {
        let opt = &self.options;
        let policy = match opt.suspend_policy {
            Suspend::All => "all",
            Suspend::Thread => "thread",
            Suspend::None => "none",
        };
        let mut result = json!({"id":self.id,"enabled":opt.enabled,"owner":self.owner,"isLogMessage":opt.is_log_message,"isLogStack":opt.is_log_stack,"suspendPolicy":policy});
        if let Some(s) = &opt.condition {
            result["condition"] = json!(s);
        }
        if let Some(s) = &opt.log_expression {
            result["logExpression"] = json!(s);
        }
        if !specialized {
            result["type"] = json!(self.site.kind());
            result["temporary"] = json!(opt.temporary);
            result["isCaptureThreadDump"] = json!(opt.is_capture_thread_dump);
            result["hitCount"] = json!(hits);
        }
        match &self.site {
            Site::Line { uri, line, .. } => {
                result["file"] = json!(uri);
                result["line"] = json!(line);
            }
            Site::Method {
                class,
                method,
                entry,
                exit,
            } if specialized => {
                result["classPattern"] = json!(class);
                result["methodName"] = json!(method);
                result["watchEntry"] = json!(entry);
                result["watchExit"] = json!(exit);
                result["emulated"] = json!(true);
            }
            Site::Exception {
                class,
                caught,
                uncaught,
            } if specialized => {
                if let Some(name) = class {
                    result["exceptionClass"] = json!(name);
                }
                result["isDefault"] = json!(class.is_none());
                result["notifyCaught"] = json!(caught);
                result["notifyUncaught"] = json!(uncaught);
            }
            _ => {}
        }
        result
    }
}
