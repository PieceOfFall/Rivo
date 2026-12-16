//! Preserve the declared output-field order without changing serde_json's
//! workspace-wide map implementation. Only strict text responses require it.
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{MapAccess, Visitor},
    ser::SerializeMap,
};
use serde_json::Value;
use std::{collections::HashMap, fmt, sync::LazyLock};

#[derive(Deserialize)]
struct Contracts {
    outputs: HashMap<String, Layout>,
}
#[derive(Deserialize)]
struct Layout {
    #[serde(default, deserialize_with = "fields")]
    properties: Vec<(String, Layout)>,
    items: Option<Box<Self>>,
}

fn fields<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<(String, Layout)>, D::Error> {
    struct Fields;
    impl<'de> Visitor<'de> for Fields {
        type Value = Vec<(String, Layout)>;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a JSON Schema properties object")
        }
        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut entries = Vec::new();
            while let Some(field) = map.next_entry()? {
                entries.push(field);
            }
            Ok(entries)
        }
    }
    deserializer.deserialize_map(Fields)
}

struct Ordered<'a>(&'a Value, &'a Layout);

impl Serialize for Ordered<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            Value::Array(rows) if let Some(layout) = self.1.items.as_deref() => {
                serializer.collect_seq(rows.iter().map(|v| Ordered(v, layout)))
            }
            Value::Object(row) if !self.1.properties.is_empty() => {
                let mut map = serializer.serialize_map(Some(row.len()))?;
                let mut seen = 0;
                for (key, layout) in &self.1.properties {
                    if let Some(value) = row.get(key) {
                        map.serialize_entry(key, &Ordered(value, layout))?;
                        seen += 1;
                    }
                }
                // Extension fields and dynamic data must never disappear.
                if seen != row.len() {
                    for (key, value) in row {
                        if !self.1.properties.iter().any(|(k, _)| k == key) {
                            map.serialize_entry(key, value)?;
                        }
                    }
                }
                map.end()
            }
            _ => self.0.serialize(serializer),
        }
    }
}
pub(crate) fn encode(name: &str, value: &Value) -> serde_json::Result<String> {
    static ORDER: LazyLock<Contracts> = LazyLock::new(|| {
        serde_json::from_str(super::idea::CONTRACT).expect("invalid bundled output field order")
    });
    match ORDER.outputs.get(name) {
        Some(layout) => serde_json::to_string(&Ordered(value, layout)),
        None => serde_json::to_string(value),
    }
}
