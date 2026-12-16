//! Resolve signatures before sending an invocation. In particular, JDWP
//! numeric conversions must not introduce Java narrowing overloads.
use super::arithmetic;
use crate::vm::Vm;
use anyhow::{Context, Result, ensure};
use rivo_java_se::descriptor;
use rivo_jdwp::{Invocation, Value};
use std::collections::HashSet;

fn parameters(signature: &str) -> Option<Vec<&str>> {
    let mut rest = descriptor::parameters(signature)?;
    let mut parts = vec![];
    while !rest.is_empty() {
        parts.push(descriptor::take_type(&mut rest)?);
    }
    Some(parts)
}

struct Candidate {
    class: u64,
    method: u64,
    params: Vec<String>,
}

impl Vm {
    fn more_specific(&mut self, left: &Candidate, right: &Candidate) -> Result<bool> {
        for (x, y) in left.params.iter().zip(&right.params) {
            if x != y && !self.convertible(x, y)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(super) fn call_method(
        &mut self,
        thread: u64,
        kind: Invocation,
        mut class: u64,
        name: &str,
        args: &[Value],
    ) -> Result<Value> {
        let constructor = kind == Invocation::Constructor;
        ensure!(
            name != "<clinit>" && (name == "<init>") == constructor,
            "Invalid JVM initializer"
        );
        ensure!(args.len() <= 255, "Too many JVM method arguments");
        let actual = args
            .iter()
            .map(|v| self.actual_type(*v))
            .collect::<Result<Vec<_>>>()?;
        let mut candidates = vec![];
        let mut seen = HashSet::new();
        for _ in 0..64 {
            if class == 0 {
                break;
            }
            let methods = self.methods(class)?;
            'method: for m in methods.iter().filter(|m| {
                m.name == name
                    && m.is_static() == (kind == Invocation::Static)
                    && m.flags & 0x40 == 0
            }) {
                let Some(params) = parameters(&m.signature) else {
                    continue;
                };
                if params.len() != args.len()
                    || !seen.insert(descriptor::parameters(&m.signature).unwrap().to_owned())
                {
                    continue;
                }
                ensure!(seen.len() <= 512, "Too many JVM overloads");
                for (a, p) in actual.iter().zip(&params) {
                    if !self.convertible(a, p)? {
                        continue 'method;
                    }
                }
                let candidate = Candidate {
                    class,
                    method: m.id,
                    params: params.into_iter().map(str::to_owned).collect(),
                };
                if actual == candidate.params {
                    return self.wire.invoke_as(thread, kind, class, m.id, args);
                }
                candidates.push(candidate);
            }
            // Constructors are not inherited. Searching a superclass would
            // construct the wrong type and can run unrelated application code.
            if constructor {
                break;
            }
            class = self.wire.superclass(class)?;
        }
        let mut best = candidates
            .first()
            .with_context(|| format!("No applicable JVM method '{name}'"))?;
        for other in candidates.iter().skip(1) {
            if self.more_specific(other, best)? {
                best = other
            }
        }
        for other in &candidates {
            ensure!(
                self.more_specific(best, other)?,
                "Ambiguous JVM method '{name}'"
            );
        }
        let values = args
            .iter()
            .zip(&best.params)
            .map(|(v, ty)| arithmetic::coerce(*v, ty))
            .collect::<Result<Vec<_>>>()?;
        self.wire
            .invoke_as(thread, kind, best.class, best.method, &values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_array_class_and_primitive_descriptors() {
        assert_eq!(
            parameters("([I[[Ljava/lang/Object;D)V"),
            Some(vec!["[I", "[[Ljava/lang/Object;", "D"])
        );
        assert_eq!(parameters("([[)V"), None);
    }
}
