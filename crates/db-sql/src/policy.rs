//! Decide whether a single parsed statement can run in a read-only transaction.
//! Server-side permissions remain essential for user-defined functions.
use anyhow::{Result, bail, ensure};
use rivo_db_core::Dbms;
use sqlparser::{
    ast::{Expr, Query, Select, Statement, Visit, Visitor},
    dialect::{Dialect, MySqlDialect, OracleDialect, PostgreSqlDialect},
    parser::Parser,
};
use std::ops::ControlFlow;

pub(super) struct Reads;
impl Visitor for Reads {
    type Break = ();

    fn pre_visit_statement(&mut self, s: &Statement) -> ControlFlow<()> {
        if !matches!(s, Statement::Query(_)) {
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    }
    fn pre_visit_query(&mut self, q: &Query) -> ControlFlow<()> {
        if !q.locks.is_empty() || q.settings.is_some() || q.format_clause.is_some() {
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    }
    fn pre_visit_select(&mut self, s: &Select) -> ControlFlow<()> {
        if s.into.is_some() {
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    }
    fn pre_visit_expr(&mut self, e: &Expr) -> ControlFlow<()> {
        if let Expr::Function(f) = e
            && let Some(name) = f.name.0.last().and_then(|p| p.as_ident())
        {
            let name = name.value.to_ascii_lowercase();
            if matches!(
                name.as_str(),
                "pg_read_file"
                    | "pg_read_binary_file"
                    | "pg_ls_dir"
                    | "pg_terminate_backend"
                    | "pg_cancel_backend"
                    | "pg_notify"
                    | "set_config"
                    | "load_file"
                    | "get_lock"
                    | "release_lock"
                    | "nextval"
                    | "setval"
                    | "lo_import"
                    | "lo_export"
                    | "lo_create"
                    | "lo_unlink"
                    | "sys_exec"
                    | "sys_eval"
            ) || name.starts_with("dblink")
                || name.starts_with("pg_advisory_")
            {
                return ControlFlow::Break(());
            }
        }
        ControlFlow::Continue(())
    }
}

pub fn is_read(kind: Dbms, text: &str, read_only: bool) -> Result<bool> {
    let dialect: &dyn Dialect = match kind {
        Dbms::Postgres => &PostgreSqlDialect {},
        Dbms::MySql => &MySqlDialect {},
        Dbms::Oracle => &OracleDialect {},
        _ => bail!("Expected a SQL dialect"),
    };
    ensure!(
        !text.contains("/*!") && !text.contains("/*M!"),
        "Unsupported executable comments"
    );
    let statements = Parser::new(dialect)
        .with_recursion_limit(64)
        .try_with_sql(text)
        .and_then(|mut p| p.parse_statements())
        .map_err(|e| anyhow::anyhow!("Unsupported SQL: {e}"))?;
    ensure!(statements.len() == 1, "Send a single SQL statement");
    let statement = &statements[0];
    let read = statement.visit(&mut Reads).is_continue();
    ensure!(
        read || !read_only,
        "The connection is read-only. Use an authorized write profile for changes."
    );
    if !read {
        ensure!(
            matches!(
                statement,
                Statement::Insert(_)
                    | Statement::Delete(_)
                    | Statement::Update(_)
                    | Statement::CreateTable(_)
                    | Statement::CreateIndex(_)
                    | Statement::AlterTable(_)
                    | Statement::Truncate(_)
                    | Statement::Drop { .. }
                    | Statement::Merge(_)
                    | Statement::CreateView(_)
            ),
            "Unsupported statement. Use a single query or a supported DML or DDL statement."
        );
    }
    Ok(read)
}
