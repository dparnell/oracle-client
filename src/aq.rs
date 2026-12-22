//! Advanced Queuing: enqueue, dequeue and listen.
use std::sync::Arc;

use crate::connection::Connection;
use crate::error::{Error, Result};
use crate::rpc::{msg, op};
use crate::ttc::codec::{Wire, Read, Writer};
use crate::types::object::{Object, ObjectType};
use crate::types::Timestamp;

const TDS_OID: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1];
const ANYDATA_OID: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0x11];
const RAW_OID: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x17];

const NO_MESSAGE: u32 = 25228;

/// A message producer or consumer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Agent {
    pub name: String,
    /// `schema.queue[@dblink]`.
    pub address: String,
    pub protocol: u8,
}

impl Agent {
    pub fn new(name: &str) -> Agent {
        Agent { name: name.into(), ..Default::default() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Visibility {
    /// Takes effect at once, in its own transaction.
    Immediate = 1,
    #[default]
    OnCommit = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DequeueMode {
    Browse = 1,
    /// Reads and locks without removing.
    Locked = 2,
    #[default]
    Remove = 3,
    /// Removes without returning the payload.
    RemoveNoData = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Navigation {
    First = 1,
    #[default]
    Next = 3,
    NextTransaction = 2,
}

/// Which kinds of message to dequeue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Delivery {
    #[default]
    Persistent,
    /// In-memory messages; needs [`Visibility::Immediate`].
    Buffered,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MessageState {
    #[default]
    Ready,
    Waiting,
    Processed,
    Expired,
}

#[derive(Debug, Clone, Default)]
pub struct EnqueueOptions {
    pub visibility: Visibility,
    pub buffered: bool,
    pub transformation: Option<String>,
    /// Places the message before this one.
    pub before: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Default)]
pub struct DequeueOptions {
    pub consumer: Option<String>,
    pub mode: DequeueMode,
    pub navigation: Navigation,
    pub visibility: Visibility,
    /// Seconds to wait for a message; `None` waits forever.
    pub wait: Option<u32>,
    pub message_id: Option<Vec<u8>>,
    pub correlation: Option<String>,
    /// SQL condition over message properties and `tab.user_data`.
    pub condition: Option<String>,
    pub transformation: Option<String>,
    pub delivery: Delivery,
}

impl DequeueOptions {
    /// Returns immediately when the queue is empty.
    pub fn no_wait() -> Self {
        Self { wait: Some(0), ..Default::default() }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Payload {
    Raw(Vec<u8>),
    Object(Object),
}

impl From<Vec<u8>> for Payload {
    fn from(v: Vec<u8>) -> Self {
        Payload::Raw(v)
    }
}
impl From<&[u8]> for Payload {
    fn from(v: &[u8]) -> Self {
        Payload::Raw(v.to_vec())
    }
}
impl From<Object> for Payload {
    fn from(v: Object) -> Self {
        Payload::Object(v)
    }
}

/// A message with its properties. Fields marked *out* are filled by dequeue only.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// `None` after [`DequeueMode::RemoveNoData`].
    pub payload: Option<Payload>,
    /// Lower values are delivered first in priority-ordered queues.
    pub priority: i32,
    /// Seconds before the message becomes visible.
    pub delay: i32,
    /// Seconds until the message expires; -1 is never.
    pub expiration: i32,
    pub correlation: String,
    pub exception_queue: String,
    pub sender: Agent,
    /// Overrides the queue's subscribers.
    pub recipients: Vec<Agent>,
    /// Message id in the previous queue, for propagated messages.
    pub original_id: Vec<u8>,
    /// *out*
    pub id: Vec<u8>,
    /// *out* Number of dequeue attempts.
    pub attempts: i32,
    /// *out*
    pub state: MessageState,
    /// *out*
    pub enqueue_time: Option<Timestamp>,
    /// *out*
    pub transaction_group: String,
    /// *out*
    pub buffered: bool,
}

impl Message {
    pub fn new(payload: impl Into<Payload>) -> Message {
        Message { payload: Some(payload.into()), ..Message::empty() }
    }
    fn empty() -> Message {
        Message {
            payload: None,
            priority: 0,
            delay: 0,
            expiration: -1,
            correlation: String::new(),
            exception_queue: String::new(),
            sender: Agent::default(),
            recipients: vec![],
            original_id: vec![],
            id: vec![],
            attempts: 0,
            state: MessageState::Ready,
            enqueue_time: None,
            transaction_group: String::new(),
            buffered: false,
        }
    }
    pub fn raw(&self) -> Option<&[u8]> {
        match &self.payload {
            Some(Payload::Raw(v)) => Some(v),
            _ => None,
        }
    }
    pub fn object(&self) -> Option<&Object> {
        match &self.payload {
            Some(Payload::Object(o)) => Some(o),
            _ => None,
        }
    }
}

/// Signed length followed by CLR data, as used for text inside message properties.
fn sized(w: &mut Writer, v: &[u8]) {
    w.ub4(v.len() as u32);
    if !v.is_empty() {
        w.clr(v);
    }
}

fn read_sized(r: &mut impl Read) -> Result<Vec<u8>> {
    if r.ub4()? == 0 { Ok(vec![]) } else { r.clr() }
}

/// Object image header.
fn type_header(w: &mut Writer, oid: &[u8], image: usize) {
    let mut toid = vec![0, 36, 2, 8];
    toid.extend_from_slice(oid);
    toid.extend_from_slice(&TDS_OID);
    sized(w, &toid);
    w.ub4(0).ub4(0).ub2(0).ub4(image as u32).ub2(1);
}

/// Skips an image header and returns the image length.
fn read_type_header(r: &mut impl Read) -> Result<usize> {
    for _ in 0..3 {
        read_sized(r)?;
    }
    r.ub2()?;
    let n = r.ub4()?;
    r.ub2()?;
    Ok(n as usize)
}

fn write_properties(w: &mut Writer, m: &Message, ver: u8) {
    w.sb4(m.priority).sb4(m.delay).sb4(m.expiration);
    sized(w, m.correlation.as_bytes());
    w.sb4(0);
    sized(w, m.exception_queue.as_bytes());
    w.sb4(0).ub4(0); // state, enqueue time
    if ver >= 3 {
        w.ub4(0); // transaction group
    }
    w.ub4(4).u8(14);
    w.keyword(m.sender.name.as_bytes(), &[], 64);
    w.keyword(m.sender.address.as_bytes(), &[], 65);
    w.keyword(&[], &[m.sender.protocol], 66);
    w.keyword(&[], &m.original_id, 69);
}

/// Lets the server choose the shard of a queue.
const ANY_SHARD: u32 = u32::MAX;

fn write_properties_tail(w: &mut Writer, ver: u8) {
    if ver >= 3 {
        w.ub4(1);
        type_header(w, &ANYDATA_OID, 0);
        w.ub4(0).ub4(0);
        if ver >= 4 {
            w.ub4(0);
        }
        if ver >= 16 {
            w.ub4(ANY_SHARD);
        }
    }
}

pub(crate) fn text(v: Vec<u8>) -> String {
    String::from_utf8(v).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

fn read_properties(r: &mut impl Read, ver: u8) -> Result<Message> {
    let mut m = Message::empty();
    m.priority = r.sb4()?;
    m.delay = r.sb4()?;
    m.expiration = r.sb4()?;
    m.correlation = text(read_sized(r)?);
    m.attempts = r.sb4()?;
    m.exception_queue = text(read_sized(r)?);
    m.state = match r.sb4()? {
        1 => MessageState::Waiting,
        2 => MessageState::Processed,
        3 => MessageState::Expired,
        _ => MessageState::Ready,
    };
    let mut t = read_sized(r)?;
    t.truncate(7); // 9i sends a larger buffer
    if !t.is_empty() {
        m.enqueue_time = Some(Timestamp::from_wire(&t)?);
    }
    if ver >= 3 {
        m.transaction_group = text(read_sized(r)?);
    }
    let n = r.sb4()?;
    r.u8()?;
    for _ in 0..n {
        let (t, b, k) = r.keyword()?;
        match k {
            64 => m.sender.name = text(t),
            65 => m.sender.address = text(t),
            66 => m.sender.protocol = b.first().copied().unwrap_or(0),
            69 => m.original_id = b,
            _ => {}
        }
    }
    if ver >= 3 {
        r.ub4()?;
        r.ub4()?;
        r.ub4()?;
        if ver >= 4 {
            m.buffered = r.ub4()? & 2 != 0;
        }
        if ver >= 16 {
            r.ub4()?; // shard
        }
    }
    Ok(m)
}

/// Agents travel as three keyword entries each: name, address and protocol.
fn write_agents(a: &[Agent], wire: Wire) -> Vec<u8> {
    let mut w = Writer::with(wire);
    for (i, a) in a.iter().enumerate() {
        let k = i as u16 * 3;
        w.keyword(a.name.as_bytes(), &[], k);
        w.keyword(a.address.as_bytes(), &[], k + 1);
        w.keyword(&[], &[a.protocol], k + 2);
    }
    w.buf
}

fn read_agents(r: &mut impl Read, n: u16) -> Result<Vec<Agent>> {
    let mut v: Vec<Agent> = vec![];
    for _ in 0..n {
        let (t, b, k) = r.keyword()?;
        let i = k as usize / 3;
        if v.len() <= i {
            v.resize(i + 1, Agent::default());
        }
        match k % 3 {
            0 => v[i].name = text(t),
            1 => v[i].address = text(t),
            _ => v[i].protocol = b.first().copied().unwrap_or(0),
        }
    }
    Ok(v)
}

fn transformation(t: &Option<String>, wire: Wire) -> Option<Vec<u8>> {
    t.as_ref().map(|t| Writer::with(wire).keyword(t.as_bytes(), &[], 196).buf.clone())
}

/// A queue bound to a connection.
#[derive(Debug, Clone)]
pub struct Queue {
    conn: Connection,
    name: String,
    /// `None` for RAW queues.
    ty: Option<Arc<ObjectType>>,
}

impl Connection {
    /// Opens a queue with RAW payloads.
    pub fn raw_queue(&self, name: &str) -> Queue {
        Queue { conn: self.clone(), name: name.into(), ty: None }
    }
    /// Opens a queue whose payload is the object type `type_name`.
    pub fn object_queue(&self, name: &str, type_name: &str) -> Result<Queue> {
        Ok(Queue { conn: self.clone(), name: name.into(), ty: Some(self.object_type(type_name)?) })
    }

    /// Waits until a message is available for one of `agents` and returns that agent, or `None` on
    /// timeout. `wait` is in seconds; `None` waits forever.
    pub fn listen(&self, agents: &[Agent], wait: Option<u32>) -> Result<Option<Agent>> {
        if agents.is_empty() {
            return Err(Error::Usage("listen needs at least one agent".into()));
        }
        let mut c = self.lock()?;
        // The argument block as sent by the native client. The two result arguments of
        // the call schema are sent as zero integers, not as pointers.
        let mut w = c.writer();
        w.ptr(true).sb4(agents.len() as i32 * 3).sb4(wait.map_or(-1, |w| w as i32)).ub4(0).ub4(0);
        if c.ver >= 4 {
            w.ptr(true);
        }
        w.raw(&write_agents(agents, w.wire()));
        if c.ver >= 4 {
            w.ub4(0);
        }
        let mut found = vec![];
        let end = c.rpc(op::AQ_LISTEN, &w.buf, &mut |c, m| {
            if m == msg::PARAMETER {
                let n = c.net.ub2()?;
                found = read_agents(&mut c.net, n)?;
                if c.ver >= 4 {
                    c.net.ub4()?;
                }
            }
            Ok(m == msg::PARAMETER)
        })?;
        // ORA-25254: time-out in LISTEN.
        if end.code == 25254 {
            return Ok(None);
        }
        end.check()?;
        // Unlike in requests, the address (the queue) comes first in the reply and the name second.
        Ok(found.into_iter().next().map(|a| Agent { name: a.address, address: a.name, ..a }))
    }
}

impl Queue {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn payload_type(&self) -> Option<&Arc<ObjectType>> {
        self.ty.as_ref()
    }
    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    /// Puts a message on the queue and returns its 16-byte id.
    pub fn enqueue(&self, m: &Message, o: &EnqueueOptions) -> Result<Vec<u8>> {
        let cs = self.conn.charsets();
        let mut c = self.conn.lock()?;
        let mut p = c.writer();
        write_properties(&mut p, m, c.ver);
        write_properties_tail(&mut p, c.ver);
        let mut b = c
            .builder(op::AQ_ENQUEUE)?
            .text("aqeqnm", "aqeqnl", self.name.as_bytes())
            .int("aqevis", o.visibility as i64)
            .out("aqemsi")
            .int("aqemsl", 16)
            .int("aqever", 1)
            .int("aqeflg", o.buffered as i64 * 2);
        b = b.embed("aqempr", p.buf);
        if !m.recipients.is_empty() {
            b = b.data("aqerec", write_agents(&m.recipients, c.net.wire)).int("aqerel", m.recipients.len() as i64 * 3);
        }
        if let Some(id) = &o.before {
            b = b.text("aqermi", "aqerml", id).int("aqeseq", 2);
        }
        if let Some(t) = transformation(&o.transformation, c.net.wire) {
            b = b.data("aqeex2", t).int("aqee2l", 1);
        }
        b = match (&self.ty, &m.payload) {
            (None, Some(Payload::Raw(v))) => b.text("aqetoi", "aqetol", &RAW_OID).data("aqeraw", v.clone()).int("aqeral", v.len() as i64),
            (Some(t), Some(Payload::Object(v))) if v.object_type().oid == t.oid => {
                let image = v.image(cs)?;
                let mut w = c.writer();
                type_header(&mut w, &t.oid, image.len());
                w.clr(&image);
                b.text("aqetoi", "aqetol", &t.oid).data("aqepay", w.buf)
            }
            _ => return Err(Error::Usage(format!("payload does not match queue {}", self.name))),
        };
        let mut id = vec![];
        c.call(op::AQ_ENQUEUE, b, &mut |c, m| {
            if m == msg::PARAMETER {
                id = c.net.bytes(16)?;
                c.net.ub2()?;
            }
            Ok(m == msg::PARAMETER)
        })?
        .check()?;
        Ok(id)
    }

    /// Enqueues several messages, one call each.
    pub fn enqueue_many(&self, messages: &[Message], o: &EnqueueOptions) -> Result<Vec<Vec<u8>>> {
        messages.iter().map(|m| self.enqueue(m, o)).collect()
    }

    /// Takes the next message, or returns `None` when the wait time passes without one.
    pub fn dequeue(&self, o: &DequeueOptions) -> Result<Option<Message>> {
        let charsets = self.conn.charsets();
        let mut c = self.conn.lock()?;
        let oid = self.ty.as_ref().map_or(&RAW_OID[..], |t| &t.oid);
        let txt = |s: &Option<String>| s.clone().unwrap_or_default().into_bytes();
        let mut b = c
            .builder(op::AQ_DEQUEUE)?
            .text("aqdqnm", "aqdqnl", self.name.as_bytes())
            .out("aqdmpr")
            .out("aqdmpl")
            .out("aqdrec")
            .out("aqdrel")
            .text("aqdcnm", "aqdcnl", &txt(&o.consumer))
            .int("aqdmod", o.mode as i64)
            .int("aqdnav", o.navigation as i64)
            .int("aqdvis", o.visibility as i64)
            .int("aqdwai", o.wait.map_or(-1, |w| w as i64))
            .text("aqdsmi", "aqdsml", o.message_id.as_deref().unwrap_or(&[]))
            .text("aqdcor", "aqdcol", &txt(&o.correlation))
            .text("aqdtoi", "aqdtol", oid)
            .int("aqdver", 1)
            .out("aqdpay")
            .out("aqdmsi")
            .int("aqdmsl", 16)
            .int("aqdflg", match o.delivery {
                Delivery::Persistent => 0,
                Delivery::Buffered => 2,
                Delivery::Both => 16,
            })
            .text("aqdcnd", "aqdcdl", &txt(&o.condition));
        if let Some(t) = transformation(&o.transformation, c.net.wire) {
            b = b.data("aqdext", t).int("aqdexl", 1);
        }
        let mut message = None;
        let mut image = None;
        let end = c.call(op::AQ_DEQUEUE, b, &mut |c, m| {
            if m == msg::PARAMETER {
                let ver = c.ver;
                let mut m = if c.net.ub2()? > 0 { read_properties(&mut c.net, ver)? } else { Message::empty() };
                let n = c.net.ub2()?;
                m.recipients = read_agents(&mut c.net, n)?;
                if read_type_header(&mut c.net)? > 0 {
                    image = Some(c.net.clr()?);
                }
                m.id = c.net.bytes(16)?;
                message = Some(m);
            }
            Ok(m == msg::PARAMETER)
        })?;
        drop(c);
        if end.code == NO_MESSAGE {
            return Ok(None);
        }
        end.check()?;
        let Some(mut m) = message else { return Ok(None) };
        if o.mode != DequeueMode::RemoveNoData {
            m.payload = match (&self.ty, image) {
                // RAW images start with a four-byte length.
                (None, i) => Some(Payload::Raw(i.map_or(vec![], |i| i.get(4..).unwrap_or(&[]).to_vec()))),
                (Some(t), Some(i)) => Some(Payload::Object(Object::from_image(Some(&self.conn), t, &i, charsets)?)),
                (Some(_), None) => None,
            };
        }
        Ok(Some(m))
    }

    /// Dequeues up to `max` messages, waiting only for the first.
    pub fn dequeue_many(&self, max: usize, o: &DequeueOptions) -> Result<Vec<Message>> {
        let mut out = vec![];
        let mut o = o.clone();
        while out.len() < max {
            match self.dequeue(&o)? {
                Some(m) => out.push(m),
                None => break,
            }
            o.wait = Some(0);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ttc::codec::Slice;

    #[test]
    fn agents_round_trip() {
        let a = vec![Agent::new("A"), Agent { name: "B".into(), address: "S.Q".into(), protocol: 3 }];
        let mut w = Writer::new();
        w.raw(&write_agents(&a, Wire::default()));
        assert_eq!(read_agents(&mut Slice(&w.buf), 6).unwrap(), a);
    }

    #[test]
    fn properties_round_trip() {
        let mut m = Message::empty();
        m.priority = -3;
        m.delay = 60;
        m.correlation = "corr".into();
        m.exception_queue = "EQ".into();
        m.sender = Agent { name: "me".into(), address: "there".into(), protocol: 1 };
        m.original_id = vec![7; 16];
        let mut w = Writer::new();
        write_properties(&mut w, &m, 6);
        w.ub4(0).ub4(0).ub4(0).ub4(0);
        let mut r = Slice(&w.buf);
        assert_eq!(read_properties(&mut r, 6).unwrap(), m);
        assert!(r.0.is_empty());
    }
}
