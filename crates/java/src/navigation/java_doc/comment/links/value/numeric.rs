//! Numeric promotions for ConstantExpressionVisitor. Shift distance is
//! masked using the left operand's promoted width; integer division by zero
//! is not a constant while floating point division uses IEEE 754.
use super::Value;

fn compare<T: PartialOrd>(a: T, op: &str, b: T) -> Option<Value> {
    Some(Value::Bool(match op {
        "<" => a < b,
        "<=" => a <= b,
        ">" => a > b,
        ">=" => a >= b,
        "==" => a == b,
        "!=" => a != b,
        _ => return None,
    }))
}

fn floating<T>(a: T, op: &str, b: T, make: impl FnOnce(T) -> Value) -> Option<Value>
where
    T: std::ops::Add<Output = T>
        + std::ops::Sub<Output = T>
        + std::ops::Mul<Output = T>
        + std::ops::Div<Output = T>
        + std::ops::Rem<Output = T>
        + PartialOrd,
{
    Some(make(match op {
        "+" => a + b,
        "-" => a - b,
        "*" => a * b,
        "/" => a / b,
        "%" => a % b,
        _ => return compare(a, op, b),
    }))
}

impl Value {
    pub(super) fn integral(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v as i64),
            Self::Long(v) => Some(*v),
            Self::Char(v) => Some(*v as i64),
            _ => None,
        }
    }

    fn double(&self) -> Option<f64> {
        match self {
            Self::Float(v) => Some(*v as f64),
            Self::Double(v) => Some(*v),
            _ => Some(self.integral()? as f64),
        }
    }

    fn single(&self) -> Option<f32> {
        match self {
            Self::Float(v) => Some(*v),
            Self::Double(v) => Some(*v as f32),
            _ => Some(self.integral()? as f32),
        }
    }

    pub(super) fn cast(self, ty: &str) -> Option<Self> {
        match ty {
            "boolean" if matches!(self, Self::Bool(_)) => Some(self),
            "String" | "java.lang.String" if matches!(self, Self::Text(_)) => Some(self),
            "float" => Some(Self::Float(self.single()?)),
            "double" => Some(Self::Double(self.double()?)),
            "long" => Some(Self::Long(
                self.integral()
                    .or_else(|| self.double().map(|d| d as i64))?,
            )),
            _ => {
                let n = self
                    .integral()
                    .map(|n| n as i32)
                    .or_else(|| self.double().map(|d| d as i32))?;
                match ty {
                    "byte" => Some(Self::Int(n as i8 as i32)),
                    "short" => Some(Self::Int(n as i16 as i32)),
                    "char" => char::from_u32(n as u16 as u32).map(Self::Char),
                    "int" => Some(Self::Int(n)),
                    _ => None,
                }
            }
        }
    }

    pub(super) fn prefix(self, op: &str) -> Option<Self> {
        Some(match (self, op) {
            (Self::Bool(v), "!") => Self::Bool(!v),
            (Self::Int(v), "-") => Self::Int(v.wrapping_neg()),
            (Self::Long(v), "-") => Self::Long(v.wrapping_neg()),
            (Self::Float(v), "-") => Self::Float(-v),
            (Self::Double(v), "-") => Self::Double(-v),
            (Self::Int(v), "~") => Self::Int(!v),
            (Self::Long(v), "~") => Self::Long(!v),
            (Self::Char(v), _) => return Self::Int(v as i32).prefix(op),
            (v, "+") if v.double().is_some() => v,
            _ => return None,
        })
    }

    pub(super) fn numeric(self, op: &str, right: Self) -> Option<Self> {
        if matches!(self, Self::Double(_)) || matches!(right, Self::Double(_)) {
            return floating(self.double()?, op, right.double()?, Self::Double);
        }
        if matches!(self, Self::Float(_)) || matches!(right, Self::Float(_)) {
            return floating(self.single()?, op, right.single()?, Self::Float);
        }
        let (a, b) = (self.integral()?, right.integral()?);
        let left_wide = matches!(self, Self::Long(_));
        let wide =
            left_wide || (matches!(right, Self::Long(_)) && !matches!(op, "<<" | ">>" | ">>>"));
        let shift = (b as u32) & if wide { 63 } else { 31 };
        let result = match op {
            "+" => a.wrapping_add(b),
            "-" => a.wrapping_sub(b),
            "*" => a.wrapping_mul(b),
            "/" if b != 0 => a.wrapping_div(b),
            "%" if b != 0 => a.wrapping_rem(b),
            "<<" => a.wrapping_shl(shift),
            ">>" => a.wrapping_shr(shift),
            ">>>" if wide => ((a as u64) >> shift) as i64,
            ">>>" => ((a as u32) >> shift) as i64,
            "&" => a & b,
            "|" => a | b,
            "^" => a ^ b,
            _ => return compare(a, op, b),
        };
        Some(if wide {
            Self::Long(result)
        } else {
            Self::Int(result as i32)
        })
    }
}
