use super::snapshot::Source;
use anyhow::Result;
use redb::{Database, ReadableDatabase, TableDefinition};
use rivo_core::{Budget, Project};
use rivo_syntax::Unit;
use std::collections::HashSet;

const UNITS: TableDefinition<&str, &[u8]> = TableDefinition::new("units_v1");
pub struct Cache(Database);
impl Cache {
    pub fn open(p: &Project) -> Result<Self> {
        let path = p.cache_dir()?.join("syntax-v56-annotation-records.redb");
        let db = Database::builder().set_cache_size(8 << 20).create(path)?;
        Ok(Self(db))
    }

    pub fn load(&self, path: &str, hash: &[u8; 32]) -> Option<Unit> {
        let txn = self.0.begin_read().ok()?;
        let table = txn.open_table(UNITS).ok()?;
        let encoded = table.get(path).ok()??;
        let bytes = encoded.value();
        if bytes.get(..32) != Some(hash.as_slice()) {
            return None;
        }
        let unit: Unit = postcard::from_bytes(&bytes[32..]).ok()?;
        (unit.hash == *hash).then_some(unit)
    }

    pub fn save(
        &self,
        files: &[Source],
        updated: &HashSet<&str>,
        reconcile: bool,
        budget: &Budget,
    ) -> Result<()> {
        let write = self.0.begin_write()?;
        {
            let mut table = write.open_table(UNITS)?;
            if reconcile {
                let live: HashSet<&str> = files.iter().map(|f| f.path.as_str()).collect();
                table.retain(|key, _| live.contains(key))?;
            }
            for f in files {
                if !updated.contains(f.path.as_str()) {
                    continue;
                }
                budget.check()?;
                let mut encoded = f.unit.hash.to_vec();
                encoded.extend(postcard::to_allocvec(f.unit.as_ref())?);
                table.insert(f.path.as_str(), encoded.as_slice())?;
            }
        }
        write.commit()?;
        Ok(())
    }
}
