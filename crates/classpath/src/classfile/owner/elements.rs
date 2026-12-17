//! Child productions of ClsClassImpl, ClsMethodImpl and ClsTypeElementImpl.
//! A type under a modifier owner can have an external annotation path,
//! including qualifiers. Reference lists start with an empty path.
use super::{Header, Member};
use crate::classfile::annotations::visits::Attributes;
use rivo_java_se::generics::{self, Type, Variance};
use rivo_syntax::{OWNER_VISIT_LIMIT, java_primitive};

#[derive(Default)]
pub(super) struct Visits {
    pub(super) count: u32,
    #[cfg(test)]
    pub(super) trace: Vec<&'static str>,
}

impl Visits {
    pub(super) fn full(&self) -> bool {
        self.count >= OWNER_VISIT_LIMIT
    }
    pub(super) fn push(&mut self, _kind: &'static str) {
        if !self.full() {
            #[cfg(test)]
            self.trace.push(_kind);
            self.count += 1;
        }
    }

    pub(super) fn class(&mut self, header: &Header<'_>, attrs: &Attributes) {
        self.push("Class");
        self.member(attrs);
        self.push("Identifier");
        let interface = header.flags & 0x0200 != 0;
        let types = header.signature.and_then(generics::parse_class);
        self.push("ReferenceList"); // extends
        for (i, &name) in header.parents.iter().enumerate() {
            if self.full() {
                break;
            }
            if !interface && i == 1 {
                self.push("ReferenceList"); // implements
            }
            if matches!(
                name,
                "java/lang/Object"
                    | "java/lang/Enum"
                    | "java/lang/Record"
                    | "java/lang/annotation/Annotation"
            ) {
                continue;
            }
            if let Some(ty) = types.as_ref().and_then(|s| s.parents.get(i)) {
                self.reference(ty, false);
            } else {
                self.push("JavaCodeReferenceElement");
            }
        }
        if interface || header.parents.len() < 2 {
            self.push("ReferenceList");
        }
    }

    pub(super) fn field(&mut self, member: &Member<'_>, attrs: &Attributes) {
        self.push(if member.flags & 0x4000 != 0 {
            "EnumConstant"
        } else {
            "Field"
        });
        self.member(attrs);
        // ClsEnumConstantImpl.getTypeElement returns null.
        if member.flags & 0x4000 != 0 {
            self.push("Identifier");
            return;
        }
        let ty = member
            .signature
            .and_then(generics::parse_field)
            .or_else(|| generics::parse_field(member.descriptor));
        if let Some(ty) = ty {
            self.ty(&ty, true);
        } else {
            self.push("TypeElement");
        }
        self.push("Identifier");
    }

    pub(super) fn member(&mut self, attrs: &Attributes) {
        if attrs.deprecated {
            self.push("DocComment");
            self.push("DocTag");
            self.push("DocTag$NameElement");
        }
        self.modifiers(attrs, None);
    }

    pub(super) fn modifiers(&mut self, attrs: &Attributes, parameter: Option<u8>) {
        self.push("ModifierList");
        for (target, nodes) in &attrs.annotations {
            if *target == parameter {
                for &node in nodes {
                    self.push(node);
                }
            }
        }
    }

    pub(super) fn ty(&mut self, ty: &Type, external: bool) {
        self.push("TypeElement");
        match ty.variance {
            Variance::Any => return,
            Variance::Exact => {}
            Variance::Extends | Variance::Super => self.push("TypeElement"),
        }
        if ty.dimensions != 0 {
            self.push("TypeElement"); // deepest component, regardless of rank
        }
        if !java_primitive(&ty.name) && ty.name != "void" {
            self.reference(ty, external);
        }
    }

    fn reference(&mut self, ty: &Type, external: bool) {
        self.push("JavaCodeReferenceElement");
        if external {
            for _ in ty.name.matches('.') {
                if self.full() {
                    return;
                }
                self.push("JavaCodeReferenceElement");
            }
        }
        if external {
            for q in &ty.qualifiers {
                self.arguments(&q.arguments, external);
            }
        }
        self.arguments(&ty.arguments, external);
    }

    fn arguments(&mut self, args: &[Type], external: bool) {
        if !args.is_empty() {
            self.push("ReferenceParameterList");
            for argument in args {
                self.ty(argument, external);
            }
        }
    }
}
