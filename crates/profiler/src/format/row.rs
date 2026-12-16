//! Decode scalar fields into reusable storage. Non-profile fields are
//! traversed only to find the next entry in a checkpoint.
use super::{
    metadata::{Layout, Type},
    reader::Reader,
};
use anyhow::{Context, Result, bail, ensure};
use rivo_core::Budget;

#[derive(Default)]
pub(super) struct Row {
    values: Vec<u64>,
    pub text: String,
    pub frames: Vec<Frame>,
}

#[derive(Clone, Copy)]
pub(crate) struct Frame {
    pub method: u64,
    pub line: i32,
}

impl Row {
    pub fn number(&self, ty: &Type, key: &str) -> Result<u64> {
        let idx = ty
            .fields
            .iter()
            .position(|f| f.name == key && !f.array)
            .context("Missing JFR profiling field")?;
        self.values
            .get(idx)
            .copied()
            .context("Invalid JFR profiling field")
    }
}

pub(super) struct Decoder<'a> {
    pub layout: &'a Layout,
    pub budget: &'a Budget,
    steps: usize,
    frames: usize,
}

impl<'a> Decoder<'a> {
    pub fn new(layout: &'a Layout, budget: &'a Budget) -> Self {
        Self {
            layout,
            budget,
            steps: 0,
            frames: 0,
        }
    }

    fn tick(&mut self) -> Result<()> {
        self.steps += 1;
        if self.steps.is_multiple_of(4096) {
            self.budget.check()?;
            ensure!(
                self.steps <= 80_000_000,
                "JFR field processing limit exceeded"
            );
        }
        Ok(())
    }

    pub fn decode(&mut self, r: &mut Reader<'_>, ty: &Type, row: &mut Row) -> Result<()> {
        row.values.clear();
        row.text.clear();
        row.frames.clear();
        self.structure(r, ty, Some(row), 0)
    }

    fn structure(
        &mut self,
        r: &mut Reader<'_>,
        ty: &Type,
        mut row: Option<&mut Row>,
        depth: u8,
    ) -> Result<()> {
        ensure!(depth < 16, "Recursive JFR field layout");
        if ty.fields.is_empty() {
            self.primitive(r, &ty.name, None)?;
        }
        for field in &ty.fields {
            let count = if field.array { r.count(1 << 20)? } else { 1 };
            let child = self.layout.get(field.ty)?;
            let stack =
                row.is_some() && ty.name == "jdk.types.StackTrace" && field.name == "frames";
            if stack {
                self.frames += count;
                ensure!(
                    count <= 4096 && self.frames <= 2_000_000,
                    "JFR stack frame limit exceeded"
                );
                ensure!(
                    child.name == "jdk.types.StackFrame" && !field.pool,
                    "Invalid JFR frame type"
                );
            }
            let keep = !field.array && ty.name == "jdk.types.Symbol" && field.name == "string";
            let mut value = 0;
            let mut frame = Row::default();
            for _ in 0..count {
                self.tick()?;
                if field.pool {
                    value = r.var()?;
                } else if stack {
                    frame.values.clear();
                    self.structure(r, child, Some(&mut frame), depth + 1)?;
                    let f = Frame {
                        method: frame.number(child, "method")?,
                        line: frame.number(child, "lineNumber")? as i32,
                    };
                    if let Some(row) = row.as_mut() {
                        row.frames.push(f);
                    }
                } else if child.fields.is_empty() {
                    let output = if keep {
                        row.as_mut().map(|r| &mut r.text)
                    } else {
                        None
                    };
                    value = self.primitive(r, &child.name, output)?;
                } else {
                    self.structure(r, child, None, depth + 1)?;
                }
            }
            if let Some(row) = row.as_mut() {
                row.values.push(value);
            }
        }
        Ok(())
    }

    fn primitive(&self, r: &mut Reader<'_>, name: &str, text: Option<&mut String>) -> Result<u64> {
        match name {
            "boolean" | "byte" => Ok(r.byte()?.into()),
            "short" | "char" | "int" | "long" => r.var(),
            "float" => Ok(u32::from_be_bytes(r.take(4)?.try_into()?).into()),
            "double" => Ok(u64::from_be_bytes(r.take(8)?.try_into()?)),
            "java.lang.String" => {
                let s = r.text(text.is_some())?;
                if let Some(out) = text {
                    ensure!(s.len() <= 65536, "JFR symbol too long");
                    out.push_str(&s);
                }
                Ok(0)
            }
            _ => bail!("Unknown JFR primitive type"),
        }
    }
}
