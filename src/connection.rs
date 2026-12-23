//! Connections and sessions.
use crate::failover::{Failover, FailoverEvent, FailoverMode};
use crate::error::{DbError, Error, Result};
use crate::lob::Lob;
use crate::net::descriptor::{self, Description};
use crate::net::security::{Checksum, Encryption, Security};
use crate::net::{ClientId, Interrupter, Options, Session, TlsOptions};
use crate::rpc::{mode, msg, op, ClientInfo, Core, Logon};
use crate::statement::{Executed, Params, Parsing, Row, Rows, Statement};
use crate::ttc::codec::{Encoding, Read as _, Representations};
use crate::types::object::{Attribute, Object, ObjectType, TypeKind};
use crate::ttc::charset;
use crate::types::datetime::{ZoneRules, ZONE_QUERY};
use crate::types::value::{Charsets, SqlType, Value};
use crate::Column;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

/// Administrative privilege requested at logon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Privilege {
    #[default]
    None,
    Sysdba,
    Sysoper,
    Sysasm,
    /// Backup and recovery, since 12.1 like the following ones.
    Sysbackup,
    /// Data Guard.
    Sysdg,
    /// Key management.
    Syskm,
    /// Real Application Clusters, since 12.2.
    Sysrac,
}

/// Whether a pooled server session may carry state from an earlier user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Purity {
    #[default]
    Default,
    New,
    SelfPurity,
}

type Signer = Arc<dyn Fn(&[u8]) -> Result<Vec<u8>> + Send + Sync>;

/// Access token of an identity service, used instead of a password. Needs a TCPS connection.
#[derive(Clone)]
pub struct AccessToken {
    token: String,
    signer: Option<Signer>,
}

impl AccessToken {
    /// A bearer token, for example an OAuth 2.0 access token.
    pub fn bearer(token: impl Into<String>) -> AccessToken {
        AccessToken { token: token.into(), signer: None }
    }
    /// A token whose owner must prove to have the private key it was issued for, like the database
    /// tokens of Oracle Cloud Infrastructure. `sign` makes an RSA signature (PKCS #1 v1.5 with
    /// SHA-256) of the given bytes.
    pub fn with_proof(token: impl Into<String>, sign: impl Fn(&[u8]) -> Result<Vec<u8>> + Send + Sync + 'static) -> AccessToken {
        AccessToken { token: token.into(), signer: Some(Arc::new(sign)) }
    }
    fn present(&self, d: &Description, peer: std::net::SocketAddr, now: std::time::SystemTime) -> Result<crate::rpc::Token> {
        let proof = match &self.signer {
            None => None,
            Some(sign) => {
                let service = d.connect_data.get("SERVICE_NAME").ok_or_else(|| Error::Config("signed tokens need a SERVICE_NAME".into()))?;
                let header = format!("date: {}\n(request-target): {service}\nhost: {}:{}", http_date(now)?, peer.ip(), peer.port());
                let signature = crate::net::base64(&sign(header.as_bytes())?);
                Some((header, signature))
            }
        };
        Ok(crate::rpc::Token { text: self.token.trim().to_string(), proof })
    }
}

/// Like `Sun, 06 Nov 1994 08:49:37 GMT`.
fn http_date(t: std::time::SystemTime) -> Result<String> {
    let s = t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let c = crate::types::Timestamp::from_unix(s, 0, crate::types::Zone::Offset(0))?;
    let day = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][(s / 86400 % 7) as usize];
    let month = &"JanFebMarAprMayJunJulAugSepOctNovDec"[c.month as usize * 3 - 3..][..3];
    Ok(format!("{day}, {:02} {month} {} {:02}:{:02}:{:02} GMT", c.day, c.year, c.hour, c.minute, c.second))
}

/// Connection settings.
#[derive(Clone)]
pub struct Config {
    pub user: String,
    pub password: String,
    /// Authenticates by this token; `user` and `password` are not used then.
    pub token: Option<AccessToken>,
    /// EZConnect string, full descriptor or tnsnames.ora alias.
    pub connect_string: String,
    pub privilege: Privilege,
    /// Allows connecting to an idle instance in order to start it.
    pub prelim: bool,
    /// Sets a new password while logging on, e.g. when the old one has expired.
    pub new_password: Option<String>,
    /// Connects through `user` as this user.
    pub proxy_client: Option<String>,
    pub roles: Vec<String>,
    pub edition: Option<String>,
    pub program: String,
    pub driver: String,
    /// Session time zone, e.g. `+02:00` or `Europe/Berlin`.
    pub time_zone: Option<String>,
    pub nls_language: String,
    pub nls_territory: String,
    pub connect_timeout: Option<Duration>,
    /// Longest wait for the server during a call. A call that takes longer is interrupted and fails with
    /// ORA-03156; the session remains usable if the server reacts in time, else it is abandoned.
    pub call_timeout: Option<Duration>,
    pub fetch_size: u32,
    pub lob_prefetch: u32,
    pub statement_cache: usize,
    pub autocommit: bool,
    /// Native network encryption and checksums; by default taken from sqlnet.ora, else off unless the
    /// server asks for them.
    pub security: Option<Security>,
    /// Interrupts calls without TCP urgent data, for networks that do not carry it. Also set by
    /// `DISABLE_OOB=ON` in sqlnet.ora.
    pub disable_oob: bool,
    /// Settings for TCPS addresses.
    pub tls: TlsOptions,
    /// Directory holding tnsnames.ora and sqlnet.ora.
    pub tns_admin: Option<PathBuf>,
    /// Connection class for database resident connection pooling.
    pub connection_class: String,
    pub purity: Purity,
    /// Representation of integers and pointers to ask for. The server may still choose the universal one, see
    /// [`Connection::encoding`].
    pub encoding: Encoding,
    /// Reconnects when the session is lost. Overrides `FAILOVER_MODE` of the connect descriptor.
    pub failover: Option<Failover>,
}

fn env(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.is_empty())
}

impl Config {
    /// Settings with defaults; `user` may be `proxy[client]`.
    pub fn new(user: &str, password: &str, connect_string: &str) -> Config {
        let (user, proxy_client) = match user.strip_suffix(']').and_then(|u| u.split_once('[')) {
            Some((p, c)) => (p.to_string(), Some(c.to_string())),
            None => (user.to_string(), None),
        };
        // NLS_LANG is LANGUAGE_TERRITORY.CHARSET.
        let nls = env("NLS_LANG").unwrap_or_default();
        let nls = nls.split('.').next().unwrap_or("");
        let (lang, terr) = nls.split_once('_').unwrap_or((nls, ""));
        let or = |v: &str, d: &str| if v.is_empty() { d.to_string() } else { v.to_string() };
        Config {
            user,
            password: password.into(),
            token: None,
            connect_string: connect_string.into(),
            privilege: Privilege::None,
            prelim: false,
            new_password: None,
            proxy_client,
            roles: vec![],
            edition: env("ORA_EDITION"),
            program: std::env::current_exe().ok().and_then(|p| p.file_name().map(|f| f.to_string_lossy().into_owned())).unwrap_or_else(|| "oraclient".into()),
            driver: concat!("oraclient-rs ", env!("CARGO_PKG_VERSION")).into(),
            time_zone: env("ORA_SDTZ"),
            nls_language: or(lang, "AMERICAN"),
            nls_territory: or(terr, "AMERICA"),
            connect_timeout: Some(Duration::from_secs(60)),
            call_timeout: None,
            fetch_size: 100,
            lob_prefetch: 4000,
            statement_cache: 20,
            autocommit: false,
            security: None,
            disable_oob: false,
            tls: TlsOptions::default(),
            tns_admin: None,
            connection_class: String::new(),
            purity: Purity::Default,
            encoding: Encoding::default(),
            failover: None,
        }
    }
    pub fn privilege(mut self, p: Privilege) -> Config {
        self.privilege = p;
        self
    }
    pub fn connect(&self) -> Result<Connection> {
        Connection::open(self)
    }

    fn logon(&self, d: &Description) -> Result<Logon> {
        let class = if self.connection_class.is_empty() { d.connect_data.get("POOL_CONNECTION_CLASS").unwrap_or("").to_string() } else { self.connection_class.clone() };
        let purity = match (self.purity, d.connect_data.get("POOL_PURITY").map(str::to_ascii_uppercase).as_deref()) {
            (Purity::Default, Some("NEW")) => Purity::New,
            (Purity::Default, Some("SELF")) => Purity::SelfPurity,
            (p, _) => p,
        };
        let quote = |s: &str| -> Result<String> {
            if s.contains(['\'', '\0']) { Err(Error::Config(format!("invalid setting {s:?}"))) } else { Ok(format!("'{s}'")) }
        };
        let mut alter = format!("ALTER SESSION SET NLS_LANGUAGE={} NLS_TERRITORY={}", quote(&self.nls_language)?, quote(&self.nls_territory)?);
        if let Some(z) = &self.time_zone {
            alter = format!("{alter} TIME_ZONE={}", quote(z)?);
        }
        if self.prelim {
            alter.clear();
        }
        let mut m = match self.privilege {
            Privilege::None => 0,
            Privilege::Sysdba => mode::SYSDBA,
            Privilege::Sysoper => mode::SYSOPER,
            Privilege::Sysasm => mode::SYSASM,
            Privilege::Sysbackup => mode::SYSBACKUP,
            Privilege::Sysdg => mode::SYSDG,
            Privilege::Syskm => mode::SYSKM,
            Privilege::Sysrac => mode::SYSRAC,
        };
        if self.prelim {
            m |= mode::PRELIM;
        }
        let id = client_id(&self.program);
        Ok(Logon {
            user: if self.token.is_some() { String::new() } else { self.user.clone() },
            password: self.password.clone(),
            token: None,
            new_password: self.new_password.clone(),
            proxy_client: self.proxy_client.clone(),
            mode: m,
            terminal: id.machine.clone(),
            program: id.program,
            machine: id.machine,
            os_user: id.os_user,
            driver: self.driver.clone(),
            edition: self.edition.clone(),
            alter_session: alter,
            roles: self.roles.clone(),
            pool: (d.is_pooled() || !class.is_empty()).then_some(
                (class, match purity {
                    Purity::Default => 0,
                    Purity::New => 1,
                    Purity::SelfPurity => 2,
                })
            ),
        })
    }
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config").field("user", &self.user).field("connect_string", &self.connect_string).field("privilege", &self.privilege).finish_non_exhaustive()
    }
}

pub(crate) fn client_id(program: &str) -> ClientId {
    ClientId {
        program: program.to_string(),
        machine: env("COMPUTERNAME").or_else(|| env("HOSTNAME")).unwrap_or_else(|| "localhost".into()),
        os_user: env("USERNAME").or_else(|| env("USER")).unwrap_or_else(|| "unknown".into()),
    }
}

/// Server resources waiting to be released with the next call.
#[derive(Default)]
struct Garbage {
    cursors: Vec<u32>,
    lobs: Vec<Vec<u8>>,
}

struct Inner {
    core: Mutex<Core>,
    interrupter: Mutex<Interrupter>,
    /// Counts the sessions this connection went through; server cursors belong to one of them.
    epoch: AtomicU64,
    /// Closed by the application: no failover.
    closed: AtomicBool,
    /// Failover interrupted a transaction that the application must roll back.
    lost_transaction: AtomicBool,
    config: Config,
    description: Description,
    ncharset: u16,
    charset: u16,
    zone: OnceLock<ZoneRules>,
    garbage: Mutex<Garbage>,
    /// Least recently used first.
    cache: Mutex<Vec<(String, Parsing)>>,
    /// How many cursors `cache` may hold.
    cache_size: AtomicUsize,
    types: Mutex<HashMap<String, Arc<ObjectType>>>,
    /// Context of the active global transaction branch.
    xa: Mutex<Vec<u8>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        let c = self.core.get_mut().unwrap_or_else(|e| e.into_inner());
        if c.in_transaction && !c.is_dead() {
            let _ = c.simple(op::ROLLBACK, &[]);
        }
        if self.config.prelim { c.net.close() } else { c.logoff() }
    }
}

/// A database session. Clones share the session; calls from several threads are serialised.
///
/// When the last clone is dropped, an open transaction is rolled back and the session ends.
#[derive(Clone)]
pub struct Connection(Arc<Inner>);

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Connection({}@{})", self.0.config.user, self.0.config.connect_string)
    }
}

impl Connection {
    /// Connects with default settings.
    pub fn connect(user: &str, password: &str, connect_string: &str) -> Result<Connection> {
        Config::new(user, password, connect_string).connect()
    }

    /// Opens a session.
    fn establish(config: &Config) -> Result<(Core, Description)> {
        let descs = descriptor::resolve(&config.connect_string, config.tns_admin.as_deref())?;
        let mut settings = descriptor::sqlnet_settings(config.tns_admin.as_deref())?;
        if let Some(s) = &config.security {
            settings.security = s.clone();
        }
        let mut options = Options { timeout: config.connect_timeout, settings, disable_oob: config.disable_oob, tls: config.tls.clone() };
        let start = |options: &Options| -> Result<(Core, Description)> {
            let (mut net, description) = Session::connect(&descs, &client_id(&config.program), options)?;
            net.set_timeout(description.connect_timeout.or(options.settings.connect_timeout).or(config.connect_timeout))?;
            Ok((Core::new(net, config.encoding)?, description))
        };
        let (mut core, mut description) = start(&options)?;
        if core.net.uses_urgent_data() && core.caps.banner.contains("WIN") {
            // 9i on Windows agrees to urgent data, but then notices no interrupt at all.
            options.disable_oob = true;
            drop(core);
            (core, description) = start(&options)?;
        }
        let mut logon = config.logon(&description)?;
        if let Some(t) = &config.token {
            if !core.net.is_tls() {
                return Err(Error::Config("access tokens are only sent over TCPS".into()));
            }
            logon.token = Some(t.present(&description, core.net.peer()?, std::time::SystemTime::now())?);
        }
        core.logon(&logon)?;
        core.net.set_call_timeout(config.call_timeout)?;
        Ok((core, description))
    }

    fn open(config: &Config) -> Result<Connection> {
        let (core, description) = Self::establish(config)?;
        let mut config = config.clone();
        config.failover = config.failover.or_else(|| Failover::from_description(&description));
        Ok(Connection(Arc::new(Inner {
            interrupter: Mutex::new(core.net.interrupter()?),
            epoch: AtomicU64::new(1),
            closed: AtomicBool::new(false),
            lost_transaction: AtomicBool::new(false),
            ncharset: core.caps.ncharset,
            charset: core.caps.charset,
            core: Mutex::new(core),
            cache_size: AtomicUsize::new(config.statement_cache),
            config,
            description,
            zone: OnceLock::new(),
            garbage: Mutex::default(),
            cache: Mutex::default(),
            types: Mutex::default(),
            xa: Mutex::default(),
        })))
    }

    /// Locks the session for a call, attaching pending cleanup work.
    pub(crate) fn lock(&self) -> Result<MutexGuard<'_, Core>> {
        let mut c = self.0.core.lock().unwrap_or_else(|e| e.into_inner());
        if c.is_dead() && !self.0.closed.load(Ordering::Acquire) {
            if let Some(f) = &self.0.config.failover {
                let lost = c.in_transaction;
                self.fail_over(f, &mut c)?;
                drop(c);
                f.report(FailoverEvent::End(self));
                // Set last, so that the callback can prepare the session.
                self.0.lost_transaction.store(lost, Ordering::Release);
                c = self.0.core.lock().unwrap_or_else(|e| e.into_inner());
            }
        }
        if self.0.lost_transaction.load(Ordering::Acquire) {
            return Err(Error::Net { code: 25402, message: "transaction must roll back".into() });
        }
        let g = std::mem::take(&mut *self.0.garbage.lock().unwrap());
        c.closed_cursors.extend(g.cursors);
        if !g.lobs.is_empty() && !c.is_dead() {
            let p = crate::lob::free_temporaries(&c, &g.lobs)?;
            c.piggybacks.extend(p);
        }
        Ok(c)
    }
    fn fail_over(&self, f: &Failover, c: &mut Core) -> Result<()> {
        f.report(FailoverEvent::Begin);
        let mut attempt = 0;
        let core = loop {
            match Self::establish(&self.0.config) {
                Ok((core, _)) => break core,
                Err(error) if attempt < f.retries => {
                    attempt += 1;
                    f.report(FailoverEvent::Retry { attempt, error: &error });
                    std::thread::sleep(f.delay);
                }
                Err(e) => {
                    f.report(FailoverEvent::Abort);
                    return Err(e);
                }
            }
        };
        *self.0.interrupter.lock().unwrap() = core.net.interrupter()?;
        *c = core;
        self.clear_caches();
        Ok(())
    }
    /// Reconnects now if the session is lost and failover is on. Returns the session count.
    pub(crate) fn revive(&self) -> Result<u64> {
        drop(self.lock()?);
        Ok(self.epoch())
    }
    pub(crate) fn epoch(&self) -> u64 {
        self.0.epoch.load(Ordering::Acquire)
    }
    pub(crate) fn failover_mode(&self) -> Option<FailoverMode> {
        self.0.config.failover.as_ref().map(|f| f.mode)
    }
    pub(crate) fn xa_context(&self) -> &Mutex<Vec<u8>> {
        &self.0.xa
    }
    pub(crate) fn options(&self) -> &Config {
        &self.0.config
    }
    pub(crate) fn same_session(&self, o: &Connection) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
    /// Representation of integers and pointers in this session's messages.
    pub fn encoding(&self) -> Result<Encoding> {
        Ok(self.representations()?.encoding())
    }
    /// The same for each type: the server may accept a machine's integers but not its pointers.
    pub fn representations(&self) -> Result<Representations> {
        Ok(self.lock()?.net.wire.reps)
    }
    /// Character sets of the database: ordinary and national.
    pub(crate) fn charsets(&self) -> Charsets<'_> {
        (self.0.charset, self.0.ncharset, self.0.zone.get())
    }
    /// JSON as text that survives the conversion to the database character set.
    pub(crate) fn json_text(&self, j: &crate::types::Json) -> String {
        if matches!(self.0.charset, 871 | 873) { j.to_string() } else { j.to_ascii() }
    }
    /// Rules of the database's time zone, asked for once.
    pub(crate) fn db_zone(&self) -> Result<&ZoneRules> {
        if let Some(z) = self.0.zone.get() {
            return Ok(z);
        }
        let s: String = self.query_row("select dbtimezone from dual", &())?.map_or(Ok(String::new()), |r| r.get(0))?;
        let s = s.trim_matches(|c: char| c == '\0' || c.is_whitespace());
        let parse = || {
            let (h, m) = s.trim_start_matches(['+', '-']).split_once(':')?;
            let n = h.parse::<i16>().ok()? * 60 + m.parse::<i16>().ok()?;
            Some(if s.starts_with('-') { -n } else { n })
        };
        let z = match parse() {
            Some(minutes) => ZoneRules::fixed(minutes),
            None => self.zone_rules(s)?,
        };
        Ok(self.0.zone.get_or_init(|| z))
    }
    /// The offsets that a named time zone has in this server.
    fn zone_rules(&self, name: &str) -> Result<ZoneRules> {
        let r = self.execute(ZONE_QUERY, &crate::named! { "z" => name, "o" => crate::Bind::out_sized(SqlType::Varchar, 32767) })?;
        r.out::<Option<String>>("o")?.and_then(|s| ZoneRules::parse(&s)).ok_or_else(|| Error::Convert(format!("unknown database time zone {name:?}")))
    }
    /// Learns how the database's character set encodes text, if the client does not know it.
    /// Values that the server does not convert need it: attributes of objects and direct path rows.
    pub(crate) fn prepare_text(&self) -> Result<()> {
        if charset::known(self.0.charset) { Ok(()) } else { charset::learn(self, self.0.charset, None) }
    }
    /// Learns the database's time zone if one of the columns needs it.
    pub(crate) fn zone_for(&self, columns: &[Column]) -> Result<()> {
        if columns.iter().any(|c| c.ty == SqlType::TimestampLtz) { self.db_zone().map(drop) } else { Ok(()) }
    }
    pub(crate) fn ncharset(&self) -> u16 {
        self.0.ncharset
    }
    pub(crate) fn discard_cursor(&self, id: u32, epoch: u64) {
        if id != 0 && epoch == self.epoch() {
            self.0.garbage.lock().unwrap().cursors.push(id);
        }
    }
    pub(crate) fn discard_temp_lob(&self, l: Vec<u8>) {
        self.0.garbage.lock().unwrap().lobs.push(l);
    }
    pub(crate) fn cached_statement(&self, sql: &str) -> Parsing {
        let mut c = self.0.cache.lock().unwrap();
        c.iter().position(|x| x.0 == sql).map(|i| c.remove(i).1).unwrap_or_default()
    }
    /// Forgets cached cursors, which do not survive a change of server session.
    pub(crate) fn clear_caches(&self) {
        self.0.epoch.fetch_add(1, Ordering::AcqRel);
        self.0.cache.lock().unwrap().clear();
        *self.0.garbage.lock().unwrap() = Garbage::default();
    }
    pub(crate) fn release_statement(&self, sql: &str, p: Parsing, cacheable: bool) {
        if p.id == 0 || p.epoch != self.epoch() {
            return;
        }
        let size = self.0.cache_size.load(Ordering::Acquire);
        if !cacheable || size == 0 {
            return self.discard_cursor(p.id, p.epoch);
        }
        self.0.cache.lock().unwrap().push((sql.to_string(), p));
        self.shrink_cache(size);
    }
    /// Closes the least recently used cursors beyond a number.
    fn shrink_cache(&self, size: usize) {
        let mut c = self.0.cache.lock().unwrap();
        let surplus = c.len().saturating_sub(size);
        let old: Vec<_> = c.drain(..surplus).collect();
        drop(c);
        for (_, p) in old {
            self.discard_cursor(p.id, p.epoch);
        }
    }
    /// Changes how many statements keep their cursors for the next execution, at first `Config::statement_cache`.
    pub fn set_statement_cache(&self, size: usize) {
        self.0.cache_size.store(size, Ordering::Release);
        self.shrink_cache(size);
    }

    // ----- statements

    pub fn prepare(&self, sql: &str) -> Statement {
        Statement::new(self, sql)
    }
    /// Prepares and executes DML, DDL or PL/SQL.
    pub fn execute(&self, sql: &str, params: &(impl Params + ?Sized)) -> Result<Executed> {
        self.prepare(sql).execute(params)
    }
    /// Prepares and runs a query.
    pub fn query(&self, sql: &str, params: &(impl Params + ?Sized)) -> Result<Rows> {
        self.prepare(sql).query(params)
    }
    /// First row of a query, if any.
    pub fn query_row(&self, sql: &str, params: &(impl Params + ?Sized)) -> Result<Option<Row>> {
        self.prepare(sql).query(params)?.next_row()
    }

    // ----- transactions

    pub fn commit(&self) -> Result<()> {
        self.lock()?.simple(op::COMMIT, &[]).map(drop)
    }
    pub fn rollback(&self) -> Result<()> {
        if self.0.lost_transaction.swap(false, Ordering::AcqRel) {
            return Ok(());
        }
        self.lock()?.simple(op::ROLLBACK, &[]).map(drop)
    }
    /// True when the server reported an open transaction after the last call.
    pub fn in_transaction(&self) -> bool {
        self.0.core.lock().unwrap_or_else(|e| e.into_inner()).in_transaction
    }

    // ----- session

    /// Checks that the server responds.
    pub fn ping(&self) -> Result<()> {
        self.lock()?.ping()
    }
    /// Interrupts the call running in another thread; it fails with ORA-01013, even if the server has
    /// just completed it (servers up to 11.2 then report ORA-03111). Does nothing when no call is running.
    pub fn interrupt(&self) -> Result<()> {
        self.0.interrupter.lock().unwrap().interrupt()
    }
    /// False once the session is known to be lost.
    pub fn is_alive(&self) -> bool {
        !self.0.core.lock().unwrap_or_else(|e| e.into_inner()).is_dead()
    }
    /// Ends the session now instead of when the last clone is dropped. Rolls back open work.
    pub fn close(&self) -> Result<()> {
        self.0.closed.store(true, Ordering::Release);
        self.0.lost_transaction.store(false, Ordering::Release);
        let mut c = self.lock()?;
        if c.in_transaction && !c.is_dead() {
            c.simple(op::ROLLBACK, &[])?;
        }
        c.logoff();
        Ok(())
    }
    /// Changes the longest wait for the server, see [`Config::call_timeout`].
    pub fn set_call_timeout(&self, t: Option<Duration>) -> Result<()> {
        self.lock()?.net.set_call_timeout(t)
    }
    /// Changes the password of the connected user.
    pub fn change_password(&self, old: &str, new: &str) -> Result<()> {
        let mut c = self.lock()?;
        let user = c.user.clone();
        c.change_password(&user, old, new)
    }
    /// Sets attributes visible in `V$SESSION` with the next call. `None` leaves a value unchanged.
    ///
    /// 9i only learns the identifier this way, as from Oracle's client. For the rest call `DBMS_APPLICATION_INFO` there.
    pub fn set_client_info(&self, i: ClientInfo) -> Result<()> {
        let mut c = self.lock()?;
        let old = c.client_info.take().unwrap_or_default();
        c.client_info = Some(ClientInfo {
            identifier: i.identifier.or(old.identifier),
            module: i.module.or(old.module),
            action: i.action.or(old.action),
            info: i.info.or(old.info),
            operation: i.operation.or(old.operation),
        });
        Ok(())
    }
    /// Sets the schema used for unqualified names.
    pub fn set_current_schema(&self, schema: &str) -> Result<()> {
        if self.protocol_version() < 3 {
            // 9i has no call for this.
            return self.execute(&format!("alter session set current_schema = \"{}\"", schema.replace('"', "")), &()).map(drop);
        }
        let mut c = self.lock()?;
        let mut w = c.writer();
        c.builder(op::SET_SCHEMA)?.text("scsschema", "scsschemal", schema.as_bytes()).encode(&mut w)?;
        c.piggybacks.push((op::SET_SCHEMA, w.buf));
        c.ping()
    }
    /// Sets or clears an attribute of the `CLIENTCONTEXT` application context namespace.
    pub fn set_app_context(&self, namespace: &str, attributes: &[(&str, Option<&str>)]) -> Result<()> {
        let mut c = self.lock()?;
        if c.ver < 3 {
            return Err(Error::Usage("the server has no client contexts; they need 10g".into()));
        }
        let mut kv = c.writer();
        for (k, v) in attributes {
            kv.key_value(k.as_bytes(), v.unwrap_or("").as_bytes(), 0);
        }
        let mut w = c.writer();
        c.builder(op::APP_CONTEXT)?
            .text("kvansp", "kvanspl", namespace.as_bytes())
            .data("kvaivl", kv.buf)
            .int("kvaivn", attributes.len() as i64)
            .int("kvanfl", 1)
            .encode(&mut w)?;
        c.piggybacks.push((op::APP_CONTEXT, w.buf));
        c.ping()
    }
    /// Removes every attribute of a namespace set by [`Connection::set_app_context`].
    pub fn clear_app_context(&self, namespace: &str) -> Result<()> {
        let mut c = self.lock()?;
        if c.ver < 3 {
            return Err(Error::Usage("the server has no client contexts; they need 10g".into()));
        }
        let mut w = c.writer();
        c.builder(op::APP_CONTEXT)?.text("kvansp", "kvanspl", namespace.as_bytes()).int("kvanfl", 2).encode(&mut w)?;
        c.piggybacks.push((op::APP_CONTEXT, w.buf));
        c.ping()
    }

    /// Banner such as `Oracle Database 11g Enterprise Edition Release 11.2.0.4.0`.
    pub fn server_banner(&self) -> Result<String> {
        let mut c = self.lock()?;
        let b = c.builder(op::VERSION)?.out("vertxt").int("vertxtl", 256).out("vertxtr").out("vernump");
        let mut text = vec![];
        c.call(op::VERSION, b, &mut |c, m| {
            if m != msg::PARAMETER {
                return Ok(false);
            }
            c.net.ub2()?;
            text = c.net.clr()?;
            c.net.ub4()?;
            Ok(true)
        })?
        .check()?;
        Ok(String::from_utf8_lossy(&text).trim_end_matches('\0').to_string())
    }
    /// Five-part server version, e.g. `[11, 2, 0, 4, 0]`.
    pub fn server_version(&self) -> [u32; 5] {
        self.0.core.lock().unwrap_or_else(|e| e.into_inner()).version()
    }
    /// Negotiated protocol field version.
    pub fn protocol_version(&self) -> u8 {
        self.0.core.lock().unwrap_or_else(|e| e.into_inner()).ver
    }
    /// Byte order of the server's machine, as far as its messages show it.
    pub(crate) fn server_is_little_endian(&self) -> bool {
        let c = self.0.core.lock().unwrap_or_else(|e| e.into_inner());
        match c.net.wire.reps.ub4 {
            Some(o) => o == crate::ttc::codec::ByteOrder::Little,
            None => ["IBMPC", "86", "Alpha", "VMS"].iter().any(|s| c.caps.banner.contains(s)),
        }
    }
    /// A property reported at logon, e.g. `AUTH_SC_SERVICE_NAME`, `AUTH_SESSION_ID`.
    pub fn property(&self, key: &str) -> Option<String> {
        self.0.core.lock().unwrap_or_else(|e| e.into_inner()).props.get(key).cloned()
    }
    /// When the user logged on before this session, in UTC. Servers report it since 12.1.
    pub fn last_login(&self) -> Option<crate::types::Timestamp> {
        let image = crate::auth::unhex(self.property("AUTH_LAST_LOGIN")?.as_bytes()).ok()?;
        // The time zone behind the time is left empty.
        crate::types::Timestamp::from_wire(image.get(..11)?).ok().map(|t| t.with_zone(crate::types::Zone::Offset(0)))
    }
    /// Session id and serial number.
    pub fn session_id(&self) -> Option<(u32, u32)> {
        Some((self.property("AUTH_SESSION_ID")?.parse().ok()?, self.property("AUTH_SERIAL_NUM")?.parse().ok()?))
    }
    /// Takes warnings received since the last call, such as a password about to expire.
    pub fn take_warnings(&self) -> Vec<DbError> {
        std::mem::take(&mut self.0.core.lock().unwrap_or_else(|e| e.into_inner()).warnings)
    }
    /// Native encryption and checksum algorithms agreed with the server.
    pub fn protection(&self) -> Result<(Option<Encryption>, Option<Checksum>)> {
        let c = self.lock()?;
        Ok(c.net.protection().map_or((None, None), |p| (p.encryption(), p.checksum())))
    }
    /// Name of this connection in the logs and traces of all parties, sent while connecting.
    pub fn connection_id(&self) -> String {
        self.0.core.lock().unwrap_or_else(|e| e.into_inner()).net.connection_id.clone()
    }
    /// Logical transaction identifier, if Transaction Guard is enabled for the service (since 12.1).
    ///
    /// After a lost connection, `DBMS_APP_CONT.GET_LTXID_OUTCOME` tells whether the commit happened.
    pub fn ltxid(&self) -> Option<Vec<u8>> {
        Some(self.0.core.lock().unwrap_or_else(|e| e.into_inner()).ltxid.clone()).filter(|v| !v.is_empty())
    }
    pub fn config(&self) -> &Config {
        &self.0.config
    }
    /// The descriptor that led to the connection.
    pub fn description(&self) -> &Description {
        &self.0.description
    }

    // ----- LOBs

    /// Creates a temporary CLOB, NCLOB or BLOB.
    pub fn create_temp_lob(&self, ty: &SqlType) -> Result<Lob> {
        Lob::temporary(self, ty)
    }
    pub(crate) fn temp_lob_from(&self, ty: &SqlType, v: &Value) -> Result<Lob> {
        let l = Lob::temporary(self, ty)?;
        match (v, l.is_text()) {
            (Value::Text(s), true) => l.write_text(0, s)?,
            (Value::Bytes(b), false) => l.write(0, b)?,
            _ => return Err(Error::Usage(format!("cannot store this value in a {ty:?}"))),
        }
        Ok(l)
    }
    /// Creates a BFILE locator for a file in a directory object.
    pub fn bfile(&self, directory: &str, name: &str) -> Result<Lob> {
        let r = self.query_row("select bfilename(:1, :2) from dual", &[&directory, &name])?;
        r.ok_or_else(|| Error::proto("no row from dual"))?.get(0usize)
    }
    /// A BFILE locator that names no file yet, like a descriptor fresh from `OCIDescriptorAlloc`.
    /// The server does not take it for NULL.
    pub fn empty_bfile(&self) -> Lob {
        Lob::empty_file(self)
    }

    // ----- object types

    /// Describes a named type. `name` may be qualified with a schema.
    pub fn object_type(&self, name: &str) -> Result<Arc<ObjectType>> {
        let up = |s: &str| s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).map_or_else(|| s.to_uppercase(), str::to_string);
        if let Some((s, n)) = name.split_once('.') {
            return self.object_type_of(&up(s), &up(n));
        }
        let name = up(name);
        let sql = "select owner from (select owner, 1 p from all_types where type_name = :n and owner = sys_context('USERENV', 'CURRENT_SCHEMA') \
                   union all select table_owner, 2 from all_synonyms where synonym_name = :n and owner in (user, 'PUBLIC') \
                   union all select 'SYS', 3 from all_types where type_name = :n and owner = 'SYS') order by p";
        match self.query_row(sql, &crate::named! { "n" => name })? {
            Some(r) => self.object_type_of(&r.get::<String>(0usize)?, &name),
            None => Err(Error::Usage(format!("no type named {name}"))),
        }
    }

    /// Fetches the object a [`Value::Ref`] points to (`OCIObjectPin`); `None` if it was deleted.
    pub fn deref(&self, r: &Value, ty: &Arc<ObjectType>) -> Result<Option<Object>> {
        let b = crate::statement::Bind::typed(r.clone(), SqlType::Ref(ty.clone()));
        match self.query_row("select deref(:1) from dual", &[b])? {
            Some(row) => row.get(0usize),
            None => Ok(None),
        }
    }
    /// Wraps a value in a `SYS.ANYDATA` that remembers its type.
    pub fn any_data(&self, v: impl Into<Value>) -> Result<Object> {
        self.object_type_of("SYS", "ANYDATA")?.with_values(vec![v.into()])
    }
    pub(crate) fn object_type_by_oid(&self, oid: &[u8]) -> Result<Arc<ObjectType>> {
        if let Some(t) = self.0.types.lock().unwrap().values().find(|t| t.oid == oid) {
            return Ok(t.clone());
        }
        let r = self
            .query_row("select owner, type_name from all_types where type_oid = :1", &[&oid.to_vec()])?
            .ok_or_else(|| Error::Convert("the value has a type that is not visible to this user".into()))?;
        self.object_type_of(&r.get::<String>(0usize)?, &r.get::<String>(1usize)?)
    }

    pub(crate) fn object_type_of(&self, schema: &str, name: &str) -> Result<Arc<ObjectType>> {
        let key = format!("{schema}.{name}");
        if let Some(t) = self.0.types.lock().unwrap().get(&key) {
            return Ok(t.clone());
        }
        let r = self
            .query_row("select typecode, type_oid from all_types where owner = :1 and type_name = :2", &[&schema, &name])?
            .ok_or_else(|| Error::Usage(format!("no type named {key}")))?;
        let code: String = r.get(0usize)?;
        let oid: Vec<u8> = r.get(1usize)?;
        let member = |tn: Option<String>, to: Option<String>, tm: Option<String>, cs: Option<String>| -> Result<SqlType> { self.member_type(tn, to, tm, cs) };
        let kind = match code.as_str() {
            "OBJECT" => {
                let sql = "select attr_name, attr_type_name, attr_type_owner, attr_type_mod, character_set_name from all_type_attrs where owner = :1 and type_name = :2 order by attr_no";
                let mut a = vec![];
                for r in self.query(sql, &[&schema, &name])? {
                    let r = r?;
                    a.push(Attribute { name: r.get(0usize)?, ty: member(r.get(1usize)?, r.get(2usize)?, r.get(3usize)?, r.get(4usize)?)? });
                }
                TypeKind::Object(a)
            }
            "COLLECTION" => {
                let sql = "select elem_type_name, elem_type_owner, elem_type_mod, character_set_name, upper_bound from all_coll_types where owner = :1 and type_name = :2";
                let r = self.query_row(sql, &[&schema, &name])?.ok_or_else(|| Error::Usage(format!("no collection type {key}")))?;
                TypeKind::Collection { element: member(r.get(0usize)?, r.get(1usize)?, r.get(2usize)?, r.get(3usize)?)?, limit: r.get(4usize)? }
            }
            _ if name == "XMLTYPE" => {
                self.prepare_text()?;
                TypeKind::XmlType
            }
            _ if name == "ANYDATA" && schema == "SYS" => {
                self.prepare_text()?;
                TypeKind::AnyData
            }
            _ => TypeKind::Opaque,
        };
        let t = Arc::new(ObjectType { schema: schema.into(), name: name.into(), oid, version: 1, kind });
        self.0.types.lock().unwrap().insert(key, t.clone());
        Ok(t)
    }

    fn member_type(&self, name: Option<String>, owner: Option<String>, modifier: Option<String>, charset: Option<String>) -> Result<SqlType> {
        let n = name.unwrap_or_default();
        let national = charset.as_deref() == Some("NCHAR_CS");
        if let Some(o) = owner {
            let t = self.object_type_of(&o, &n)?;
            return Ok(if modifier.as_deref() == Some("REF") { SqlType::Ref(t) } else { SqlType::Object(t) });
        }
        Ok(match n.as_str() {
            "VARCHAR2" | "VARCHAR" | "STRING" | "CHAR" if !national => {
                self.prepare_text()?;
                if n == "CHAR" { SqlType::Char } else { SqlType::Varchar }
            }
            "VARCHAR2" | "VARCHAR" | "STRING" => SqlType::NVarchar,
            "NVARCHAR2" => SqlType::NVarchar,
            "CHAR" | "NCHAR" => SqlType::NChar,
            "RAW" => SqlType::Raw,
            "DATE" => SqlType::Date,
            "BINARY_FLOAT" => SqlType::BinaryFloat,
            "BINARY_DOUBLE" => SqlType::BinaryDouble,
            "CLOB" => if national { SqlType::NClob } else { SqlType::Clob },
            "NCLOB" => SqlType::NClob,
            "BLOB" => SqlType::Blob,
            "BFILE" | "BINARY FILE LOB" => SqlType::Bfile,
            "TIMESTAMP" => SqlType::Timestamp,
            s if s.ends_with("WITH LOCAL TZ") || s.ends_with("WITH LOCAL TIME ZONE") => {
                // Values of the type can only be encoded with it.
                self.db_zone()?;
                SqlType::TimestampLtz
            }
            s if s.ends_with("WITH TZ") || s.ends_with("WITH TIME ZONE") => SqlType::TimestampTz,
            "INTERVAL YEAR TO MONTH" => SqlType::IntervalYM,
            "INTERVAL DAY TO SECOND" => SqlType::IntervalDS,
            "UROWID" => SqlType::URowid,
            "XMLTYPE" | "ANYDATA" => SqlType::Object(self.object_type_of("SYS", &n)?),
            _ => SqlType::Number,
        })
    }

    /// Replaces the raw `[oid, image]` pair produced by the row reader with a decoded object.
    pub(crate) fn resolve_object(&self, v: &mut Value, t: Option<&Arc<ObjectType>>) -> Result<()> {
        if let Value::Array(a) = v {
            if let ([Value::Bytes(_), Value::Bytes(image)], Some(t)) = (a.as_slice(), t) {
                *v = Object::from_image(Some(self), t, image, self.charsets())?.into_plain();
            } else {
                a.iter_mut().try_for_each(|x| self.resolve_object(x, t))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{Timestamp, Zone};

    /// A connection to the database that `tests/live.rs` uses, if one is configured.
    pub(crate) fn live() -> Option<Connection> {
        let env = |n: &str| std::env::var(n).ok();
        Some(Config::new(&env("ORA_USER")?, &env("ORA_PASSWORD")?, &env("ORA_CONNECT")?).connect().unwrap())
    }

    #[test]
    fn live_zone_rules_are_those_of_the_server() {
        let Some(c) = live() else { return };
        // Some installations of 9i know no names at all.
        if c.query_row("select tz_offset('Europe/Berlin') from dual", &()).is_err() {
            return;
        }
        let sql = "select n, extract(timezone_hour from u) * 60 + extract(timezone_minute from u), extract(timezone_hour from l) * 60 + extract(timezone_minute from l) from \
            (select n, from_tz(t, '+00:00') at time zone '{}' u, from_tz(t, '{}') l from \
            (select n, cast(date '1970-01-01' + n / 24 as timestamp) t from (select (level - 1) * 168 + 12 n from dual connect by level <= 3000)))";
        for zone in ["Europe/Berlin", "America/New_York", "Asia/Tokyo", "Australia/Sydney", "America/Sao_Paulo"] {
            let rules = c.zone_rules(zone).unwrap();
            for r in c.query(&sql.replace("{}", zone), &()).unwrap() {
                let r = r.unwrap();
                let t = Timestamp::from_unix(r.get::<i64>(0).unwrap() * 3600, 0, Zone::None).unwrap();
                assert_eq!((rules.at(t.unix_seconds()), rules.at_local(&t)), (r.get(1).unwrap(), r.get(2).unwrap()), "{zone} {t}");
            }
        }
        // Hours around the ends of summer time, and what the server takes a repeated hour for.
        let rules = c.zone_rules("Europe/Berlin").unwrap();
        for hour in 0..5 {
            let t = Timestamp::new(2020, 10, 25, hour, 30, 0, 0).unwrap();
            let sql = "select extract(timezone_hour from from_tz(cast(:1 as timestamp), 'Europe/Berlin')) * 60 from dual";
            assert_eq!(rules.at_local(&t), c.query_row(sql, &[&t]).unwrap().unwrap().get::<i16>(0).unwrap(), "{t}");
        }
        assert!(c.zone_rules("No/Where").is_err());
    }

    #[test]
    fn token_proof() {
        let d = &descriptor::parse_ezconnect("tcps://h/svc").unwrap();
        let t = AccessToken::with_proof(" abc\n", |b| Ok(b[..5].to_vec()));
        let now = std::time::UNIX_EPOCH + Duration::from_secs(784_111_777);
        let p = t.present(d, "10.0.0.1:2484".parse().unwrap(), now).unwrap();
        assert_eq!(p.text, "abc");
        let (header, signature) = p.proof.unwrap();
        assert_eq!(header, "date: Sun, 06 Nov 1994 08:49:37 GMT\n(request-target): svc\nhost: 10.0.0.1:2484");
        assert_eq!(signature, "ZGF0ZTo=");
    }
}
