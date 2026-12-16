use rivo_db_core::{Cell, Dbms, Field};

enum Kind {
    Integer(usize, bool),
    Number,
    Bool,
    Date,
    Json,
    Text(Option<usize>),
    Other,
}

pub(super) struct Conversion {
    kind: Kind,
    null_on_failure: bool,
    mysql: bool,
}

impl Conversion {
    pub fn new(db: Dbms, f: &Field, null_on_failure: bool) -> Self {
        let ty = f.sql_type.to_ascii_lowercase();
        let unsigned = ty.contains("unsigned");
        let kind = match ty.split([' ', '(']).next().unwrap_or_default() {
            "tinyint" => Kind::Integer(8, unsigned),
            "int2" | "smallint" => Kind::Integer(16, unsigned),
            "mediumint" => Kind::Integer(24, unsigned),
            "int" | "integer" | "int4" => Kind::Integer(32, unsigned),
            "bigint" | "int8" => Kind::Integer(64, unsigned),
            "decimal" | "numeric" | "number" | "float" | "float4" | "float8" | "real"
            | "double" => Kind::Number,
            "bool" | "boolean" => Kind::Bool,
            "date" => Kind::Date,
            "json" | "jsonb" => Kind::Json,
            "varchar" | "char" | "character" | "varchar2" | "nvarchar2" => Kind::Text(
                ty.split_once('(')
                    .and_then(|(_, s)| s.strip_suffix(')')?.parse().ok()),
            ),
            _ => Kind::Other,
        };
        Self {
            kind,
            null_on_failure,
            mysql: db == Dbms::MySql,
        }
    }

    pub fn risky(&self, source_type: &str) -> bool {
        matches!(self.kind, Kind::Integer(..) | Kind::Number | Kind::Bool)
            && matches!(
                source_type.to_ascii_lowercase().as_str(),
                "text" | "varchar" | "var_string" | "varchar2"
            )
    }

    pub fn value(&self, value: &Cell) -> Cell {
        let raw = value.as_ref()?;
        let s = raw.trim();
        if self.mysql && matches!(self.kind, Kind::Integer(8, _)) {
            if s.eq_ignore_ascii_case("true") {
                return Some("1".into());
            }
            if s.eq_ignore_ascii_case("false") {
                return Some("0".into());
            }
        }
        let valid = !self.null_on_failure
            || match self.kind {
                Kind::Integer(bits, unsigned) => s.parse::<i128>().is_ok_and(|n| {
                    let cap = 1i128 << (bits - usize::from(!unsigned));
                    let floor = if unsigned { 0 } else { -cap };
                    (floor..cap).contains(&n)
                }),
                Kind::Number => s.parse::<f64>().is_ok_and(f64::is_finite),
                Kind::Bool => matches!(
                    s.to_ascii_lowercase().as_str(),
                    "true"
                        | "false"
                        | "t"
                        | "f"
                        | "y"
                        | "n"
                        | "yes"
                        | "no"
                        | "1"
                        | "0"
                        | "on"
                        | "off"
                ),
                Kind::Json => serde_json::from_str::<serde_json::Value>(s).is_ok(),
                Kind::Date => chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok(),
                Kind::Text(Some(n)) => raw.chars().count() <= n,
                _ => true,
            };
        valid.then(|| raw.clone())
    }
}
