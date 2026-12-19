//! Assertions refine the observed value only on normal completion.
//! Match the declaring class or an unambiguous explicit library import.
mod spring;
use super::{Flow, Node, Value, bare, children, has_assignment, operator};
use rivo_java::Resolver;
use rivo_syntax::Kind;

const JUPITER: &str = "org.junit.jupiter.api.Assertions";
const JUNIT4: &str = "org.junit.Assert";
const ASSERTJ: &str = "org.assertj.core.api.Assertions";

impl Flow<'_> {
    pub(in crate::flow::nulls) fn assertion(&mut self, call: Node<'_>) {
        if call.kind() != "method_invocation" || self.path.facts.impossible {
            return;
        }
        let Some(name) = call.child_by_field_name("name") else {
            return;
        };
        let method = self.raw(name);
        match method {
            "assertNotNull" | "assertNull" | "assertTrue" | "assertFalse" => {
                self.junit(call, method);
            }
            "state" | "isTrue" | "notNull" | "isNull" | "hasText" | "hasLength" | "notEmpty"
                if self.spring_precondition(call, method) => {}
            "isNotNull" | "isNull" | "isEmpty" | "isNotEmpty" | "isNotBlank" | "hasSize" => {
                if let Some(slot) = self.fluent_subject(call, method) {
                    self.path.facts.assume(
                        slot,
                        if method == "isNull" {
                            Value::Null
                        } else {
                            Value::NonNull
                        },
                    );
                }
            }
            _ => {}
        }
    }

    fn junit(&mut self, call: Node<'_>, method: &str) {
        let Some(owner) = self.static_owner(call, &[JUPITER, JUNIT4]) else {
            return;
        };
        let Some(list) = call.child_by_field_name("arguments") else {
            return;
        };
        let args: Vec<_> = children(list).take(3).collect();
        if !(1..=2).contains(&args.len()) || has_assignment(list) {
            return;
        }
        let arg = if owner == JUNIT4 && args.len() == 2 {
            args[1]
        } else {
            args[0]
        };
        match method {
            "assertNotNull" | "assertNull" => {
                if let Some(i) = self.slot(arg) {
                    self.path.facts.assume(
                        i,
                        if method == "assertNull" {
                            Value::Null
                        } else {
                            Value::NonNull
                        },
                    );
                }
            }
            _ => {
                let truth = method == "assertTrue";
                let value = bare(arg);
                if value.kind() == "binary_expression"
                    && let Some(op @ ("==" | "!=")) = operator(value)
                    && ["left", "right"].iter().any(|name| {
                        value
                            .child_by_field_name(name)
                            .is_some_and(|v| bare(v).kind() == "null_literal")
                    })
                    && let Some(name) = call.child_by_field_name("name")
                {
                    let better = if truth == (op == "==") {
                        "assertNull"
                    } else {
                        "assertNotNull"
                    };
                    self.warn(
                        name,
                        "SimplifiableAssertion",
                        format!("'{method}()' can be simplified to '{better}()'"),
                    );
                }
                self.assert_boolean(arg, truth);
            }
        }
    }

    fn assert_boolean(&mut self, arg: Node<'_>, truth: bool) {
        let mut facts = Vec::new();
        self.boolean_input(arg, truth, &mut facts, 0);
        for (i, value) in facts {
            self.path.facts.assume(i, value);
        }
    }

    fn fluent_subject(&self, call: Node<'_>, method: &str) -> Option<usize> {
        let checks = self.checks.as_ref()?;
        // Minimal project declarations alone do not carry the fluent
        // library's contract in the reference profile.
        if !checks.enhanced && !self.binary_owner(ASSERTJ) {
            return None;
        }
        let terminal = call.child_by_field_name("arguments")?;
        if children(terminal).take(2).count() != usize::from(method == "hasSize")
            || has_assignment(terminal)
        {
            return None;
        }
        let mut n = bare(call.child_by_field_name("object")?);
        for _ in 0..8 {
            if n.kind() != "method_invocation" {
                return None;
            }
            let list = n.child_by_field_name("arguments")?;
            match self.raw(n.child_by_field_name("name")?) {
                "assertThat" => {
                    self.static_owner(n, &[ASSERTJ])?;
                    let mut args = children(list);
                    let first = args.next()?;
                    return if args.next().is_some() {
                        None
                    } else {
                        self.slot(first)
                    };
                }
                "as" | "describedAs" if !has_assignment(list) => {
                    n = bare(n.child_by_field_name("object")?);
                }
                _ => return None,
            }
        }
        None
    }

    fn binary_owner(&self, name: &str) -> bool {
        let Some(checks) = self.checks.as_ref() else {
            return false;
        };
        matches!(checks.db.types_named(name), [id] if checks.db.path(id.file).contains("!/"))
    }

    fn static_owner(&self, call: Node<'_>, owners: &[&'static str]) -> Option<&'static str> {
        let checks = self.checks.as_ref()?;
        let db = checks.db;
        let unit = db.unit(checks.file);
        let name = call.child_by_field_name("name")?;
        let method = self.raw(name);
        let owner = |path: &str| owners.iter().copied().find(|&s| s == path);
        if let Some(site) = db.reference_at(checks.file, name.start_byte() as u32)
            && let Some(def) = Resolver::new(db).definition(site)
        {
            let symbol = db.symbol(def.symbol);
            if symbol.kind != Kind::Method || !symbol.has_flag("static") {
                return None;
            }
            return owner(&db.fqn(db.owner_type(def.symbol)?));
        }
        let qualifier = call.child_by_field_name("object").map(|q| self.raw(q));
        if let Some(q) = qualifier {
            let first = q.split('.').next()?;
            if self.lookup(first, call.start_byte()).is_some()
                || unit
                    .symbols
                    .iter()
                    .any(|s| s.name == first && (s.kind.is_type() || s.kind == Kind::Field))
            {
                return None;
            }
            if q.contains('.') {
                return owner(q);
            }
            } else if unit
            .symbols
            .iter()
            .any(|s| s.kind == Kind::Method && s.name == method)
        {
            return None;
        }
        let mut matches = unit.imports.iter().filter_map(|import| {
            if import.is_static != qualifier.is_none() {
                return None;
            }
            let (path, ident) = import.path.rsplit_once('.')?;
            (ident == qualifier.unwrap_or(method)).then_some(if import.is_static {
                path
            } else {
                &import.path
            })
        });
        let found = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        owner(found)
    }
}
