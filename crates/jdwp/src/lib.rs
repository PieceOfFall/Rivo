//! Minimal typed JDWP client for local JVMs. Callers own the target selection,
//! launch and event loop. Requests never implicitly resume a suspended thread.
//! Protocol reference: https://docs.oracle.com/en/java/javase/25/docs/specs/jdwp/jdwp-protocol.html
mod commands;
mod events;
mod packet;
mod wire;

pub use commands::*;
pub use events::{Batch, Event, Kind, Modifier, Policy, Step};
pub use wire::{Connection, ProtocolError};

#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
pub struct Location {
    pub type_tag: u8,
    pub class: u64,
    pub method: u64,
    pub offset: u64,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    Void,
    Bool(bool),
    Byte(i8),
    Char(u16),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    Object { tag: u8, id: u64 },
}
impl Value {
    pub fn tag(&self) -> u8 {
        match self {
            Self::Void => b'V',
            Self::Bool(_) => b'Z',
            Self::Char(_) => b'C',
            Self::Short(_) => b'S',
            Self::Byte(_) => b'B',
            Self::Int(_) => b'I',
            Self::Long(_) => b'J',
            Self::Float(_) => b'F',
            Self::Double(_) => b'D',
            Self::Object { tag, .. } => *tag,
        }
    }
    pub fn object(&self) -> Option<u64> {
        match self {
            Self::Object { id, .. } if *id != 0 => Some(*id),
            _ => None,
        }
    }
}
