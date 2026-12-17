//! Compiled Java has a different child tree from its source attachment.
//! Walk the classfile declarations in stub order and record each reachable
//! method with the number of its parameters reached by the same scan.
mod elements;
#[cfg(test)]
mod tests;
use super::{
    Header, Member,
    view::{self, Details, Pass},
};
use anyhow::{Context, Result, ensure};
use elements::Visits;
use rivo_core::Budget;
use rivo_java_se::{descriptor, generics};
use rivo_syntax::Kind;
use std::collections::HashSet;

pub(crate) struct Method {
    pub name: String,
    pub descriptor: String,
    pub parameters: usize,
}

pub(crate) struct Class {
    pub name: String,
    pub methods: Vec<Method>,
}

#[derive(Default)]
pub(crate) struct Walk {
    visits: Visits,
    pub classes: Vec<Class>,
}

impl Walk {
    /// InnerClasses is ordered. Fetch each child from its declaring archive
    /// only after finishing its parent's fields and methods.
    pub fn read(
        root: &str,
        budget: &Budget,
        mut bytes: impl FnMut(&str) -> Result<Option<Vec<u8>>>,
    ) -> Result<Option<Self>> {
        let mut result = Self::default();
        let mut seen = HashSet::new();
        let mut pending = vec![(root.to_owned(), false)];
        let mut expanded = 0;
        // Names and signatures can reuse a single constant pool entry.
        // Bound their total expansion independently of compressed and raw bytes.
        let mut remaining = crate::declarations::MAX_BYTES;
        let mut charge = |size: usize| -> Result<()> {
            remaining = remaining
                .checked_sub(size as u64)
                .context("Compiled owner exceeds declaration budget")?;
            Ok(())
        };
        charge(root.len())?;
        while let Some((name, instance)) = pending.pop() {
            if result.visits.full() {
                break;
            }
            budget.check()?;
            if !seen.insert(name.clone()) {
                continue;
            }
            let Some(data) = bytes(&name)? else {
                if name == root {
                    return Ok(None);
                }
                continue;
            };
            let (header, items, view) = view::parse_with(&data, Pass::Owner)?;
            ensure!(header.name == name, "Class and archive entry disagree");
            let mut methods = Vec::new();
            let enumeration = view.is_enum;
            let attrs = view.owner_attributes(None, Kind::Class, 0, &mut expanded)?;
            result.visits.class(&header, &attrs);
            for (i, item) in items.iter().enumerate() {
                if result.visits.full() {
                    break;
                }
                if i.is_multiple_of(64) {
                    budget.check()?;
                }
                charge(
                    item.name.len() + item.descriptor.len() + item.signature.map_or(0, str::len),
                )?;
                if !item.descriptor.starts_with('(') {
                    let attrs = view.owner_attributes(Some(i), Kind::Field, 0, &mut expanded)?;
                    result.visits.field(item, &attrs);
                    continue;
                }
                if enumeration && enum_helper(item) {
                    continue;
                }
                let (descriptor, _) =
                    item.visible_descriptor(enumeration, instance || view.enclosing_instance)?;
                methods.push(result.visits.method(
                    &view,
                    item,
                    i,
                    descriptor.into_owned(),
                    &mut expanded,
                )?);
            }
            result.classes.push(Class {
                name: name.replace(['/', '$'], "."),
                methods,
            });
            if result.visits.full() {
                break;
            }
            // ClsClassImpl omits anonymous and local classes from getOwnInnerClasses.
            for (child, flags) in view.inner.into_iter().rev() {
                ensure!(pending.len() < 8192, "Too many nested declarations");
                charge(child.len())?;
                pending.push((child.to_owned(), flags & 8 == 0));
            }
        }
        Ok(Some(result))
    }
}

fn enum_helper(item: &Member<'_>) -> bool {
    (item.name == "values" && item.descriptor.starts_with("()"))
        || (item.name == "valueOf" && item.descriptor.starts_with("(Ljava/lang/String;)"))
}

impl Visits {
    fn method(
        &mut self,
        view: &Details<'_>,
        item: &Member<'_>,
        i: usize,
        descriptor: String,
        expanded: &mut usize,
    ) -> Result<Method> {
        let types = item
            .signature
            .and_then(generics::parse_method)
            .or_else(|| generics::parse_method(&descriptor))
            .context("Invalid method signature")?;
        let kind = if item.name == "<init>" {
            Kind::Constructor
        } else {
            Kind::Method
        };
        let attrs = view.owner_attributes(Some(i), kind, types.inputs.len(), expanded)?;
        self.push("Method");
        self.member(&attrs);
        if kind == Kind::Method {
            self.ty(&types.output, true);
        }
        self.push("Identifier");
        self.push("ParameterList");
        let mut parameters = 0;
        for (index, arg) in types.inputs.iter().enumerate() {
            if self.full() {
                break;
            }
            self.push("Parameter");
            parameters += 1;
            self.modifiers(&attrs, Some(index as u8));
            self.ty(arg, true);
        }
        self.push("ReferenceList");
        for _ in &item.exceptions {
            self.push("JavaCodeReferenceElement");
        }
        Ok(Method {
            name: item.name.to_owned(),
            descriptor,
            parameters,
        })
    }
}

impl Member<'_> {
    /// StubBuildingVisitor.visitMethod omits the enum name and ordinal
    /// and the non-static enclosing instance from constructor signatures.
    /// Bytecode edges still use the original JVM descriptor.
    pub(crate) fn visible_descriptor(
        &self,
        enumeration: bool,
        inner: bool,
    ) -> Result<(std::borrow::Cow<'_, str>, usize)> {
        let hidden = if self.name != "<init>" {
            0
        } else if enumeration && self.descriptor.starts_with("(Ljava/lang/String;I") {
            2
        } else if !enumeration && inner && !self.descriptor.starts_with("()") {
            1
        } else {
            0
        };
        if hidden == 0 {
            return Ok((std::borrow::Cow::Borrowed(self.descriptor), 0));
        }
        let mut tail = self
            .descriptor
            .strip_prefix('(')
            .context("Missing descriptor")?;
        for _ in 0..hidden {
            descriptor::take_type(&mut tail).context("Missing constructor parameter")?;
        }
        Ok((std::borrow::Cow::Owned(format!("({tail}")), hidden))
    }
}
