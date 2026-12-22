//! Subscriptions: continuous query notification and Advanced Queuing notification.
//!
//! The *server* opens a connection back to the client to deliver events, so the client listens on
//! a TCP port that the database host must be able to reach.
use std::io::Write;
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::Arc;
use std::time::Duration;

use crate::aq::text;
use crate::connection::Connection;
use crate::error::{Error, Result};
use crate::net::{encode_packet, packet, read_packet};
use crate::rpc::{msg, op};
use crate::statement::{Params, Rows};
use crate::ttc::codec::{Read, Slice, Writer};
use crate::types::Timestamp;

/// What changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    Startup,
    Shutdown,
    ShutdownAny,
    /// The registration ended.
    Deregistered,
    ObjectChange,
    QueryChange,
    Other(u32),
}

impl EventKind {
    fn from(n: u32) -> Self {
        match n {
            1 => Self::Startup,
            2 => Self::Shutdown,
            3 => Self::ShutdownAny,
            5 => Self::Deregistered,
            6 => Self::ObjectChange,
            7 => Self::QueryChange,
            n => Self::Other(n),
        }
    }
}

/// Bits describing changes to a table or row.
pub mod operation {
    /// Too many rows changed to list them.
    pub const ALL_ROWS: u32 = 1;
    pub const INSERT: u32 = 2;
    pub const UPDATE: u32 = 4;
    pub const DELETE: u32 = 8;
    pub const ALTER: u32 = 16;
    pub const DROP: u32 = 32;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowChange {
    pub operation: u32,
    pub rowid: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableChange {
    /// Bits from [`operation`].
    pub operation: u32,
    /// `SCHEMA.TABLE`.
    pub table: String,
    pub object_id: u32,
    /// Filled when rowids were requested.
    pub rows: Vec<RowChange>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryChange {
    /// As returned by [`Subscription::query_id`].
    pub query_id: u64,
    pub kind: EventKind,
    pub tables: Vec<TableChange>,
}

/// A database change event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeEvent {
    pub kind: EventKind,
    pub registration: u64,
    pub database: String,
    pub transaction: [u8; 8],
    pub scn: u64,
    /// For [`EventKind::ObjectChange`].
    pub tables: Vec<TableChange>,
    /// For [`EventKind::QueryChange`].
    pub queries: Vec<QueryChange>,
}

/// A message arrived on a queue.
#[derive(Debug, Clone, PartialEq)]
pub struct QueueEvent {
    pub queue: String,
    pub consumer: String,
    pub message_id: Vec<u8>,
    /// RAW payload, when requested.
    pub payload: Vec<u8>,
    pub correlation: String,
    pub priority: i32,
    pub enqueue_time: Option<Timestamp>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Change(ChangeEvent),
    Queue(QueueEvent),
    /// The registration ended or timed out.
    Deregistered,
}

/// Groups events into one notification per interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grouping {
    pub seconds: u32,
    /// Delivers only the last event instead of a summary.
    pub last_only: bool,
    /// Number of groups before the registration reverts to single events; 0 is unlimited.
    pub repeat: u32,
}

#[derive(Debug, Clone, Default)]
pub struct SubscribeOptions {
    /// Local address announced to the server. Defaults to the address used to reach it.
    pub host: Option<IpAddr>,
    /// Local port; 0 picks a free one.
    pub port: u16,
    /// Seconds until the registration expires; 0 is never.
    pub timeout: u32,
    /// Survives instance failure.
    pub reliable: bool,
    /// Ends the registration after the first event.
    pub once: bool,
    /// Lists changed rowids.
    pub rowids: bool,
    /// Notifies when query *results* change rather than any row of the tables involved.
    pub query_level: bool,
    /// Accepts queries too complex for exact query-level tracking.
    pub best_effort: bool,
    /// Limits events to these [`operation`] bits (INSERT, UPDATE, DELETE); 0 is all.
    pub operations: u32,
    /// Transactions the client may lag behind.
    pub transaction_lag: u32,
    /// Includes RAW payloads in queue events.
    pub payload: bool,
    pub grouping: Option<Grouping>,
}

/// An active registration. Dropping it cancels the registration.
pub struct Subscription {
    conn: Connection,
    id: u64,
    context: [u8; 4],
    name: String,
    location: String,
    port: u16,
    stop: Arc<AtomicBool>,
    events: Receiver<Event>,
}

const NS_QUEUE: u32 = 1;
const NS_CHANGE: u32 = 2;

impl Connection {
    /// Registers for change notification. Add queries with [`Subscription::register`].
    /// Needs the CHANGE NOTIFICATION privilege and a 10.2 server.
    pub fn subscribe_changes(&self, o: &SubscribeOptions) -> Result<Subscription> {
        if self.protocol_version() < 4 {
            // 9i would end the session.
            return Err(Error::Usage("change notification needs Oracle 10.2 or later".into()));
        }
        self.subscribe("", NS_CHANGE, o)
    }
    /// Registers for messages on `queue`, given as `SCHEMA.QUEUE` or `SCHEMA.QUEUE:CONSUMER`.
    pub fn subscribe_queue(&self, queue: &str, o: &SubscribeOptions) -> Result<Subscription> {
        self.subscribe(queue, NS_QUEUE, o)
    }

    fn subscribe(&self, name: &str, ns: u32, o: &SubscribeOptions) -> Result<Subscription> {
        let host = match o.host {
            Some(h) => h,
            None => self.lock()?.net.local_addr()?.ip(),
        };
        let listener = TcpListener::bind((host, o.port))?;
        let port = listener.local_addr()?.port();
        let context: [u8; 4] = crate::auth::random(4)?.try_into().expect("four bytes");
        let location = format!("(ADDRESS=(PROTOCOL=tcp)(HOST={host})(PORT={port}))?PR=0");
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, events) = channel();
        let ver = self.protocol_version();
        let s = stop.clone();
        std::thread::Builder::new().name("oraclient-notify".into()).spawn(move || serve(listener, context, ns, ver, tx, s))?;
        let mut sub = Subscription { conn: self.clone(), id: 0, context, name: name.into(), location, port, stop, events };
        sub.id = sub.call(1, ns, o)?;
        Ok(sub)
    }
}

/// Change filter bits. Bit 0 announces that the operation bits restrict the events.
fn change_filter(o: &SubscribeOptions) -> u32 {
    let mut f = 0;
    for (on, bit) in [(o.rowids, 16), (o.query_level, 32), (o.best_effort, 64)] {
        if on {
            f |= bit;
        }
    }
    if o.operations != 0 {
        f |= o.operations & 0xe | 1;
    }
    f
}

impl Subscription {
    fn call(&self, opcode: i64, ns: u32, o: &SubscribeOptions) -> Result<u64> {
        let mut c = self.conn.lock()?;
        let ver = c.ver;
        let sized = |w: &mut Writer, v: &[u8]| {
            w.ub4(v.len() as u32);
            if !v.is_empty() {
                w.clr(v);
            }
        };
        let register = opcode == 1;
        let qos = o.reliable as u32 | (o.once as u32) << 4 | (o.payload as u32) << 1;
        let mut w = c.writer();
        w.ub4(ns);
        sized(&mut w, self.name.as_bytes());
        sized(&mut w, &self.context);
        w.ub4(if register { 23 } else { 0 });
        if ver >= 4 {
            w.ub4(qos).ub4(0).ub4(o.timeout).ub2(0);
            w.ub4(change_filter(o)).ub4(o.transaction_lag).ub4(self.id as u32);
        }
        if ver >= 5 {
            match o.grouping {
                Some(g) => w.u8(1).ub4(g.seconds).u8(if g.last_only { 2 } else { 1 }).dalc(&[]).sb4(g.repeat as i32),
                None => w.u8(0).ub4(0).u8(0).dalc(&[]).sb4(0),
            };
            w.ub8(self.id);
        }
        let user = c.user.clone();
        let mut b = c
            .builder(op::NOTIFICATION)?
            .int("kpnopc", opcode)
            .text("kpnusr", "kpnusrl", user.as_bytes())
            .text("kpnloc", "kpnlocl", self.location.as_bytes())
            .data("kpnsuba", w.buf)
            .int("kpnsubn", 1)
            .int("kpnprs", 1)
            .int("kpnver", 2);
        if ver >= 4 {
            b = b.out("kpnrl");
        }
        if ver >= 5 {
            b = b.out("kpngrl");
        }
        let mut id = 0;
        c.call(op::NOTIFICATION, b, &mut |c, m| {
            if m == msg::PARAMETER {
                let n = c.net.ub4()?;
                for _ in 0..n {
                    c.net.ub2()?;
                }
                for _ in 0..n {
                    id = c.net.ub4()? as u64;
                }
                if ver >= 5 {
                    for _ in 0..c.net.ub4()? {
                        id = c.net.ub8()?;
                        if ver >= 7 && c.net.sb4()? > 0 {
                            c.net.clr()?; // name of the registration
                        }
                    }
                }
                if ver >= 7 {
                    // Names of the database instance and of the client's notification group.
                    for _ in 0..2 {
                        for _ in 0..c.net.ub4()? {
                            c.net.dalc()?;
                        }
                    }
                }
            }
            Ok(m == msg::PARAMETER)
        })?
        .check()?;
        Ok(id)
    }

    /// Server-assigned registration id (`USER_CHANGE_NOTIFICATION_REGS.REGID`).
    pub fn id(&self) -> u64 {
        self.id
    }
    /// Local port the server delivers to.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Runs `sql` and watches its result (or its tables). Returns the rows and the query id.
    pub fn register(&self, sql: &str, params: &(impl Params + ?Sized)) -> Result<(Rows, u64)> {
        let mut s = self.conn.prepare(sql);
        s.registration(self.id);
        let rows = s.query(params)?;
        let id = s.query_id();
        Ok((rows, id))
    }

    /// Waits for the next event.
    pub fn recv(&self) -> Result<Event> {
        self.events.recv().map_err(|_| ended())
    }
    /// Waits for an event; `None` when `t` passes first.
    pub fn recv_timeout(&self, t: Duration) -> Result<Option<Event>> {
        match self.events.recv_timeout(t) {
            Ok(e) => Ok(Some(e)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(ended()),
        }
    }

    /// Cancels the registration, reporting failures that dropping would ignore.
    pub fn unsubscribe(self) -> Result<()> {
        self.cancel()
    }

    fn cancel(&self) -> Result<()> {
        if self.stop.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        // Unblocks accept().
        if let Some(h) = self.location.split("HOST=").nth(1).and_then(|h| h.split(')').next()?.parse::<IpAddr>().ok()) {
            let _ = TcpStream::connect_timeout(&(h, self.port).into(), Duration::from_secs(1));
        }
        if self.id == 0 {
            return Ok(());
        }
        let ns = if self.name.is_empty() { NS_CHANGE } else { NS_QUEUE };
        self.call(2, ns, &SubscribeOptions::default()).map(drop)
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let _ = self.cancel();
    }
}

fn ended() -> Error {
    Error::Usage("the notification listener has stopped".into())
}

fn serve(l: TcpListener, context: [u8; 4], ns: u32, ver: u8, tx: Sender<Event>, stop: Arc<AtomicBool>) {
    for s in l.incoming() {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let (Ok(s), tx, stop) = (s, tx.clone(), stop.clone()) else { continue };
        // One thread per emon connection; a failure only ends that connection.
        std::thread::spawn(move || {
            let _ = deliver(s, context, ns, ver, tx, stop);
        });
    }
}

/// Data of consecutive packets, seen as one stream.
struct Stream {
    s: TcpStream,
    buf: Vec<u8>,
    at: usize,
}

impl Stream {
    /// Fetches the next DATA packet, answering connection setup on the way.
    fn next(&mut self) -> Result<()> {
        loop {
            let p = read_packet(&mut self.s)?;
            match p.kind {
                packet::CONNECT => {
                    // Version 308, no options, 8 KB SDU, 32 KB TDU, hardware byte order, no data.
                    let body = [1, 0x34, 0, 0, 8, 0, 0x7f, 0xff, 1, 0, 0, 0, 0, 24, 0x41, 1];
                    self.s.write_all(&encode_packet(packet::ACCEPT, 0, &body))?;
                }
                packet::DATA if p.body.get(2..6) == Some(&[0xde, 0xad, 0xbe, 0xef]) => self.s.write_all(&encode_packet(packet::DATA, 0, &no_services()))?,
                packet::DATA if p.body.len() > 2 => {
                    self.buf = p.body;
                    self.at = 2;
                    return Ok(());
                }
                packet::DATA => return Err(ended()),
                packet::MARKER => {}
                k => return Err(Error::proto(format!("unexpected packet type {k}"))),
            }
        }
    }
}

impl Read for Stream {
    fn fill(&mut self, mut out: &mut [u8]) -> Result<()> {
        while !out.is_empty() {
            if self.at == self.buf.len() {
                self.next()?;
            }
            let n = out.len().min(self.buf.len() - self.at);
            out[..n].copy_from_slice(&self.buf[self.at..self.at + n]);
            self.at += n;
            out = &mut out[n..];
        }
        Ok(())
    }
}

/// Network services reply that declines authentication, encryption and checksumming.
fn no_services() -> Vec<u8> {
    const VERSION: [u8; 4] = [10, 32, 1, 0];
    let field = |v: &mut Vec<u8>, ty: u16, d: &[u8]| {
        v.extend_from_slice(&(d.len() as u16).to_be_bytes());
        v.extend_from_slice(&ty.to_be_bytes());
        v.extend_from_slice(d);
    };
    let mut services = vec![];
    for (id, fields) in [
        (4u8, &[(6, &[0, 0x1f][..]), (1, &[0xde, 0xad, 0xbe, 0xef, 0, 3, 0, 0, 0, 2, 0, 4, 0, 1])][..]),
        (1, &[(6, &[0xfb, 0xff])]),
        (2, &[(2, &[0])]),
        (3, &[(2, &[0])]),
    ] {
        services.extend_from_slice(&[0, id, 0, fields.len() as u8 + 1, 0, 0, 0, 0]);
        field(&mut services, 5, &VERSION);
        fields.iter().for_each(|(t, d)| field(&mut services, *t, d));
    }
    let mut v = vec![0, 0, 0xde, 0xad, 0xbe, 0xef];
    v.extend_from_slice(&(services.len() as u16 + 13).to_be_bytes());
    v.extend_from_slice(&VERSION);
    v.extend_from_slice(&[0, 4, 0]);
    v.extend(services);
    v
}

fn u32be(r: &mut impl Read) -> Result<u32> {
    Ok((r.u16be()? as u32) << 16 | r.u16be()? as u32)
}

/// `ub1 type, ub4 length, data`.
fn item(r: &mut impl Read) -> Result<Vec<u8>> {
    r.u8()?;
    let n = u32be(r)? as usize;
    r.bytes(n)
}

fn deliver(s: TcpStream, context: [u8; 4], ns: u32, ver: u8, tx: Sender<Event>, stop: Arc<AtomicBool>) -> Result<()> {
    let mut r = Stream { s, buf: vec![], at: 0 };
    loop {
        // The stream lies idle between notifications.
        if r.at == r.buf.len() {
            r.next()?;
        }
        let (mine, event) = notification(&mut r, &context, ns, ver)?;
        if stop.load(Ordering::SeqCst) {
            return Ok(());
        }
        if let (true, Some(e)) = (mine, event) {
            if tx.send(e).is_err() {
                return Ok(());
            }
        }
    }
}

/// Reads one notification; the flag tells whether it carries our registration context.
fn notification(r: &mut impl Read, context: &[u8; 4], ns: u32, ver: u8) -> Result<(bool, Option<Event>)> {
    let version = r.u16be()?;
    let header = u32be(r)?;
    item(r)?; // character set
    item(r)?;
    item(r)?;
    let mut mine = false;
    for _ in 0..header.saturating_sub(21) / 9 {
        mine |= item(r)? == context;
    }
    if !mine {
        // The payload layout depends on the registration, so nothing further can be read.
        return Err(Error::proto("notification for an unknown registration"));
    }
    let mut event = None;
    if version >= 2 {
        r.u16be()?;
        let n = u32be(r)? as usize;
        let body = r.bytes(n)?;
        let b = &mut Slice(&body);
        event = Some(if ns == NS_CHANGE { Event::Change(change_event(b)?) } else { Event::Queue(queue_event(b, ver)?) });
    }
    if version >= 3 {
        r.u16be()?;
        u32be(r)?;
        r.u8()?;
        u32be(r)?;
        if r.u16be()? == 1 {
            event = Some(Event::Deregistered);
        }
    }
    Ok((mine, event))
}

fn change_event(r: &mut Slice) -> Result<ChangeEvent> {
    let name = text(item(r)?);
    item(r)?;
    r.u8()?;
    u32be(r)?;
    let mut e = ChangeEvent {
        kind: EventKind::Other(0),
        registration: name.trim_start_matches("CHNF").parse().unwrap_or(0),
        database: String::new(),
        transaction: [0; 8],
        scn: 0,
        tables: vec![],
        queries: vec![],
    };
    if r.0.is_empty() {
        return Ok(e);
    }
    r.u16be()?;
    u32be(r)?;
    e.kind = EventKind::from(u32be(r)?);
    let n = r.u16be()? as usize;
    e.database = text(r.bytes(n)?);
    r.fill(&mut e.transaction)?;
    let base = u32be(r)? as u64;
    e.scn = (r.u16be()? as u64) << 32 | base;
    match e.kind {
        EventKind::ObjectChange => e.tables = tables(r)?,
        EventKind::QueryChange => {
            for _ in 0..r.u16be()? {
                let low = u32be(r)? as u64;
                e.queries.push(QueryChange { query_id: (u32be(r)? as u64) << 32 | low, kind: EventKind::from(u32be(r)?), tables: tables(r)? });
            }
        }
        _ => {}
    }
    Ok(e)
}

fn tables(r: &mut Slice) -> Result<Vec<TableChange>> {
    let short = |r: &mut Slice| -> Result<String> {
        let n = r.u16be()? as usize;
        Ok(text(r.bytes(n)?))
    };
    (0..r.u16be()?)
        .map(|_| {
            let operation = u32be(r)?;
            let mut t = TableChange { operation, table: short(r)?, object_id: u32be(r)?, rows: vec![] };
            if operation & operation::ALL_ROWS == 0 {
                for _ in 0..r.u16be()? {
                    t.rows.push(RowChange { operation: u32be(r)?, rowid: short(r)? });
                }
            }
            Ok(t)
        })
        .collect()
}

fn queue_event(r: &mut Slice, ver: u8) -> Result<QueueEvent> {
    item(r)?; // registration name
    item(r)?; // namespace
    let mut e = QueueEvent { queue: String::new(), consumer: String::new(), message_id: vec![], payload: item(r)?, correlation: String::new(), priority: 0, enqueue_time: None };
    if r.0.is_empty() {
        return Ok(e);
    }
    let signed = |sign: Vec<u8>, v: Vec<u8>| {
        let n = v.iter().fold(0i64, |a, b| a << 8 | *b as i64) as i32;
        if sign.first() == Some(&1) { -n } else { n }
    };
    if ver >= 4 {
        item(r)?; // delivery mode
    }
    e.queue = text(item(r)?);
    e.message_id = item(r)?;
    e.consumer = text(item(r)?);
    e.priority = signed(item(r)?, item(r)?);
    item(r)?; // delay
    item(r)?; // expiration sign and value
    item(r)?;
    item(r)?; // attempts
    let t = item(r)?;
    e.enqueue_time = (t.len() >= 7).then(|| Timestamp::from_wire(&t)).transpose()?;
    item(r)?; // state
    item(r)?; // exception queue
    e.correlation = text(item(r)?);
    Ok(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn services_reply_has_consistent_lengths() {
        let v = no_services();
        assert_eq!(v.len(), 2 + 117);
        assert_eq!(u16::from_be_bytes([v[6], v[7]]), 117);
    }

    fn put(v: &mut Vec<u8>, d: &[u8]) {
        v.push(0);
        v.extend_from_slice(&(d.len() as u32).to_be_bytes());
        v.extend_from_slice(d);
    }

    fn sample(context: &[u8]) -> Vec<u8> {
        let mut e = vec![];
        put(&mut e, b"CHNF42");
        put(&mut e, &[2]);
        put(&mut e, &[]);
        e.extend_from_slice(&[0, 1, 0, 0, 0, 42, 0, 0, 0, 6, 0, 2]);
        e.extend_from_slice(b"DB");
        e.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8, 0, 0, 0, 9, 0, 1]);
        e.extend_from_slice(&[0, 1, 0, 0, 0, 2, 0, 3]);
        e.extend_from_slice(b"S.T");
        e.extend_from_slice(&[0, 0, 0, 77, 0, 1, 0, 0, 0, 2, 0, 18]);
        e.extend_from_slice(b"AAAR3sAAEAAAACXAAA");
        let mut n = vec![0, 2, 0, 0, 0, 30];
        put(&mut n, &[3, 0x69]);
        put(&mut n, &[0, 0]);
        put(&mut n, &[0, 0]);
        put(&mut n, context);
        n.extend_from_slice(&[0, 0]);
        n.extend_from_slice(&(e.len() as u32).to_be_bytes());
        n.extend(e);
        n
    }

    #[test]
    fn server_session_is_answered_and_events_arrive() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let (tx, rx) = channel();
        std::thread::spawn(move || serve(l, [9, 8, 7, 6], NS_CHANGE, 6, tx, Arc::default()));
        let mut s = TcpStream::connect(addr).unwrap();
        s.write_all(&encode_packet(packet::CONNECT, 0, &[0; 50])).unwrap();
        assert_eq!(read_packet(&mut s).unwrap().kind, packet::ACCEPT);
        s.write_all(&encode_packet(packet::DATA, 0, &no_services())).unwrap();
        assert_eq!(read_packet(&mut s).unwrap().body, no_services());
        // Split over two packets.
        let n = sample(&[9, 8, 7, 6]);
        for part in [&n[..25], &n[25..]] {
            s.write_all(&encode_packet(packet::DATA, 0, &[&[0, 0], part].concat())).unwrap();
        }
        let Event::Change(e) = rx.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!() };
        assert_eq!((e.registration, e.database.as_str(), e.scn), (42, "DB", 1 << 32 | 9));
        assert_eq!(e.tables[0].table, "S.T");
        assert_eq!(e.tables[0].rows, [RowChange { operation: operation::INSERT, rowid: "AAAR3sAAEAAAACXAAA".into() }]);
    }

    #[test]
    fn foreign_registrations_are_refused() {
        let n = sample(&[0; 4]);
        assert!(notification(&mut Slice(&n), &[1; 4], NS_CHANGE, 6).is_err());
    }

    #[test]
    fn queue_events_with_and_without_a_delivery_mode() {
        let body = |mode: bool| {
            let mut b = vec![];
            for v in [&b"U.Q"[..], &[1], b"data"].into_iter().chain(mode.then_some(&[1][..])).chain([&b"U.Q"[..], &[7; 16], b"", &[0], &[0, 0, 0, 4], &[0; 4], &[1], &[0, 0, 0, 1], &[0; 4], &[120, 126, 12, 22, 1, 1, 1], &[0], b"", b"c9"]) {
                put(&mut b, v);
            }
            b
        };
        let (old, new) = (queue_event(&mut Slice(&body(false)), 2).unwrap(), queue_event(&mut Slice(&body(true)), 4).unwrap());
        assert_eq!(old, new);
        assert_eq!((&old.queue[..], &old.payload[..], old.priority, &old.correlation[..]), ("U.Q", &b"data"[..], 4, "c9"));
    }
}
