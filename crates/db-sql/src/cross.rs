//! Compile dg_cross table functions to numbered, local tables. The inner SQL
//! is never part of the outer DuckDB query or its process arguments.
use anyhow::{Context, Result, bail, ensure};
use sqlparser::{
    ast::{
        Expr, FunctionArg, FunctionArgExpr, FunctionArgOperator, Ident, ObjectName, Query,
        Statement, TableFactor, Value, Visit, VisitMut, VisitorMut,
    },
    dialect::DuckDbDialect,
    parser::Parser,
};
use std::{collections::BTreeSet, ops::ControlFlow};

pub struct Source {
    pub connection: String,
    pub text: String,
    pub path: Option<String>,
}

pub struct Plan {
    pub sources: Vec<Source>,
    pub outer: String,
}

fn literal(arg: &FunctionArgExpr) -> Result<String> {
    if let FunctionArgExpr::Expr(Expr::Value(v)) = arg
        && let Value::SingleQuotedString(s) = &v.value
        && !s.trim().is_empty()
    {
        return Ok(s.clone());
    }
    bail!("dg_cross requires non-empty plain single-quoted literals")
}

fn source(args: &[FunctionArg]) -> Result<Source> {
    let [
        FunctionArg::Unnamed(conn),
        FunctionArg::Unnamed(text),
        rest @ ..,
    ] = args
    else {
        bail!("Expected dg_cross('connection', 'query' [, search_path := 'path'])")
    };
    let path = match rest {
        [] => None,
        [
            FunctionArg::Named {
                name,
                arg,
                operator: FunctionArgOperator::Assignment,
            },
        ]
        | [
            FunctionArg::ExprNamed {
                name: Expr::Identifier(name),
                arg,
                operator: FunctionArgOperator::Assignment,
            },
        ] if name.value.eq_ignore_ascii_case("search_path") => Some(literal(arg)?),
        _ => bail!("Only search_path := 'database.schema' is supported"),
    };
    Ok(Source {
        connection: literal(conn)?,
        text: literal(text)?,
        path,
    })
}

#[derive(Default)]
struct Rewrite {
    ctes: BTreeSet<String>,
    sources: Vec<Source>,
}

fn simple(name: &ObjectName) -> Result<String> {
    ensure!(name.0.len() == 1, "Use a single unqualified name");
    let id = name.0[0].as_ident().context("Expected an identifier")?;
    Ok(id.value.to_ascii_lowercase())
}

impl Rewrite {
    fn rewrite(&mut self, table: &mut TableFactor) -> Result<()> {
        match table {
            TableFactor::Table { name, args, .. } => {
                let ident = simple(name)?;
                if let Some(func) = args {
                    ensure!(
                        ident == "dg_cross" && func.settings.is_none(),
                        "Only dg_cross table functions are allowed"
                    );
                    ensure!(self.sources.len() < 16, "Too many data inputs");
                    let local = format!("rivo_input_{}", self.sources.len());
                    self.sources.push(source(&func.args)?);
                    *name = ObjectName::from(Ident::new(local));
                    *args = None;
                } else {
                    ensure!(
                        self.ctes.contains(&ident),
                        "Only dg_cross and local CTEs are available"
                    );
                }
            }
            TableFactor::Derived { .. } | TableFactor::NestedJoin { .. } => {}
            _ => bail!("Unsupported table expression in a cross-database query"),
        }
        Ok(())
    }
}

impl VisitorMut for Rewrite {
    type Break = anyhow::Error;

    fn pre_visit_query(&mut self, q: &mut Query) -> ControlFlow<Self::Break> {
        if let Some(with) = &q.with {
            for cte in &with.cte_tables {
                let name = cte.alias.name.value.to_ascii_lowercase();
                if name.starts_with("rivo_input_") {
                    return ControlFlow::Break(anyhow::anyhow!("Reserved table name"));
                }
                self.ctes.insert(name);
            }
        }
        ControlFlow::Continue(())
    }

    fn pre_visit_table_factor(&mut self, t: &mut TableFactor) -> ControlFlow<Self::Break> {
        match self.rewrite(t) {
            Ok(()) => ControlFlow::Continue(()),
            Err(e) => ControlFlow::Break(e),
        }
    }

    fn pre_visit_expr(&mut self, e: &mut Expr) -> ControlFlow<Self::Break> {
        if let Expr::Function(f) = e {
            let Ok(name) = simple(&f.name) else {
                return ControlFlow::Break(anyhow::anyhow!("Unsupported function name"));
            };
            if matches!(
                name.as_str(),
                "query"
                    | "query_table"
                    | "dg_cross"
                    | "getenv"
                    | "glob"
                    | "write_blob"
                    | "write_text"
            ) || name.starts_with("read_")
                || name.ends_with("_scan")
            {
                return ControlFlow::Break(anyhow::anyhow!("Unsupported function in outer query"));
            }
        }
        ControlFlow::Continue(())
    }
}

pub fn plan(text: &str) -> Result<Plan> {
    ensure!(
        text.len() <= 96 * 1024 && !text.contains('\0'),
        "Invalid or oversized cross-database query"
    );
    let dialect = DuckDbDialect {};
    let mut statements = Parser::new(&dialect)
        .with_recursion_limit(64)
        .try_with_sql(text)?
        .parse_statements()?;
    let [statement @ Statement::Query(_)] = statements.as_mut_slice() else {
        bail!("Expected one read-only DuckDB query")
    };
    ensure!(
        Visit::visit(statement, &mut super::policy::Reads).is_continue(),
        "Expected one read-only DuckDB query"
    );
    let mut rewrite = Rewrite::default();
    if let ControlFlow::Break(e) = VisitMut::visit(statement, &mut rewrite) {
        return Err(e);
    }
    let distinct: BTreeSet<_> = rewrite.sources.iter().map(|s| &s.connection).collect();
    ensure!(
        distinct.len() >= 2,
        "Use execute_sql_query for a single connection"
    );
    let outer = statement.to_string();
    ensure!(
        outer.starts_with("SELECT ") || outer.starts_with("WITH ") || outer.starts_with('('),
        "Unsupported outer query"
    );
    Ok(Plan {
        outer,
        sources: rewrite.sources,
    })
}
