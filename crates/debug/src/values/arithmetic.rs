//! JVM numeric promotion and wrapping integer arithmetic.
use anyhow::{Result, bail, ensure};
use rivo_jdwp::Value;

pub fn integer(v: Value) -> Result<i64> {
    Ok(match v {
        Value::Int(x) => x as i64,
        Value::Char(x) => x as i64,
        Value::Short(x) => x as i64,
        Value::Byte(x) => x as i64,
        Value::Long(x) => x,
        _ => bail!("Expected an integer"),
    })
}
fn double(v: Value) -> Result<f64> {
    Ok(match v {
        Value::Double(x) => x,
        Value::Float(x) => x as f64,
        _ => integer(v)? as f64,
    })
}

pub fn coerce(v: Value, signature: &str) -> Result<Value> {
    let tag = signature.as_bytes().first().copied().unwrap_or_default();
    if tag == v.tag() {
        return Ok(v);
    }
    Ok(match tag {
        b'B' => Value::Byte(integer(v)?.try_into()?),
        b'S' => Value::Short(integer(v)?.try_into()?),
        b'C' => Value::Char(integer(v)?.try_into()?),
        b'I' => Value::Int(integer(v)?.try_into()?),
        b'J' => Value::Long(integer(v)?),
        b'F' => Value::Float(double(v)? as f32),
        b'D' => Value::Double(double(v)?),
        b'L' | b'[' if matches!(v, Value::Object { .. }) => v,
        _ => bail!("Value is not assignable to {signature}"),
    })
}

pub fn unary(op: &str, value: Value) -> Result<Value> {
    Ok(match (op, value) {
        ("!", Value::Bool(x)) => Value::Bool(!x),
        ("-", Value::Double(x)) => Value::Double(-x),
        ("-", Value::Float(x)) => Value::Float(-x),
        ("-", Value::Long(x)) => Value::Long(x.wrapping_neg()),
        ("-", x) => Value::Int((integer(x)? as i32).wrapping_neg()),
        ("+", x) => {
            double(x)?;
            x
        }
        ("~", Value::Long(x)) => Value::Long(!x),
        ("~", x) => Value::Int(!(integer(x)? as i32)),
        _ => bail!("Invalid unary operator {op}"),
    })
}

macro_rules! numeric {
    ($x:expr,$y:expr,$op:expr,$v:ident) => {{
        let (x, y) = ($x, $y);
        match $op {
            "<" => Value::Bool(x < y),
            "<=" => Value::Bool(x <= y),
            ">" => Value::Bool(x > y),
            ">=" => Value::Bool(x >= y),
            "==" => Value::Bool(x == y),
            "!=" => Value::Bool(x != y),
            "+" => Value::$v(x + y),
            "-" => Value::$v(x - y),
            "*" => Value::$v(x * y),
            "/" => Value::$v(x / y),
            "%" => Value::$v(x % y),
            op => bail!("Invalid numeric operator {op}"),
        }
    }};
}
macro_rules! integral {
    ($x:expr,$y:expr,$op:expr,$v:ident,$u:ty) => {{
        let (x, y) = ($x, $y);
        match $op {
            "+" => Value::$v(x.wrapping_add(y)),
            "-" => Value::$v(x.wrapping_sub(y)),
            "*" => Value::$v(x.wrapping_mul(y)),
            "/" => {
                ensure!(y != 0, "java.lang.ArithmeticException : / by zero");
                Value::$v(x.wrapping_div(y))
            }
            "%" => {
                ensure!(y != 0, "java.lang.ArithmeticException : / by zero");
                Value::$v(x.wrapping_rem(y))
            }
            "&" => Value::$v(x & y),
            "|" => Value::$v(x | y),
            "^" => Value::$v(x ^ y),
            "<<" => Value::$v(x.wrapping_shl(y as u32)),
            ">>" => Value::$v(x.wrapping_shr(y as u32)),
            ">>>" => Value::$v((x as $u).wrapping_shr(y as u32) as _),
            op => numeric!(x, y, op, $v),
        }
    }};
}

pub fn binary(left: Value, op: &str, right: Value) -> Result<Value> {
    Ok(match (left, right) {
        (Value::Bool(x), Value::Bool(y)) => Value::Bool(match op {
            "==" => x == y,
            "!=" | "^" => x != y,
            "&&" | "&" => x && y,
            "||" | "|" => x || y,
            _ => bail!("Invalid boolean operator {op}"),
        }),
        (Value::Object { id: a, .. }, Value::Object { id: b, .. }) if matches!(op, "==" | "!=") => {
            Value::Bool((a == b) == (op == "=="))
        }
        (Value::Double(_), _) | (_, Value::Double(_)) => {
            numeric!(double(left)?, double(right)?, op, Double)
        }
        (Value::Float(_), _) | (_, Value::Float(_)) => {
            numeric!(double(left)? as f32, double(right)? as f32, op, Float)
        }
        _ if matches!(left, Value::Long(_))
            || (matches!(right, Value::Long(_)) && !matches!(op, "<<" | ">>" | ">>>")) =>
        {
            integral!(integer(left)?, integer(right)?, op, Long, u64)
        }
        _ => integral!(integer(left)? as i32, integer(right)? as i32, op, Int, u32),
    })
}

/// A compound assignment includes the implicit narrowing cast to its LHS.
pub(super) fn compound(value: Value, signature: &str) -> Result<Value> {
    let integral = || -> Result<i32> {
        Ok(match value {
            Value::Float(v) => v as i32,
            Value::Double(v) => v as i32,
            other => integer(other)? as i32,
        })
    };
    Ok(match signature {
        "B" => Value::Byte(integral()? as i8),
        "C" => Value::Char(integral()? as u16),
        "S" => Value::Short(integral()? as i16),
        "I" => Value::Int(integral()?),
        "J" if matches!(value, Value::Float(_) | Value::Double(_)) => {
            Value::Long(double(value)? as i64)
        }
        _ => coerce(value, signature)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn java_overflow_operators_and_promotion() -> Result<()> {
        assert_eq!(
            binary(Value::Int(i32::MAX), "+", Value::Int(1))?,
            Value::Int(i32::MIN)
        );
        assert_eq!(
            binary(Value::Long(i64::MIN), "/", Value::Int(-1))?,
            Value::Long(i64::MIN)
        );
        assert_eq!(
            binary(Value::Int(-1), ">>>", Value::Long(33))?,
            Value::Int(i32::MAX)
        );
        assert_eq!(
            binary(Value::Long(i64::MAX), ">", Value::Long(i64::MAX - 1))?,
            Value::Bool(true)
        );
        assert!(binary(Value::Int(1), "/", Value::Int(0)).is_err());
        assert!(coerce(Value::Int(200), "B").is_err());
        Ok(())
    }
}
