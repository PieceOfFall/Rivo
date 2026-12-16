//! Extract physical relations from a parsed statement, excluding CTE names.
//! For templates that are not valid SQL yet, report conservative token matches.
use super::template::Template;
use serde_json::{Value, json};
use sqlparser::{
    ast::{ObjectName, Query, Statement, Visit, Visitor},
    dialect::GenericDialect,
    parser::Parser,
    tokenizer::{Token, Tokenizer},
};
use std::{collections::BTreeSet, ops::ControlFlow};

#[derive(Default)]
struct Relations {
    names: BTreeSet<String>,
    scopes: Vec<BTreeSet<String>>,
}
impl Visitor for Relations {
    type Break = ();
    fn pre_visit_query(&mut self, q: &Query) -> ControlFlow<()> {
        self.scopes.push(
            q.with
                .iter()
                .flat_map(|w| &w.cte_tables)
                .map(|cte| cte.alias.name.value.to_lowercase())
                .collect(),
        );
        ControlFlow::Continue(())
    }
    fn post_visit_query(&mut self, _: &Query) -> ControlFlow<()> {
        self.scopes.pop();
        ControlFlow::Continue(())
    }
    fn pre_visit_relation(&mut self, name: &ObjectName) -> ControlFlow<()> {
        let path = name
            .0
            .iter()
            .filter_map(|p| p.as_ident().map(|v| v.value.as_str()))
            .collect::<Vec<_>>()
            .join(".");
        if !path.is_empty()
            && !path.contains("__rivo_dynamic__")
            && !self
                .scopes
                .iter()
                .rev()
                .any(|s| s.contains(&path.to_lowercase()))
        {
            self.names.insert(path);
        }
        ControlFlow::Continue(())
    }
}

fn fallback(text: &str) -> BTreeSet<String> {
    let mut tables = BTreeSet::new();
    let Ok(tokens) = Tokenizer::new(&GenericDialect {}, text).tokenize() else {
        return tables;
    };
    let tokens = tokens
        .into_iter()
        .filter(|v| !matches!(v, Token::Whitespace(_)))
        .collect::<Vec<_>>();
    for (i, token) in tokens.iter().enumerate() {
        let Token::Word(w) = token else { continue };
        if w.quote_style.is_some()
            || !matches!(
                w.value.to_uppercase().as_str(),
                "FROM" | "JOIN" | "UPDATE" | "INTO"
            )
        {
            continue;
        }
        let Some(Token::Word(word)) = tokens.get(i + 1) else {
            continue;
        };
        let mut name = word.value.clone();
        let mut pos = i + 2;
        while let (Some(Token::Period), Some(Token::Word(part))) =
            (tokens.get(pos), tokens.get(pos + 1))
        {
            name.push('.');
            name.push_str(&part.value);
            pos += 2;
        }
        if !name.contains("__rivo_dynamic__")
            && !matches!(name.to_uppercase().as_str(), "SELECT" | "SET" | "VALUES")
        {
            tables.insert(name);
        }
    }
    tables
}

pub fn describe(item: &mut Value) {
    let t = Template::expand(item["text"].as_str().unwrap_or(""));
    let mut relations = Relations::default();
    // The recursion guard in the parser does not limit visitor depth for
    // long, left-associative expressions. Prefer lexical evidence for these.
    let parsed = (t.sql.split_whitespace().take(1501).count() <= 1500
        && t.sql
            .bytes()
            .filter(|c| {
                matches!(
                    c,
                    b'+' | b'-' | b'*' | b'/' | b'|' | b'&' | b'=' | b'<' | b'>' | b'%'
                )
            })
            .take(257)
            .count()
            <= 256)
        .then(|| {
            Parser::new(&GenericDialect {})
                .with_recursion_limit(48)
                .try_with_sql(&t.sql)
                .and_then(|mut p| p.parse_statements())
        });
    let complete = if let Some(Ok(stmts)) = parsed
        && !stmts.is_empty()
    {
        if stmts.len() == 1 && matches!(item["origin"].as_str(), Some("Query" | "NativeQuery")) {
            item["operation"] = json!(match &stmts[0] {
                Statement::Query(_) => "select",
                Statement::Update(_) => "update",
                Statement::Insert(_) => "insert",
                Statement::Delete(_) => "delete",
                _ => "query",
            });
        }
        for stmt in stmts {
            let _ = stmt.visit(&mut relations);
        }
        !t.partial
    } else {
        relations.names = fallback(&t.sql);
        false
    };
    item["analysis"] = json!(if !complete || item["truncated"] == true {
        "partial"
    } else if item["dynamic"] == true {
        "template"
    } else {
        "parsed"
    });
    if item["language"] == "jpql" {
        item["entities"] = json!(relations.names);
        item["tables"] = json!([]);
    } else {
        item["tables"] = json!(relations.names);
    }
    item["conditions"] = json!(t.conditions);
    item["boundParameters"] = json!(t.bound);
    item["substitutions"] = json!(t.substitutions);
}
