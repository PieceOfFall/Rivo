//! JVMS 4.7.9.1. Accept complete signatures only. Limit size, branching,
//! array rank and nesting even when called on an external dependency.
use super::{ClassSignature, Parameter, Signature, Type, Variance};

struct Parser<'a> {
    input: &'a str,
    remaining: usize,
}

pub fn parse_method(text: &str) -> Option<Signature> {
    let mut p = Parser::new(text)?;
    let parameters = p.parameters()?;
    p.eat('(').then_some(())?;
    let mut inputs = Vec::new();
    let mut slots = 0;
    while !p.eat(')') {
        let ty = p.ty(0, false)?;
        slots += if ty.dimensions == 0 && matches!(ty.name.as_str(), "double" | "long") {
            2
        } else {
            1
        };
        if slots > 255 {
            return None;
        }
        inputs.push(ty);
    }
    let output = p.ty(0, true)?;
    let mut throws = Vec::new();
    while p.eat('^') {
        if !p.input.starts_with(['L', 'T']) {
            return None;
        }
        throws.push(p.ty(0, false)?);
    }
    p.input.is_empty().then_some(Signature {
        parameters,
        inputs,
        output,
        throws,
    })
}

pub fn parse_field(text: &str) -> Option<Type> {
    let mut p = Parser::new(text)?;
    let field = p.reference(0)?;
    p.input.is_empty().then_some(field)
}

/// The catalog stores both generic Signature attributes and erased field
/// descriptors. Only the latter may have a scalar primitive at the root.
pub(super) fn field_type(text: &str) -> Option<Type> {
    let mut p = Parser::new(text)?;
    let field = p.ty(0, false)?;
    p.input.is_empty().then_some(field)
}

pub fn parse_class(text: &str) -> Option<ClassSignature> {
    let mut p = Parser::new(text)?;
    let parameters = p.parameters()?;
    let mut parents = Vec::new();
    while !p.input.is_empty() {
        if !p.input.starts_with('L') {
            return None;
        }
        parents.push(p.ty(0, false)?);
    }
    (!parents.is_empty()).then_some(ClassSignature {
        parameters,
        parents,
    })
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Option<Self> {
        (input.len() <= u16::MAX as usize).then_some(Self {
            input,
            remaining: 4096,
        })
    }

    fn eat(&mut self, c: char) -> bool {
        if let Some(rest) = self.input.strip_prefix(c) {
            self.input = rest;
            true
        } else {
            false
        }
    }

    fn word(&mut self) -> Option<&'a str> {
        let end = self
            .input
            .find(['.', '/', ';', '[', '<', '>', ':', '(', ')', '^'])?;
        if end == 0 {
            return None;
        }
        let (name, tail) = self.input.split_at(end);
        self.input = tail;
        Some(name)
    }

    fn parameters(&mut self) -> Option<Vec<Parameter>> {
        let mut result = Vec::new();
        if !self.eat('<') {
            return Some(result);
        }
        while !self.eat('>') {
            let name = self.word()?.to_owned();
            self.eat(':').then_some(())?;
            let mut bounds = Vec::new();
            if !self.input.starts_with(':') {
                bounds.push(self.reference(0)?);
            }
            while self.eat(':') {
                bounds.push(self.reference(0)?);
            }
            result.push(Parameter { name, bounds });
        }
        (!result.is_empty()).then_some(result)
    }

    fn reference(&mut self, depth: usize) -> Option<Type> {
        if !self.input.starts_with(['L', 'T', '[']) {
            return None;
        }
        self.ty(depth, false)
    }

    fn arguments(&mut self, depth: usize) -> Option<Vec<Type>> {
        let mut result = Vec::new();
        if !self.eat('<') {
            return Some(result);
        }
        while !self.eat('>') {
            if self.eat('*') {
                self.remaining = self.remaining.checked_sub(1)?;
                result.push(Type {
                    name: "java.lang.Object".into(),
                    qualifiers: Box::default(),
                    arguments: Vec::new(),
                    dimensions: 0,
                    variable: false,
                    variance: Variance::Any,
                });
                continue;
            }
            let variance = if self.eat('+') {
                Variance::Extends
            } else if self.eat('-') {
                Variance::Super
            } else {
                Variance::Exact
            };
            let mut argument = self.reference(depth + 1)?;
            argument.variance = variance;
            result.push(argument);
        }
        (!result.is_empty()).then_some(result)
    }

    fn ty(&mut self, depth: usize, allow_void: bool) -> Option<Type> {
        if depth >= 32 {
            return None;
        }
        self.remaining = self.remaining.checked_sub(1)?;
        let mut dimensions = 0;
        while self.eat('[') {
            dimensions += 1;
            if dimensions > 255 {
                return None;
            }
        }
        let mut arguments = Vec::new();
        let mut qualifiers = Vec::new();
        let variable = self.eat('T');
        let name = if variable {
            let name = self.word()?.to_owned();
            self.eat(';').then_some(())?;
            name
        } else if self.eat('L') {
            let mut name = self.word()?.to_owned();
            while self.eat('/') {
                name.push('.');
                name.push_str(self.word()?);
            }
            arguments = self.arguments(depth)?;
            while self.eat('.') {
                if !arguments.is_empty() {
                    qualifiers.push(super::Qualifier {
                        end: name.len(),
                        arguments,
                    });
                }
                name.push('.');
                name.push_str(self.word()?);
                // Only the final class's parameters are declared directly
                // on this type. Do not shift them by outer type arguments.
                arguments = self.arguments(depth)?;
            }
            self.eat(';').then_some(())?;
            name.replace('$', ".")
        } else {
            let primitive = match self.input.as_bytes().first()? {
                b'V' if allow_void && dimensions == 0 => "void",
                b'Z' => "boolean",
                b'B' => "byte",
                b'C' => "char",
                b'D' => "double",
                b'F' => "float",
                b'I' => "int",
                b'J' => "long",
                b'S' => "short",
                _ => return None,
            };
            self.input = &self.input[1..];
            primitive.to_owned()
        };
        Some(Type {
            name,
            qualifiers: qualifiers.into_boxed_slice(),
            arguments,
            variable,
            dimensions,
            variance: Variance::Exact,
        })
    }
}
