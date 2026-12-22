//! Client-side session pool, with optional use of database resident connection pooling (DRCP).
use std::ops::Deref;
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};

use crate::connection::{Config, Connection};
use crate::error::{Error, Result};
use crate::rpc::op;

/// What to do when every session is busy and the pool is at its maximum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WhenBusy {
    #[default]
    Wait,
    WaitFor(Duration),
    Fail,
    /// Opens a session beyond the maximum; it is closed when released.
    Force,
}

type Callback = Arc<dyn Fn(&Connection) -> Result<()> + Send + Sync>;
/// Called with the session and the wanted tag when the found session's tag differs.
type TagCallback = Arc<dyn Fn(&Connection, &str) -> Result<()> + Send + Sync>;

#[derive(Clone)]
pub struct PoolConfig {
    pub connection: Config,
    pub min: usize,
    pub max: usize,
    /// Sessions opened at a time when the pool grows.
    pub increment: usize,
    pub when_busy: WhenBusy,
    /// Idle sessions beyond `min` are closed after this time.
    pub idle_timeout: Option<Duration>,
    /// Sessions are replaced once they reach this age.
    pub max_lifetime: Option<Duration>,
    /// Sessions idle for longer than this are pinged before being handed out.
    pub ping_after: Option<Duration>,
    /// Runs once for each new session.
    pub on_create: Option<Callback>,
    pub on_tag: Option<TagCallback>,
}

impl PoolConfig {
    pub fn new(connection: Config, min: usize, max: usize) -> PoolConfig {
        PoolConfig {
            connection,
            min,
            max,
            increment: 1,
            when_busy: WhenBusy::Wait,
            idle_timeout: None,
            max_lifetime: None,
            ping_after: Some(Duration::from_secs(60)),
            on_create: None,
            on_tag: None,
        }
    }
    pub fn build(self) -> Result<Pool> {
        Pool::new(self)
    }
}

struct Idle {
    conn: Connection,
    user: String,
    tag: String,
    since: Instant,
    created: Instant,
}

#[derive(Default)]
struct State {
    /// Most recently used last.
    idle: Vec<Idle>,
    open: usize,
    closed: bool,
}

struct Shared {
    config: PoolConfig,
    state: Mutex<State>,
    freed: Condvar,
}

/// Counts of sessions in a pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolStatus {
    pub open: usize,
    pub busy: usize,
}

/// A pool of sessions. Clones share the pool.
#[derive(Clone)]
pub struct Pool(Arc<Shared>);

/// Options for [`Pool::get_with`].
#[derive(Debug, Clone, Default)]
pub struct Acquire {
    /// Different credentials from the pool's, for a heterogeneous pool.
    pub user: Option<(String, String)>,
    /// Prefers a session carrying this tag.
    pub tag: String,
}

impl Pool {
    pub fn new(config: PoolConfig) -> Result<Pool> {
        if config.max == 0 || config.min > config.max {
            return Err(Error::Config("pool sizes must satisfy min <= max and max > 0".into()));
        }
        let p = Pool(Arc::new(Shared { state: Mutex::default(), freed: Condvar::new(), config }));
        p.grow(p.0.config.min)?;
        Ok(p)
    }

    fn create(&self, user: Option<&(String, String)>) -> Result<Connection> {
        let mut c = self.0.config.connection.clone();
        if let Some((u, p)) = user {
            c.user = u.clone();
            c.password = p.clone();
        }
        let conn = c.connect()?;
        if let Some(f) = &self.0.config.on_create {
            f(&conn)?;
        }
        Ok(conn)
    }

    /// Adds idle sessions for the pool's own user.
    fn grow(&self, n: usize) -> Result<()> {
        for _ in 0..n {
            {
                let mut s = self.0.state.lock().unwrap();
                if s.open >= self.0.config.max || s.closed {
                    return Ok(());
                }
                s.open += 1;
            }
            match self.create(None) {
                Ok(conn) => {
                    let now = Instant::now();
                    let user = self.0.config.connection.user.clone();
                    self.0.state.lock().unwrap().idle.insert(0, Idle { conn, user, tag: String::new(), since: now, created: now });
                    self.0.freed.notify_one();
                }
                Err(e) => {
                    self.0.forget();
                    return Err(e);
                }
            }
        }
        Ok(())
    }

    pub fn get(&self) -> Result<PooledConnection> {
        self.get_with(&Acquire::default())
    }

    pub fn get_with(&self, a: &Acquire) -> Result<PooledConnection> {
        let cfg = &self.0.config;
        let user = a.user.as_ref().map_or(&cfg.connection.user, |u| &u.0).clone();
        let deadline = match cfg.when_busy {
            WhenBusy::WaitFor(d) => Some(Instant::now() + d),
            _ => None,
        };
        loop {
            let mut s = self.0.state.lock().unwrap();
            if s.closed {
                return Err(Error::Usage("the pool is closed".into()));
            }
            // A session with the right tag wins; otherwise the most recently used one.
            let mine = |i: &Idle| i.user == user;
            let found = s.idle.iter().rposition(|i| mine(i) && i.tag == a.tag).or_else(|| s.idle.iter().rposition(mine));
            if let Some(i) = found {
                let i = s.idle.remove(i);
                drop(s);
                if self.usable(&i) {
                    // Handing it to the guard first returns it if the callback fails.
                    let mut g = PooledConnection { conn: Some(i.conn), pool: Arc::downgrade(&self.0), user, tag: i.tag, created: i.created };
                    if g.tag != a.tag {
                        if let Some(f) = &cfg.on_tag {
                            if let Err(e) = f(&g, &a.tag) {
                                g.discard();
                                return Err(e);
                            }
                            g.tag = a.tag.clone();
                        }
                    }
                    return Ok(g);
                }
                self.0.forget();
                continue;
            }
            // An idle session of another user makes room for a new one.
            if s.open >= cfg.max && !s.idle.is_empty() {
                let victim = s.idle.remove(0);
                s.open -= 1;
                drop(s);
                drop(victim);
                continue;
            }
            if s.open < cfg.max || cfg.when_busy == WhenBusy::Force {
                s.open += 1;
                drop(s);
                let conn = match self.create(a.user.as_ref()) {
                    Ok(c) => c,
                    Err(e) => {
                        self.0.forget();
                        return Err(e);
                    }
                };
                let mut g = PooledConnection { conn: Some(conn), pool: Arc::downgrade(&self.0), user, tag: String::new(), created: Instant::now() };
                if !a.tag.is_empty() {
                    if let Some(f) = &cfg.on_tag {
                        if let Err(e) = f(&g, &a.tag) {
                            g.discard();
                            return Err(e);
                        }
                        g.tag = a.tag.clone();
                    }
                }
                if a.user.is_none() && cfg.increment > 1 {
                    // Growing further is an optimisation; the caller already has a session.
                    let _ = self.grow(cfg.increment - 1);
                }
                return Ok(g);
            }
            match (cfg.when_busy, deadline) {
                (WhenBusy::Fail, _) => return Err(busy()),
                (_, Some(d)) => {
                    let left = d.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(busy());
                    }
                    drop(self.0.freed.wait_timeout(s, left).unwrap());
                }
                _ => drop(self.0.freed.wait(s).unwrap()),
            }
        }
    }

    fn usable(&self, i: &Idle) -> bool {
        let cfg = &self.0.config;
        i.conn.is_alive()
            && cfg.max_lifetime.is_none_or(|m| i.created.elapsed() < m)
            && (cfg.ping_after.is_none_or(|p| i.since.elapsed() < p) || i.conn.ping().is_ok())
    }

    /// Closes idle sessions that have outlived the configured timeout. Also happens on release.
    pub fn trim(&self) {
        self.0.trim();
    }

    pub fn status(&self) -> PoolStatus {
        let s = self.0.state.lock().unwrap();
        PoolStatus { open: s.open, busy: s.open - s.idle.len() }
    }

    /// Closes idle sessions and refuses further requests. Busy sessions close when released.
    pub fn close(&self) {
        let idle = {
            let mut s = self.0.state.lock().unwrap();
            s.closed = true;
            s.open -= s.idle.len();
            std::mem::take(&mut s.idle)
        };
        self.0.freed.notify_all();
        drop(idle);
    }
}

fn busy() -> Error {
    Error::Usage("ORA-24418: no free session in the pool".into())
}

impl Shared {
    fn forget(&self) {
        self.state.lock().unwrap().open -= 1;
        self.freed.notify_one();
    }

    fn trim(&self) {
        let Some(t) = self.config.idle_timeout else { return };
        let mut old = vec![];
        let mut s = self.state.lock().unwrap();
        while s.open > self.config.min && s.idle.first().is_some_and(|i| i.since.elapsed() >= t) {
            old.push(s.idle.remove(0));
            s.open -= 1;
        }
        drop(s);
    }

    fn release(&self, i: Idle, keep: bool) {
        // Uncommitted work never leaks to the next user.
        let ok = keep && i.conn.is_alive() && (!i.conn.in_transaction() || i.conn.rollback().is_ok());
        {
            let mut s = self.state.lock().unwrap();
            if ok && !s.closed && s.open <= self.config.max {
                s.idle.push(Idle { since: Instant::now(), ..i });
            } else {
                s.open -= 1;
                drop(s);
                drop(i);
            }
        }
        self.freed.notify_one();
        self.trim();
    }
}

/// A session borrowed from a [`Pool`]; returned when dropped, after rolling back open work.
pub struct PooledConnection {
    conn: Option<Connection>,
    pool: Weak<Shared>,
    user: String,
    tag: String,
    created: Instant,
}

impl PooledConnection {
    /// The tag the session was found with or given.
    pub fn tag(&self) -> &str {
        &self.tag
    }
    /// Labels the session for later [`Acquire::tag`] requests.
    pub fn set_tag(&mut self, tag: &str) {
        self.tag = tag.into();
    }
    /// Closes the session instead of returning it.
    pub fn discard(mut self) {
        self.give_back(false);
    }
    fn give_back(&mut self, keep: bool) {
        if let (Some(conn), Some(p)) = (self.conn.take(), self.pool.upgrade()) {
            p.release(Idle { conn, user: std::mem::take(&mut self.user), tag: std::mem::take(&mut self.tag), since: Instant::now(), created: self.created }, keep);
        }
    }
}

impl Deref for PooledConnection {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        self.conn.as_ref().expect("present until dropped")
    }
}

impl Drop for PooledConnection {
    fn drop(&mut self) {
        self.give_back(true);
    }
}

impl Connection {
    /// Hands the pooled server session of a DRCP connection (`SERVER=POOLED`) back to the
    /// database while keeping the network connection. The next call obtains a session again,
    /// possibly a different one, so session state must not be relied upon.
    pub fn release_server_session(&self, tag: Option<&str>) -> Result<()> {
        if !self.description().is_pooled() {
            return Err(Error::Usage("not a DRCP connection".into()));
        }
        if self.in_transaction() {
            self.rollback()?;
        }
        self.clear_caches();
        let mut c = self.lock()?;
        let b = c.builder(op::SESSION_RELEASE)?.text("sessrlstag", "sessrlstaglen", tag.unwrap_or("").as_bytes()).int("sessrlsmode", 0);
        c.call(op::SESSION_RELEASE, b, &mut |_, _| Ok(false))?.check()?;
        Ok(())
    }
}
