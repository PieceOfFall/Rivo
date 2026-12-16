//! A checkpoint may refer to entries in another checkpoint of this chunk.
//! Keep references as numeric keys until the entire chain has been read.
use super::{
    reader::Reader,
    row::{Decoder, Frame, Row},
};
use anyhow::{Context, Result, ensure};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Pool {
    symbols: HashMap<u64, String>,
    classes: HashMap<u64, u64>,
    methods: HashMap<u64, MethodKey>,
    stacks: HashMap<u64, Vec<Frame>>,
}

struct MethodKey {
    class: u64,
    name: u64,
    descriptor: u64,
}

impl Pool {
    pub fn read(data: &[u8], mut at: usize, decoder: &mut Decoder<'_>) -> Result<Self> {
        let mut pool = Self::default();
        let mut entries = 0;
        let mut bytes = 0;
        let mut upper = data.len();
        let mut row = Row::default();
        while at > 0 {
            decoder.budget.check()?;
            ensure!(at >= 68 && at < upper, "Invalid JFR checkpoint offset");
            let (id, mut r) = Reader::new(&data[at..upper]).record()?;
            ensure!(id == 1, "Expected JFR checkpoint");
            r.var()?;
            r.var()?;
            let delta = r.var()? as i64;
            r.byte()?;
            for _ in 0..r.count(16384)? {
                let ty = decoder.layout.get(r.var()?)?;
                let count = r.count(524288)?;
                entries += count;
                ensure!(entries <= 524288, "Too many JFR pool entries");
                for _ in 0..count {
                    let key = r.var()?;
                    decoder.decode(&mut r, ty, &mut row)?;
                    let get = |name| row.number(ty, name);
                    match ty.name.as_str() {
                        "jdk.types.Symbol" => {
                            bytes += row.text.len();
                            ensure!(bytes <= 16 << 20, "JFR symbols exceed 16 MiB");
                            pool.symbols
                                .entry(key)
                                .or_insert_with(|| std::mem::take(&mut row.text));
                        }
                        "java.lang.Class" => {
                            pool.classes.entry(key).or_insert(get("name")?);
                        }
                        "jdk.types.Method" => {
                            pool.methods.entry(key).or_insert(MethodKey {
                                class: get("type")?,
                                name: get("name")?,
                                descriptor: get("descriptor")?,
                            });
                        }
                        "jdk.types.StackTrace" => {
                            pool.stacks
                                .entry(key)
                                .or_insert_with(|| std::mem::take(&mut row.frames));
                        }
                        _ => {}
                    }
                }
            }
            ensure!(r.remaining() == 0, "Inconsistent JFR checkpoint size");
            if delta == 0 {
                break;
            }
            upper = at;
            ensure!(delta < 0, "Invalid JFR checkpoint chain");
            at = at
                .checked_sub(usize::try_from(delta.unsigned_abs())?)
                .context("JFR checkpoint outside chunk")?;
            ensure!(at > 0, "JFR checkpoint points at header");
        }
        Ok(pool)
    }

    pub fn frames(&self, id: u64) -> &[Frame] {
        self.stacks.get(&id).map(Vec::as_slice).unwrap_or_default()
    }

    pub fn class_name(&self, key: u64) -> Option<&str> {
        self.symbols
            .get(self.classes.get(&key)?)
            .map(String::as_str)
    }

    pub fn method(&self, key: u64) -> Option<(&str, &str, &str)> {
        let method = self.methods.get(&key)?;
        Some((
            self.class_name(method.class)?,
            self.symbols.get(&method.name)?,
            self.symbols.get(&method.descriptor)?,
        ))
    }
}
