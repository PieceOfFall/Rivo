//! The guard providers in HardcodedContracts match the declaration before
//! ordinary source inference. Their default clauses are ordered, so display
//! and delegation use different forms of the same contract.
use super::{Constraint, Contract, Doc, Mutation, RetVal};
use crate::SymbolId;
use rivo_syntax::Kind;

pub(super) fn contract(
    owner: &str,
    name: &str,
    is_static: bool,
    arity: usize,
    returns_void: bool,
) -> Option<String> {
    if arity == 0 {
        return None;
    }
    let (condition, identity) = match (owner, name) {
        ("com.google.common.base.Preconditions", "checkNotNull")
        | ("java.util.Objects", "requireNonNull")
            if is_static =>
        {
            (Constraint::Null, true)
        }
        ("com.google.common.base.Preconditions", "checkState" | "checkArgument") if is_static => {
            (Constraint::False, false)
        }
        (
            "org.apache.commons.lang.Validate"
            | "org.apache.commons.lang3.Validate"
            | "org.springframework.util.Assert",
            name,
        ) => match name {
            "notNull" => (Constraint::Null, !returns_void),
            "isTrue" | "state" => (Constraint::False, false),
            _ => return None,
        },
        _ => return None,
    };
    let mut constraints = vec![Constraint::Any; arity];
    constraints[0] = condition;
    let mut result = Contract {
        constraints,
        ret: RetVal::Fail,
    }
    .format();
    if identity {
        let fallback = Contract {
            constraints: vec![Constraint::Any; arity],
            ret: RetVal::Param(0),
        };
        result.push_str("; ");
        result.push_str(&fallback.format());
    }
    Some(result)
}

impl Doc<'_> {
    pub(super) fn guard(&self, id: SymbolId) -> Option<(String, Mutation)> {
        let sym = self.db.symbol(id);
        if sym.kind != Kind::Method {
            return None;
        }
        let owner = self.db.fqn(self.db.owner_type(id)?);
        let rule = contract(
            &owner,
            &sym.name,
            sym.has_flag("static"),
            sym.params.len(),
            sym.ty == "void",
        )?;
        let supplier = owner == "java.util.Objects"
            && sym.params.len() == 2
            && self.qualified(id, &sym.params[1].ty).contains("Supplier");
        Some((
            rule,
            if supplier {
                Mutation::Unknown
            } else {
                Mutation::Pure
            },
        ))
    }
}

fn intersect(a: &[Constraint], b: &[Constraint]) -> Option<Vec<Constraint>> {
    use Constraint::*;
    a.iter()
        .zip(b)
        .map(|(&l, &r)| match (l, r) {
            (Any, c) | (c, Any) => Some(c),
            (NotNull, c @ (True | False)) | (c @ (True | False), NotNull) => Some(c),
            _ if l == r => Some(l),
            _ => None,
        })
        .collect()
}

/// StandardMethodContract.toNonIntersectingStandardContracts. Each clause
/// sees only the argument states left by the preceding clauses.
pub(super) fn disjoint(clauses: Vec<Contract>) -> Vec<Contract> {
    const LIMIT: usize = 300;
    if clauses.len() < 2 {
        return clauses;
    }
    let arity = clauses[0].constraints.len();
    let mut remaining = vec![vec![Constraint::Any; arity]];
    let mut result = Vec::new();
    for clause in clauses {
        if clause.constraints.len() != arity {
            return vec![];
        }
        let mut next = Vec::new();
        for state in remaining {
            if let Some(constraints) = intersect(&state, &clause.constraints) {
                result.push(Contract {
                    constraints,
                    ret: clause.ret,
                });
                if result.len() >= LIMIT {
                    return vec![];
                }
            }
            // The complement of (a && b) is (!a) or (a && !b).
            let mut prefix = vec![Constraint::Any; arity];
            for (i, &constraint) in clause.constraints.iter().enumerate() {
                if constraint == Constraint::Any {
                    continue;
                }
                prefix[i] = constraint.negate();
                if let Some(rest) = intersect(&state, &prefix) {
                    next.push(rest);
                    if next.len() > LIMIT {
                        return vec![];
                    }
                }
                prefix[i] = constraint;
            }
        }
        if next.is_empty() {
            break;
        }
        remaining = next;
    }
    result
}
