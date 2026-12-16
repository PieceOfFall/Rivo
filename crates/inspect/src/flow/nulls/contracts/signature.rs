//! Project parameter annotations onto the declaring method's initial slots.
//! Lambdas and nested classes have separate arguments and return contracts.
use super::{
    DATA, Flow, Node, Value,
    binding::{declared, nonnull_label},
};
use crate::flow::Returns;

impl Flow<'_> {
    pub(in crate::flow) fn entry_contracts(&mut self) {
        let Some(checks) = self.checks.as_ref() else {
            return;
        };
        let Some(id) = checks.method else { return };
        let method = checks.db.symbol(id);
        let unit = checks.db.unit(id.file);
        for (i, (local, param)) in self.locals.iter().zip(&method.params).enumerate() {
            if local.at != param.at.start as usize {
                continue;
            }
            let (value, elements) =
                declared(unit, param.at, unit.parameter_annotations(param), true);
            if param.ty.ends_with("...") {
                if checks.enhanced && value == Value::Nullable {
                    self.path.facts.set_elements(i, 1);
                }
                continue;
            }
            if value != Value::Unknown {
                self.path.facts.set(i, value);
            }
            if elements != 0 {
                self.path.facts.set_elements(i, elements);
            }
        }
    }
}

impl Flow<'_> {
    pub(in crate::flow) fn return_contract(&mut self, expr: Node<'_>) {
        if self.returns != Returns::Value || expr.byte_range().len() > 1024 {
            return;
        }
        let Some(checks) = self.checks.as_ref() else {
            return;
        };
        let Some(id) = checks.method else { return };
        let value = self.value(expr);
        if !matches!(value, Value::Nullable | Value::Null) {
            return;
        }
        let Some(label) = nonnull_label(checks.db.unit(id.file), checks.db.symbol(id)) else {
            return;
        };
        let reason = if expr.kind() == "null_literal" {
            "'null' is returned".to_owned()
        } else {
            format!(
                "Expression '{}' might evaluate to null but is returned",
                self.raw(expr)
            )
        };
        self.warn(
            expr,
            DATA,
            format!("{reason} by the method declared as @{label}"),
        );
    }
}
