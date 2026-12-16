mod classes;
mod heap;
mod invoke;
mod objects;
mod stack;

use crate::Connection;
use anyhow::Result;
pub use classes::{Class, Line, Member, Variable};
pub use invoke::{Invocation, Thrown};
pub use stack::Frame;

impl Connection {
    pub fn resume(&mut self) -> Result<()> {
        self.query(1, 9, |_| {})?;
        Ok(())
    }
    pub fn suspend(&mut self) -> Result<()> {
        self.query(1, 8, |_| {})?;
        Ok(())
    }
    pub fn dispose(&mut self) -> Result<()> {
        self.query(1, 6, |_| {})?;
        Ok(())
    }
}
