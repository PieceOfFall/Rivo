use crate::{Dbms, Endpoint, Login};
use anyhow::{Result, ensure};
use rivo_core::Budget;

#[derive(Clone)]
pub struct Request {
    pub endpoint: Endpoint,
    pub login: Login,
    pub schema: String,
    pub text: String,
    pub read_only: bool,
    pub budget: Budget,
}

impl Request {
    pub fn validate(&self) -> Result<()> {
        self.budget.check()?;
        ensure!(
            !self.text.trim().is_empty()
                && self.text.len() <= 256 * 1024
                && !self.text.contains('\0'),
            "Expected a query of at most 256 KiB"
        );
        ensure!(
            self.schema.len() <= 256 && !self.schema.chars().any(char::is_control),
            "Invalid schema"
        );
        Ok(())
    }
    pub fn use_database(&mut self, database: &str) -> Result<()> {
        if database.is_empty() || database == self.endpoint.database {
            return Ok(());
        }
        ensure!(
            database.len() <= 256 && !database.chars().any(char::is_control),
            "Invalid database"
        );
        match self.endpoint.kind {
            Dbms::Redis => {
                database.parse::<u32>()?;
            }
            Dbms::Mongo => ensure!(
                !database.contains(['.', '/', '\\', ' ', '$', '"']),
                "Invalid MongoDB database"
            ),
            Dbms::Oracle => anyhow::bail!("Select a connection for the requested Oracle service"),
            _ => {}
        }
        self.endpoint.database = database.to_owned();
        Ok(())
    }
}

pub fn identifier(name: &str, quote: char) -> Result<String> {
    ensure!(
        !name.is_empty() && name.len() <= 256 && !name.chars().any(char::is_control),
        "Invalid identifier"
    );
    Ok(format!(
        "{quote}{}{quote}",
        name.replace(quote, &format!("{quote}{quote}"))
    ))
}
