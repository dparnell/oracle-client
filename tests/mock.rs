//! Whole conversations against a scripted server on a local socket.
//!
//! The script checks the function code of each request and plays back a reply, so these tests cover
//! packet framing, logon, call encoding, reply decoding and connection state without a database.
//! Each runs with servers on several kinds of machine, see [`Machine`].
use std::cell::Cell;
use std::collections::VecDeque;
use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use oraclient::aq::{DequeueOptions, EnqueueOptions, Message};
use oraclient::auth;
use oraclient::direct::DirectOptions;
use oraclient::net::{encode_large_packet, encode_packet, packet, read_large_packet, read_packet, Packet};
use oraclient::pool::{PoolConfig, WhenBusy};
use oraclient::ttc::caps::server_protocol_reply;
use oraclient::ttc::codec::{Encoded, Read, Slice, Wire, Writer};
use oraclient::txn::{Prepared, XaOptions, XaStart, Xid};
use oraclient::{Bind, ByteOrder, Config, Connection, Encoding, Error, Json, Layout, Number, Representations, SqlType, Value};

const SDU: usize = 8192;

enum Step {
    /// Replies to a call of this function.
    Call(u8, Vec<u8>),
    /// Interrupts the reply after its first bytes, then sends the second message.
    Break(u8, Vec<u8>, Vec<u8>),
}

type Log = Arc<Mutex<Vec<Vec<u8>>>>;

thread_local! {
    /// The mock server of the running test.
    static MACHINE: Cell<Machine> = const { Cell::new(UNIVERSAL) };
    /// Behaves like a 21c server instead of 11.2: field version 16, protocol version 318 with 32-bit
    /// packet lengths, and long values in chunks of more than 255 bytes.
    static MODERN: Cell<bool> = const { Cell::new(false) };
}

/// A kind of server, and what the client asks it for.
#[derive(Clone, Copy)]
struct Machine {
    ask: Encoding,
    /// Codes that the server answers with for types 25 to 33: UB2, UB4, SB1, SB2, SB4, SWORD, UWORD and pointers.
    codes: [u16; 9],
    /// What these codes mean.
    reps: Representations,
}

const NONE: Representations = Representations { sb1: false, ub2: None, sb2: None, ub4: None, sb4: None, pointer: None };
const fn reps(two: ByteOrder, four: ByteOrder, pointer: Option<u8>) -> Representations {
    Representations { sb1: true, ub2: Some(two), sb2: Some(two), ub4: Some(four), sb4: Some(four), pointer }
}

const UNIVERSAL: Machine = Machine { ask: Encoding::Universal, codes: [1; 9], reps: NONE };
const NATIVE: Machine = Machine { ask: Encoding::Native, codes: [24, 25, 10, 22, 23, 23, 25, 12, 12], reps: reps(ByteOrder::Little, ByteOrder::Little, Some(8)) };
const DECLINED: Machine = Machine { ask: Encoding::Native, ..UNIVERSAL };
/// Integers like the client's, pointers of 32 bits.
const X86: Machine = Machine { ask: Encoding::Native, codes: [24, 25, 10, 22, 23, 23, 25, 1, 1], reps: reps(ByteOrder::Little, ByteOrder::Little, None) };
const SPARC: Machine = Machine { ask: Encoding::Any, codes: [28, 29, 10, 26, 27, 27, 29, 12, 12], reps: reps(ByteOrder::Big, ByteOrder::Big, Some(8)) };
const POWER32: Machine = Machine {
    ask: Encoding::Fixed(Layout { order: ByteOrder::Big, pointer: 4 }),
    codes: [28, 29, 10, 26, 27, 27, 29, 10, 10],
    reps: reps(ByteOrder::Big, ByteOrder::Big, Some(4)),
};
const PDP11: Machine = Machine { ask: Encoding::Any, codes: [24, 31, 10, 22, 30, 30, 31, 11, 11], reps: reps(ByteOrder::Little, ByteOrder::Middle, Some(2)) };
/// Only integers of two bytes and pointers in common.
const MIXED: Machine = Machine { ask: Encoding::Native, codes: [24, 1, 1, 22, 1, 1, 1, 12, 12], reps: Representations { ub2: Some(ByteOrder::Little), sb2: Some(ByteOrder::Little), pointer: Some(8), ..NONE } };

fn wire() -> Wire {
    Wire { reps: MACHINE.get().reps, big_chunks: MODERN.get() }
}
fn writer() -> Writer {
    Writer::with(wire())
}
fn read_one(s: &mut TcpStream) -> std::io::Result<Packet> {
    if MODERN.get() { read_large_packet(s) } else { read_packet(s) }
}
fn encode_one(kind: u8, body: &[u8]) -> Vec<u8> {
    if MODERN.get() { encode_large_packet(kind, 0, body) } else { encode_packet(kind, 0, body) }
}

/// Makes a test of each function for each machine.
macro_rules! on_every_machine {
    ($($name:ident)*) => {
        on_every_machine! { @universal UNIVERSAL $($name)* }
        on_every_machine! { @native NATIVE $($name)* }
        on_every_machine! { @declined DECLINED $($name)* }
        on_every_machine! { @x86 X86 $($name)* }
        on_every_machine! { @sparc SPARC $($name)* }
        on_every_machine! { @power32 POWER32 $($name)* }
        on_every_machine! { @pdp11 PDP11 $($name)* }
        on_every_machine! { @mixed MIXED $($name)* }
    };
    (@$module:ident $machine:ident $($name:ident)*) => {
        mod $module {
            $(#[test] fn $name() { super::MACHINE.set(super::$machine); super::$name() })*
        }
    };
}

fn read_message(s: &mut TcpStream) -> Option<Vec<u8>> {
    let mut m = vec![];
    loop {
        let p = read_one(s).ok()?;
        assert_eq!(p.kind, packet::DATA);
        // End-of-file flag.
        if p.body[1] & 0x40 != 0 {
            return None;
        }
        m.extend_from_slice(&p.body[2..]);
        if p.body.len() + 8 < SDU {
            return Some(m);
        }
    }
}

fn send(s: &mut TcpStream, m: &[u8]) {
    for part in m.chunks(SDU - 10) {
        s.write_all(&encode_one(packet::DATA, &[&[0, 0], part].concat())).unwrap();
    }
}

fn is_call(m: &[u8], op: u8) -> bool {
    m.starts_with(&[3, op]) || m.first() == Some(&17) && m.windows(2).any(|w| w == [3, op])
}

/// The end-of-call message.
fn end(code: u32, rows: u64, cursor: u16, transaction: bool, text: &str) -> Vec<u8> {
    let mut w = writer();
    w.u8(4).ub4(transaction as u32 * 2).ub2(0).ub4(rows as u32).ub2(code as u16).ub2(0).ub2(0).ub2(cursor).ub2(if code == 942 { 14 } else { 0 });
    w.raw(&[0; 6]);
    w.ub4(0).ub2(0).u8(0).ub4(0).ub2(0);
    w.sb4(0).u8(0).u8(0).ub2(0).ub4(0).ub2(0).ub4(0).ub4(0).ub4(0);
    if MODERN.get() {
        w.ub4(code).ub8(rows).ub4(0).ub4(0);
    }
    if code != 0 {
        w.clr(text.as_bytes());
    }
    w.buf
}

fn ok() -> Vec<u8> {
    end(0, 0, 0, false, "")
}

fn auth_reply(kv: &[(&str, &[u8], u32)]) -> Vec<u8> {
    let mut w = writer();
    w.u8(8).ub2(kv.len() as u16);
    for (k, v, f) in kv {
        w.key_value(k.as_bytes(), v, *f);
    }
    w.raw(&ok());
    w.buf
}

/// Extracts a value from the key/value list of an authentication request.
fn auth_value(m: &[u8], key: &str) -> Vec<u8> {
    let at = m.windows(key.len()).position(|w| w == key.as_bytes()).unwrap_or_else(|| panic!("no {key}"));
    Encoded(Slice(&m[at + key.len()..]), wire()).dalc().unwrap()
}

fn serve(mut s: TcpStream, verifier: u32, mut script: VecDeque<Step>, log: Log) {
    // A stuck conversation fails instead of hanging the suite.
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    assert_eq!(read_packet(&mut s).unwrap().kind, packet::CONNECT);
    let mut b = vec![];
    let modern = MODERN.get();
    for v in [if modern { 318u16 } else { 314 }, 1, SDU as u16, 32767, 1, 0, 24, 0x400] {
        b.extend_from_slice(&v.to_be_bytes());
    }
    if modern {
        b.extend([0; 8]);
        b.extend([SDU as u32, 1 << 20].iter().flat_map(|v| v.to_be_bytes()));
    }
    s.write_all(&encode_packet(packet::ACCEPT, 0, &b)).unwrap();

    let mut compile = [0; 40];
    compile[7] = 6;
    compile[15] = 1;
    compile[27] = 1;
    if modern {
        compile[7] = 16;
        compile[37] = 0x30;
    }
    assert_eq!(read_message(&mut s).unwrap()[0], 1);
    send(&mut s, &server_protocol_reply(&compile, &[2, 0]));
    assert_eq!(read_message(&mut s).unwrap()[0], 2);
    let mut w = writer();
    w.u8(2);
    for (t, rep) in (25u16..).zip(MACHINE.get().codes) {
        w.u16be(t).u16be(t).u16be(rep).u16be(0);
    }
    send(&mut s, &w.u16be(0).buf);

    let c = auth::server::challenge(verifier, "SCOTT", "tiger");
    let m = read_message(&mut s).unwrap();
    assert!(is_call(&m, 118));
    let (vgen, sder) = (c.vgen_count.to_string(), c.sder_count.to_string());
    send(
        &mut s,
        &auth_reply(&[
            ("AUTH_SESSKEY", &c.session_key, 0),
            ("AUTH_VFR_DATA", &c.verifier_data, verifier),
            ("AUTH_PBKDF2_CSK_SALT", &c.csk_salt, 0),
            ("AUTH_PBKDF2_VGEN_COUNT", vgen.as_bytes(), 0),
            ("AUTH_PBKDF2_SDER_COUNT", sder.as_bytes(), 0),
        ]),
    );
    let Some(m) = read_message(&mut s) else { return };
    assert!(is_call(&m, 115));
    let accepted = auth::server::accept(&c, "SCOTT", "tiger", &auth_value(&m, "AUTH_SESSKEY"), &auth_value(&m, "AUTH_PASSWORD"));
    match accepted {
        Ok((p, proof)) if p == "tiger" => send(&mut s, &auth_reply(&[("AUTH_SVR_RESPONSE", proof.as_bytes(), 0), ("AUTH_VERSION_NO", b"186647552", 0), ("AUTH_SESSION_ID", b"77", 0), ("AUTH_SERIAL_NUM", b"5", 0)])),
        _ => return send(&mut s, &end(1017, 0, 0, false, "ORA-01017: invalid username/password; logon denied\n")),
    }

    while let Some(m) = read_message(&mut s) {
        // Housekeeping needs no script.
        if is_call(&m, 9) {
            log.lock().unwrap().push(m);
            send(&mut s, &ok());
            break;
        }
        let step = script.pop_front().unwrap_or_else(|| panic!("unexpected request {:02x?}", &m[..m.len().min(40)]));
        match step {
            Step::Call(op, reply) => {
                assert!(is_call(&m, op), "expected function {op}, got {:02x?}", &m[..m.len().min(40)]);
                log.lock().unwrap().push(m);
                send(&mut s, &reply);
            }
            Step::Break(op, partial, reply) => {
                assert!(is_call(&m, op));
                send(&mut s, &partial);
                s.write_all(&encode_one(packet::MARKER, &[1, 0, 1])).unwrap();
                s.write_all(&encode_one(packet::MARKER, &[1, 0, 2])).unwrap();
                let p = read_one(&mut s).unwrap();
                assert_eq!((p.kind, &p.body[..]), (packet::MARKER, &[1, 0, 2][..]));
                send(&mut s, &reply);
            }
        }
    }
    assert!(script.is_empty(), "{} steps were not used", script.len());
}

struct Mock {
    config: Config,
    log: Log,
    threads: Vec<JoinHandle<()>>,
}

impl Mock {
    /// One script per expected connection.
    fn new(verifier: u32, scripts: Vec<Vec<Step>>) -> Mock {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut config = Config::new("scott", "tiger", &format!("//127.0.0.1:{}/svc", l.local_addr().unwrap().port()));
        config.call_timeout = Some(Duration::from_secs(10));
        let (machine, modern) = (MACHINE.get(), MODERN.get());
        config.encoding = machine.ask;
        let log = Log::default();
        let count = scripts.len();
        let scripts = Arc::new(Mutex::new(scripts.into_iter()));
        let threads = (0..count)
            .map(|_| {
                let (l, log, scripts) = (l.try_clone().unwrap(), log.clone(), scripts.clone());
                std::thread::spawn(move || {
                    MACHINE.set(machine);
                    MODERN.set(modern);
                    // The lock gives the first connection the first script.
                    let (stream, script) = {
                        let mut scripts = scripts.lock().unwrap();
                        (l.accept().unwrap().0, scripts.next().unwrap())
                    };
                    serve(stream, verifier, script.into(), log)
                })
            })
            .collect();
        Mock { config, log, threads }
    }
    fn connect(script: Vec<Step>) -> (Mock, Connection) {
        let m = Mock::new(0x1b25, vec![script]);
        let c = m.config.connect().unwrap();
        assert_eq!(c.representations().unwrap(), MACHINE.get().reps);
        (m, c)
    }
    fn request(&self, i: usize) -> Vec<u8> {
        self.log.lock().unwrap()[i].clone()
    }
    /// Fails if a server thread saw anything unexpected.
    fn finish(self) {
        self.threads.into_iter().for_each(|t| t.join().unwrap());
    }
}

fn oac(w: &mut Writer, dty: u8, size: u32, form: u8) {
    w.u8(dty).u8(3).u8(0).u8(0).ub4(size).ub4(0);
    if MODERN.get() { w.ub8(0) } else { w.ub4(0) };
    w.ub4(0).ub2(0).ub2(if form == 0 { 0 } else { 873 }).u8(form).ub4(size);
    if MODERN.get() {
        w.ub4(0);
    }
}

fn describe(columns: &[(&str, u8, u32, u8)]) -> Vec<u8> {
    [vec![16, 0], describe_body(columns)].concat()
}

fn describe_body(columns: &[(&str, u8, u32, u8)]) -> Vec<u8> {
    let mut w = writer();
    w.ub4(100).ub4(columns.len() as u32).u8(0);
    for (name, dty, size, form) in columns {
        oac(&mut w, *dty, *size, *form);
        w.u8(1).u8(0).dalc(name.as_bytes()).dalc(&[]).dalc(&[]).ub2(0).ub4(0);
    }
    w.dalc(&[]).ub4(0).ub4(0).ub4(0).ub4(0).dalc(&[]);
    w.buf
}

fn row_header(kind: u8) -> Vec<u8> {
    writer().u8(kind).u8(0).ub2(0).ub4(0).ub4(0).ub2(0).dalc(&[]).dalc(&[]).buf.clone()
}

fn row(values: &[&[u8]]) -> Vec<u8> {
    let mut w = writer();
    w.u8(7);
    values.iter().for_each(|v| {
        w.clr(v);
    });
    w.buf
}

fn num(n: i64) -> Vec<u8> {
    Number::from(n).as_wire().to_vec()
}

const EXECUTE: u8 = 94;

fn logon_with_every_verifier() {
    for v in [2361, 0x1b25, 0xb152, 0x4815] {
        let m = Mock::new(v, vec![vec![]]);
        let c = m.config.connect().unwrap_or_else(|e| panic!("verifier {v:#x}: {e}"));
        assert_eq!(c.server_version(), [11, 2, 0, 4, 0]);
        assert_eq!(c.session_id(), Some((77, 5)));
        assert_eq!(c.protocol_version(), if MODERN.get() { 16 } else { 6 });
        drop(c);
        m.finish();
    }
}

fn wrong_password_is_reported() {
    let mut m = Mock::new(0x1b25, vec![vec![]]);
    m.config.password = "lion".into();
    assert_eq!(m.config.connect().unwrap_err().code(), Some(1017));
    m.finish();
}

fn query_with_compressed_rows_and_several_fetches() {
    let cols = [("ENAME", 1, 10, 1), ("SAL", 2, 22, 0)];
    let first = [describe(&cols), end(0, 0, 5, false, "")].concat();
    let fetch1 = [
        row_header(6),
        row(&[b"KING", &num(5000)]),
        // Only column 2 is sent; the name repeats.
        writer().u8(21).ub2(1).u8(0b10).buf.clone(),
        row(&[&num(-7)]),
        end(0, 2, 5, false, ""),
    ]
    .concat();
    let fetch2 = [row_header(6), row(&["Žižka".as_bytes(), b""]), end(1403, 3, 5, false, "ORA-01403: no data found")].concat();
    let (m, c) = Mock::connect(vec![Step::Call(EXECUTE, first), Step::Call(EXECUTE, fetch1), Step::Call(5, fetch2)]);
    let rows = c.query("select ename, sal from emp where deptno = :1", &[&10]).unwrap();
    let got: Vec<(String, Option<i64>)> = rows.map(|r| r.map(|r| (r.get("ename").unwrap(), r.get(1).unwrap()))).collect::<Result<_, _>>().unwrap();
    assert_eq!(got, [("KING".into(), Some(5000)), ("KING".into(), Some(-7)), ("Žižka".into(), None)]);
    assert!(String::from_utf8_lossy(&m.request(0)).contains("deptno = :1"));
    drop(c);
    m.finish();
}

fn errors_carry_position_and_leave_the_connection_usable() {
    let (m, c) = Mock::connect(vec![
        Step::Call(EXECUTE, end(942, 0, 0, false, "ORA-00942: table or view does not exist\n")),
        Step::Call(147, ok()),
    ]);
    match c.query("select * from nowhere", &()) {
        Err(Error::Db(e)) => assert_eq!((e.code, e.offset), (942, 14)),
        r => panic!("{:?}", r.map(|_| ())),
    }
    c.ping().unwrap();
    drop(c);
    m.finish();
}

fn dml_counts_rows_and_open_work_is_rolled_back_on_drop() {
    let (m, c) = Mock::connect(vec![Step::Call(EXECUTE, end(0, 3, 2, true, "")), Step::Call(15, ok())]);
    assert_eq!(c.execute("update emp set sal = sal * 2 where deptno = :1", &[&20]).unwrap().rows, 3);
    assert!(c.in_transaction());
    drop(c);
    m.finish();
}

fn commit_ends_the_transaction() {
    let (m, c) = Mock::connect(vec![Step::Call(EXECUTE, end(0, 1, 2, true, "")), Step::Call(14, ok())]);
    c.execute("delete from emp", &()).unwrap();
    c.commit().unwrap();
    assert!(!c.in_transaction());
    drop(c);
    m.finish();
}

fn plsql_out_parameters() {
    let reply = [row_header(11), vec![32, 16], writer().u8(7).clr(b"hello").ub2(0).buf.clone(), end(0, 1, 3, false, "")].concat();
    let (m, c) = Mock::connect(vec![Step::Call(EXECUTE, reply)]);
    let r = c.execute("begin p(:a, :b); end;", &(1, Bind::out_sized(SqlType::Varchar, 100))).unwrap();
    assert_eq!(r.out::<String>(1).unwrap(), "hello");
    drop(c);
    m.finish();
}

fn a_break_inside_a_reply_recovers() {
    let partial = [describe(&[("X", 2, 22, 0)]), row_header(6), vec![7, 5]].concat();
    let (m, c) = Mock::connect(vec![
        Step::Break(EXECUTE, partial, end(1013, 0, 0, false, "ORA-01013: user requested cancel of current operation\n")),
        Step::Call(147, ok()),
    ]);
    assert_eq!(c.query("select x from t", &()).map(|_| ()).unwrap_err().code(), Some(1013));
    c.ping().unwrap();
    drop(c);
    m.finish();
}

fn a_lost_server_is_fatal() {
    let (m, c) = Mock::connect(vec![Step::Call(147, end(3113, 0, 0, false, "ORA-03113: end-of-file on communication channel\n"))]);
    assert!(c.ping().unwrap_err().is_fatal());
    assert!(!c.is_alive());
    assert_eq!(c.ping().unwrap_err().code(), Some(3114));
    drop(c);
    m.finish();
}

fn two_phase_commit() {
    let context = writer().u8(8).ub4(0).ub2(4).raw(&[1, 2, 3, 4]).buf.clone();
    let state = |s: u32| [writer().u8(8).ub4(s).buf.clone(), ok()].concat();
    let (m, c) = Mock::connect(vec![
        Step::Call(103, [context.clone(), ok()].concat()),
        Step::Call(103, [context, ok()].concat()),
        Step::Call(104, state(1)),
        Step::Call(104, state(5)),
        Step::Call(104, state(4)),
    ]);
    let x = Xid::new(99, *b"global", *b"branch").unwrap();
    c.xa_start(&x, XaStart::New, XaOptions::default()).unwrap();
    c.xa_end(&x, false).unwrap();
    assert_eq!(c.xa_prepare(&x).unwrap(), Prepared::Ready);
    c.xa_commit(&x, false).unwrap();
    assert_eq!(c.xa_prepare(&x).unwrap(), Prepared::ReadOnly);
    // Detaching presents the context the server handed out.
    let r = m.request(1);
    assert!(r.windows(4 + 12).any(|w| w == b"\x01\x02\x03\x04globalbranch"));
    drop(c);
    m.finish();
}

fn queues() {
    let mut w = writer();
    w.u8(8).ub2(1);
    w.sb4(2).sb4(0).sb4(-1).dalc(b"cor").sb4(1).dalc(&[]).sb4(0);
    w.dalc(&[120, 113, 8, 13, 7, 1, 1]).dalc(&[]);
    w.sb4(0).u8(0).ub4(0).ub4(0).ub4(0).ub4(0);
    w.ub2(0); // recipients
    w.dalc(&[]).dalc(&[]).dalc(&[]).ub2(0).ub4(9).ub2(0); // type header, 4 + 5 bytes
    w.clr(b"\0\0\0\x05hello").raw(&[7; 16]).raw(&ok());
    let enqueued = [writer().u8(8).raw(&[9; 16]).ub2(0).buf.clone(), ok()].concat();
    let (m, c) = Mock::connect(vec![
        Step::Call(121, enqueued),
        Step::Call(122, w.buf),
        Step::Call(122, end(25228, 0, 0, false, "ORA-25228: timeout\n")),
        Step::Call(126, end(25254, 0, 0, false, "ORA-25254: time-out in LISTEN\n")),
    ]);
    let q = c.raw_queue("SCOTT.Q");
    assert_eq!(q.enqueue(&Message::new(&b"hello"[..]), &EnqueueOptions::default()).unwrap(), [9; 16]);
    let got = q.dequeue(&DequeueOptions::no_wait()).unwrap().unwrap();
    assert_eq!((got.raw(), got.priority, got.correlation.as_str(), got.attempts), (Some(&b"hello"[..]), 2, "cor", 1));
    assert_eq!((got.id.as_slice(), got.enqueue_time.unwrap().year), (&[7; 16][..], 2013));
    assert!(q.dequeue(&DequeueOptions::no_wait()).unwrap().is_none());
    assert!(c.listen(&[Default::default()], Some(1)).unwrap().is_none());
    drop((q, c));
    m.finish();
}

fn direct_path_load() {
    let mut w = writer();
    w.u8(8).ub2(2);
    for (name, dty, size, form) in [("ID", 2, 22, 0), ("NAME", 1, 5, 1)] {
        oac(&mut w, dty, size, form);
        w.u8((name == "NAME") as u8).u8(0).dalc(name.as_bytes()).dalc(&[]).dalc(&[]).ub2(0).ub4(0);
    }
    w.ub2(0).ub2(4).ub4(0).ub4(0).ub4(0).ub4(17).raw(&ok());
    let done = || [writer().u8(8).ub2(0).buf.clone(), ok()].concat();
    let (m, c) = Mock::connect(vec![Step::Call(128, w.buf), Step::Call(129, done()), Step::Call(130, done()), Step::Call(14, ok())]);
    let mut l = c.direct_load("T", &["ID", "NAME"], &DirectOptions::default()).unwrap();
    l.row(&[&1, &"one"]).unwrap();
    l.row(&[&2, &None::<&str>]).unwrap();
    assert!(l.row(&[&None::<i32>, &"x"]).is_err(), "ID is NOT NULL");
    assert!(l.row(&[&3, &"toolong"]).is_err());
    assert_eq!(l.finish().unwrap(), 2);
    c.commit().unwrap();
    let sent = m.request(1);
    assert!(sent.ends_with(&[0x1c, 0, 11, 2, 2, 0xc1, 2, 3, b'o', b'n', b'e', 0x1c, 0, 8, 2, 2, 0xc1, 3, 0xff]), "{sent:02x?}");
    drop(c);
    m.finish();
}

fn an_abandoned_direct_load_aborts() {
    let w = writer().u8(8).ub2(0).ub2(0).ub2(4).ub4(0).ub4(0).ub4(0).ub4(17).raw(&ok()).buf.clone();
    let (m, c) = Mock::connect(vec![Step::Call(128, w), Step::Call(130, [writer().u8(8).ub2(0).buf.clone(), ok()].concat())]);
    drop(c.direct_load("T", &[], &DirectOptions::default()).unwrap());
    // Operation 1 on cursor 17.
    let args = writer().ub4(1).ub4(17).buf.clone();
    assert!(m.request(1).windows(args.len()).any(|w| w == args));
    drop(c);
    m.finish();
}

fn pool_reuses_limits_and_tags_sessions() {
    let m = Mock::new(0x1b25, vec![vec![Step::Call(EXECUTE, end(0, 1, 2, true, "")), Step::Call(15, ok())], vec![]]);
    let mut p = PoolConfig::new(m.config.clone(), 1, 2);
    p.when_busy = WhenBusy::Fail;
    let p = p.build().unwrap();
    assert_eq!((p.status().open, p.status().busy), (1, 0));
    let mut a = p.get().unwrap();
    a.execute("delete from t", &()).unwrap();
    a.set_tag("blue");
    let b = p.get().unwrap();
    assert!(p.get().is_err());
    drop(a); // rolls back
    drop(b);
    let blue = p.get_with(&oraclient::pool::Acquire { tag: "blue".into(), ..Default::default() }).unwrap();
    assert_eq!(blue.tag(), "blue");
    assert!(!blue.in_transaction());
    p.close();
    assert!(p.get().is_err());
    drop(blue);
    assert_eq!(p.status().open, 0);
    m.finish();
}

fn large_messages_span_packets_both_ways() {
    let big: String = "αβγ".repeat(20_000);
    let cols = [("C", 1, 4000, 1)];
    let wide = "x".repeat(4000);
    let first = [describe(&cols), end(0, 0, 5, false, "")].concat();
    let mut rows = row_header(6);
    for _ in 0..50 {
        rows.extend(row(&[wide.as_bytes()]));
    }
    rows.extend(end(1403, 50, 5, false, "ORA-01403"));
    let (m, c) = Mock::connect(vec![Step::Call(EXECUTE, end(0, 1, 1, false, "")), Step::Call(EXECUTE, first), Step::Call(EXECUTE, rows)]);
    c.execute("insert into t values (:1)", &[&big]).unwrap();
    let got: Vec<Value> = c.query("select c from t", &()).unwrap().map(|r| r.unwrap().get(0).unwrap()).collect();
    assert_eq!(got, vec![Value::Text(wide); 50]);
    assert!(m.request(0).len() > big.len());
    drop(c);
    m.finish();
}

fn lob_prefetch_then_server_reads() {
    let mut locator = vec![0u8; 40];
    locator[1] = 38;
    let cell = |size: u64, text: &str| writer().ub4(40).ub8(size).ub4(8132).u8(0).u8(1).clr(text.as_bytes()).clr(&locator).buf.clone();
    let first = [describe(&[("DOC", 112, 4000, 1)]), end(0, 0, 5, false, "")].concat();
    let rows = [row_header(6), vec![7], cell(3, "abc"), vec![7], cell(6, "abc"), end(1403, 2, 5, false, "ORA-01403")].concat();
    let tail = [writer().u8(14).clr(b"abcdef").u8(8).raw(&locator).ub8(6).buf.clone(), ok()].concat();
    let (m, c) = Mock::connect(vec![Step::Call(EXECUTE, first), Step::Call(EXECUTE, rows), Step::Call(96, tail)]);
    let got: Vec<String> = c.query("select doc from t", &()).unwrap().map(|r| r.unwrap().get(0).unwrap()).collect();
    assert_eq!(got, ["abc", "abcdef"]);
    drop(c);
    m.finish();
}

/// JSON in a row and as a bind, with a value that needs several chunks.
fn json_type() {
    MODERN.set(true);
    let v = Json::object([("k", Json::from("é".repeat(40_000))), ("n", Json::from(vec![1, 2]))]);
    let image = v.to_oson().unwrap();
    let mut locator = [0u8; 40];
    locator[1] = 38;
    let first = [describe(&[("J", 119, 4000, 0)]), end(0, 0, 5, false, "")].concat();
    let cell = writer().u8(7).ub4(40).ub8(image.len() as u64).ub4(8060).clr(&image).clr(&locator).buf.clone();
    let rows = [row_header(6), cell, writer().u8(7).ub4(0).buf.clone(), end(1403, 2, 5, false, "ORA-01403")].concat();
    let (m, c) = Mock::connect(vec![Step::Call(EXECUTE, first), Step::Call(EXECUTE, rows), Step::Call(EXECUTE, end(0, 1, 6, false, ""))]);
    assert_eq!(c.protocol_version(), 16);
    let got: Vec<Option<Json>> = c.query("select j from t", &()).unwrap().map(|r| r.unwrap().get(0).unwrap()).collect();
    assert_eq!(got, [Some(v.clone()), None]);
    c.execute("insert into t values (:1)", &[&v]).unwrap();
    // The value follows a locator with its length.
    let sent = writer().clr(&image).buf.clone();
    let at = m.request(2).windows(sent.len()).position(|w| w == sent).expect("image");
    let r = m.request(2);
    assert_eq!(r[at - 40..at - 30], [0, 38, 0, 4, 0x61, 8, 0, 0, 0, 1]);
    assert_eq!(r[at - 30..at - 22], (image.len() as u64).to_be_bytes());
    drop(c);
    m.finish();
}

fn implicit_results() {
    MODERN.set(true);
    let mut w = writer();
    w.u8(27).ub4(2);
    for (name, id) in [("A", 7), ("B", 8)] {
        w.ub2(0).raw(&describe_body(&[(name, 2, 22, 0)])).ub4(id);
    }
    let rows = |n| [row_header(6), row(&[&num(n)]), end(1403, 1, 7, false, "ORA-01403")].concat();
    let (m, c) = Mock::connect(vec![Step::Call(EXECUTE, [w.buf.clone(), end(0, 1, 3, false, "")].concat()), Step::Call(EXECUTE, rows(1)), Step::Call(EXECUTE, rows(2))]);
    let r = c.execute("begin p; end;", &()).unwrap();
    assert_eq!(r.results.len(), 2);
    let got: Vec<i32> = r.results.iter().flat_map(|c| c.rows()).map(|r| r.unwrap().get(0).unwrap()).collect();
    assert_eq!(got, [1, 2]);
    drop((r, c));
    m.finish();
}

fn booleans() {
    MODERN.set(true);
    let value = |b: &[u8], ind| writer().raw(b).ub2(ind).buf.clone();
    let reply = [row_header(11), vec![32, 16, 16], vec![7], value(&[2, 1, 1], 0), value(&[0xfd, 1], 0xffff), end(0, 1, 3, false, "")].concat();
    let (m, c) = Mock::connect(vec![Step::Call(EXECUTE, reply)]);
    let r = c.execute("begin p(:1, :2, :3); end;", &(Bind::typed(false, SqlType::Boolean), Bind::out(SqlType::Boolean), Bind::out(SqlType::Boolean))).unwrap();
    assert_eq!((r.out::<Option<bool>>(1).unwrap(), r.out::<Option<bool>>(2).unwrap()), (Some(true), None));
    assert!(m.request(0).ends_with(&[7, 1, 0, 0xfd, 1, 0xfd, 1]) || m.request(0).ends_with(&[7, 1, 0]), "{:02x?}", &m.request(0)[m.request(0).len() - 12..]);
    drop(c);
    m.finish();
}

/// The conversations that also have to work with a newer server.
fn modern_server() {
    MODERN.set(true);
    logon_with_every_verifier();
    wrong_password_is_reported();
    query_with_compressed_rows_and_several_fetches();
    a_break_inside_a_reply_recovers();
    large_messages_span_packets_both_ways();
}

on_every_machine! {
    json_type
    implicit_results
    booleans
    modern_server
    logon_with_every_verifier
    wrong_password_is_reported
    query_with_compressed_rows_and_several_fetches
    errors_carry_position_and_leave_the_connection_usable
    dml_counts_rows_and_open_work_is_rolled_back_on_drop
    commit_ends_the_transaction
    plsql_out_parameters
    a_break_inside_a_reply_recovers
    a_lost_server_is_fatal
    two_phase_commit
    queues
    direct_path_load
    an_abandoned_direct_load_aborts
    pool_reuses_limits_and_tags_sessions
    large_messages_span_packets_both_ways
    lob_prefetch_then_server_reads
}
