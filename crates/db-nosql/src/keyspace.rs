use anyhow::{Result, ensure};
use redis::{Client, IntoConnectionInfo, aio::MultiplexedConnection};
use rivo_db_core::{Endpoint, Login};

pub(super) async fn connect(e: &Endpoint, l: &Login) -> Result<MultiplexedConnection> {
    let scheme = if e.tls { "rediss" } else { "redis" };
    let info = format!("{scheme}://{}/{}", e.server(), e.database).into_connection_info()?;
    let mut settings = info.redis_settings().clone();
    if !l.user().is_empty() {
        settings = settings.set_username(l.user());
    }
    if !l.password().is_empty() {
        settings = settings.set_password(l.password());
    }
    let client = Client::open(info.set_redis_settings(settings))?;
    Ok(client.get_multiplexed_async_connection().await?)
}

pub(super) async fn version(e: &Endpoint, l: &Login) -> Result<String> {
    let mut conn = connect(e, l).await?;
    let pong: String = redis::cmd("PING").query_async(&mut conn).await?;
    ensure!(pong == "PONG", "Unexpected Redis PING response");
    let info: redis::RedisResult<String> = redis::cmd("INFO")
        .arg("server")
        .query_async(&mut conn)
        .await;
    // Accounts restricted to a keyspace may not be allowed to inspect INFO.
    Ok(info
        .ok()
        .and_then(|data| {
            data.lines()
                .find_map(|line| line.strip_prefix("redis_version:").map(str::to_owned))
        })
        .unwrap_or_else(|| "PONG".into()))
}

use redis::Value;
use rivo_db_core::{Column, Request, Table};
use serde_json::Value as Json;

const READ: &[&str] = &[
    "PING",
    "GET",
    "MGET",
    "STRLEN",
    "GETRANGE",
    "TYPE",
    "TTL",
    "PTTL",
    "EXISTS",
    "DBSIZE",
    "SCAN",
    "HSCAN",
    "HGET",
    "HGETALL",
    "HKEYS",
    "HLEN",
    "HMGET",
    "HEXISTS",
    "HVALS",
    "LRANGE",
    "LLEN",
    "LINDEX",
    "SCARD",
    "SISMEMBER",
    "SMEMBERS",
    "SSCAN",
    "ZCARD",
    "ZCOUNT",
    "ZRANGE",
    "ZREVRANGE",
    "ZRANK",
    "ZSCORE",
    "ZSCAN",
    "XLEN",
    "XRANGE",
    "XREVRANGE",
    "JSON.GET",
    "JSON.TYPE",
];
const WRITE: &[&str] = &[
    "SET", "MSET", "EXPIRE", "PEXPIRE", "PERSIST", "DEL", "UNLINK", "INCR", "INCRBY", "DECR",
    "DECRBY", "APPEND", "HSET", "HDEL", "HINCRBY", "LPUSH", "RPUSH", "LPOP", "RPOP", "LSET",
    "SADD", "SREM", "ZADD", "ZREM", "XADD", "XDEL", "JSON.SET", "JSON.DEL",
];

fn value(v: Value, depth: usize) -> Result<Json> {
    ensure!(depth <= 32, "Redis reply nesting exceeds 32 levels");
    Ok(match v {
        Value::Nil => Json::Null,
        Value::Int(n) => n.into(),
        Value::Double(n) => n.into(),
        Value::Boolean(b) => b.into(),
        Value::BulkString(v) | Value::BigNumber(v) => Table::text(&v).into(),
        Value::Okay => "OK".into(),
        Value::SimpleString(s) | Value::VerbatimString { text: s, .. } => s.into(),
        Value::Attribute { data, .. } => value(*data, depth + 1)?,
        Value::Set(v) | Value::Array(v) => Json::Array(
            v.into_iter()
                .map(|v| value(v, depth + 1))
                .collect::<Result<_>>()?,
        ),
        Value::Map(pairs) => Json::Array(
            pairs
                .into_iter()
                .map(|(k, v)| {
                    Ok(Json::Array(vec![
                        value(k, depth + 1)?,
                        value(v, depth + 1)?,
                    ]))
                })
                .collect::<Result<_>>()?,
        ),
        _ => anyhow::bail!("Unsupported Redis response"),
    })
}

fn cell(v: Json) -> Option<String> {
    match v {
        Json::Null => None,
        Json::String(s) => Some(s),
        _ => Some(v.to_string()),
    }
}

pub(super) async fn execute(req: &Request) -> Result<Table> {
    let parts: Vec<String> = if req.text.trim_start().starts_with('[') {
        serde_json::from_str(&req.text)?
    } else {
        use anyhow::Context;
        shlex::split(&req.text).context("Expected one Redis command with quoted arguments")?
    };
    let Some((command, args)) = parts.split_first() else {
        anyhow::bail!("Empty Redis command")
    };
    let name = command.to_ascii_uppercase();
    let read = READ.contains(&name.as_str());
    ensure!(
        read || WRITE.contains(&name.as_str()),
        "Unsupported Redis command"
    );
    ensure!(read || !req.read_only, "Redis connection is read-only");
    ensure!(args.len() <= 4096, "Too many Redis arguments");
    let mut conn = connect(&req.endpoint, &req.login).await?;
    req.budget.check()?;
    let raw: Value = redis::cmd(&name).arg(args).query_async(&mut conn).await?;
    let data = value(raw, 0)?;
    let mut table = if name == "HGETALL" {
        let mut table = Table::new(vec![
            Column::new("field", "string"),
            Column::new("value", "string"),
        ])?;
        if let Json::Array(values) = data {
            for pair in values.as_chunks::<2>().0 {
                table.push(vec![cell(pair[0].clone()), cell(pair[1].clone())])?;
            }
        }
        table
    } else {
        let mut table = Table::new(vec![Column::new("value", "string")])?;
        match data {
            Json::Array(values) => {
                for v in values {
                    table.push(vec![cell(v)])?;
                }
            }
            other => table.push(vec![cell(other)])?,
        }
        table
    };
    table.read_only = read;
    Ok(table)
}
