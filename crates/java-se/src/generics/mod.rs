//! Generic declarations from the Java Virtual Machine Signature attribute.
//! This decoder is independent of project names and source type resolution.
mod catalog;
mod parse;
pub(crate) use catalog::Catalog;
pub use catalog::{Class, Method, class, class_for_inheritance, may_throw, may_throw_with_arity};
pub use parse::{parse_class, parse_field, parse_method};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub enum Variance {
    #[default]
    Exact,
    Extends,
    Super,
    Any,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Qualifier {
    /// Byte offset of the separator after this component in Type.name.
    pub end: usize,
    pub arguments: Vec<Type>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Type {
    pub name: String,
    /// Type arguments on non-static enclosing classes in source order.
    /// The final class has its own arguments, independent of this list.
    pub qualifiers: Box<[Qualifier]>,
    pub arguments: Vec<Type>,
    pub variable: bool,
    pub dimensions: usize,
    pub variance: Variance,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parameter {
    pub name: String,
    pub bounds: Vec<Type>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ClassSignature {
    pub parameters: Vec<Parameter>,
    pub parents: Vec<Type>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Signature {
    pub parameters: Vec<Parameter>,
    pub inputs: Vec<Type>,
    pub output: Type,
    /// JVMS ThrowsSignature entries preserve declared type variables.
    pub throws: Vec<Type>,
}

impl std::fmt::Display for Type {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.variance {
            Variance::Any => return f.write_str("?"),
            Variance::Extends => f.write_str("? extends ")?,
            Variance::Super => f.write_str("? super ")?,
            Variance::Exact => (),
        }
        let mut start = 0;
        for q in &self.qualifiers {
            f.write_str(self.name.get(start..q.end).ok_or(std::fmt::Error)?)?;
            write_args(f, &q.arguments)?;
            start = q.end;
        }
        f.write_str(self.name.get(start..).ok_or(std::fmt::Error)?)?;
        write_args(f, &self.arguments)?;
        for _ in 0..self.dimensions {
            f.write_str("[]")?;
        }
        Ok(())
    }
}

fn write_args(f: &mut std::fmt::Formatter<'_>, arguments: &[Type]) -> std::fmt::Result {
    if !arguments.is_empty() {
        f.write_str("<")?;
        for (i, arg) in arguments.iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            write!(f, "{arg}")?;
        }
        f.write_str(">")?;
    }
    Ok(())
}
