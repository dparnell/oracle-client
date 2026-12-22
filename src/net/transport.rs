//! The byte stream below TNS: a TCP socket, optionally wrapped in TLS.
use super::{encode_packet, packet, MARK_INTERRUPT};
use crate::error::{Error, Result};
#[cfg(feature = "tls")]
use std::io::ErrorKind;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
#[cfg(feature = "tls")]
use std::time::Instant;

/// Settings for `PROTOCOL=TCPS`. Using them needs the crate feature `tls`.
#[derive(Debug, Clone, Default)]
pub struct TlsOptions {
    /// PEM file with additional trusted certificates.
    pub ca_file: Option<PathBuf>,
    /// Client certificate: a PKCS#12 file such as a wallet's `ewallet.p12`, and its password.
    pub identity: Option<(PathBuf, String)>,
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
    /// Set by an [`Interrupter`] of a TLS session, which cannot write by itself.
    pending: Arc<AtomicBool>,
}

impl std::fmt::Debug for Transport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Transport({:?}, tls: {})", self.tcp, self.is_tls())
    }
}

/// Interrupts the call running on a session from another thread.
#[derive(Debug)]
pub struct Interrupter {
    tcp: TcpStream,
    urgent: bool,
    tls: Option<Arc<AtomicBool>>,
}

impl Interrupter {
    /// Sends the interrupt marker; the running call then fails with ORA-01013.
    pub fn interrupt(&self) -> Result<()> {
        if let Some(pending) = &self.tls {
            pending.store(true, Ordering::Release);
            return Ok(());
        }
        if self.urgent {
            // Wakes the server process, which then reads the marker. Without it a server that is not
            // using the CPU, as in DBMS_LOCK.SLEEP, notices the marker only at the end.
            socket2::SockRef::from(&self.tcp).send_out_of_band(b"!")?;
        }
        (&self.tcp).write_all(&encode_packet(packet::MARKER, 0, &[1, 0, MARK_INTERRUPT]))?;
        Ok(())
    }
}

/// How often a TLS session looks for a pending interrupt while it waits for the server.
#[cfg(feature = "tls")]
const POLL: Duration = Duration::from_millis(50);

impl Transport {
    pub fn plain(tcp: TcpStream) -> Transport {
        Transport { tcp, kind: Kind::Plain, timeout: None, urgent: false, pending: Arc::default() }
    }

    /// Runs a TLS handshake on the socket, replacing an earlier TLS session if there is one.
    #[cfg(feature = "tls")]
    pub fn start_tls(&mut self, host: &str, server_dn: Option<&str>, o: &TlsOptions) -> Result<()> {
        use native_tls::{Certificate, Identity, Protocol, TlsConnector};
        let config = |e: native_tls::Error| Error::Config(format!("TLS settings: {e}"));
        let file = |p: &PathBuf| std::fs::read(p).map_err(|e| Error::Config(format!("cannot read {}: {e}", p.display())));
        let mut b = TlsConnector::builder();
        b.min_protocol_version(Some(if o.legacy_versions { Protocol::Tlsv10 } else { Protocol::Tlsv12 }));
        b.danger_accept_invalid_hostnames(o.any_host_name || server_dn.is_some());
        if let Some(p) = &o.ca_file {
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
    pub fn start_tls(&mut self, _: &str, _: Option<&str>, _: &TlsOptions) -> Result<()> {
        Err(Error::Config("TCPS needs the crate feature \"tls\"".into()))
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
    pub fn interrupter(&self) -> Result<Interrupter> {
        Ok(Interrupter { tcp: self.tcp.try_clone()?, urgent: self.urgent, tls: self.is_tls().then(|| self.pending.clone()) })
    }
    pub fn local_addr(&self) -> Result<std::net::SocketAddr> {
        Ok(self.tcp.local_addr()?)
    }
    /// Waits in short steps so that a pending interrupt is noticed.
    #[cfg(feature = "tls")]
    fn read_tls(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let start = Instant::now();
        loop {
            let Kind::Tls(s) = &mut self.kind else { unreachable!("TLS session") };
            match s.read(out) {
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    if self.pending.swap(false, Ordering::AcqRel) {
                        self.write_all(&encode_packet(packet::MARKER, 0, &[1, 0, MARK_INTERRUPT]))?;
                    } else if self.timeout.is_some_and(|t| start.elapsed() >= t) {
                        return Err(e);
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
        self.tcp.read(out)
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
