//! Spring 5 has Java 8 guard overloads without Spring 7's @Contract.
//! Source contracts are evaluated separately by the ordinary binder.
use super::{Flow, Node, Value, children, has_assignment};

const ASSERT: &str = "org.springframework.util.Assert";

impl Flow<'_> {
    pub(super) fn spring_precondition(&mut self, call: Node<'_>, method: &str) -> bool {
        let Some(arguments) = call.child_by_field_name("arguments") else {
            return false;
        };
        let arity = children(arguments).take(3).count();
        if !(1..=2).contains(&arity)
            || !self.binary_owner(ASSERT)
            || self.static_owner(call, &[ASSERT]).is_none()
            || has_assignment(arguments)
        {
            return false;
        }
        let Some(first) = children(arguments).next() else {
            return false;
        };
        match method {
            "state" | "isTrue" => self.assert_boolean(first, true),
            _ => {
                if let Some(slot) = self.slot(first) {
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
        }
        true
    }
}
