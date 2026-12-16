//! Keep a projection of class and field descriptors. Attribute values, labels,
//! annotations and other event data do not enter the profiling report.
use super::reader::Reader;
use anyhow::{Context, Result, ensure};
use rivo_core::Budget;
use std::{borrow::Cow, collections::HashMap};

#[derive(Default)]
pub(super) struct Layout {
    types: HashMap<u64, Type>,
}

pub(super) struct Type {
    pub name: String,
    pub fields: Vec<Field>,
}

pub(super) struct Field {
    pub name: String,
    pub ty: u64,
    pub pool: bool,
    pub array: bool,
}

struct Metadata<'a, 'b> {
    strings: Vec<Cow<'a, str>>,
    budget: &'b Budget,
    nodes: usize,
    bytes: usize,
    layout: Layout,
}

impl Layout {
    pub fn get(&self, id: u64) -> Result<&Type> {
        self.types.get(&id).context("Missing JFR type descriptor")
    }

    pub fn read(mut record: Reader<'_>, budget: &Budget) -> Result<Self> {
        // Timestamp, duration and content id.
        for _ in 0..3 {
            record.var()?;
        }
        let count = record.count(131_072)?;
        let mut strings = Vec::with_capacity(count);
        let mut size = 0;
        for i in 0..count {
            if i % 1024 == 0 {
                budget.check()?;
            }
            let s = record.text(true)?;
            size += s.len();
            ensure!(size <= 8 << 20, "JFR metadata dictionary exceeds 8 MiB");
            strings.push(s);
        }
        let mut tree = Metadata {
            strings,
            budget,
            nodes: 0,
            bytes: 0,
            layout: Self::default(),
        };
        tree.visit(&mut record, 0, None)?;
        ensure!(
            record.remaining() == 0 && !tree.layout.types.is_empty(),
            "Invalid JFR metadata"
        );
        Ok(tree.layout)
    }
}

impl Metadata<'_, '_> {
    fn word(&self, r: &mut Reader<'_>) -> Result<&str> {
        let index = r.count(self.strings.len())?;
        self.strings
            .get(index)
            .map(AsRef::as_ref)
            .context("Invalid JFR metadata word")
    }

    fn visit(&mut self, r: &mut Reader<'_>, depth: u8, parent: Option<u64>) -> Result<()> {
        ensure!(depth <= 32, "JFR metadata nesting limit exceeded");
        self.nodes += 1;
        ensure!(self.nodes <= 262_144, "Too many JFR metadata nodes");
        if self.nodes.is_multiple_of(1024) {
            self.budget.check()?;
        }
        let tag = self.word(r)?;
        let mut name = "";
        let mut id = None;
        let mut ty = None;
        let mut pool = false;
        let mut array = false;
        for _ in 0..r.count(256)? {
            let attr = self.word(r)?;
            let value = self.word(r)?;
            match (tag, attr) {
                ("class" | "field", "name") => name = value,
                ("class", "id") => id = Some(value.parse::<u64>()?),
                ("field", "class") => ty = Some(value.parse::<u64>()?),
                ("field", "dimension") => {
                    ensure!(matches!(value, "0" | "1"), "Multidimensional JFR field");
                    array = value == "1";
                }
                ("field", "constantPool") => pool = value == "true",
                _ => {}
            }
        }
        if matches!(tag, "class" | "field") {
            ensure!(
                !name.is_empty() && name.len() <= 4096,
                "Invalid JFR field or type name"
            );
            let charge = name.len();
            if tag == "class" {
                let id = id.context("JFR class without id")?;
                let value = Type {
                    name: name.into(),
                    fields: Vec::new(),
                };
                ensure!(self.layout.types.len() < 16_384, "Too many JFR types");
                ensure!(
                    self.layout.types.insert(id, value).is_none(),
                    "Duplicate JFR type"
                );
            } else {
                let field = Field {
                    name: name.into(),
                    ty: ty.context("JFR field without type")?,
                    pool,
                    array,
                };
                let owner = parent
                    .and_then(|id| self.layout.types.get_mut(&id))
                    .context("JFR field without class")?;
                ensure!(owner.fields.len() < 512, "Too many fields in JFR type");
                owner.fields.push(field);
            }
            self.bytes += charge;
            ensure!(self.bytes <= 4 << 20, "JFR descriptor names exceed 4 MiB");
        }
        for _ in 0..r.count(262_144)? {
            self.visit(r, depth + 1, id)?;
        }
        Ok(())
    }
}
