//! The byte stream below TNS: a TCP socket, optionally wrapped in TLS.
use super::{encode_large_packet, encode_packet, packet, MARK_INTERRUPT, MARK_RESET};
use crate::error::{Error, Result};
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use std::time::Instant;

use super::descriptor::NetSettings;

/// Settings for `PROTOCOL=TCPS`. Using them needs the crate feature `tls`.
#[derive(Debug, Clone, Default)]
pub struct TlsOptions {
    /// PEM file with additional trusted certificates.
    pub ca_file: Option<PathBuf>,
    /// Client certificate: a PKCS#12 file such as a wallet's `ewallet.p12`, and its password.
    pub identity: Option<(PathBuf, String)>,
    /// Password of `ewallet.p12` in the directory that `WALLET_LOCATION` names.
    pub wallet_password: Option<String>,
    /// Accepts a certificate issued for another host name. `SSL_SERVER_CERT_DN` is checked regardless.
    pub any_host_name: bool,
    /// Allows TLS 1.0 and 1.1, all that unpatched 11.2 servers speak. The system may still refuse.
    pub legacy_versions: bool,
}

enum Kind {
    Plain,
    #[cfg(feature = "tls")]
    Tls(Box<native_tls::TlsStream<TcpStream>>),
}

pub(super) struct Transport {
    tcp: TcpStream,
    kind: Kind,
    timeout: Option<Duration>,
    /// The server reacts to TCP urgent data, even while it waits for something else.
    pub urgent: bool,
    /// Packets have a 32-bit length.
    pub large: bool,
    /// Timeouts interrupt the call before they end the session.
    pub interrupts: bool,
    pub timed_out: bool,
    signal: Arc<Mutex<Signal>>,
}

/// What an [`Interrupter`] and the thread that runs a call know about each other.
#[derive(Debug, Default)]
struct Signal {
    /// A call is running. Only then can there be an interrupt: the server would apply a later one to
    /// the next call.
    busy: bool,
    /// The server has been sent a marker that it has not answered.
    sent: bool,
    /// Wanted by an [`Interrupter`] of a TLS session, which cannot write by itself.
    #[cfg_attr(not(feature = "tls"), allow(dead_code))]
    pending: bool,
}

fn locked(s: &Mutex<Signal>) -> MutexGuard<'_, Signal> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

impl std::fmt::Debug for Transport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Transport({:?}, tls: {})", self.tcp, self.is_tls())
    }
}

fn frame(large: bool, kind: u8, body: &[u8]) -> Vec<u8> {
    if large { encode_large_packet(kind, 0, body) } else { encode_packet(kind, 0, body) }
}

/// Interrupts the call running on a session from another thread.
#[derive(Debug)]
pub struct Interrupter {
    tcp: TcpStream,
    urgent: bool,
    large: bool,
    tls: bool,
    signal: Arc<Mutex<Signal>>,
}

impl Interrupter {
    /// Sends the interrupt marker; the running call then fails with ORA-01013. Does nothing between calls.
    pub fn interrupt(&self) -> Result<()> {
        let mut s = locked(&self.signal);
        if !s.busy || s.sent {
            return Ok(());
        }
        if self.tls {
            s.pending = true;
            return Ok(());
        }
        if self.urgent {
            // Wakes the server process, which then reads the marker. Without it a server that is not
            // using the CPU, as in DBMS_LOCK.SLEEP, notices the marker only at the end.
            socket2::SockRef::from(&self.tcp).send_out_of_band(b"!")?;
        }
        (&self.tcp).write_all(&frame(self.large, packet::MARKER, &[1, 0, MARK_INTERRUPT]))?;
        s.sent = true;
        Ok(())
    }
}

/// How often a TLS session looks for a pending interrupt while it waits for the server.
#[cfg(feature = "tls")]
const POLL: Duration = Duration::from_millis(50);

/// How long the server may take to answer the interrupt that a timeout causes.
const GRACE: Duration = Duration::from_secs(5);

impl Transport {
    /// Sends an interrupt when a call has taken too long. False if that is not possible (any more).
    fn interrupt_late_call(&mut self) -> std::io::Result<bool> {
        if !self.interrupts || self.timed_out {
            return Ok(false);
        }
        let signal = self.signal.clone();
        let mut signal = locked(&signal);
        if !signal.busy {
            return Ok(false);
        }
        self.timed_out = true;
        if !signal.sent {
            signal.sent = true;
            if self.urgent {
                socket2::SockRef::from(&self.tcp).send_out_of_band(b"!")?;
            }
            let m = self.packet(packet::MARKER, &[1, 0, MARK_INTERRUPT]);
            self.write_all(&m)?;
        }
        Ok(true)
    }

    pub fn plain(tcp: TcpStream) -> Transport {
        Transport { tcp, kind: Kind::Plain, timeout: None, urgent: false, large: false, interrupts: false, timed_out: false, signal: Arc::default() }
    }

    /// Runs a TLS handshake on the socket, replacing an earlier TLS session if there is one.
    #[cfg(feature = "tls")]
    pub fn start_tls(&mut self, host: &str, server_dn: Option<&str>, o: &TlsOptions, net: &NetSettings) -> Result<()> {
        use native_tls::{Certificate, Identity, Protocol, TlsConnector};
        let config = |e: native_tls::Error| Error::Config(format!("TLS settings: {e}"));
        let file = |p: &PathBuf| std::fs::read(p).map_err(|e| Error::Config(format!("cannot read {}: {e}", p.display())));
        let mut b = TlsConnector::builder();
        b.min_protocol_version(Some(if o.legacy_versions { Protocol::Tlsv10 } else { Protocol::Tlsv12 }));
        b.danger_accept_invalid_hostnames(o.any_host_name || server_dn.is_some() || net.dn_match == Some(false));
        let wallet = net.wallet.as_ref().filter(|_| o.identity.is_none());
        let pem = wallet.map(|w| w.join("ewallet.pem")).filter(|p| p.exists());
        let p12 = wallet.map(|w| w.join("ewallet.p12")).filter(|p| p.exists());
        for p in o.ca_file.iter().chain(&pem) {
            let pem = file(p)?;
            let text = String::from_utf8_lossy(&pem);
            const END: &str = "-----END CERTIFICATE-----";
            for part in text.split_inclusive(END).filter(|p| p.trim_end().ends_with(END)) {
                b.add_root_certificate(Certificate::from_pem(part.trim_start().as_bytes()).map_err(config)?);
            }
        }
        if let Some((p, password)) = &o.identity {
            b.identity(Identity::from_pkcs12(&file(p)?, password).map_err(config)?);
        }
        if let (Some(p), Some(password)) = (&p12, &o.wallet_password) {
            b.identity(Identity::from_pkcs12(&file(p)?, password).map_err(config)?);
        } else if let Some(p) = &pem {
            // A key in the clear can be used as it is.
            let bytes = file(p)?;
            let text = String::from_utf8_lossy(&bytes);
            const KEY: (&str, &str) = ("-----BEGIN PRIVATE KEY-----", "-----END PRIVATE KEY-----");
            if let Some((a, e)) = text.find(KEY.0).zip(text.find(KEY.1)) {
                b.identity(Identity::from_pkcs8(&bytes, text[a..e + KEY.1.len()].as_bytes()).map_err(config)?);
            }
        } else if let Some(w) = wallet {
            let what = if p12.is_some() { "needs TlsOptions::wallet_password" } else { "has neither ewallet.p12 nor ewallet.pem" };
            return Err(Error::Config(format!("the wallet {} {what}", w.display())));
        }
        self.tcp.set_read_timeout(self.timeout)?;
        let s = b.build().map_err(config)?.connect(host, self.tcp.try_clone()?).map_err(|e| Error::Net { code: 28860, message: format!("TLS handshake failed: {e}") })?;
        if let Some(want) = server_dn {
            let der = s.peer_certificate().ok().flatten().and_then(|c| c.to_der().ok()).unwrap_or_default();
            let have = subject(&der).unwrap_or_default();
            if !same_name(&have, want) {
                return Err(Error::Net { code: 29003, message: format!("the server certificate was issued for {have:?}, not {want:?}") });
            }
        }
        self.kind = Kind::Tls(Box::new(s));
        self.set_timeout(self.timeout)
    }
    #[cfg(not(feature = "tls"))]
    pub fn start_tls(&mut self, _: &str, _: Option<&str>, _: &TlsOptions, _: &NetSettings) -> Result<()> {
        Err(Error::Config("TCPS needs the crate feature \"tls\"".into()))
    }

    /// Encodes a packet in the format of this connection.
    pub fn packet(&self, kind: u8, body: &[u8]) -> Vec<u8> {
        frame(self.large, kind, body)
    }
    pub fn peer(&self) -> std::io::Result<std::net::SocketAddr> {
        self.tcp.peer_addr()
    }
    pub fn is_tls(&self) -> bool {
        !matches!(self.kind, Kind::Plain)
    }
    pub fn set_timeout(&mut self, t: Option<Duration>) -> Result<()> {
        self.timeout = t;
        self.tcp.set_write_timeout(t)?;
        let read = match self.kind {
            Kind::Plain => t,
            #[cfg(feature = "tls")]
            Kind::Tls(_) => Some(t.map_or(POLL, |t| t.min(POLL))),
        };
        self.tcp.set_read_timeout(read)?;
        Ok(())
    }
    /// A call starts: from now on it can be interrupted.
    pub fn begin_call(&self) {
        locked(&self.signal).busy = true;
    }
    /// The reply is complete. True if the server still has to answer an interrupt.
    pub fn end_call(&self) -> bool {
        std::mem::take(&mut *locked(&self.signal)).sent
    }
    /// Writes a reset marker, which makes the server forget an interrupt sent before. The call is about
    /// to end with an error, so it cannot be interrupted any more.
    pub fn write_reset(&mut self) -> std::io::Result<()> {
        let signal = self.signal.clone();
        let mut signal = locked(&signal);
        *signal = Signal::default();
        let m = self.packet(packet::MARKER, &[1, 0, MARK_RESET]);
        self.write_all(&m)
    }
    pub fn interrupter(&self) -> Result<Interrupter> {
        Ok(Interrupter { tcp: self.tcp.try_clone()?, urgent: self.urgent, large: self.large, tls: self.is_tls(), signal: self.signal.clone() })
    }
    pub fn local_addr(&self) -> Result<std::net::SocketAddr> {
        Ok(self.tcp.local_addr()?)
    }
    /// Waits in short steps so that a pending interrupt is noticed.
    #[cfg(feature = "tls")]
    fn read_tls(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let mut deadline = self.timeout.map(|t| Instant::now() + t);
        loop {
            let Kind::Tls(s) = &mut self.kind else { unreachable!("TLS session") };
            match s.read(out) {
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    let signal = self.signal.clone();
                    let mut signal = locked(&signal);
                    if std::mem::take(&mut signal.pending) {
                        signal.sent = true;
                        let m = self.packet(packet::MARKER, &[1, 0, MARK_INTERRUPT]);
                        self.write_all(&m)?;
                    } else if deadline.is_some_and(|d| Instant::now() >= d) {
                        drop(signal);
                        if !self.interrupt_late_call()? {
                            return Err(e);
                        }
                        deadline = Some(Instant::now() + GRACE);
                    }
                }
                r => return r,
            }
        }
    }
    pub fn shutdown(&mut self) {
        let _ = self.tcp.shutdown(Shutdown::Both);
    }
}

impl Read for Transport {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        #[cfg(feature = "tls")]
        if self.is_tls() {
            return self.read_tls(out);
        }
        let mut deadline = None;
        loop {
            match self.tcp.read(out) {
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    let now = Instant::now();
                    match deadline {
                        None if self.interrupt_late_call()? => deadline = Some(now + GRACE),
                        Some(d) if now < d => {}
                        _ => return Err(e),
                    }
                }
                r => return r,
            }
        }
    }
}

impl Write for Transport {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        match &mut self.kind {
            Kind::Plain => self.tcp.write(b),
            #[cfg(feature = "tls")]
            Kind::Tls(s) => s.write(b),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match &mut self.kind {
            Kind::Plain => self.tcp.flush(),
            #[cfg(feature = "tls")]
            Kind::Tls(s) => s.flush(),
        }
    }
}

/// Reads one DER element: tag, content, rest.
#[cfg(any(feature = "tls", test))]
fn der(b: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, &first) = (b.first()?, b.get(1)?);
    let (len, at) = if first < 0x80 {
        (first as usize, 2)
    } else {
        let n = (first & 0x7F) as usize;
        if n > 4 {
            return None;
        }
        (b.get(2..2 + n)?.iter().fold(0, |a, &x| a << 8 | x as usize), 2 + n)
    };
    let end = at.checked_add(len)?;
    Some((tag, b.get(at..end)?, &b[end..]))
}

/// Subject of an X.509 certificate as `CN=…,OU=…`.
#[cfg(any(feature = "tls", test))]
fn subject(cert: &[u8]) -> Option<String> {
    let mut b = der(der(cert)?.1)?.1;
    if der(b)?.0 == 0xA0 {
        b = der(b)?.2; // version
    }
    for _ in 0..4 {
        b = der(b)?.2; // serial number, algorithm, issuer, validity
    }
    let mut rdns = der(b)?.1;
    let mut names = Vec::new();
    while !rdns.is_empty() {
        let (_, mut set, rest) = der(rdns)?;
        rdns = rest;
        while !set.is_empty() {
            let (_, pair, rest) = der(set)?;
            set = rest;
            let (_, oid, value) = der(pair)?;
            let (tag, v, _) = der(value)?;
            let key = match oid {
                [0x55, 4, 3] => "CN",
                [0x55, 4, 6] => "C",
                [0x55, 4, 7] => "L",
                [0x55, 4, 8] => "ST",
                [0x55, 4, 10] => "O",
                [0x55, 4, 11] => "OU",
                [0x09, 0x92, 0x26, 0x89, 0x93, 0xF2, 0x2C, 0x64, 1, 25] => "DC",
                _ => "?",
            };
            let text = if tag == 0x1E {
                String::from_utf16_lossy(&v.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>())
            } else {
                String::from_utf8_lossy(v).into_owned()
            };
            names.push(format!("{key}={}", text.replace(',', "\\,")));
        }
    }
    Some(names.join(","))
}

/// Compares distinguished names regardless of order, case and blanks.
#[cfg(any(feature = "tls", test))]
fn same_name(a: &str, b: &str) -> bool {
    let parts = |s: &str| {
        let mut v: Vec<String> = s.replace("\\,", "\u{1}").split(',').map(|p| p.split('=').map(str::trim).collect::<Vec<_>>().join("=").to_lowercase()).collect();
        v.sort();
        v
    };
    !a.is_empty() && parts(a) == parts(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn certificate_names() {
        let tlv = |t: u8, v: &[u8]| [&[t, v.len() as u8][..], v].concat();
        let rdn = |oid: &[u8], v: &str| tlv(0x31, &tlv(0x30, &[tlv(6, oid), tlv(0x0C, v.as_bytes())].concat()));
        let name = tlv(0x30, &[rdn(&[0x55, 4, 6], "DE"), rdn(&[0x55, 4, 10], "A, B"), rdn(&[0x55, 4, 3], "db")].concat());
        let tbs = tlv(0x30, &[tlv(0xA0, &tlv(2, &[2])), tlv(2, &[9]), tlv(0x30, &[]), tlv(0x30, &[]), tlv(0x30, &[]), name].concat());
        let cert = tlv(0x30, &tbs);
        let s = subject(&cert).unwrap();
        assert_eq!(s, "C=DE,O=A\\, B,CN=db");
        assert!(same_name(&s, "cn = DB, o=a\\, b, c=de"));
        assert!(!same_name(&s, "cn=db"));
        assert!(!same_name("", ""));
        for i in 0..cert.len() {
            assert!(subject(&cert[..i]).is_none());
        }
    }
}
