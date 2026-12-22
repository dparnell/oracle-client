//! Connect strings: TNS descriptors, `tnsnames.ora` aliases, `sqlnet.ora` and EZConnect.
use super::security::Security;
use crate::error::{Error, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A node of the `(KEY=value)` / `(KEY=(...)(...))` grammar used by all Oracle Net files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub key: String,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Text(String),
    List(Vec<Node>),
}

impl Node {
    fn text(key: &str, v: impl Into<String>) -> Node {
        Node { key: key.into(), value: Value::Text(v.into()) }
    }
    fn list(key: &str, v: Vec<Node>) -> Node {
        Node { key: key.into(), value: Value::List(v) }
    }
    pub fn is(&self, key: &str) -> bool {
        self.key.eq_ignore_ascii_case(key)
    }
    pub fn children(&self) -> &[Node] {
        match &self.value {
            Value::List(l) => l,
            _ => &[],
        }
    }
    pub fn child(&self, key: &str) -> Option<&Node> {
        self.children().iter().find(|n| n.is(key))
    }
    /// Text of a direct child.
    pub fn get(&self, key: &str) -> Option<&str> {
        match &self.child(key)?.value {
            Value::Text(t) => Some(t),
            _ => None,
        }
    }
    /// Depth-first search for the first text value under `key`.
    pub fn find(&self, key: &str) -> Option<&str> {
        if self.is(key) {
            if let Value::Text(t) = &self.value {
                return Some(t);
            }
        }
        self.children().iter().find_map(|c| c.find(key))
    }

    /// Parses a single parenthesised descriptor.
    pub fn parse(s: &str) -> Result<Node> {
        let mut p = Parser { s: s.as_bytes(), i: 0 };
        let n = p.node()?;
        p.ws();
        if p.i != p.s.len() {
            return Err(Error::Config(format!("unexpected text after descriptor at offset {}", p.i)));
        }
        Ok(n)
    }
}

impl std::fmt::Display for Node {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "({}=", self.key)?;
        match &self.value {
            // Padded base64, which servers expect without quotes.
            Value::Text(t) if self.is("CONNECTION_ID") => f.write_str(t)?,
            Value::Text(t) if t.contains(['(', ')', '=']) => write!(f, "\"{t}\"")?,
            Value::Text(t) => f.write_str(t)?,
            Value::List(l) => {
                for n in l {
                    write!(f, "{n}")?;
                }
            }
        }
        f.write_str(")")
    }
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while let Some(&c) = self.s.get(self.i) {
            if c == b'#' {
                while self.i < self.s.len() && self.s[self.i] != b'\n' {
                    self.i += 1;
                }
            } else if c.is_ascii_whitespace() {
                self.i += 1;
            } else {
                break;
            }
        }
    }
    fn peek(&mut self) -> Option<u8> {
        self.ws();
        self.s.get(self.i).copied()
    }
    fn expect(&mut self, c: u8) -> Result<()> {
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            Err(Error::Config(format!("expected '{}' at offset {}", c as char, self.i)))
        }
    }
    fn until(&mut self, stops: &[u8]) -> String {
        let a = self.i;
        while self.i < self.s.len() && !stops.contains(&self.s[self.i]) {
            self.i += 1;
        }
        String::from_utf8_lossy(&self.s[a..self.i]).trim().to_string()
    }
    fn word(&mut self, stops: &[u8]) -> Result<String> {
        match self.peek() {
            Some(q @ (b'"' | b'\'')) => {
                self.i += 1;
                let v = self.until(&[q]);
                self.expect(q)?;
                Ok(v)
            }
            _ => Ok(self.until(stops)),
        }
    }
    fn node(&mut self) -> Result<Node> {
        self.expect(b'(')?;
        let key = self.until(b"=()");
        if key.is_empty() {
            return Err(Error::Config(format!("missing keyword at offset {}", self.i)));
        }
        self.expect(b'=')?;
        let value = self.value(b")")?;
        self.expect(b')')?;
        Ok(Node { key, value })
    }
    fn value(&mut self, stops: &[u8]) -> Result<Value> {
        if self.peek() != Some(b'(') {
            return Ok(Value::Text(self.word(stops)?));
        }
        // Lists are either (K=V)(K=V) or, in sqlnet.ora, (a, b, c).
        let start = self.i;
        let mut l = Vec::new();
        while self.peek() == Some(b'(') {
            match self.node() {
                Ok(n) => l.push(n),
                Err(e) if l.is_empty() => {
                    self.i = start + 1;
                    let t = self.until(b"()");
                    self.expect(b')').map_err(|_| e)?;
                    return Ok(Value::Text(t));
                }
                Err(e) => return Err(e),
            }
        }
        Ok(Value::List(l))
    }
}

/// Parses a `tnsnames.ora` or `sqlnet.ora` file into `NAME -> value` pairs (names uppercased).
pub fn parse_ora_file(text: &str) -> Result<HashMap<String, Value>> {
    let mut p = Parser { s: text.as_bytes(), i: 0 };
    let mut out = HashMap::new();
    while p.peek().is_some() {
        let names = p.until(b"=\n");
        p.expect(b'=')?;
        let v = p.value(b"\n#")?;
        for n in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            out.insert(n.to_ascii_uppercase(), v.clone());
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    Tcp,
    Tcps,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub protocol: Protocol,
    pub host: String,
    pub port: u16,
    /// HTTP proxy that tunnels to the address: `HTTPS_PROXY` and `HTTPS_PROXY_PORT`.
    pub proxy: Option<(String, u16)>,
}

impl Address {
    fn from_node(n: &Node) -> Result<Address> {
        let protocol = match n.get("PROTOCOL").unwrap_or("TCP").to_ascii_uppercase().as_str() {
            "TCP" => Protocol::Tcp,
            "TCPS" => Protocol::Tcps,
            p => return Err(Error::Config(format!("unsupported protocol {p}"))),
        };
        let host = n.get("HOST").ok_or_else(|| Error::Config("ADDRESS without HOST".into()))?.to_string();
        let port = match n.get("PORT") {
            Some(p) => p.parse().map_err(|_| Error::Config(format!("invalid port {p:?}")))?,
            None if protocol == Protocol::Tcps => 2484,
            None => 1521,
        };
        let proxy = n.get("HTTPS_PROXY").map(|h| (h.to_string(), n.get("HTTPS_PROXY_PORT").and_then(|p| p.parse().ok()).unwrap_or(80)));
        Ok(Address { protocol, host, port, proxy })
    }
    pub fn node(&self) -> Node {
        let p = if self.protocol == Protocol::Tcp { "tcp" } else { "tcps" };
        Node::list("ADDRESS", vec![Node::text("PROTOCOL", p), Node::text("HOST", &*self.host), Node::text("PORT", self.port.to_string())])
    }
}

/// One `DESCRIPTION`: candidate addresses plus the data presented to the listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Description {
    /// Addresses in the order they should be tried (before load-balance shuffling).
    pub addresses: Vec<Address>,
    pub load_balance: bool,
    pub failover: bool,
    pub retry_count: u32,
    pub retry_delay: Duration,
    /// `CONNECT_TIMEOUT`: longest wait for an answer while connecting and logging on.
    pub connect_timeout: Option<Duration>,
    /// `TRANSPORT_CONNECT_TIMEOUT`: longest wait for the TCP connection to one address.
    pub transport_timeout: Option<Duration>,
    pub sdu: Option<u32>,
    /// Sizes of the socket buffers.
    pub receive_buffer: Option<u32>,
    pub send_buffer: Option<u32>,
    /// `ENABLE=BROKEN`: lets TCP probe idle connections.
    pub keepalive: bool,
    /// `EXPIRE_TIME`, in minutes there: idle time before probing starts.
    pub expire_time: Option<Duration>,
    /// Contents of `SECURITY`, which override sqlnet.ora.
    pub security: Option<Node>,
    /// The `CONNECT_DATA` node.
    pub connect_data: Node,
}

fn on(n: &Node, key: &str, default: bool) -> bool {
    n.get(key).map_or(default, yes)
}

fn yes(v: &str) -> bool {
    matches!(v.trim().to_ascii_uppercase().as_str(), "ON" | "YES" | "TRUE")
}

fn duration(v: &str) -> Option<Duration> {
    let v = v.trim().to_ascii_lowercase();
    let split = v.find(|c: char| !c.is_ascii_digit()).unwrap_or(v.len());
    let n: u64 = v[..split].parse().ok()?;
    Some(match v[split..].trim() {
        "ms" => Duration::from_millis(n),
        "min" => Duration::from_secs(n * 60),
        _ => Duration::from_secs(n),
    })
}

impl Description {
    fn from_node(d: &Node) -> Result<Description> {
        let mut addresses = Vec::new();
        let mut load_balance = on(d, "LOAD_BALANCE", false);
        for c in d.children() {
            if c.is("ADDRESS") {
                addresses.push(Address::from_node(c)?);
            } else if c.is("ADDRESS_LIST") {
                load_balance |= on(c, "LOAD_BALANCE", false);
                for a in c.children().iter().filter(|a| a.is("ADDRESS")) {
                    addresses.push(Address::from_node(a)?);
                }
            }
        }
        if addresses.is_empty() {
            return Err(Error::Config("descriptor has no usable ADDRESS".into()));
        }
        let num = |k: &str| d.get(k).and_then(|v| v.parse::<u32>().ok());
        Ok(Description {
            addresses,
            load_balance,
            failover: on(d, "FAILOVER", true),
            retry_count: num("RETRY_COUNT").unwrap_or(0),
            retry_delay: d.get("RETRY_DELAY").and_then(duration).unwrap_or(Duration::from_secs(1)),
            connect_timeout: d.get("CONNECT_TIMEOUT").and_then(duration),
            transport_timeout: d.get("TRANSPORT_CONNECT_TIMEOUT").and_then(duration),
            sdu: num("SDU"),
            receive_buffer: num("RECV_BUF_SIZE"),
            send_buffer: num("SEND_BUF_SIZE"),
            expire_time: num("EXPIRE_TIME").filter(|&n| n > 0).map(|n| Duration::from_secs(n as u64 * 60)),
            security: d.child("SECURITY").cloned(),
            keepalive: d.get("ENABLE").is_some_and(|v| v.eq_ignore_ascii_case("BROKEN")),
            connect_data: d.child("CONNECT_DATA").cloned().unwrap_or(Node::list("CONNECT_DATA", vec![])),
        })
    }

    /// `SSL_SERVER_CERT_DN`, if given.
    pub fn server_cert_dn(&self) -> Option<&str> {
        self.security.as_ref()?.get("SSL_SERVER_CERT_DN")
    }
    /// The settings of this description on top of those of sqlnet.ora.
    pub fn settings(&self, base: &NetSettings) -> Result<NetSettings> {
        let mut s = base.clone();
        s.connect_timeout = self.connect_timeout.or(s.connect_timeout);
        s.transport_timeout = self.transport_timeout.or(s.transport_timeout);
        s.expire_time = self.expire_time.or(s.expire_time);
        if let Some(n) = &self.security {
            s.apply(&|k| n.get(k).map(str::to_string))?;
            if let Some(d) = n.child("MY_WALLET_DIRECTORY").or(n.child("WALLET_LOCATION")) {
                s.wallet = wallet_directory(&d.value);
            }
        }
        Ok(s)
    }
    /// True for `(SERVER=POOLED)` (DRCP) connections.
    pub fn is_pooled(&self) -> bool {
        self.connect_data.get("SERVER").is_some_and(|s| s.eq_ignore_ascii_case("POOLED"))
    }

    /// The descriptor text sent in the CONNECT packet for one address.
    pub fn connect_string(&self, addr: &Address, program: &str, host: &str, user: &str, connection_id: Option<&str>) -> String {
        let clean = |s: &str| -> String { s.chars().map(|c| if "()=\"'\\".contains(c) { '?' } else { c }).collect() };
        let mut cd: Vec<Node> = self.connect_data.children().iter().filter(|n| !n.is("CONNECTION_ID_PREFIX")).cloned().collect();
        if !cd.iter().any(|n| n.is("CID")) {
            cd.push(Node::list("CID", vec![Node::text("PROGRAM", clean(program)), Node::text("HOST", clean(host)), Node::text("USER", clean(user))]));
        }
        if let Some(id) = connection_id.filter(|_| !cd.iter().any(|n| n.is("CONNECTION_ID"))) {
            let prefix = self.connect_data.get("CONNECTION_ID_PREFIX").unwrap_or("");
            cd.push(Node::text("CONNECTION_ID", clean(prefix) + id));
        }
        Node::list("DESCRIPTION", vec![Node::list("CONNECT_DATA", cd), addr.node()]).to_string()
    }
}

/// Parses a full descriptor (`DESCRIPTION` or `DESCRIPTION_LIST`).
pub fn parse_descriptor(s: &str) -> Result<Vec<Description>> {
    from_node(&Node::parse(s)?)
}

fn from_node(n: &Node) -> Result<Vec<Description>> {
    if n.is("DESCRIPTION_LIST") {
        let v = n.children().iter().filter(|c| c.is("DESCRIPTION")).map(Description::from_node).collect::<Result<Vec<_>>>()?;
        if v.is_empty() {
            return Err(Error::Config("empty DESCRIPTION_LIST".into()));
        }
        Ok(v)
    } else if n.is("DESCRIPTION") {
        Ok(vec![Description::from_node(n)?])
    } else {
        Err(Error::Config(format!("expected DESCRIPTION, found {}", n.key)))
    }
}

/// Parameters after `?` of an EZConnect string that belong into a sublist of the description.
const CONNECT_DATA_KEYS: [&str; 4] = ["POOL_CONNECTION_CLASS", "POOL_PURITY", "SERVICE_TAG", "CONNECTION_ID_PREFIX"];
const SECURITY_KEYS: [&str; 7] =
    ["SSL_SERVER_CERT_DN", "SSL_SERVER_DN_MATCH", "WALLET_LOCATION", "ENCRYPTION_CLIENT", "ENCRYPTION_TYPES_CLIENT", "CRYPTO_CHECKSUM_CLIENT", "CRYPTO_CHECKSUM_TYPES_CLIENT"];

/// Splits at `sep` outside of double quotes.
fn split_unquoted(s: &str, sep: char) -> Vec<&str> {
    let mut quoted = false;
    s.split(|c| {
        quoted ^= c == '"';
        c == sep && !quoted
    })
    .collect()
}

/// Hosts of one address list: `host[,host…][:port]`, repeated. A port holds for all hosts since the last one.
fn parse_hosts(s: &str, protocol: &str, proxy: &[Node]) -> Option<Vec<Node>> {
    let mut hosts = Vec::new();
    let mut waiting = Vec::new();
    let mut flush = |waiting: &mut Vec<String>, port: Option<&str>| {
        for h in waiting.drain(..) {
            let mut a = vec![Node::text("PROTOCOL", protocol), Node::text("HOST", h)];
            a.extend(port.map(|p| Node::text("PORT", p)));
            a.extend_from_slice(proxy);
            hosts.push(Node::list("ADDRESS", a));
        }
    };
    for part in s.split(',') {
        let part = part.trim();
        let (host, port) = match part.strip_prefix('[') {
            Some(r) => {
                let (h, p) = r.split_once(']')?;
                (h, if p.is_empty() { None } else { Some(p.strip_prefix(':')?) })
            }
            None => part.split_once(':').map_or((part, None), |(h, p)| (h, Some(p))),
        };
        if host.is_empty() || host.contains(|c: char| c.is_whitespace() || "()=".contains(c)) {
            return None;
        }
        waiting.push(host.to_string());
        if let Some(p) = port {
            p.parse::<u16>().ok()?;
            flush(&mut waiting, Some(p));
        }
    }
    flush(&mut waiting, None);
    Some(hosts)
}

/// Parses EZConnect: `[tcp[s]:][//]host[,host…][:port][,…][;…][/[service][:server][/instance]][?key=value[&…]]`.
///
/// A `;` separates address lists, which are tried one after the other. The parameters are those of
/// a `DESCRIPTION`, for example `connect_timeout`, `retry_count` or `ssl_server_cert_dn`.
pub fn parse_ezconnect(s: &str) -> Result<Description> {
    let bad = || Error::Config(format!("invalid connect string {s:?}"));
    let (main, params) = s.split_once('?').unwrap_or((s, ""));
    let main = main.trim();
    let scheme = main.split_once(':').filter(|(p, _)| p.eq_ignore_ascii_case("tcp") || p.eq_ignore_ascii_case("tcps"));
    // `tcp:1521/x` is a host with that name.
    let scheme = scheme.filter(|(_, r)| r.starts_with("//") || r.split('/').next().is_some_and(|h| h.parse::<u16>().is_err()));
    let (protocol, rest) = scheme.map_or(("tcp", main), |(p, r)| (p, r));
    let rest = rest.strip_prefix("//").unwrap_or(rest);
    let (hosts, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (svc, instance) = path.split_once('/').map_or((path, None), |(a, b)| (a, Some(b)));
    let (service, server) = svc.split_once(':').map_or((svc, None), |(a, b)| (a, Some(b)));

    let mut data = vec![Node::text("SERVICE_NAME", service)];
    for (k, v) in [("SERVER", server), ("INSTANCE_NAME", instance)] {
        data.extend(v.filter(|x| !x.is_empty()).map(|x| Node::text(k, x)));
    }
    let (mut description, mut security, mut proxy) = (Vec::new(), Vec::new(), Vec::new());
    for p in split_unquoted(params, '&').into_iter().filter(|p| !p.trim().is_empty()) {
        let (k, v) = p.split_once('=').ok_or_else(bad)?;
        let (k, v) = (k.trim().to_ascii_uppercase(), v.trim().trim_matches('"'));
        let n = Node::text(&k, v);
        if CONNECT_DATA_KEYS.contains(&&*k) {
            data.push(n);
        } else if SECURITY_KEYS.contains(&&*k) {
            security.push(n);
        } else if k.starts_with("HTTPS_PROXY") {
            proxy.push(n);
        } else {
            description.push(n);
        }
    }
    for list in hosts.split(';') {
        description.push(Node::list("ADDRESS_LIST", parse_hosts(list, protocol, &proxy).ok_or_else(bad)?));
    }
    description.push(Node::list("CONNECT_DATA", data));
    description.push(Node::list("SECURITY", security));
    Description::from_node(&Node::list("DESCRIPTION", description))
}

/// Directories searched for configuration files: explicit, `TNS_ADMIN`, `ORACLE_HOME/network/admin`.
pub fn config_dirs(explicit: Option<&Path>) -> Vec<PathBuf> {
    if let Some(p) = explicit {
        return vec![p.to_path_buf()];
    }
    let mut v = Vec::new();
    if let Some(p) = std::env::var_os("TNS_ADMIN") {
        v.push(p.into());
    }
    if let Some(p) = std::env::var_os("ORACLE_HOME") {
        v.push(PathBuf::from(p).join("network").join("admin"));
    }
    v
}

/// Settings that sqlnet.ora and the connect descriptor share.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NetSettings {
    pub security: Security,
    pub disable_oob: bool,
    pub connect_timeout: Option<Duration>,
    pub transport_timeout: Option<Duration>,
    pub expire_time: Option<Duration>,
    /// `SSL_SERVER_DN_MATCH`: whether a TLS certificate must fit the host name.
    pub dn_match: Option<bool>,
    /// Directory with `ewallet.p12` or `ewallet.pem`.
    pub wallet: Option<PathBuf>,
}

/// `directory` or `(SOURCE=(METHOD=FILE)(METHOD_DATA=(DIRECTORY=directory)))`.
fn wallet_directory(v: &Value) -> Option<PathBuf> {
    match v {
        Value::Text(t) if t.trim().is_empty() || t.eq_ignore_ascii_case("SYSTEM") => None,
        Value::Text(t) => Some(t.trim().into()),
        Value::List(l) => l.iter().find_map(|n| n.find("DIRECTORY")).map(PathBuf::from),
    }
}

impl NetSettings {
    /// Reads the settings of a `SECURITY` list, named without the prefix `SQLNET.`.
    fn apply(&mut self, get: &dyn Fn(&str) -> Option<String>) -> Result<()> {
        let names = |t: String| t.split(',').map(|x| x.trim().trim_matches(['(', ')']).to_string()).collect::<Vec<_>>();
        if let Some(t) = get("ENCRYPTION_CLIENT") {
            self.security.encryption = t.parse()?;
        }
        if let Some(t) = get("CRYPTO_CHECKSUM_CLIENT") {
            self.security.checksum = t.parse()?;
        }
        if let Some(t) = get("ENCRYPTION_TYPES_CLIENT") {
            self.security.encryption_types = names(t).iter().map(|n| n.parse()).collect::<Result<_>>()?;
        }
        if let Some(t) = get("CRYPTO_CHECKSUM_TYPES_CLIENT") {
            self.security.checksum_types = names(t).iter().map(|n| n.parse()).collect::<Result<_>>()?;
        }
        if let Some(t) = get("SSL_SERVER_DN_MATCH") {
            self.dn_match = Some(yes(&t));
        }
        Ok(())
    }
}

/// Reads the first sqlnet.ora found.
pub fn sqlnet_settings(tns_admin: Option<&Path>) -> Result<NetSettings> {
    let mut s = NetSettings::default();
    for dir in config_dirs(tns_admin) {
        let Ok(bytes) = std::fs::read(dir.join("sqlnet.ora")) else { continue };
        let f = parse_ora_file(&String::from_utf8_lossy(&bytes))?;
        let get = |k: &str| match f.get(k) {
            Some(Value::Text(t)) if !t.trim().is_empty() => Some(t.trim().to_string()),
            _ => None,
        };
        s.apply(&|k| get(&format!("SQLNET.{k}")).or_else(|| get(k)))?;
        s.disable_oob = get("DISABLE_OOB").is_some_and(|t| yes(&t));
        s.connect_timeout = get("SQLNET.OUTBOUND_CONNECT_TIMEOUT").and_then(|t| duration(&t));
        s.transport_timeout = get("TCP.CONNECT_TIMEOUT").and_then(|t| duration(&t));
        s.expire_time = get("SQLNET.EXPIRE_TIME").and_then(|t| t.parse::<u64>().ok()).filter(|&n| n > 0).map(|n| Duration::from_secs(n * 60));
        s.wallet = f.get("WALLET_LOCATION").and_then(wallet_directory);
        break;
    }
    Ok(s)
}

/// Resolves any supported connect string.
pub fn resolve(s: &str, tns_admin: Option<&Path>) -> Result<Vec<Description>> {
    let s = s.trim();
    if s.is_empty() {
        return Err(Error::Config("empty connect string".into()));
    }
    if s.starts_with('(') {
        return parse_descriptor(s);
    }
    for dir in config_dirs(tns_admin) {
        let Ok(bytes) = std::fs::read(dir.join("tnsnames.ora")) else { continue };
        let names = parse_ora_file(&String::from_utf8_lossy(&bytes))?;
        if let Some(Value::List(l)) = names.get(&s.to_ascii_uppercase()) {
            return from_node(l.first().ok_or_else(|| Error::Config(format!("empty entry for {s}")))?);
        }
    }
    if s.contains(['/', ':', '?', ',']) {
        return Ok(vec![parse_ezconnect(s)?]);
    }
    Err(Error::Net { code: 12154, message: format!("could not resolve the connect identifier {s:?}") })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::security::{Checksum, Encryption, Level};

    #[test]
    fn ezconnect_forms() {
        let d = parse_ezconnect("//db.example.com:1522/orcl.example.com:pooled/inst1").unwrap();
        assert_eq!(d.addresses, [Address { protocol: Protocol::Tcp, host: "db.example.com".into(), port: 1522, proxy: None }]);
        assert_eq!(d.connect_data.get("SERVICE_NAME"), Some("orcl.example.com"));
        assert_eq!(d.connect_data.get("INSTANCE_NAME"), Some("inst1"));
        assert!(d.is_pooled());
        assert_eq!(parse_ezconnect("h/s").unwrap().addresses[0].port, 1521);
        assert_eq!(parse_ezconnect("tcps://h/s").unwrap().addresses[0].port, 2484);
        assert_eq!(parse_ezconnect("[::1]:1523/s").unwrap().addresses[0].host, "::1");
        assert!(parse_ezconnect("h:notaport/s").is_err());
    }

    #[test]
    fn ezconnect_plus() {
        let d = parse_ezconnect(
            "tcps://a,b:1600,[::1]:1601;c/svc:dedicated/i?connect_timeout=5&transport_connect_timeout=300ms&retry_count=2&retry_delay=4&sdu=16384&expire_time=2&load_balance=on\
             &ssl_server_cert_dn=\"cn=x&y,o=z\"&https_proxy=prox&https_proxy_port=3128&pool_connection_class=K&pool_purity=SELF&connection_id_prefix=app-",
        )
        .unwrap();
        let a: Vec<_> = d.addresses.iter().map(|a| (a.host.as_str(), a.port)).collect();
        assert_eq!(a, [("a", 1600), ("b", 1600), ("::1", 1601), ("c", 2484)]);
        assert!(d.addresses.iter().all(|a| a.protocol == Protocol::Tcps && a.proxy == Some(("prox".into(), 3128))));
        assert_eq!((d.connect_timeout, d.transport_timeout), (Some(Duration::from_secs(5)), Some(Duration::from_millis(300))));
        assert_eq!((d.retry_count, d.retry_delay, d.sdu, d.load_balance), (2, Duration::from_secs(4), Some(16384), true));
        assert_eq!((d.expire_time, d.server_cert_dn()), (Some(Duration::from_secs(120)), Some("cn=x&y,o=z")));
        assert_eq!((d.connect_data.get("POOL_CONNECTION_CLASS"), d.connect_data.get("POOL_PURITY")), (Some("K"), Some("SELF")));
        let s = d.connect_string(&d.addresses[0], "p", "h", "u", Some("AA=="));
        assert!(s.contains("(CONNECTION_ID=app-AA==)") && !s.contains("PREFIX"), "{s}");
        // The scheme needs no slashes, and is not mistaken for a host name.
        assert_eq!(parse_ezconnect("tcps:h:1/s").unwrap().addresses[0].protocol, Protocol::Tcps);
        let d = parse_ezconnect("tcp:1525/s").unwrap();
        assert_eq!((d.addresses[0].host.as_str(), d.addresses[0].port), ("tcp", 1525));
        for s in ["h/s?x", "a,,b/s", "[::1/s", "a b/s", ";a/s"] {
            assert!(parse_ezconnect(s).is_err(), "{s}");
        }
    }

    #[test]
    fn descriptor_lists_and_options() {
        let d = parse_descriptor(
            "(DESCRIPTION_LIST=(DESCRIPTION=(LOAD_BALANCE=on)(RETRY_COUNT=3)(CONNECT_TIMEOUT=500ms)
              (ADDRESS_LIST=(ADDRESS=(PROTOCOL=TCP)(HOST=a)(PORT=1))(ADDRESS=(PROTOCOL=tcps)(HOST=b)))
              (CONNECT_DATA=(SID=x)))(DESCRIPTION=(ADDRESS=(HOST=c))(CONNECT_DATA=(SERVICE_NAME=y))))",
        )
        .unwrap();
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].addresses.len(), 2);
        assert_eq!((d[0].load_balance, d[0].retry_count), (true, 3));
        assert_eq!(d[0].connect_timeout, Some(Duration::from_millis(500)));
        assert_eq!(d[0].addresses[1].port, 2484);
        assert_eq!(d[1].connect_data.get("SERVICE_NAME"), Some("y"));
    }

    #[test]
    fn connect_string_is_sanitised() {
        let d = parse_ezconnect("h/s").unwrap();
        let s = d.connect_string(&d.addresses[0], "my(prog)", "pc", "me", Some("AAAA=="));
        assert_eq!(s, "(DESCRIPTION=(CONNECT_DATA=(SERVICE_NAME=s)(CID=(PROGRAM=my?prog?)(HOST=pc)(USER=me))(CONNECTION_ID=AAAA==))(ADDRESS=(PROTOCOL=tcp)(HOST=h)(PORT=1521)))");
        Node::parse(&s).unwrap();
    }

    #[test]
    fn ora_files() {
        let f = parse_ora_file(
            "# comment\nPROD, prod.world =\n (DESCRIPTION=\n  (ADDRESS=(PROTOCOL=TCP)(HOST=p)(PORT=1521)) # inline\n  (CONNECT_DATA=(SERVICE_NAME=prod)))\n\nNAMES.DIRECTORY_PATH= (TNSNAMES, EZCONNECT)\nSQLNET.EXPIRE_TIME = 10\n",
        )
        .unwrap();
        assert!(matches!(&f["PROD.WORLD"], Value::List(l) if l[0].find("HOST") == Some("p")));
        assert_eq!(f["NAMES.DIRECTORY_PATH"], Value::Text("TNSNAMES, EZCONNECT".into()));
        assert_eq!(f["SQLNET.EXPIRE_TIME"], Value::Text("10".into()));
    }

    #[test]
    fn tnsnames_lookup() {
        let dir = std::env::temp_dir().join(format!("oraclient-tns-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("tnsnames.ora"), "XE=(DESCRIPTION=(ADDRESS=(PROTOCOL=TCP)(HOST=q)(PORT=9))(CONNECT_DATA=(SID=XE)))").unwrap();
        assert_eq!(sqlnet_settings(Some(&dir)).unwrap(), NetSettings::default());
        std::fs::write(dir.join("sqlnet.ora"), "SQLNET.ENCRYPTION_CLIENT = required\nSQLNET.ENCRYPTION_TYPES_CLIENT=(AES256, 3DES168)\nSQLNET.CRYPTO_CHECKSUM_TYPES_CLIENT=(MD5)\nDISABLE_OOB=on\nSQLNET.EXPIRE_TIME=10\nTCP.CONNECT_TIMEOUT=3\nWALLET_LOCATION=(SOURCE=(METHOD=FILE)(METHOD_DATA=(DIRECTORY=/w)))\n").unwrap();
        let n = sqlnet_settings(Some(&dir)).unwrap();
        assert!(n.disable_oob);
        assert_eq!((n.expire_time, n.transport_timeout, n.connect_timeout), (Some(Duration::from_secs(600)), Some(Duration::from_secs(3)), None));
        assert_eq!(n.wallet, Some("/w".into()));
        let over = parse_ezconnect("tcps://h/s?encryption_client=rejected&wallet_location=/v&connect_timeout=9&ssl_server_dn_match=no").unwrap().settings(&n).unwrap();
        assert_eq!((over.security.encryption, over.wallet, over.dn_match), (Level::Rejected, Some("/v".into()), Some(false)));
        assert_eq!((over.connect_timeout, over.transport_timeout), (Some(Duration::from_secs(9)), Some(Duration::from_secs(3))));
        let s = n.security;
        assert_eq!((s.encryption, s.checksum), (Level::Required, Level::Accepted));
        assert_eq!((s.encryption_types, s.checksum_types), (vec![Encryption::Aes256, Encryption::TripleDes168], vec![Checksum::Md5]));
        let d = resolve("xe", Some(&dir)).unwrap();
        assert_eq!((d[0].addresses[0].host.as_str(), d[0].addresses[0].port), ("q", 9));
        assert_eq!(resolve("missing", Some(&dir)).unwrap_err().code(), Some(12154));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn malformed_descriptors() {
        for s in ["(", "(A", "(A=", "(A=(B=1)", "(=x)", "(A=1)x", "(DESCRIPTION=(CONNECT_DATA=(SID=x)))", "(FOO=1)"] {
            assert!(parse_descriptor(s).is_err(), "{s}");
        }
    }
}
