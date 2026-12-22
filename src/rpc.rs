//! The call engine: logon, function calls, piggybacks and end-of-call processing.
use crate::auth;
use crate::error::{BatchError, DbError, Error, Result};
use crate::net::Session;
use crate::ttc::caps::{self, ServerCaps};
use crate::ttc::codec::{Encoded, Encoding, Read, Slice, Writer};
use crate::ttc::schema::CallBuilder;
use std::collections::HashMap;

/// TTC message codes.
pub mod msg {
    pub const PROTOCOL: u8 = 1;
    pub const DATATYPES: u8 = 2;
    pub const FUNCTION: u8 = 3;
    pub const ERROR: u8 = 4;
    pub const ROW_HEADER: u8 = 6;
    pub const ROW_DATA: u8 = 7;
    pub const PARAMETER: u8 = 8;
    pub const STATUS: u8 = 9;
    pub const IO_VECTOR: u8 = 11;
    pub const SEND_LONG: u8 = 12;
    pub const LOB_DATA: u8 = 14;
    pub const WARNING: u8 = 15;
    pub const DESCRIBE: u8 = 16;
    pub const PIGGYBACK: u8 = 17;
    pub const FLUSH_OUT: u8 = 19;
    pub const BIT_VECTOR: u8 = 21;
    pub const SERVER_PIGGYBACK: u8 = 23;
    pub const IMPLICIT_RESULTS: u8 = 27;
}

/// TTC function codes used outside the schema tables or needed by name.
pub mod op {
    pub const FETCH: u8 = 5;
    pub const LOGOFF: u8 = 9;
    pub const COMMIT: u8 = 14;
    pub const ROLLBACK: u8 = 15;
    pub const STARTUP: u8 = 48;
    pub const SHUTDOWN: u8 = 49;
    pub const VERSION: u8 = 59;
    pub const EXECUTE: u8 = 94;
    pub const LOB: u8 = 96;
    pub const XA_START: u8 = 103;
    pub const XA_END: u8 = 104;
    pub const CLOSE_CURSORS: u8 = 105;
    pub const AUTH: u8 = 115;
    pub const SESSION_KEY: u8 = 118;
    pub const DESCRIBE: u8 = 119;
    pub const AQ_ENQUEUE: u8 = 121;
    pub const AQ_DEQUEUE: u8 = 122;
    pub const NOTIFICATION: u8 = 125;
    pub const AQ_LISTEN: u8 = 126;
    pub const DIRECT_PREPARE: u8 = 128;
    pub const DIRECT_LOAD: u8 = 129;
    pub const DIRECT_OP: u8 = 130;
    pub const CLIENT_INFO: u8 = 135;
    pub const PFILE: u8 = 138;
    pub const AQ_ARRAY: u8 = 145;
    pub const PING: u8 = 147;
    pub const SET_SCHEMA: u8 = 152;
    pub const APP_CONTEXT: u8 = 154;
    pub const SESSION_GET: u8 = 162;
    pub const SESSION_RELEASE: u8 = 163;
}

/// Outcome of one call.
#[derive(Debug, Default, Clone)]
pub struct End {
    pub code: u32,
    pub message: String,
    pub cursor: u32,
    /// Rows processed, or the number of the last row fetched.
    pub rows: u64,
    pub offset: i32,
    pub rowid: crate::types::rowid::Rowid,
    pub flags: u8,
    pub warning: u8,
    pub batch: Vec<BatchError>,
}

impl End {
    pub fn error(&self) -> Error {
        Error::Db(DbError { code: self.code, message: self.message.trim_end().to_string(), offset: self.offset, rows: self.rows })
    }
    pub fn check(self) -> Result<End> {
        if self.code == 0 { Ok(self) } else { Err(self.error()) }
    }
}

/// Logon modes.
pub mod mode {
    pub const LOGON: u32 = 1;
    pub const CHANGE_PASSWORD: u32 = 2;
    pub const SYSDBA: u32 = 0x20;
    pub const SYSOPER: u32 = 0x40;
    pub const PRELIM: u32 = 0x80;
    pub const WITH_PASSWORD: u32 = 0x100;
    pub const SYSASM: u32 = 0x40_0000;
    pub const SYSBACKUP: u32 = 0x100_0000;
    pub const SYSDG: u32 = 0x200_0000;
    pub const SYSKM: u32 = 0x400_0000;
    pub const SYSRAC: u32 = 0x800_0000;
    /// The session is authenticated by a token instead of a password.
    pub const TOKEN: u32 = 0x2000_0000;
}

/// Access token in the form that the server gets.
#[derive(Clone)]
pub struct Token {
    pub text: String,
    /// What was signed, and the signature in base64.
    pub proof: Option<(String, String)>,
}

/// Everything needed to authenticate one session.
#[derive(Clone, Default)]
pub struct Logon {
    pub user: String,
    pub password: String,
    pub token: Option<Token>,
    pub new_password: Option<String>,
    pub proxy_client: Option<String>,
    pub mode: u32,
    pub program: String,
    pub machine: String,
    pub os_user: String,
    pub terminal: String,
    pub driver: String,
    pub edition: Option<String>,
    pub alter_session: String,
    pub roles: Vec<String>,
    /// Connection class and purity, for database resident connection pooling.
    pub pool: Option<(String, u32)>,
}

/// Pending client identification, sent with the next call.
#[derive(Default, Clone, Debug)]
pub struct ClientInfo {
    pub identifier: Option<String>,
    pub module: Option<String>,
    pub action: Option<String>,
    pub info: Option<String>,
    /// Database operation for `V$SQL_MONITOR` (since 12.1).
    pub operation: Option<String>,
}

/// Keyword of the client identifier before 10g.
const CLIENT_IDENTIFIER: u16 = 278;

pub struct Core {
    pub net: Session,
    pub caps: ServerCaps,
    /// Negotiated field version.
    pub ver: u8,
    seq: u8,
    pub props: HashMap<String, String>,
    /// Shared secret from the logon, protecting later password changes.
    key: Option<auth::Key>,
    pub user: String,
    /// Logical transaction id announced last, for Transaction Guard.
    pub ltxid: Vec<u8>,
    pub closed_cursors: Vec<u32>,
    pub client_info: Option<ClientInfo>,
    /// Pre-encoded piggyback bodies: `(function, body)`.
    pub piggybacks: Vec<(u8, Vec<u8>)>,
    pub in_transaction: bool,
    pub warnings: Vec<DbError>,
    /// Incremented when the server hands the client a different pooled session.
    pub session_epoch: u32,
    dead: bool,
}

/// Handles function-specific reply messages. Returns false for messages it does not know.
pub type Handler<'a> = &'a mut dyn FnMut(&mut Core, u8) -> Result<bool>;

impl Core {
    /// Negotiates protocol and datatypes on a fresh transport.
    pub fn new(mut net: Session, enc: Encoding) -> Result<Core> {
        net.send(&caps::protocol_request())?;
        let expect = |net: &mut Session, want: u8| -> Result<()> {
            match net.u8()? {
                c if c == want => Ok(()),
                c => Err(Error::proto(format!("unexpected message {c} during negotiation"))),
            }
        };
        expect(&mut net, msg::PROTOCOL)?;
        let caps = caps::read_protocol(&mut net)?;
        net.send(&caps::datatype_request(&caps, enc))?;
        expect(&mut net, msg::DATATYPES)?;
        net.wire = caps::read_datatypes(&mut net, &caps, enc)?;
        Ok(Core {
            ver: caps.field_version(),
            net,
            caps,
            seq: 0,
            props: HashMap::new(),
            key: None,
            user: String::new(),
            ltxid: vec![],
            closed_cursors: vec![],
            client_info: None,
            piggybacks: vec![],
            in_transaction: false,
            warnings: vec![],
            session_epoch: 0,
            dead: false,
        })
    }

    pub fn is_dead(&self) -> bool {
        self.dead || self.net.is_closed()
    }
    pub fn builder(&self, op: u8) -> Result<CallBuilder> {
        CallBuilder::new(op, self.ver, self.net.wire)
    }
    /// A buffer for this connection's encoding.
    pub fn writer(&self) -> Writer {
        Writer::with(self.net.wire)
    }

    fn header(&mut self, w: &mut Writer, kind: u8, op: u8) {
        // Sequence number zero is never used.
        self.seq = self.seq % 255 + 1;
        w.u8(kind).u8(op).u8(self.seq);
    }

    fn write_piggybacks(&mut self, w: &mut Writer) -> Result<()> {
        let closed = std::mem::take(&mut self.closed_cursors);
        if !closed.is_empty() {
            self.header(w, msg::PIGGYBACK, op::CLOSE_CURSORS);
            self.builder(op::CLOSE_CURSORS)?.ub4s("ccacsn", "ccacnl", &closed).encode(w)?;
        }
        let info = self.client_info.take();
        if self.ver < 3 {
            if let Some(id) = info.and_then(|i| i.identifier) {
                self.header(w, msg::PIGGYBACK, op::CLIENT_INFO);
                let id = self.writer().keyword(id.as_bytes(), &[], CLIENT_IDENTIFIER).buf.clone();
                self.builder(op::CLIENT_INFO)?.data("cidnam", id).out("cidser").encode(w)?;
            }
        } else if let Some(i) = info {
            self.header(w, msg::PIGGYBACK, op::CLIENT_INFO);
            let mut b = self.builder(op::CLIENT_INFO)?;
            let mut flags = 0;
            for (v, p, l, bit) in [(&i.identifier, "cidcid", "cidcidl", 1), (&i.module, "cidmod", "cidmodl", 8), (&i.action, "cidact", "cidactl", 16), (&i.info, "cidcin", "cidcinl", 256), (&i.operation, "ciddbop", "ciddbopl", 512)] {
                if let (Some(v), true) = (v, bit != 512 || self.ver >= 7) {
                    flags |= bit;
                    // An empty value clears the attribute: pointer present, length zero, no data.
                    b = if v.is_empty() { b.data(p, vec![]) } else { b.text(p, l, v.as_bytes()) };
                }
            }
            b.int("cidflag", flags).encode(w)?;
        }
        for (op, body) in std::mem::take(&mut self.piggybacks) {
            self.header(w, msg::PIGGYBACK, op);
            w.raw(&body);
        }
        Ok(())
    }

    /// Issues a call described by a schema builder.
    pub fn call(&mut self, op: u8, b: CallBuilder, h: Handler) -> Result<End> {
        let mut w = self.writer();
        b.encode(&mut w)?;
        self.rpc(op, &w.buf, h)
    }

    /// Issues a call without interesting reply parameters and checks its status.
    pub fn simple(&mut self, op: u8, body: &[u8]) -> Result<End> {
        self.rpc(op, body, &mut |_, _| Ok(false))?.check()
    }

    /// Asks for a sign of life. 9i does not know this call, but that it says so is one.
    pub fn ping(&mut self) -> Result<()> {
        let end = self.rpc(op::PING, &[], &mut |_, _| Ok(false))?;
        if self.ver < 3 && end.code == 1010 { Ok(()) } else { end.check().map(drop) }
    }

    /// Issues a call and processes the whole reply.
    pub fn rpc(&mut self, op: u8, body: &[u8], h: Handler) -> Result<End> {
        if self.is_dead() {
            return Err(Error::Net { code: 3114, message: "not connected".into() });
        }
        let mut w = self.writer();
        self.write_piggybacks(&mut w)?;
        self.header(&mut w, msg::FUNCTION, op);
        w.raw(body);
        self.net.send(&w.buf)?;
        self.receive(h)
    }

    /// Processes messages up to the end of the call.
    pub fn receive(&mut self, h: Handler) -> Result<End> {
        let mut end = self.receive_reply(h)?;
        if self.net.timed_out() && end.code != 0 && !self.is_dead() {
            end = End { code: 3156, message: "ORA-03156: OCI call timed out".into(), ..end };
        }
        Ok(end)
    }

    fn receive_reply(&mut self, h: Handler) -> Result<End> {
        let in_transaction = self.in_transaction;
        loop {
            match self.message(h) {
                Ok(Some(end)) => {
                    if end.code != 0 && end.error().is_fatal() {
                        // The status sent with a session's last error does not describe its work.
                        self.in_transaction = in_transaction;
                        self.dead = true;
                        self.net.close();
                        return Ok(end);
                    }
                    match self.net.end_call() {
                        Ok(false) => return Ok(end),
                        Ok(true) => {}
                        Err(e) => {
                            self.dead = true;
                            self.net.close();
                            return Err(e);
                        }
                    }
                }
                // The remainder of the interrupted reply is gone; the error message follows.
                Ok(None) | Err(Error::Break) => {}
                Err(e) => {
                    // The stream position is unknown from here on.
                    self.dead = true;
                    self.net.close();
                    return Err(e);
                }
            }
        }
    }

    fn message(&mut self, h: Handler) -> Result<Option<End>> {
        let kind = self.net.u8()?;
        match kind {
            msg::ERROR => return self.read_end().map(Some),
            msg::STATUS => {
                self.read_status()?;
                if self.ver >= 3 {
                    self.net.ub2()?;
                }
                return Ok(Some(End::default()));
            }
            msg::WARNING => {
                let code = self.net.ub2()? as u32;
                let len = self.net.ub2()?;
                self.net.ub2()?;
                if code != 0 && len > 0 {
                    let m = self.net.clr()?;
                    self.warnings.push(DbError { code, message: String::from_utf8_lossy(&m).trim_end().to_string(), ..Default::default() });
                }
            }
            msg::SERVER_PIGGYBACK => self.read_server_piggyback()?,
            msg::FLUSH_OUT => {
                if !h(self, kind)? {
                    self.net.send(&[msg::FLUSH_OUT])?;
                }
            }
            _ => {
                if !h(self, kind)? {
                    return Err(Error::proto(format!("unexpected message {kind} in reply")));
                }
            }
        }
        Ok(None)
    }

    fn read_status(&mut self) -> Result<()> {
        if self.caps.end_of_call_status() {
            let s = self.net.ub4()?;
            if s & 8 != 0 {
                self.net.ub8()?;
            }
            self.in_transaction = s & 2 != 0;
        }
        Ok(())
    }

    fn read_end(&mut self) -> Result<End> {
        self.read_status()?;
        read_error(&mut self.net, self.ver)
    }

    fn read_server_piggyback(&mut self) -> Result<()> {
        let r = &mut self.net;
        let kind = r.u8()?;
        match kind {
            1 | 3 => {
                let n = r.ub2()?;
                r.u8()?;
                if kind == 1 && n > 0 {
                    return Err(Error::proto("the server invalidates a query cache that was not requested"));
                }
            }
            2 => {
                let n = r.ub2()? as usize;
                r.u8()?;
                r.bytes(n)?;
            }
            4 => {
                r.ub2()?;
                r.u8()?;
                let n = r.ub2()?;
                if n > 0 {
                    r.u8()?;
                    for _ in 0..n {
                        for _ in 0..2 {
                            if r.ub2()? > 0 {
                                r.clr()?;
                            }
                        }
                        r.ub2()?;
                    }
                }
                let flags = r.ub4()?;
                r.ub4()?; // session id
                r.ub2()?; // serial number
                if flags & 4 != 0 {
                    self.session_epoch += 1;
                }
            }
            5 => {
                r.ub2()?;
                r.u8()?;
                let n = r.ub4()?;
                r.u8()?;
                let kv = (0..n).map(|_| r.keyword()).collect::<Result<Vec<_>>>()?;
                r.ub4()?;
                self.session_properties(&kv);
            }
            7 => {
                // The next transaction's id.
                let id = r.dalc()?;
                self.ltxid = id;
            }
            8 => {
                // Replay context of Application Continuity, which is not used.
                r.ub2()?;
                r.u8()?;
                r.ub4()?;
                r.ub4()?;
                r.u8()?;
                r.dalc()?;
            }
            10 => {
                // Session state signatures.
                r.ub2()?;
                r.u8()?;
                for _ in 0..3 {
                    r.ub8()?;
                }
            }
            11 => {
                // Sharding key.
                r.ub2()?;
                r.u8()?;
                r.dalc()?;
            }
            k => return Err(Error::proto(format!("unknown server piggyback {k}"))),
        }
        Ok(())
    }

    /// Applies session state changes reported by the server, keyed by keyword number.
    pub fn session_properties(&mut self, kv: &[(Vec<u8>, Vec<u8>, u16)]) {
        for (text, bin, key) in kv {
            let v = if text.is_empty() { bin } else { text };
            self.props.insert(format!("SESSION_KEYWORD_{key}"), String::from_utf8_lossy(v).into_owned());
        }
    }

    fn auth_call(&mut self, op: u8, user: &str, mode: u32, kv: &[(&str, &[u8], u32)]) -> Result<HashMap<String, (Vec<u8>, u32)>> {
        let mut data = self.writer();
        for (k, v, f) in kv {
            data.key_value(k.as_bytes(), v, *f);
        }
        let b = self.builder(op)?.text("authusr", "authusrl", user.as_bytes()).int("authflg", mode as i64).data("authivl", data.buf).int("authivln", kv.len() as i64).out("authovl").out("authovln");
        let mut out = HashMap::new();
        self.call(op, b, &mut |c, m| {
            if m != msg::PARAMETER {
                return Ok(false);
            }
            for _ in 0..c.net.ub2()? {
                let (k, v, f) = c.net.key_value()?;
                out.insert(String::from_utf8_lossy(&k).trim_end_matches('\0').to_string(), (v, f));
            }
            Ok(true)
        })?
        .check()?;
        Ok(out)
    }

    /// Authenticates and establishes the session.
    pub fn logon(&mut self, l: &Logon) -> Result<()> {
        let pid = std::process::id().to_string();
        let id = |v: &'static str, s: &str| (v, s.as_bytes().to_vec(), 0);
        let ident = vec![id("AUTH_TERMINAL", &l.terminal), id("AUTH_PROGRAM_NM", &l.program), id("AUTH_MACHINE", &l.machine), id("AUTH_PID", &pid), id("AUTH_SID", &l.os_user)];
        let mode = l.mode | mode::LOGON;
        if let Some(t) = &l.token {
            let mut kv: Vec<(&'static str, Vec<u8>, u32)> = vec![("AUTH_TOKEN", t.text.clone().into_bytes(), 0)];
            if let Some((header, signature)) = &t.proof {
                kv.push(("AUTH_HEADER", header.clone().into_bytes(), 0));
                kv.push(("AUTH_SIGNATURE", signature.clone().into_bytes(), 0));
            }
            return self.authenticate(l, mode | mode::TOKEN, kv, ident, None);
        }
        let refs: Vec<_> = ident.iter().map(|(k, v, f)| (*k, v.as_slice(), *f)).collect();
        let r = self.auth_call(op::SESSION_KEY, &l.user, mode, &refs)?;
        let get = |k: &str| r.get(k).map(|v| v.0.clone()).unwrap_or_default();
        let num = |k: &str| String::from_utf8_lossy(&get(k)).parse().unwrap_or(0);
        let ch = auth::Challenge {
            session_key: get("AUTH_SESSKEY"),
            verifier_type: r.get("AUTH_VFR_DATA").map_or(2361, |v| v.1),
            verifier_data: get("AUTH_VFR_DATA"),
            csk_salt: get("AUTH_PBKDF2_CSK_SALT"),
            vgen_count: num("AUTH_PBKDF2_VGEN_COUNT"),
            sder_count: num("AUTH_PBKDF2_SDER_COUNT"),
        };
        if ch.session_key.is_empty() {
            return Err(Error::proto("the server offered no password challenge"));
        }
        let a = auth::respond(&ch, &l.user, &l.password)?;
        let mut mode = mode | mode::WITH_PASSWORD;
        let mut kv: Vec<(&'static str, Vec<u8>, u32)> = vec![];
        if let Some(k) = a.session_key {
            kv.push(("AUTH_SESSKEY", k.into_bytes(), 1));
        }
        kv.push(("AUTH_PASSWORD", a.password.into_bytes(), 0));
        if let Some(s) = a.speedy_key {
            kv.push(("AUTH_PBKDF2_SPEEDY_KEY", s.into_bytes(), 0));
        }
        if let Some(p) = &l.new_password {
            mode |= mode::CHANGE_PASSWORD;
            kv.push(("AUTH_NEWPASSWORD", auth::encrypt_password(&a.key, p)?.into_bytes(), 0));
        }
        self.authenticate(l, mode, kv, ident, Some(a.key))
    }

    /// Sends the credentials together with the settings of the new session.
    fn authenticate(&mut self, l: &Logon, mode: u32, mut kv: Vec<(&'static str, Vec<u8>, u32)>, mut ident: Vec<(&'static str, Vec<u8>, u32)>, key: Option<auth::Key>) -> Result<()> {
        if let Some(c) = &l.proxy_client {
            kv.push(("PROXY_CLIENT_NAME", c.clone().into_bytes(), 0));
        }
        kv.extend(l.roles.iter().map(|r| ("INITIAL_CLIENT_ROLE", r.clone().into_bytes(), 0)));
        kv.append(&mut ident);
        kv.push(("AUTH_ACL", b"8800".to_vec(), 0));
        // Without names for the client's side, 10g and older refuse global transactions.
        if self.ver < 5 {
            for k in ["AUTH_INTERNALNAME\0", "AUTH_EXTERNALNAME\0"] {
                kv.push((k, b"oraclient".to_vec(), 0));
            }
        }
        if !l.alter_session.is_empty() {
            kv.push(("AUTH_ALTER_SESSION", format!("{}\0", l.alter_session).into_bytes(), 1));
        }
        if let Some(e) = &l.edition {
            kv.push(("AUTH_ORA_EDITION", e.clone().into_bytes(), 0));
        }
        if let Some((class, purity)) = &l.pool {
            if !class.is_empty() {
                kv.push(("AUTH_KPPL_CONN_CLASS", class.clone().into_bytes(), 0));
            }
            kv.push(("AUTH_KPPL_PURITY", purity.to_string().into_bytes(), 1));
        }
        kv.push(("SESSION_CLIENT_CHARSET", caps::AL32UTF8.to_string().into_bytes(), 0));
        kv.push(("SESSION_CLIENT_LOBATTR", b"1".to_vec(), 0));
        kv.push(("SESSION_CLIENT_DRIVER_NAME", l.driver.clone().into_bytes(), 0));
        kv.push(("SESSION_CLIENT_VERSION", 0x0b20_0400u32.to_string().into_bytes(), 0));
        let refs: Vec<_> = kv.iter().map(|(k, v, f)| (*k, v.as_slice(), *f)).collect();
        let r = self.auth_call(op::AUTH, &l.user, mode, &refs)?;
        if let (Some(proof), Some(key)) = (r.get("AUTH_SVR_RESPONSE"), &key) {
            if !auth::verify_server(key, &proof.0)? {
                self.dead = true;
                self.net.close();
                return Err(Error::proto("the server failed to prove knowledge of the password"));
            }
        }
        self.props = r.into_iter().map(|(k, v)| (k, String::from_utf8_lossy(&v.0).trim_end_matches('\0').to_string())).collect();
        self.key = key;
        self.user = l.user.clone();
        Ok(())
    }

    /// Changes the password of the logged-on user (or `user`).
    pub fn change_password(&mut self, user: &str, old: &str, new: &str) -> Result<()> {
        let Some(key) = &self.key else {
            return Err(Error::Usage("a session that was authenticated by a token cannot change passwords".into()));
        };
        let old = auth::encrypt_password(key, old)?;
        let new = auth::encrypt_password(key, new)?;
        let kv = [("AUTH_PASSWORD", old.as_bytes(), 0), ("AUTH_NEWPASSWORD", new.as_bytes(), 0)];
        self.auth_call(op::AUTH, user, mode::CHANGE_PASSWORD | mode::WITH_PASSWORD, &kv).map(drop)
    }

    /// Five-part server version, e.g. `[11, 2, 0, 4, 0]`.
    pub fn version(&self) -> [u32; 5] {
        let n: u32 = self.props.get("AUTH_VERSION_NO").and_then(|v| v.parse().ok()).unwrap_or(0);
        if n >> 24 >= 18 {
            [n >> 24, n >> 16 & 0xff, n >> 12 & 0xf, n >> 4 & 0xff, n & 0xf]
        } else {
            [n >> 24, n >> 20 & 0xf, n >> 12 & 0xff, n >> 8 & 0xf, n & 0xff]
        }
    }

    /// Ends the session politely.
    pub fn logoff(&mut self) {
        if !self.is_dead() {
            let _ = self.net.set_timeout(Some(std::time::Duration::from_secs(5)));
            let _ = self.simple(op::LOGOFF, &[]);
        }
        self.dead = true;
        self.net.close();
    }
}

/// Reads the end-of-call message after its status word.
fn read_error(r: &mut impl Read, ver: u8) -> Result<End> {
    if ver >= 3 {
        r.ub2()?;
    }
    let mut e = End { rows: r.ub4()? as u64, code: r.ub2()? as u32, ..Default::default() };
    r.ub2()?; // array element with error
    r.ub2()?; // its error number
    e.cursor = r.ub2()? as u32;
    e.offset = r.sb2()? as i32;
    r.u8()?; // sql type
    r.sb1()?; // fatal
    e.flags = r.sb1()? as u8;
    r.sb1()?; // cursor options
    r.u8()?; // upi parameter
    e.warning = r.u8()?;
    e.rowid = crate::types::rowid::Rowid::read(r)?;
    r.sb4()?; // OS error
    r.u8()?; // statement number
    r.u8()?; // call number
    r.ub2()?; // padding
    r.ub4()?; // successful iterations
    if r.ub2()? > 0 {
        r.clr()?; // logical rowid
    }
    let codes = batch_array(r, false)?;
    let rows = batch_array(r, true)?;
    let n = r.ub4()? as usize;
    let mut texts = Vec::new();
    if n > 0 {
        r.u8()?;
        for _ in 0..n {
            texts.push(String::from_utf8_lossy(&r.keyword()?.0).trim_end().to_string());
        }
    }
    for (i, code) in codes.into_iter().enumerate() {
        e.batch.push(BatchError { row: rows.get(i).copied().unwrap_or(0), code, message: texts.get(i).cloned().unwrap_or_default() });
    }
    e.batch.sort_by_key(|b| b.row);
    if ver >= 7 {
        // Both numbers again, without the limits of the first ones.
        e.code = r.ub4()?;
        e.rows = r.ub8()?;
    }
    if ver >= 14 {
        r.ub4()?; // SQL type
        r.ub4()?; // checksum
    }
    if e.code != 0 {
        e.message = String::from_utf8_lossy(&r.clr()?).into_owned();
    }
    Ok(e)
}

/// Reads the numbers of a list of batch errors, UB4 if `wide` and else UB2.
fn batch_array(r: &mut impl Read, wide: bool) -> Result<Vec<u32>> {
    fn number(r: &mut impl Read, wide: bool) -> Result<u32> {
        if wide { r.ub4() } else { r.ub2().map(u32::from) }
    }
    let n = r.ub4()?;
    if n == 0 {
        return Ok(vec![]);
    }
    let wire = r.wire();
    let order = if wide { wire.reps.ub4 } else { wire.reps.ub2 };
    if order.is_some() {
        // The array is one byte string.
        let b = r.clr()?;
        let mut b = Encoded(Slice(&b), wire);
        return (0..n).map(|_| number(&mut b, wide)).collect();
    }
    let chunked = r.u8()? == 0xfe;
    let mut v = Vec::new();
    for _ in 0..n {
        if chunked {
            // Length of the encoded number.
            if r.wire().big_chunks {
                r.ub4()?;
            } else {
                r.u8()?;
            }
        }
        v.push(number(r, wide)?);
    }
    if chunked {
        r.u8()?; // end mark, also as UB4
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ttc::codec::{ByteOrder, Layout};

    /// Two failed rows of an array insert, with the layout recorded from an 11.2 server.
    #[test]
    fn batch_errors_in_several_encodings() {
        let big = Encoding::Fixed(Layout { order: ByteOrder::Big, pointer: 8 });
        for enc in [Encoding::Universal, Encoding::Native, big] {
            let mut w = Writer::with(enc);
            w.ub2(0).ub4(2).ub2(24381).ub2(0).ub2(0).ub2(5).ub2(0).u8(2).sb1(0).sb1(0).sb1(0).u8(0).u8(0);
            crate::types::rowid::Rowid { object: 1, file: 2, block: 3, row: 4 }.write(&mut w);
            w.sb4(0).u8(0).u8(0).ub2(0).ub4(4).ub2(0);
            if enc == Encoding::Native {
                w.ub4(2).raw(&[4, 1, 0, 1, 0]).ub4(2).raw(&[8, 3, 0, 0, 0, 1, 0, 0, 0]);
            } else if enc == big {
                w.ub4(2).raw(&[4, 0, 1, 0, 1]).ub4(2).raw(&[8, 0, 0, 0, 3, 0, 0, 0, 1]);
            } else {
                w.ub4(2).raw(&[0xfe, 2, 1, 1, 2, 1, 1, 0]).ub4(2).raw(&[0xfe, 2, 1, 3, 2, 1, 1, 0]);
            }
            w.ub4(2).u8(0x16).keyword(b"ORA-00001: b\n", &[], 0).keyword(b"ORA-00001: a\n", &[], 0);
            w.clr(b"ORA-24381: error(s) in array DML\n");
            let mut r = Encoded(Slice(&w.buf), enc.into());
            let e = read_error(&mut r, 6).unwrap();
            assert_eq!((e.code, e.rows, e.cursor, e.rowid.row), (24381, 2, 5, 4));
            let got: Vec<_> = e.batch.iter().map(|b| (b.row, b.code, b.message.as_str())).collect();
            assert_eq!(got, [(1, 1, "ORA-00001: a"), (3, 1, "ORA-00001: b")]);
            assert!(r.0.0.is_empty(), "{enc:?}");
        }
    }
}
