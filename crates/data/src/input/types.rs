use crate::{Row, Table};

fn kind(text: &str) -> &'static str {
    if text.eq_ignore_ascii_case("true") || text.eq_ignore_ascii_case("false") {
        return "boolean";
    }
    if text.starts_with('0') && text.as_bytes().get(1).is_some_and(u8::is_ascii_digit) {
        return "text";
    }
    if text.parse::<i32>().is_ok() {
        return "integer";
    }
    if text.parse::<i64>().is_ok() {
        return "bigint";
    }
    if text.parse::<f64>().is_ok_and(f64::is_finite) {
        return "double precision";
    }
    "text"
}
pub(super) fn has_header(rows: &[Row]) -> bool {
    let Some(row) = rows.first() else {
        return false;
    };
    row.iter().flatten().all(|text| kind(text) == "text")
        && row.iter().flatten().any(|v| !v.is_empty())
        && rows
            .iter()
            .skip(1)
            .take(1000)
            .flatten()
            .flatten()
            .any(|v| !v.is_empty() && kind(v) != "text")
}
pub(super) fn infer(table: &mut Table) {
    for (i, col) in table.columns.iter_mut().enumerate() {
        let mut inferred = None;
        for value in table
            .rows
            .iter()
            .take(4096)
            .filter_map(|r| r[i].as_deref())
            .filter(|v| !v.is_empty())
        {
            let next = kind(value);
            inferred = Some(match inferred {
                None => next,
                Some(t) if t == next => next,
                Some(t)
                    if matches!(t, "integer" | "bigint" | "double precision")
                        && matches!(next, "integer" | "bigint" | "double precision") =>
                {
                    if t == "double precision" || next == "double precision" {
                        "double precision"
                    } else {
                        "bigint"
                    }
                }
                _ => "text",
            });
            if inferred == Some("text") {
                break;
            }
        }
        col.type_name = inferred.unwrap_or("text").into();
    }
}
