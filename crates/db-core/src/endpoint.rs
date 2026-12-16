use anyhow::{Context, Result, bail, ensure};
use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};
use url::Url;
use zeroize::Zeroizing;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dbms {
    #[serde(rename = "PostgreSQL")]
    Postgres,
    #[serde(rename = "MySQL")]
    MySql,
    Oracle,
    #[serde(rename = "MongoDB")]
    Mongo,
    Redis,
}

impl Dbms {
    pub fn parse(name: &str) -> Result<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "postgresql" | "postgres" => Ok(Self::Postgres),
            "mysql" => Ok(Self::MySql),
            "oracle" => Ok(Self::Oracle),
            "mongodb" => Ok(Self::Mongo),
            "redis" => Ok(Self::Redis),
            _ => bail!(
                "DBMS name is not valid, use one from the list: [MongoDB, Redis, PostgreSQL, Oracle, MySQL]"
            ),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Postgres => "PostgreSQL",
            Self::MySql => "MySQL",
            Self::Oracle => "Oracle",
            Self::Mongo => "MongoDB",
            Self::Redis => "Redis",
        }
    }
}

/// No Debug or Serialize implementation. Adapters borrow the fields only
/// while constructing the native driver's authenticated connection.
#[derive(Clone, Default)]
pub struct Login {
    user: Zeroizing<String>,
    password: Zeroizing<String>,
}

impl Login {
    pub fn new(user: String, password: String) -> Self {
        Self {
            user: user.into(),
            password: password.into(),
        }
    }
    pub fn user(&self) -> &str {
        &self.user
    }
    pub fn password(&self) -> &str {
        &self.password
    }
    pub fn is_empty(&self) -> bool {
        self.user.is_empty() && self.password.is_empty()
    }
    pub fn redact(&self, message: &str) -> String {
        if self.password.is_empty() {
            message.to_owned()
        } else {
            message.replace(self.password.as_str(), "[redacted]")
        }
    }
}

#[derive(Clone, Debug)]
pub struct Endpoint {
    pub kind: Dbms,
    pub host: String,
    pub port: u16,
    pub database: String,
    pub tls: bool,
    pub sid: bool,
    pub auth_source: Option<String>,
    pub public_url: String,
}

fn decode(value: &str) -> Result<String> {
    let decoded = percent_decode_str(value)
        .decode_utf8()
        .context("Invalid UTF-8 in connection URL")?;
    ensure!(
        !decoded.chars().any(char::is_control),
        "Control character in URL"
    );
    Ok(decoded.into_owned())
}
fn setting(value: &str) -> Result<bool> {
    match value.to_ascii_lowercase().as_str() {
        "true" | "required" | "require" | "verify_identity" | "verify-full" | "verify_ca"
        | "verify-ca" => Ok(true),
        "false" | "disabled" | "disable" => Ok(false),
        _ => bail!("Use an explicit enabled or disabled TLS mode"),
    }
}

impl Endpoint {
    /// Parse an allowlisted JDBC/driver address. Never feed unchecked connection
    /// parameters, file paths or alternate socket factories into a driver.
    pub fn parse(kind: Dbms, raw: &str) -> Result<(Self, Login)> {
        ensure!(
            !raw.is_empty() && raw.len() <= 8192 && !raw.chars().any(char::is_control),
            "Invalid connection URL"
        );
        let raw = raw.trim();
        let address = raw.strip_prefix("jdbc:").unwrap_or(raw);
        let (prefix, rest, sid) = match kind {
            Dbms::Postgres => (
                "postgresql://",
                address.strip_prefix("postgresql://"),
                false,
            ),
            Dbms::MySql => ("mysql://", address.strip_prefix("mysql://"), false),
            Dbms::Mongo => ("mongodb://", address.strip_prefix("mongodb://"), false),
            Dbms::Redis if address.starts_with("rediss://") => {
                ("rediss://", address.strip_prefix("rediss://"), false)
            }
            Dbms::Redis => ("redis://", address.strip_prefix("redis://"), false),
            Dbms::Oracle if address.starts_with("oracle:thin:@//") => (
                "oracle:thin:@//",
                address.strip_prefix("oracle:thin:@//"),
                false,
            ),
            Dbms::Oracle => ("oracle:thin:@", address.strip_prefix("oracle:thin:@"), true),
        };
        let rest = rest.context("URL does not match the selected DBMS")?;
        let (authority, query) = rest.split_once('?').unwrap_or((rest, ""));
        ensure!(
            !rest.contains(['#', '\\']) && !authority.contains(['\t', '\n', '\r']),
            "Invalid URL"
        );
        let normalized = if sid {
            let (host, service) = authority
                .rsplit_once(':')
                .context("Expected Oracle host:port:SID")?;
            ensure!(
                !service.is_empty() && !host.contains('/'),
                "Invalid Oracle SID"
            );
            format!("{host}/{service}")
        } else {
            authority.to_owned()
        };
        ensure!(
            !normalized.contains("/..") && !normalized.ends_with("/."),
            "Invalid database name"
        );
        let parsed = Url::parse(&format!("rivo://{normalized}"))
            .map_err(|_| anyhow::anyhow!("Invalid connection address"))?;
        let host = parsed
            .host_str()
            .context("Missing database host")?
            .trim_matches(['[', ']']);
        ensure!(
            host.len() <= 253
                && !host.is_empty()
                && host
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-._:".contains(&c)),
            "Invalid host"
        );
        let port = parsed
            .port()
            .filter(|&v| v > 0)
            .context("An explicit database port is required")?;
        let database = decode(parsed.path().trim_start_matches('/'))?;
        ensure!(
            database.len() <= 256 && !database.contains(['\\', '/', '#', '?']),
            "Invalid database name"
        );
        if kind == Dbms::Redis && !database.is_empty() {
            database
                .parse::<u32>()
                .context("Expected a Redis database number")?;
        }
        if kind == Dbms::Oracle {
            ensure!(
                database
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_$.#".contains(&c)),
                "Invalid Oracle SID or service name"
            );
        }
        let mut user = (!parsed.username().is_empty())
            .then(|| decode(parsed.username()))
            .transpose()?;
        let mut password = parsed.password().map(decode).transpose()?;
        let mut tls = None;
        let mut auth_source = None;
        let mut options = Vec::new();
        for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
            ensure!(
                !value.chars().any(char::is_control),
                "Invalid connection parameter"
            );
            match key.to_ascii_lowercase().as_str() {
                "user" | "username" if user.is_none() => user = Some(value.into_owned()),
                "password" if password.is_none() => password = Some(value.into_owned()),
                "ssl" | "sslmode" | "tls" if tls.is_none() && kind != Dbms::Oracle => {
                    tls = Some(setting(&value)?);
                    options.push((key.into_owned(), value.into_owned()));
                }
                "authsource" if kind == Dbms::Mongo && auth_source.is_none() => {
                    auth_source = Some(value.to_string());
                    options.push((key.into_owned(), value.into_owned()));
                }
                _ => bail!("Unsupported or repeated connection parameter"),
            }
        }
        ensure!(
            prefix != "rediss://" || tls != Some(false),
            "Conflicting TLS settings"
        );
        let jdbc = if raw.starts_with("jdbc:") {
            "jdbc:"
        } else {
            ""
        };
        let mut public_url = format!("{jdbc}{prefix}{}:{port}", parsed.host_str().unwrap());
        if sid {
            public_url.push(':');
            public_url.push_str(&database);
        } else {
            public_url.push_str(parsed.path());
        }
        if !options.is_empty() {
            public_url.push('?');
            public_url.push_str(
                &url::form_urlencoded::Serializer::new(String::new())
                    .extend_pairs(options)
                    .finish(),
            );
        }
        let endpoint = Self {
            kind,
            host: host.to_owned(),
            port,
            database,
            sid,
            tls: tls.unwrap_or(prefix == "rediss://"),
            auth_source,
            public_url,
        };
        Ok((
            endpoint,
            Login::new(user.unwrap_or_default(), password.unwrap_or_default()),
        ))
    }
    pub fn server(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}
