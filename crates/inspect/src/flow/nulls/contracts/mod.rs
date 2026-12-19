//! Static call summaries for source and classfile declarations. Contract
//! evaluation never runs project bytecode or annotation processors.
mod assertions;
mod binding;
mod parse;
mod predicates;
mod signature;

use super::{DATA, Flow, Node, Path, Value, bare, children, operator};
use parse::{Action, Clause, Test};

// JVMS 4.3.3 limits a method descriptor to 255 parameter units. The
// arity is a safe upper bound here even for instance and wide parameters.
const MAX_PARAMETERS: usize = 255;

type Requirement = (usize, Value);
struct Summary {
    rules: Vec<Clause>,
    result: Value,
    read: Option<super::facts::Read>,
    elements: u8,
    required: Vec<usize>,
    arity: usize,
}

#[derive(Default)]
pub(super) struct Effect {
    yes: Vec<Requirement>,
    no: Vec<Requirement>,
    returns: Option<bool>,
}

impl Effect {
    pub(super) fn refine(&self, yes: &mut Path, no: &mut Path) {
        for &(i, v) in &self.yes {
            yes.facts.assume(i, v)
        }
        for &(i, v) in &self.no {
            no.facts.assume(i, v)
        }
        yes.facts.impossible |= self.returns == Some(false);
        no.facts.impossible |= self.returns == Some(true);
    }
}

enum Match {
    Always,
    Pending(usize, Test),
    Unproven,
}

impl Flow<'_> {
    fn applies(&self, rule: &Clause, args: &[Node<'_>], inputs: &[Value]) -> Match {
        let mut state = Match::Always;
        for &(i, test) in &rule.tests {
            match self.satisfied(args[i], test, inputs[i]) {
                Some(true) => {}
                Some(false) => return Match::Unproven,
                None if matches!(state, Match::Always) => state = Match::Pending(i, test),
                None => return Match::Unproven,
            }
        }
        state
    }

    /// Return the indices of `@NotNull` parameters for a `method_invocation` so
    /// the expression walker can check each argument immediately after evaluating
    /// it (left-to-right), matching IDEA's `ControlFlowAnalyzer`.
    pub(in crate::flow) fn required_arguments(&self, call: Node<'_>) -> Vec<usize> {
        if self.path.facts.impossible || call.kind() != "method_invocation" {
            return Vec::new();
        }
        let Some(list) = call.child_by_field_name("arguments") else {
            return Vec::new();
        };
        if self.raw(list).contains(['=', '+', '-']) && has_assignment(list) {
            return Vec::new();
        }
        let Some(summary) = self.binding(call) else {
            return Vec::new();
        };
        if children(list).count() != summary.arity {
            return Vec::new();
        }
        summary.required
    }

    pub(in crate::flow) fn check_required_arg(&mut self, arg: Node<'_>) {
        if self.path.facts.impossible {
            return;
        }
        let message = match self.value(arg) {
            Value::Null => "Passing 'null' argument to parameter annotated as non-null".to_owned(),
            Value::Nullable if arg.byte_range().len() <= 1024 => {
                format!("Argument '{}' might be null", self.raw(arg))
            }
            _ => return,
        };
        self.warn(arg, DATA, message);
        if let Some(slot) = self.slot(arg) {
            self.path.facts.assume(slot, Value::NonNull);
        }
    }

    /// Lazily check via JVMS §6 bytecode analysis (`NonNullInAnalysis`) whether
    /// parameter `idx` of a resolved binary JAR method is guaranteed `@NotNull`.
    /// Only invoked when `arg` is already proven `Null` or `Nullable` (zero cost otherwise).
    pub(in crate::flow) fn check_binary_inferred_arg(
        &mut self,
        call: Node<'_>,
        arg: Node<'_>,
        idx: usize,
    ) {
        if self.path.facts.impossible || !matches!(self.value(arg), Value::Null | Value::Nullable) {
            return;
        }
        let Some(checks) = self.checks.as_ref() else {
            return;
        };
        let Some(name_node) = call.child_by_field_name("name") else {
            return;
        };
        let Some(site) = checks
            .db
            .reference_at(checks.file, name_node.start_byte() as u32)
        else {
            return;
        };
        let Some(target) = rivo_java::Resolver::new(checks.db)
            .definition(site)
            .map(|d| d.symbol)
        else {
            return;
        };
        if !checks.db.path(target.file).ends_with(".class") {
            return;
        }
        let sym = checks.db.symbol(target);
        if sym.kind != rivo_syntax::Kind::Method
            || idx >= sym.params.len()
            || sym.params.last().is_some_and(|p| p.ty.ends_with("..."))
        {
            return;
        }
        let Some(owner) = checks.db.owner_type(target) else {
            return;
        };
        let owner_fqn = checks.db.fqn(owner);
        let param_types: Vec<String> = sym.params.iter().map(|p| p.ty.clone()).collect();
        if checks.classpath.is_binary_param_not_null(
            &owner_fqn,
            &sym.name,
            &param_types,
            idx,
            self.budget,
        ) {
            self.check_required_arg(arg);
        }
    }

    pub(super) fn contract(&mut self, call: Node<'_>) {
        if self.path.facts.impossible || call.kind() != "method_invocation" {
            return;
        }
        let Some(summary) = self.binding(call) else {
            return;
        };
        let (Some(list), Some(name)) = (
            call.child_by_field_name("arguments"),
            call.child_by_field_name("name"),
        ) else {
            return;
        };
        let args = children(list).collect::<Vec<_>>();
        if args.len() != summary.arity {
            return;
        }
        // A later argument may mutate the binding of an earlier one.
        // Do not project call preconditions onto a different value.
        if self.raw(list).contains(['=', '+', '-']) && has_assignment(list) {
            return;
        }
        // Required `@NotNull` argument checks already ran left-to-right while
        // evaluating `arguments` in `expressions.rs`.
        let mut effect = Effect::default();
        // Arguments can be expressions with no stable slot (for example
        // array elements). The call still operates on the same evaluated
        // value throughout all clauses, even if it returns that argument.
        let mut inputs = args.iter().map(|&n| self.value(n)).collect::<Vec<_>>();
        let mut value = summary.result;
        for rule in &summary.rules {
            let matched = self.applies(rule, &args, &inputs);
            match (matched, &rule.action) {
                (Match::Always, Action::Fail) => {
                    if !rule.tests.is_empty() {
                        self.warn(
                            name,
                            DATA,
                            format!(
                                "The call to '{}' always fails, according to its method contracts",
                                self.raw(name)
                            ),
                        );
                        self.null_arguments(&args);
                    }
                    self.path.facts.impossible = true;
                    return;
                }
                (Match::Pending(index, test), Action::Fail) => {
                    if let Test::IsNull(null) = test {
                        inputs[index] = if null { Value::NonNull } else { Value::Null };
                    }
                    let mut facts = Vec::new();
                    self.exclude(args[index], test, &mut facts);
                    for (i, v) in facts {
                        self.path.facts.assume(i, v);
                    }
                }
                (Match::Pending(index, test), Action::Boolean(val)) => {
                    let opposite = if *val {
                        &mut effect.no
                    } else {
                        &mut effect.yes
                    };
                    self.exclude(args[index], test, opposite);
                }
                (Match::Always, action) => {
                    match action {
                        Action::Boolean(val) => effect.returns = Some(*val),
                        Action::Return(v) => value = *v,
                        Action::Argument(index) => value = inputs[*index],
                        Action::Fail => unreachable!(),
                    };
                    self.null_arguments(&args);
                    break;
                }
                _ => {}
            }
        }
        if let Some(checks) = self.checks.as_mut() {
            if let Some(key) = summary.read {
                checks.reads.insert(call.id(), key);
                if let Some(known) = self.path.facts.read(key) {
                    value = known;
                }
            }
            if summary.elements != 0 {
                checks.array_results.insert(call.id(), summary.elements);
            }
            if value != Value::Unknown {
                checks.choices.insert(call.id(), value);
            }
            if !effect.no.is_empty() || !effect.yes.is_empty() || effect.returns.is_some() {
                checks.effects.insert(call.id(), effect);
            }
        }
    }

    fn null_arguments(&mut self, args: &[Node<'_>]) {
        for &arg in args {
            if arg.kind() == "identifier" && self.value(arg) == Value::Null {
                self.known_null(arg);
            }
        }
    }
}

fn has_assignment(list: Node<'_>) -> bool {
    let mut cursor = list.walk();
    for _ in 0..4096 {
        if matches!(
            cursor.node().kind(),
            "assignment_expression" | "update_expression"
        ) {
            return true;
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return false;
            }
        }
    }
    true
}
