//! A single owner serializes requests. Composite events can arrive ahead of
//! any reply (including IDSizes), so defer decoding until the caller drains them.
use crate::packet::{Reader, Widths, Writer};
use anyhow::{Result, bail, ensure};
use std::{
    collections::VecDeque,
    fmt,
    io::{self, Read, Write},
    net::TcpStream,
    time::{Duration, Instant},
};

const HANDSHAKE: &[u8; 14] = b"JDWP-Handshake";
const HEADER: usize = 11;
const LIMIT: usize = 32 * 1024 * 1024;
const RESPONSE: Duration = Duration::from_secs(15);

#[derive(Debug)]
pub struct ProtocolError {
    pub group: u8,
    pub command: u8,
    pub code: u16,
}
impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let reason = match self.code {
            10 => "invalid thread",
            13 => "thread not suspended",
            20 => "invalid or collected object",
            21 => "invalid class",
            22 => "class not prepared",
            23 => "invalid method",
            24 => "invalid location",
            25 => "invalid field",
            30 => "invalid frame",
            32 => "opaque frame",
            34 => "type mismatch",
            35 => "invalid slot",
            40 => "duplicate request",
            41 => "not found",
            99 => "unsupported command",
            101 => "no debug information",
            103 => "illegal argument",
            110 => "out of memory",
            112 => "VM no longer running",
            113 => "JVM internal error",
            502 => "already invoking",
            503 => "invalid array index",
            504 => "invalid array range",
            511 => "native method",
            _ => "protocol error",
        };
        write!(
            f,
            "JDWP {}.{} failed ({}) {reason}",
            self.group, self.command, self.code
        )
    }
}
impl std::error::Error for ProtocolError {}

pub struct Connection {
    socket: TcpStream,
    sizes: Widths,
    serial: u32,
    queue: VecDeque<Vec<u8>>,
    queued: usize,
}
struct Packet {
    id: u32,
    reply: bool,
    code: u16,
    body: Vec<u8>,
}
impl Connection {
    pub fn handshake(mut socket: TcpStream) -> Result<Self> {
        ensure!(
            socket.peer_addr()?.ip().is_loopback() && socket.local_addr()?.ip().is_loopback(),
            "Debug connections require loopback endpoints"
        );
        socket.set_nonblocking(false)?;
        socket.set_nodelay(true)?;
        socket.set_read_timeout(Some(RESPONSE))?;
        socket.set_write_timeout(Some(RESPONSE))?;
        socket.write_all(HANDSHAKE)?;
        let mut answer = [0u8; 14];
        socket.read_exact(&mut answer)?;
        ensure!(&answer == HANDSHAKE, "Unexpected JVM handshake");
        let mut vm = Self {
            socket,
            sizes: Widths::default(),
            serial: 0,
            queue: VecDeque::new(),
            queued: 0,
        };
        vm.sizes = Widths::read(&mut vm.query(1, 7, |_| {})?)?;
        Ok(vm)
    }

    fn packet(&mut self) -> Result<Packet> {
        let mut frame = [0u8; HEADER];
        self.socket.read_exact(&mut frame)?;
        let len = u32::from_be_bytes(frame[..4].try_into().unwrap()) as usize;
        ensure!(
            (HEADER..=LIMIT).contains(&len),
            "Invalid JVM packet size {len}"
        );
        let id = u32::from_be_bytes(frame[4..8].try_into().unwrap());
        let reply = frame[8] & 0x80 != 0;
        let code = u16::from_be_bytes([frame[9], frame[10]]);
        let mut body = vec![0; len - HEADER];
        self.socket.read_exact(&mut body)?;
        Ok(Packet {
            id,
            reply,
            code,
            body,
        })
    }

    fn enqueue(&mut self, packet: Packet) -> Result<()> {
        ensure!(
            !packet.reply && packet.code == u16::from_be_bytes([64, 100]),
            "Expected a JVM event"
        );
        ensure!(
            self.queue.len() < 8192 && self.queued + packet.body.len() <= LIMIT,
            "Too many unhandled JVM debug events"
        );
        self.queued += packet.body.len();
        self.queue.push_back(packet.body);
        Ok(())
    }

    pub(crate) fn query(
        &mut self,
        group: u8,
        command: u8,
        body: impl FnOnce(&mut Writer),
    ) -> Result<Reader> {
        let mut out = Writer::new(self.sizes);
        self.serial = self.serial.wrapping_add(1);
        out.u32(0);
        out.u32(self.serial);
        out.data.extend([0, group, command]);
        body(&mut out);
        let len = out.data.len();
        ensure!(len <= LIMIT, "JVM request exceeds size limit");
        out.data[..4].copy_from_slice(&(len as u32).to_be_bytes());
        self.socket.write_all(&out.data)?;
        let start = Instant::now();
        loop {
            ensure!(start.elapsed() < RESPONSE, "JVM reply timeout");
            let packet = self.packet()?;
            if !packet.reply {
                self.enqueue(packet)?;
                continue;
            }
            ensure!(packet.id == self.serial, "Unexpected JVM reply ID");
            if packet.code != 0 {
                return Err(ProtocolError {
                    group,
                    command,
                    code: packet.code,
                }
                .into());
            }
            return Ok(Reader::new(packet.body, self.sizes));
        }
    }

    pub(crate) fn next_packet(&mut self, wait: Duration) -> Result<Option<Reader>> {
        if let Some(bytes) = self.queue.pop_front() {
            self.queued -= bytes.len();
            return Ok(Some(Reader::new(bytes, self.sizes)));
        }
        // Peek first so that an idle poll cannot consume part of a header.
        let mut byte = [0u8; 1];
        let ready = if wait.is_zero() {
            self.socket.set_nonblocking(true)?;
            let available = self.socket.peek(&mut byte);
            self.socket.set_nonblocking(false)?;
            available
        } else {
            self.socket.set_read_timeout(Some(wait))?;
            let available = self.socket.peek(&mut byte);
            self.socket.set_read_timeout(Some(RESPONSE))?;
            available
        };
        match ready {
            Ok(0) => bail!("JVM disconnected"),
            Ok(_) => {}
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                return Ok(None);
            }
            Err(err) => return Err(err.into()),
        }
        let packet = self.packet()?;
        self.enqueue(packet)?;
        self.next_packet(Duration::ZERO)
    }
}
