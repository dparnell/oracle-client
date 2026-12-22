//! Oracle Net (TNS) transport: packet framing, connection establishment, break/reset.
pub mod descriptor;
pub mod security;
pub mod transport;

use crate::error::{Error, Result};
use crate::ttc::codec::{Encoding, Read as TtcRead};
use descriptor::{Address, Description, Protocol};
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

/// Protocol version offered; 314 is what the 11.2 client sends.
const VERSION: u16 = 314;
const VERSION_MIN: u16 = 300;
const HEADER: usize = 8;
const DATA_HEADER: usize = 10;
const DEFAULT_SDU: u32 = 8192;
/// Connect data longer than this travels in a separate DATA packet.
const MAX_INLINE_CONNECT_DATA: usize = 230;

#[derive(Debug)]
pub struct Packet {
    pub kind: u8,
    pub flags: u8,
    pub body: Vec<u8>,
}

/// Encodes a packet with the 16-bit length header used up to protocol version 314.
pub fn encode_packet(kind: u8, flags: u8, body: &[u8]) -> Vec<u8> {
    let len = (HEADER + body.len()) as u16;
    let mut v = Vec::with_capacity(len as usize);
    v.extend_from_slice(&len.to_be_bytes());
    v.extend_from_slice(&[0, 0, kind, flags, 0, 0]);
    v.extend_from_slice(body);
    v
}

/// Reads one packet.
pub fn read_packet(s: &mut impl Read) -> std::io::Result<Packet> {
    let mut h = [0; HEADER];
    s.read_exact(&mut h)?;
    let len = u16::from_be_bytes([h[0], h[1]]) as usize;
    if len < HEADER {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, format!("bad TNS packet length {len}")));
    }
    let mut body = vec![0; len - HEADER];
    s.read_exact(&mut body)?;
    Ok(Packet { kind: h[4], flags: h[5], body })
}

/// CONNECT and ACCEPT option: the sender understands urgent data as an attention signal.
const OPTION_ATTENTION: u16 = 0x0400;

fn connect_body(data: &[u8], sdu: u32, options: u16, services: u8) -> Vec<u8> {
    let mut b = Vec::with_capacity(50 + data.len());
    let sdu = sdu.clamp(512, 65535) as u16;
    for v in [VERSION, VERSION_MIN, options, sdu, 32767, 0x4f98, 0, 1, data.len() as u16, 58] {
        b.extend_from_slice(&v.to_be_bytes());
    }
    b.extend_from_slice(&[0; 4]); // max receivable connect data
    b.extend_from_slice(&[services; 2]); // native encryption and checksums
    b.resize(50, 0);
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
    pub security: Security,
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
    pub encoding: Encoding,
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
                let mut addrs = d.addresses.clone();
                if d.load_balance {
                    shuffle(&mut addrs);
                }
                if !d.failover {
                    addrs.truncate(1);
                }
                for a in &addrs {
                    let text = d.connect_string(a, &id.program, &id.machine, &id.os_user);
                    match Self::connect_one(a, text, d, o) {
                        Ok(s) => return Ok((s, d.clone())),
                        Err(e) => last = e,
                    }
                }
            }
        }
        Err(last)
    }

    fn connect_one(addr: &Address, mut text: String, d: &Description, o: &Options) -> Result<Session> {
        let mut addr = addr.clone();
        let timeout = d.connect_timeout.or(o.timeout);
        let sdu = d.sdu.unwrap_or(DEFAULT_SDU);
        let mut flags = 0;
        for _hop in 0..10 {
            let tcp = open(&addr, timeout)?;
            tcp.set_nodelay(true)?;
            let mut stream = Transport::plain(tcp);
            stream.set_timeout(timeout)?;
            let tls = |s: &mut Transport| s.start_tls(&addr.host, d.server_cert_dn.as_deref(), &o.tls);
            if addr.protocol == Protocol::Tcps {
                tls(&mut stream)?;
            }
            let attention = !o.disable_oob && addr.protocol == Protocol::Tcp;
            let options = 1 | if attention { OPTION_ATTENTION } else { 0 };
            let body = connect_body(text.as_bytes(), sdu, options, o.security.connect_flags());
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
                    let (version, sdu, tdu) = (g(0), g(4) as usize, g(6) as usize);
                    if !(VERSION_MIN..=VERSION).contains(&version) {
                        return Err(Error::proto(format!("unsupported TNS version {version}")));
                    }
                    stream.urgent = attention && g(2) & OPTION_ATTENTION != 0;
                    let mut s = Session { sdu: sdu.min(tdu).max(512), version, stream, protection: None, encoding: Encoding::Universal, inbuf: Vec::new(), pos: 0, closed: false };
                    if b[14] & 4 != 0 || b[15] & 8 != 0 {
                        o.security.unavailable()?;
                    } else if o.security.connect_flags() & 4 == 0 {
                        s.secure(&o.security)?;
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
    /// True for a TCPS connection.
    pub fn is_tls(&self) -> bool {
        self.stream.is_tls()
    }

    /// Limits how long any single network read or write may take.
    pub fn set_timeout(&mut self, t: Option<Duration>) -> Result<()> {
        self.stream.set_timeout(t)
    }

    pub fn interrupter(&self) -> Result<Interrupter> {
        self.stream.interrupter()
    }

    /// Sends one complete TTC message, split over as many DATA packets as needed.
    pub fn send(&mut self, msg: &[u8]) -> Result<()> {
        // Anything left from the previous reply belongs to a finished call.
        self.inbuf.clear();
        self.pos = 0;
        let max = self.sdu - DATA_HEADER - self.protection.as_ref().map_or(0, |p| p.overhead());
        let mut out = Vec::with_capacity(msg.len() + DATA_HEADER * (msg.len() / max + 1));
        for c in msg.chunks(max) {
            let sealed = self.protection.as_mut().map(|p| p.seal(c));
            let c = sealed.as_deref().unwrap_or(c);
            out.extend_from_slice(&((c.len() + DATA_HEADER) as u16).to_be_bytes());
            out.extend_from_slice(&[0, 0, packet::DATA, 0, 0, 0, 0, 0]);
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
        read_packet(&mut self.stream).map_err(|e| self.broken(e))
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
        let m = encode_packet(packet::MARKER, 0, &[1, 0, MARK_RESET]);
        self.stream.write_all(&m).map_err(|e| self.broken(e))?;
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
            let _ = self.stream.write_all(&encode_packet(packet::DATA, 0, &[0, 0x40]));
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
    fn encoding(&self) -> Encoding {
        self.encoding
    }
}

fn open(a: &Address, timeout: Option<Duration>) -> Result<TcpStream> {
    let mut last = None;
    for sa in (a.host.as_str(), a.port).to_socket_addrs().map_err(|e| Error::Net { code: 12545, message: format!("cannot resolve host {}: {e}", a.host) })? {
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
    Err(Error::Net { code, message: format!("cannot connect to {}:{}: {why}", a.host, a.port) })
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
        assert_eq!(p.len(), 63);
        assert_eq!(&p[..12], [0, 63, 0, 0, 1, 0, 0, 0, 1, 58, 1, 44]);
        assert_eq!(&p[24..28], [0, 5, 0, 58]);
        assert_eq!(&p[58..], b"(X=1)");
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
