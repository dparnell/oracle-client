//! Oracle Net (TNS) transport: packet framing, connection establishment, break/reset.
pub mod descriptor;
pub mod security;
pub mod transport;

use crate::error::{Error, Result};
use crate::ttc::codec::{Wire, Read as TtcRead};
use descriptor::{Address, Description, NetSettings, Protocol};
use security::{Protection, Security};
pub use transport::{Interrupter, TlsOptions};
use transport::Transport;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

/// TNS packet types.
pub mod packet {
    pub const CONNECT: u8 = 1;
    pub const ACCEPT: u8 = 2;
    pub const REFUSE: u8 = 4;
    pub const REDIRECT: u8 = 5;
    pub const DATA: u8 = 6;
    pub const RESEND: u8 = 11;
    pub const MARKER: u8 = 12;
}

/// Marker payloads.
const MARK_RESET: u8 = 2;
const MARK_INTERRUPT: u8 = 3;

/// Protocol version offered: that of the 21c client. The 11.2 client sends 314.
const VERSION: u16 = 318;
/// Packets have a 32-bit length from this version on, once the connection is accepted.
const VERSION_LARGE: u16 = 315;
const VERSION_MIN: u16 = 300;
const HEADER: usize = 8;
const DATA_HEADER: usize = 10;
const DEFAULT_SDU: u32 = 8192;
/// Largest session data unit, and that of older versions.
const MAX_SDU: u32 = 2 << 20;
const MAX_SDU_SMALL: u32 = 65535;
/// Connect data longer than this travels in a separate DATA packet.
const MAX_INLINE_CONNECT_DATA: usize = 230;

#[derive(Debug)]
pub struct Packet {
    pub kind: u8,
    pub flags: u8,
    pub body: Vec<u8>,
}

fn header(large: bool, kind: u8, flags: u8, body: usize) -> [u8; HEADER] {
    let len = (HEADER + body) as u32;
    let l = if large { len.to_be_bytes() } else { [(len >> 8) as u8, len as u8, 0, 0] };
    [l[0], l[1], l[2], l[3], kind, flags, 0, 0]
}

/// Encodes a packet with a 16-bit length: those that establish a connection, and all up to protocol
/// version 314.
pub fn encode_packet(kind: u8, flags: u8, body: &[u8]) -> Vec<u8> {
    [&header(false, kind, flags, body.len()), body].concat()
}
/// Encodes a packet with a 32-bit length, for accepted connections from protocol version 315.
pub fn encode_large_packet(kind: u8, flags: u8, body: &[u8]) -> Vec<u8> {
    [&header(true, kind, flags, body.len()), body].concat()
}

/// Reads one packet with a 16-bit length.
pub fn read_packet(s: &mut impl Read) -> std::io::Result<Packet> {
    read_any(s, false)
}
/// Reads one packet with a 32-bit length.
pub fn read_large_packet(s: &mut impl Read) -> std::io::Result<Packet> {
    read_any(s, true)
}

fn read_any(s: &mut impl Read, large: bool) -> std::io::Result<Packet> {
    let mut h = [0; HEADER];
    s.read_exact(&mut h)?;
    let len = if large { u32::from_be_bytes([h[0], h[1], h[2], h[3]]) } else { u16::from_be_bytes([h[0], h[1]]) as u32 } as usize;
    if !(HEADER..=1 << 26).contains(&len) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, format!("bad TNS packet length {len}")));
    }
    let mut body = vec![0; len - HEADER];
    s.read_exact(&mut body)?;
    Ok(Packet { kind: h[4], flags: h[5], body })
}

/// CONNECT and ACCEPT option: the sender understands urgent data as an attention signal.
const OPTION_ATTENTION: u16 = 0x0400;

/// Fixed part of a CONNECT packet, before the connect data.
const CONNECT_BODY: usize = 66;

fn connect_body(data: &[u8], sdu: u32, options: u16, services: u8) -> Vec<u8> {
    let mut b = Vec::with_capacity(CONNECT_BODY + data.len());
    let sdu = sdu.clamp(512, MAX_SDU);
    for v in [VERSION, VERSION_MIN, options, sdu.min(MAX_SDU_SMALL) as u16, 32767, 0x4f98, 0, 1, data.len() as u16, (HEADER + CONNECT_BODY) as u16] {
        b.extend_from_slice(&v.to_be_bytes());
    }
    b.extend_from_slice(&[0; 4]); // max receivable connect data
    b.extend_from_slice(&[services; 2]); // native encryption and checksums
    b.resize(50, 0);
    b.extend_from_slice(&sdu.to_be_bytes());
    b.extend_from_slice(&MAX_SDU.to_be_bytes());
    b.resize(CONNECT_BODY, 0); // compression and further options
    if data.len() <= MAX_INLINE_CONNECT_DATA {
        b.extend_from_slice(data);
    }
    b
}

/// Client identification placed in the connect descriptor.
#[derive(Debug, Clone)]
pub struct ClientId {
    pub program: String,
    pub machine: String,
    pub os_user: String,
}

/// Options for establishing a session.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Longest wait for each step, unless the descriptor says otherwise.
    pub timeout: Option<Duration>,
    /// Settings of sqlnet.ora, below those of the descriptor.
    pub settings: NetSettings,
    /// Interrupts calls without TCP urgent data, for networks that do not carry it.
    pub disable_oob: bool,
    pub tls: TlsOptions,
}

/// An established TNS session carrying a TTC byte stream.
#[derive(Debug)]
pub struct Session {
    stream: Transport,
    protection: Option<Protection>,
    /// Negotiated session data unit.
    pub sdu: usize,
    /// Negotiated TNS version.
    pub version: u16,
    /// Representation of integers in the messages, agreed after the connection is made.
    pub wire: Wire,
    /// Name of this connection in the logs of client, listener and server.
    pub connection_id: String,
    inbuf: Vec<u8>,
    pos: usize,
    closed: bool,
}

impl Session {
    /// Tries every description and address according to the failover and load-balance settings.
    pub fn connect(descs: &[Description], id: &ClientId, o: &Options) -> Result<(Session, Description)> {
        let mut last = Error::Config("no address to connect to".into());
        for d in descs {
            for attempt in 0..=d.retry_count {
                if attempt > 0 {
                    std::thread::sleep(d.retry_delay);
                }
                let id_text = connection_id();
                let mut addrs = d.addresses.clone();
                if d.load_balance {
                    shuffle(&mut addrs);
                }
                if !d.failover {
                    addrs.truncate(1);
                }
                for a in &addrs {
                    let text = d.connect_string(a, &id.program, &id.machine, &id.os_user, Some(&id_text));
                    match Self::connect_one(a, text, d, o) {
                        Ok(mut s) => {
                            s.connection_id = d.connect_data.get("CONNECTION_ID").map_or_else(|| d.connect_data.get("CONNECTION_ID_PREFIX").unwrap_or("").to_string() + &id_text, str::to_string);
                            return Ok((s, d.clone()));
                        }
                        Err(e) => last = e,
                    }
                }
            }
        }
        Err(last)
    }

    fn connect_one(addr: &Address, mut text: String, d: &Description, o: &Options) -> Result<Session> {
        let mut addr = addr.clone();
        let set = d.settings(&o.settings)?;
        let timeout = set.connect_timeout.or(o.timeout);
        let security = &set.security;
        let sdu = d.sdu.unwrap_or(DEFAULT_SDU);
        let mut flags = 0;
        for _hop in 0..10 {
            let tcp = open(&addr, set.transport_timeout.or(timeout))?;
            tcp.set_nodelay(true)?;
            tune(&tcp, d, set.expire_time)?;
            let mut stream = Transport::plain(tcp);
            stream.set_timeout(timeout)?;
            if addr.proxy.is_some() {
                tunnel(&mut stream, &addr)?;
            }
            let tls = |s: &mut Transport| s.start_tls(&addr.host, d.server_cert_dn(), &o.tls, &set);
            if addr.protocol == Protocol::Tcps {
                tls(&mut stream)?;
            }
            let attention = !(o.disable_oob || set.disable_oob) && addr.proxy.is_none() && addr.protocol == Protocol::Tcp;
            let options = 1 | if attention { OPTION_ATTENTION } else { 0 };
            let body = connect_body(text.as_bytes(), sdu, options, security.connect_flags());
            let hello = |s: &mut Transport| -> Result<()> {
                s.write_all(&encode_packet(packet::CONNECT, flags, &body))?;
                if text.len() > MAX_INLINE_CONNECT_DATA {
                    let mut b = vec![0, 0];
                    b.extend_from_slice(text.as_bytes());
                    s.write_all(&encode_packet(packet::DATA, 0, &b))?;
                }
                Ok(())
            };
            hello(&mut stream)?;
            let mut resends = 0;
            let reply = loop {
                let p = read_packet(&mut stream).map_err(|e| match e.kind() {
                    std::io::ErrorKind::UnexpectedEof => Error::Net { code: 12537, message: "connection closed by the listener".into() },
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => Error::Net { code: 12170, message: "connect timeout".into() },
                    _ => e.into(),
                })?;
                if p.kind == packet::RESEND && resends < 5 {
                    resends += 1;
                    // The process taking over the socket wants its own TLS session.
                    if p.flags & 8 != 0 && stream.is_tls() {
                        tls(&mut stream)?;
                    }
                    hello(&mut stream)?;
                } else {
                    break p;
                }
            };
            match reply.kind {
                packet::ACCEPT => {
                    let b = &reply.body;
                    if b.len() < 16 {
                        return Err(Error::proto("short ACCEPT packet"));
                    }
                    let g = |i: usize| u16::from_be_bytes([b[i], b[i + 1]]);
                    let (version, mut sdu, mut tdu) = (g(0), g(4) as usize, g(6) as usize);
                    if version >= VERSION_LARGE && b.len() >= 32 {
                        let wide = |i: usize| (g(i) as usize) << 16 | g(i + 2) as usize;
                        (sdu, tdu) = (wide(24), wide(28));
                    }
                    if !(VERSION_MIN..=VERSION).contains(&version) {
                        return Err(Error::proto(format!("unsupported TNS version {version}")));
                    }
                    stream.urgent = attention && g(2) & OPTION_ATTENTION != 0;
                    stream.large = version >= VERSION_LARGE;
                    let mut s = Session { sdu: sdu.min(tdu).max(512), version, stream, protection: None, wire: Wire::default(), inbuf: Vec::new(), pos: 0, closed: false, connection_id: String::new() };
                    if b[14] & 4 != 0 || b[15] & 8 != 0 {
                        security.unavailable()?;
                    } else if security.connect_flags() & 4 == 0 {
                        s.secure(security)?;
                    }
                    s.set_timeout(None)?;
                    return Ok(s);
                }
                packet::REFUSE => return Err(refusal(&reply.body)),
                packet::REDIRECT => {
                    // The target may be too long for this packet and follow in a DATA packet.
                    let len = reply.body.get(..2).map_or(0, |b| u16::from_be_bytes([b[0], b[1]])) as usize;
                    let mut t = reply.body.get(2..).unwrap_or(&[]).to_vec();
                    if t.len() < len {
                        let p = read_packet(&mut stream)?;
                        t.extend_from_slice(p.body.get(2..).unwrap_or(&[]));
                    }
                    t.truncate(len);
                    let t = String::from_utf8_lossy(&t).into_owned();
                    let (target, data) = match t.split_once('\0') {
                        Some((a, b)) => (a, Some(b)),
                        None => (t.as_str(), None),
                    };
                    let node = descriptor::Node::parse(target)?;
                    let get = |k: &str| node.find(k).ok_or_else(|| Error::proto(format!("redirect without {k}")));
                    addr = Address {
                        protocol: if get("PROTOCOL")?.eq_ignore_ascii_case("tcps") { Protocol::Tcps } else { Protocol::Tcp },
                        host: get("HOST")?.to_string(),
                        port: get("PORT")?.parse().map_err(|_| Error::proto("bad redirect port"))?,
                        proxy: addr.proxy.clone(),
                    };
                    if let Some(d) = data {
                        text = d.to_string();
                    }
                    flags = 4; // connection results from a redirect
                }
                k => return Err(Error::proto(format!("unexpected packet type {k} during connect"))),
            }
        }
        Err(Error::proto("too many redirects"))
    }

    /// Negotiates native encryption and checksums.
    fn secure(&mut self, want: &Security) -> Result<()> {
        self.send(&security::hello(want)?)?;
        let mut m = Vec::new();
        while m.len() < 6 || Some(m.len()) < security::message_len(&m) {
            let b = self.u8()?;
            m.push(b);
        }
        let (second, protection) = security::answer(want, &m)?;
        if let Some(m) = second {
            self.send(&m)?;
        }
        self.protection = protection;
        Ok(())
    }
    /// Native encryption and checksum algorithms in use.
    pub fn protection(&self) -> Option<&Protection> {
        self.protection.as_ref()
    }
    /// Address of the server at the other end of the socket.
    pub fn peer(&self) -> Result<std::net::SocketAddr> {
        Ok(self.stream.peer()?)
    }
    /// True for a TCPS connection.
    pub fn is_tls(&self) -> bool {
        self.stream.is_tls()
    }

    /// Limits how long any single network read or write may take.
    pub fn set_timeout(&mut self, t: Option<Duration>) -> Result<()> {
        self.stream.set_timeout(t)
    }

    /// Limits how long a call may wait for the server. Then the call is interrupted, and only if the
    /// server does not react to that either the session is lost.
    pub fn set_call_timeout(&mut self, t: Option<Duration>) -> Result<()> {
        self.stream.interrupts = true;
        self.stream.set_timeout(t)
    }
    /// True if the last call was interrupted because of its timeout.
    pub fn timed_out(&mut self) -> bool {
        std::mem::take(&mut self.stream.timed_out)
    }

    /// Ends a call whose reply is complete. If it was interrupted too late to matter, the server still
    /// answers the interrupt: then this waits for the answer and returns true, and an error message
    /// follows.
    pub fn end_call(&mut self) -> Result<bool> {
        if !self.stream.end_call() {
            return Ok(false);
        }
        loop {
            match self.receive() {
                Ok(()) => {}
                Err(Error::Break) => return Ok(true),
                Err(e) => return Err(e),
            }
        }
    }
    /// True if interrupts are announced by TCP urgent data.
    pub fn uses_urgent_data(&self) -> bool {
        self.stream.urgent
    }
    pub fn interrupter(&self) -> Result<Interrupter> {
        self.stream.interrupter()
    }

    /// Sends one complete TTC message, split over as many DATA packets as needed.
    pub fn send(&mut self, msg: &[u8]) -> Result<()> {
        self.stream.timed_out = false;
        self.stream.begin_call();
        // Anything left from the previous reply belongs to a finished call.
        self.inbuf.clear();
        self.pos = 0;
        let max = self.sdu - DATA_HEADER - self.protection.as_ref().map_or(0, |p| p.overhead());
        let mut out = Vec::with_capacity(msg.len() + DATA_HEADER * (msg.len() / max + 1));
        for c in msg.chunks(max) {
            let sealed = self.protection.as_mut().map(|p| p.seal(c));
            let c = sealed.as_deref().unwrap_or(c);
            out.extend_from_slice(&header(self.stream.large, packet::DATA, 0, c.len() + 2));
            out.extend_from_slice(&[0, 0]);
            out.extend_from_slice(c);
        }
        self.stream.write_all(&out).map_err(|e| self.broken(e))
    }

    fn broken(&mut self, e: std::io::Error) -> Error {
        self.closed = true;
        match e.kind() {
            std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted | std::io::ErrorKind::BrokenPipe => {
                Error::Net { code: 3113, message: "end-of-file on communication channel".into() }
            }
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => Error::Net { code: 3136, message: "call timeout; the connection was abandoned".into() },
            _ => Error::Io(e),
        }
    }

    fn next_packet(&mut self) -> Result<Packet> {
        let large = self.stream.large;
        read_any(&mut self.stream, large).map_err(|e| self.broken(e))
    }

    fn append(&mut self, p: Packet) -> Result<()> {
        if self.pos > 0 {
            self.inbuf.drain(..self.pos);
            self.pos = 0;
        }
        let data = p.body.get(2..).ok_or_else(|| Error::proto("short DATA packet"))?;
        match &mut self.protection {
            Some(p) if !data.is_empty() => {
                let clear = p.open(data).inspect_err(|_| self.closed = true)?;
                self.inbuf.extend(clear);
            }
            _ => self.inbuf.extend_from_slice(data),
        }
        Ok(())
    }

    fn receive(&mut self) -> Result<()> {
        let p = self.next_packet()?;
        match p.kind {
            packet::DATA => {
                let eof = p.body.len() == 2 && p.body[1] & 0x40 != 0;
                self.append(p)?;
                if eof {
                    self.closed = true;
                    return Err(Error::Net { code: 3113, message: "server closed the session".into() });
                }
                Ok(())
            }
            packet::MARKER => {
                self.reset(p.body.get(2) == Some(&MARK_RESET))?;
                Err(Error::Break)
            }
            k => {
                self.closed = true;
                Err(Error::proto(format!("unexpected packet type {k}")))
            }
        }
    }

    /// Completes a break: acknowledge with RESET, wait for the peer's RESET (which is `already`
    /// here when the server reacts to our interrupt), then keep the first DATA packet, which starts
    /// the error reply.
    fn reset(&mut self, mut already: bool) -> Result<()> {
        self.inbuf.clear();
        self.pos = 0;
        self.stream.write_reset().map_err(|e| self.broken(e))?;
        while !already {
            let p = self.next_packet()?;
            already = p.kind == packet::MARKER && p.body.get(2) == Some(&MARK_RESET);
        }
        if let Some(p) = &mut self.protection {
            p.renew();
        }
        loop {
            let p = self.next_packet()?;
            if p.kind == packet::DATA {
                return self.append(p);
            } else if p.kind != packet::MARKER {
                return Err(Error::proto(format!("unexpected packet type {} after reset", p.kind)));
            }
        }
    }

    /// Bytes received but not yet consumed.
    pub fn buffered(&self) -> usize {
        self.inbuf.len() - self.pos
    }

    /// Address of this end of the connection.
    pub fn local_addr(&self) -> Result<std::net::SocketAddr> {
        self.stream.local_addr()
    }
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Sends end-of-file and closes the socket.
    pub fn close(&mut self) {
        if !self.closed {
            self.closed = true;
            let m = self.stream.packet(packet::DATA, &[0, 0x40]);
            let _ = self.stream.write_all(&m);
        }
        self.stream.shutdown();
    }
}

impl TtcRead for Session {
    fn fill(&mut self, out: &mut [u8]) -> Result<()> {
        while self.buffered() < out.len() {
            self.receive()?;
        }
        out.copy_from_slice(&self.inbuf[self.pos..self.pos + out.len()]);
        self.pos += out.len();
        Ok(())
    }
    fn wire(&self) -> Wire {
        self.wire
    }
}

fn open(a: &Address, timeout: Option<Duration>) -> Result<TcpStream> {
    let mut last = None;
    let (host, port) = a.proxy.as_ref().map_or((a.host.as_str(), a.port), |(h, p)| (h, *p));
    for sa in (host, port).to_socket_addrs().map_err(|e| Error::Net { code: 12545, message: format!("cannot resolve host {host}: {e}") })? {
        let r = match timeout {
            Some(t) => TcpStream::connect_timeout(&sa, t),
            None => TcpStream::connect(sa),
        };
        match r {
            Ok(s) => return Ok(s),
            Err(e) => last = Some(e),
        }
    }
    let (code, why) = match &last {
        Some(e) if e.kind() == std::io::ErrorKind::TimedOut => (12170, e.to_string()),
        Some(e) => (12541, e.to_string()),
        None => (12545, "no address".into()),
    };
    Err(Error::Net { code, message: format!("cannot connect to {host}:{port}: {why}") })
}

/// Applies the socket settings of a description.
fn tune(s: &TcpStream, d: &Description, idle: Option<Duration>) -> Result<()> {
    let s = socket2::SockRef::from(s);
    if let Some(t) = idle {
        // As the original client: six seconds between ten probes.
        s.set_tcp_keepalive(&socket2::TcpKeepalive::new().with_time(t).with_interval(Duration::from_secs(6)))?;
    } else if d.keepalive {
        s.set_keepalive(true)?;
    }
    if let Some(n) = d.receive_buffer {
        s.set_recv_buffer_size(n as usize)?;
    }
    if let Some(n) = d.send_buffer {
        s.set_send_buffer_size(n as usize)?;
    }
    Ok(())
}

/// Asks an HTTP proxy for a tunnel to the address.
fn tunnel(s: &mut Transport, a: &Address) -> Result<()> {
    let host = if a.host.contains(':') { format!("[{}]", a.host) } else { a.host.clone() };
    if host.contains(['\r', '\n', ' ']) {
        return Err(Error::Config(format!("invalid host {host:?}")));
    }
    s.write_all(format!("CONNECT {host}:{0} HTTP/1.1\r\nHost: {host}:{0}\r\n\r\n", a.port).as_bytes())?;
    s.flush()?;
    let mut reply = Vec::new();
    while !reply.ends_with(b"\r\n\r\n") {
        let mut b = [0];
        if reply.len() > 8192 || s.read(&mut b)? == 0 {
            return Err(Error::Net { code: 12547, message: "the proxy closed the connection or sent no HTTP answer".into() });
        }
        reply.push(b[0]);
    }
    let first = String::from_utf8_lossy(&reply).lines().next().unwrap_or("").to_string();
    match first.split(' ').nth(1) {
        Some(c) if first.starts_with("HTTP/") && c.starts_with('2') => Ok(()),
        _ => Err(Error::Net { code: 12547, message: format!("the proxy refused the connection: {first}") }),
    }
}

/// 128 random bits in base64.
fn connection_id() -> String {
    let mut b = [0; 16];
    let _ = getrandom::getrandom(&mut b);
    base64(&b)
}

/// Base64 with padding.
pub(crate) fn base64(b: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in b.chunks(3) {
        let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            s.push(if i <= c.len() { ABC[(v >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    s
}

fn refusal(body: &[u8]) -> Error {
    let text = String::from_utf8_lossy(body.get(4..).unwrap_or(&[])).into_owned();
    let code = descriptor::Node::parse(text.trim_end_matches('\0').trim()).ok().and_then(|n| n.find("ERR").and_then(|e| e.parse().ok())).unwrap_or(12564);
    let what = match code {
        12505 => "listener does not know of the requested SID",
        12514 => "listener does not know of the requested service",
        12516 | 12519 | 12520 => "listener could not find an available handler",
        12521 => "listener does not know of the requested instance",
        12528 => "all instances are blocking new connections",
        _ => "connection refused by the listener",
    };
    Error::Net { code, message: format!("{what} {text}") }
}

fn shuffle<T>(v: &mut [T]) {
    for i in (1..v.len()).rev() {
        let mut b = [0; 4];
        let _ = getrandom::getrandom(&mut b);
        v.swap(i, u32::from_le_bytes(b) as usize % (i + 1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn id() -> ClientId {
        ClientId { program: "t".into(), machine: "m".into(), os_user: "u".into() }
    }
    fn accept_packet(sdu: u16, services: bool) -> Vec<u8> {
        let mut b = Vec::new();
        for v in [314u16, 1, sdu, 32767, 1, 0, 24] {
            b.extend_from_slice(&v.to_be_bytes());
        }
        // version, options, sdu, tdu, byte order, data length, data offset, flags
        b.extend_from_slice(&[if services { 1 } else { 4 }, 0]);
        encode_packet(packet::ACCEPT, 0, &b)
    }
    fn listen() -> (TcpListener, String) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let p = l.local_addr().unwrap().port();
        (l, format!("127.0.0.1:{p}/svc"))
    }
    fn dial(s: &str) -> Result<Session> {
        Session::connect(&descriptor::resolve(s, None)?, &id(), &Options { timeout: Some(Duration::from_secs(5)), ..Default::default() }).map(|r| r.0)
    }

    #[test]
    fn connect_packet_layout() {
        let p = encode_packet(packet::CONNECT, 0, &connect_body(b"(X=1)", 8192, 0x0401, 4));
        assert_eq!(p.len(), 79);
        assert_eq!(&p[..12], [0, 79, 0, 0, 1, 0, 0, 0, 1, 62, 1, 44]);
        assert_eq!(&p[24..28], [0, 5, 0, 74]);
        assert_eq!(&p[58..66], [0, 0, 32, 0, 0, 32, 0, 0]);
        assert_eq!(&p[74..], b"(X=1)");
    }

    #[test]
    fn resend_then_accept_and_split_messages() {
        let (l, addr) = listen();
        let t = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let first = read_packet(&mut s).unwrap();
            s.write_all(&encode_packet(packet::RESEND, 0, &[])).unwrap();
            assert_eq!(read_packet(&mut s).unwrap().body, first.body);
            s.write_all(&accept_packet(512, false)).unwrap();
            let (mut got, mut n) = (Vec::new(), 0);
            while got.len() < 1200 {
                let p = read_packet(&mut s).unwrap();
                assert!(p.body.len() + 8 <= 512);
                got.extend_from_slice(&p.body[2..]);
                n += 1;
            }
            assert_eq!(n, 3);
            // Reply split at an awkward boundary.
            s.write_all(&encode_packet(packet::DATA, 0, &[0, 0, 3, b'a'])).unwrap();
            s.write_all(&encode_packet(packet::DATA, 0, &[0, 0, b'b', b'c'])).unwrap();
        });
        let mut s = dial(&addr).unwrap();
        s.send(&[7; 1200]).unwrap();
        assert_eq!(s.clr().unwrap(), b"abc");
        t.join().unwrap();
    }

    #[test]
    fn redirect_and_refuse() {
        let (l, addr) = listen();
        let (l2, _) = listen();
        let port2 = l2.local_addr().unwrap().port();
        let t = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            read_packet(&mut s).unwrap();
            let t = format!("(ADDRESS=(PROTOCOL=tcp)(HOST=127.0.0.1)(PORT={port2}))\0(NEW=1)");
            let mut b = (t.len() as u16).to_be_bytes().to_vec();
            b.extend_from_slice(t.as_bytes());
            s.write_all(&encode_packet(packet::REDIRECT, 0, &b)).unwrap();
            let (mut s, _) = l2.accept().unwrap();
            let p = read_packet(&mut s).unwrap();
            assert_eq!(p.flags, 4);
            assert!(p.body.ends_with(b"(NEW=1)"));
            let mut b = vec![0, 0, 0, 40];
            b.extend_from_slice(b"(DESCRIPTION=(TMP=)(ERR=12514)(CODE=1))");
            s.write_all(&encode_packet(packet::REFUSE, 0, &b)).unwrap();
        });
        assert_eq!(dial(&addr).unwrap_err().code(), Some(12514));
        t.join().unwrap();
    }

    #[test]
    fn break_reset_exchange() {
        let (l, addr) = listen();
        let t = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            read_packet(&mut s).unwrap();
            s.write_all(&accept_packet(8192, false)).unwrap();
            s.write_all(&encode_packet(packet::DATA, 0, &[0, 0, 9, 9])).unwrap();
            s.write_all(&encode_packet(packet::MARKER, 0, &[1, 0, 1])).unwrap();
            s.write_all(&encode_packet(packet::MARKER, 0, &[1, 0, 2])).unwrap();
            let p = read_packet(&mut s).unwrap();
            assert_eq!((p.kind, p.body.as_slice()), (packet::MARKER, [1u8, 0, 2].as_slice()));
            s.write_all(&encode_packet(packet::DATA, 0, &[0, 0, 4])).unwrap();
        });
        let mut s = dial(&addr).unwrap();
        assert!(matches!(s.bytes(5), Err(Error::Break)));
        assert_eq!(s.u8().unwrap(), 4);
        t.join().unwrap();
        assert_eq!(s.u8().unwrap_err().code(), Some(3113));
    }

    #[test]
    fn protected_session_with_break() {
        let (l, addr) = listen();
        let t = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            read_packet(&mut s).unwrap();
            s.write_all(&accept_packet(512, true)).unwrap();
            let data = |s: &mut TcpStream| read_packet(s).unwrap().body[2..].to_vec();
            let put = |s: &mut TcpStream, b: &[u8]| s.write_all(&encode_packet(packet::DATA, 0, &[&[0, 0], b].concat())).unwrap();
            let hello = data(&mut s);
            put(&mut s, &security::server::reply(&hello, 12, 3));
            let mut p = security::server::finish(&data(&mut s), 12, 3);
            let mut got = Vec::new();
            while got.len() < 1200 {
                let b = data(&mut s);
                assert!(b.len() + 10 <= 512);
                got.extend(p.open(&b).unwrap());
            }
            assert_eq!(got, [7; 1200]);
            for m in [1, 2] {
                s.write_all(&encode_packet(packet::MARKER, 0, &[1, 0, m])).unwrap();
            }
            assert_eq!(read_packet(&mut s).unwrap().kind, packet::MARKER);
            p.renew();
            let m = p.seal(&[4]);
            put(&mut s, &m);
        });
        let mut s = dial(&addr).unwrap();
        assert_eq!(s.protection().unwrap().encryption(), Some(security::Encryption::TripleDes168));
        s.send(&[7; 1200]).unwrap();
        assert!(matches!(s.u8(), Err(Error::Break)));
        assert_eq!(s.u8().unwrap(), 4);
        t.join().unwrap();
    }

    #[test]
    fn large_packets() {
        let (l, addr) = listen();
        let t = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let hello = read_packet(&mut s).unwrap();
            assert_eq!(hello.body[..4], [1, 62, 1, 44]);
            let mut b: Vec<u8> = [318u16, 1, 8192, 32767, 1, 0, 40, 0x0400, 0, 0, 0, 0].iter().flat_map(|v| v.to_be_bytes()).collect();
            b.extend([100_000u32, 1 << 20].iter().flat_map(|v| v.to_be_bytes()));
            s.write_all(&encode_packet(packet::ACCEPT, 0, &b)).unwrap();
            let p = read_large_packet(&mut s).unwrap();
            assert_eq!((p.kind, p.body.len()), (packet::DATA, 90_002));
            s.write_all(&encode_large_packet(packet::DATA, 0, &[&[0, 0][..], &[9; 80_000]].concat())).unwrap();
        });
        let mut s = dial(&format!("{addr}?sdu=100000")).unwrap();
        assert_eq!((s.version, s.sdu), (318, 100_000));
        s.send(&[5; 90_000]).unwrap();
        assert_eq!(s.bytes(80_000).unwrap(), [9; 80_000]);
        t.join().unwrap();
    }

    #[test]
    fn https_proxy() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let t = std::thread::spawn(move || {
            for accept in [true, false] {
                let (mut s, _) = l.accept().unwrap();
                let mut b = [0; 1];
                let mut req = Vec::new();
                while !req.ends_with(b"\r\n\r\n") {
                    s.read_exact(&mut b).unwrap();
                    req.push(b[0]);
                }
                assert!(req.starts_with(b"CONNECT db.invalid:1525 HTTP/1.1\r\nHost: db.invalid:1525\r\n"));
                if !accept {
                    s.write_all(b"HTTP/1.1 403 Forbidden\r\n\r\n").unwrap();
                    continue;
                }
                s.write_all(b"HTTP/1.1 200 Connection established\r\nVia: x\r\n\r\n").unwrap();
                read_packet(&mut s).unwrap();
                s.write_all(&accept_packet(8192, false)).unwrap();
            }
        });
        let url = format!("db.invalid:1525/s?https_proxy=127.0.0.1&https_proxy_port={port}&expire_time=1&recv_buf_size=65536");
        let s = dial(&url).unwrap();
        assert_eq!(s.connection_id.len(), 24);
        assert!(dial(&url).unwrap_err().to_string().contains("403"));
        t.join().unwrap();
        assert_eq!((base64(b"a"), base64(b"ab"), base64(b"abc")), ("YQ==".into(), "YWI=".into(), "YWJj".into()));
    }

    #[test]
    fn failover_to_second_address() {
        let (l, _) = listen();
        let port = l.local_addr().unwrap().port();
        let t = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            read_packet(&mut s).unwrap();
            s.write_all(&accept_packet(8192, false)).unwrap();
        });
        let d = format!("(DESCRIPTION=(ADDRESS=(HOST=127.0.0.1)(PORT=1))(ADDRESS=(HOST=127.0.0.1)(PORT={port}))(CONNECT_DATA=(SID=x)))");
        dial(&d).unwrap();
        t.join().unwrap();
    }
}
