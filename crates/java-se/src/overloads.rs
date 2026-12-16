//! Tighten the minimum SDK only if an exact descriptor is present and no
//! earlier overload could accept the call. Unknown reference conversions,
//! array covariance, boxing and varargs keep the earlier candidate.
use super::{Availability, Method};
use crate::descriptor;

#[derive(PartialEq, Eq)]
enum Conversion {
    Exact,
    Possible,
    Impossible,
}

fn compare(actual: &str, parameter: &str) -> Conversion {
    use Conversion::*;
    let actual = actual.split('<').next().unwrap_or(actual);
    if actual.starts_with('<')
        || actual.is_empty()
        || actual.contains('[')
        || parameter.starts_with('[')
    {
        return Possible;
    }
    let primitive = descriptor::primitive(actual);
    if let Some(code) = primitive {
        if code == parameter {
            return Exact;
        }
        if parameter.len() == 1 {
            return if descriptor::widens(code, parameter) {
                Possible
            } else {
                Impossible
            };
        }
        return if parameter == "Ljava/lang/String;" {
            Impossible
        } else {
            Possible
        };
    }
    let class = match actual {
        "String" | "Number" | "Object" | "Integer" | "Long" | "Double" | "Short" | "Boolean"
        | "Float" | "Byte" | "Character" => format!("java.lang.{actual}"),
        ty if ty.contains('.') => ty.to_owned(),
        _ => return Possible,
    };
    if parameter.len() == 1 {
        return if matches!(
            class.as_str(),
            "java.lang.Integer"
                | "java.lang.Long"
                | "java.lang.Byte"
                | "java.lang.Character"
                | "java.lang.Boolean"
                | "java.lang.Double"
                | "java.lang.Float"
                | "java.lang.Short"
        ) {
            Possible
        } else {
            Impossible
        };
    }
    let Some(expected) = parameter
        .strip_prefix('L')
        .and_then(|v| v.strip_suffix(';'))
    else {
        return Possible;
    };
    let expected = expected.replace(['/', '$'], ".");
    if class == expected {
        return Exact;
    }
    if matches!(
        expected.as_str(),
        "java.lang.String"
            | "java.lang.Integer"
            | "java.lang.Long"
            | "java.lang.Byte"
            | "java.lang.Character"
            | "java.lang.Boolean"
            | "java.lang.Double"
            | "java.lang.Float"
            | "java.lang.Short"
    ) {
        return Impossible;
    }
    Possible
}

impl Method {
    fn conversion(&self, args: &[Option<String>]) -> Conversion {
        if self.varargs {
            return Conversion::Possible;
        }
        let Some(mut params) = descriptor::parameters(&self.descriptor) else {
            return Conversion::Possible;
        };
        let mut conversion = Conversion::Exact;
        for arg in args {
            let Some(param) = descriptor::take_type(&mut params) else {
                return Conversion::Possible;
            };
            match arg.as_ref().map(|ty| compare(ty, param)) {
                Some(Conversion::Impossible) => return Conversion::Impossible,
                Some(Conversion::Exact) => {}
                _ => conversion = Conversion::Possible,
            }
        }
        conversion
    }
}

impl Availability {
    pub fn required_release(&self, infer: impl FnOnce() -> Vec<Option<String>>) -> u16 {
        if self.overloads.is_empty() {
            return self.release;
        }
        let args = infer();
        let mut possible = None;
        let mut exact = false;
        for method in &self.overloads {
            let conversion = method.conversion(&args);
            if conversion == Conversion::Impossible {
                continue;
            }
            exact |= conversion == Conversion::Exact;
            possible = Some(possible.map_or(method.since, |v: u16| v.min(method.since)));
        }
        if exact {
            possible.unwrap_or(self.release)
        } else {
            self.release
        }
    }
}
