use crate::{Connection, Location, Value};
use anyhow::{Result, ensure};

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub id: u64,
    pub location: Location,
}

impl Connection {
    pub fn threads(&mut self) -> Result<Vec<u64>> {
        let mut r = self.query(1, 4, |_| {})?;
        (0..r.count(500_000)?).map(|_| r.object()).collect()
    }
    pub fn thread_name(&mut self, thread: u64) -> Result<String> {
        self.query(11, 1, |w| w.object(thread))?.string()
    }
    pub fn thread_group(&mut self, thread: u64) -> Result<String> {
        let group = self.query(11, 5, |w| w.object(thread))?.object()?;
        if group == 0 {
            return Ok(String::new());
        }
        self.query(12, 1, |w| w.object(group))?.string()
    }
    pub fn thread_status(&mut self, thread: u64) -> Result<(u32, bool)> {
        let mut r = self.query(11, 4, |w| w.object(thread))?;
        Ok((r.u32()?, r.u32()? & 1 != 0))
    }
    pub fn resume_thread(&mut self, thread: u64) -> Result<()> {
        self.query(11, 3, |w| w.object(thread))?;
        Ok(())
    }
    pub fn suspend_thread(&mut self, thread: u64) -> Result<()> {
        self.query(11, 2, |w| w.object(thread))?;
        Ok(())
    }
    pub fn frame_count(&mut self, thread: u64) -> Result<u32> {
        self.query(11, 7, |w| w.object(thread))?.u32()
    }
    pub fn frames(&mut self, thread: u64, start: u32, count: i32) -> Result<Vec<Frame>> {
        let mut r = self.query(11, 6, |w| {
            w.object(thread);
            w.u32(start);
            w.i32(count);
        })?;
        (0..r.count(100_000)?)
            .map(|_| {
                Ok(Frame {
                    id: r.frame()?,
                    location: r.location()?,
                })
            })
            .collect()
    }
    pub fn locals(&mut self, thread: u64, frame: u64, slots: &[(u32, u8)]) -> Result<Vec<Value>> {
        ensure!(slots.len() <= 65536, "Too many JVM local variables");
        let mut r = self.query(16, 1, |w| {
            w.object(thread);
            w.frame(frame);
            w.u32(slots.len() as u32);
            for (slot, tag) in slots {
                w.u32(*slot);
                w.byte(*tag)
            }
        })?;
        ensure!(
            r.count(65536)? == slots.len(),
            "Inconsistent local variable count"
        );
        (0..slots.len()).map(|_| r.tagged()).collect()
    }
    pub fn set_local(&mut self, thread: u64, frame: u64, slot: u32, value: &Value) -> Result<()> {
        self.query(16, 2, |w| {
            w.object(thread);
            w.frame(frame);
            w.u32(1);
            w.u32(slot);
            w.value(value, true)
        })?;
        Ok(())
    }
    pub fn this_object(&mut self, thread: u64, frame: u64) -> Result<Value> {
        self.query(16, 3, |w| {
            w.object(thread);
            w.frame(frame)
        })?
        .tagged()
    }
}
