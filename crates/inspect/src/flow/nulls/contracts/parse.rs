//! Literal subset shared by JetBrains and Spring @Contract. Unsupported
//! syntax invalidates the declaration instead of silently weakening it.
use super::Value;

#[derive(Clone, Copy)]
pub(super) enum Test {
    IsNull(bool),
    Boolean(bool),
}

pub(super) enum Action {
    Fail,
    Return(Value),
    Boolean(bool),
    Argument(usize),
}

pub(super) struct Clause {
    pub tests: Vec<(usize, Test)>,
    pub action: Action,
}

pub(super) fn parse(source: &str, arity: usize) -> Option<Vec<Clause>> {
    if source.len() > 2048 || arity > super::MAX_PARAMETERS {
        return None;
    }
    let mut clauses = vec![];
    for clause in source.split(';') {
        if clauses.len() >= 16 {
            return None;
        }
        let (args, action) = clause.split_once("->")?;
        let mut tests = vec![];
        let mut count = 0;
        if !args.trim().is_empty() {
            for (index, part) in args.split(',').enumerate() {
                count += 1;
                let test = match part.trim() {
                    "_" => continue,
                    "null" => Test::IsNull(true),
                    "!null" => Test::IsNull(false),
                    "true" => Test::Boolean(true),
                    "false" => Test::Boolean(false),
                    _ => return None,
                };
                tests.push((index, test));
            }
        }
        if count != arity {
            return None;
        }
        let action = match action.trim() {
            "fail" => Action::Fail,
            "null" => Action::Return(Value::Null),
            "!null" | "new" | "this" => Action::Return(Value::NonNull),
            "true" => Action::Boolean(true),
            "false" => Action::Boolean(false),
            text => {
                let index = text
                    .strip_prefix("param")?
                    .parse::<usize>()
                    .ok()?
                    .checked_sub(1)?;
                if index >= arity {
                    return None;
                }
                Action::Argument(index)
            }
        };
        clauses.push(Clause { tests, action });
    }
    Some(clauses)
}
