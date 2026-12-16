use crate::{Connection, Value};
use anyhow::{Result, ensure};

impl Connection {
    pub fn instance_counts(&mut self, classes: &[u64]) -> Result<Vec<u64>> {
        ensure!(classes.len() <= 100_000, "Too many classes in heap query");
        let mut r = self.query(1, 21, |out| {
            out.u32(classes.len() as u32);
            for class in classes {
                out.class(*class);
            }
        })?;
        ensure!(
            r.count(100_000)? == classes.len(),
            "Inconsistent JVM snapshot"
        );
        (0..classes.len()).map(|_| r.u64()).collect()
    }
    pub fn instances(&mut self, class: u64, limit: u32) -> Result<Vec<Value>> {
        ensure!((1..=4096).contains(&limit), "Invalid instance limit");
        let mut r = self.query(2, 16, |w| {
            w.class(class);
            w.u32(limit);
        })?;
        (0..r.count(limit as usize)?).map(|_| r.tagged()).collect()
    }
    pub fn referrers(&mut self, object: u64, limit: u32) -> Result<Vec<Value>> {
        ensure!(
            (1..=4096).contains(&limit),
            "Invalid referring object limit"
        );
        let mut r = self.query(9, 10, |w| {
            w.object(object);
            w.u32(limit);
        })?;
        (0..r.count(limit as usize)?).map(|_| r.tagged()).collect()
    }
    pub fn pin(&mut self, object: u64, pin: bool) -> Result<()> {
        self.query(9, if pin { 7 } else { 8 }, |w| w.object(object))?;
        Ok(())
    }
    pub fn reflected_type(&mut self, object: u64) -> Result<(u8, u64)> {
        let mut r = self.query(17, 1, |w| w.object(object))?;
        Ok((r.byte()?, r.class()?))
    }
    pub fn class_object(&mut self, class: u64) -> Result<u64> {
        self.query(2, 11, |w| w.class(class))?.object()
    }
}
