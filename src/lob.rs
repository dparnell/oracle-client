//! Large objects: CLOB, NCLOB, BLOB, BFILE and temporary LOBs.
//!
//! Offsets are zero-based. For character LOBs, offsets and lengths count UTF-16 code units, as the
//! server does.
use crate::connection::Connection;
use crate::error::{Error, Result};
use crate::rpc::{msg, op};
use crate::ttc::caps::{AL16UTF16, AL32UTF8};
use crate::ttc::charset::{decode_text, encode_text};
use crate::ttc::codec::{Encoded, Read as _, Slice, Wire, Writer};
use crate::types::value::SqlType;
use std::fmt;
use std::sync::{Arc, Mutex};

mod code {
    pub const LENGTH: i64 = 0x1;
    pub const READ: i64 = 0x2;
    pub const COPY: i64 = 0x4;
    pub const ERASE: i64 = 0x8;
    pub const TRIM: i64 = 0x20;
    pub const WRITE: i64 = 0x40;
    pub const APPEND: i64 = 0x80;
    pub const FILE_OPEN: i64 = 0x100;
    pub const CREATE_TEMP: i64 = 0x110;
    pub const FREE_TEMP: i64 = 0x111;
    pub const FILE_CLOSE: i64 = 0x200;
    pub const FILE_IS_OPEN: i64 = 0x400;
    pub const FILE_EXISTS: i64 = 0x800;
    pub const LOAD_FILE: i64 = 0x2000;
    pub const WRITE_APPEND: i64 = 0x2_0000;
    pub const CHUNK_SIZE: i64 = 0x4000;
    pub const OPEN: i64 = 0x8000;
    pub const CLOSE: i64 = 0x1_0000;
    pub const IS_OPEN: i64 = 0x1_1000;
    pub const STORAGE_LIMIT: i64 = 0x4_0000;
    pub const ARRAY: i64 = 0x8_0000;
}

/// Largest piece moved per round trip by the whole-LOB helpers.
const PIECE: u64 = 1 << 20;

struct State {
    locator: Vec<u8>,
    size: Option<u64>,
    chunk: u32,
    /// Leading content delivered with the row, and its character set.
    prefetched: Option<(Vec<u8>, u16)>,
}

struct Inner {
    conn: Connection,
    dty: u8,
    form: u8,
    state: Mutex<State>,
}

/// A LOB locator. Clones refer to the same LOB.
#[derive(Clone)]
pub struct Lob(Arc<Inner>);

fn is_temporary(l: &[u8]) -> bool {
    l.get(7).is_some_and(|b| b & 1 != 0) || l.get(4).is_some_and(|b| b & 0x40 != 0)
}

impl Drop for Inner {
    fn drop(&mut self) {
        let l = std::mem::take(&mut self.state.get_mut().unwrap_or_else(|e| e.into_inner()).locator);
        if is_temporary(&l) {
            self.conn.discard_temp_lob(l);
        }
    }
}

/// Arguments of one LOB call.
#[derive(Default)]
struct Call<'a> {
    code: i64,
    offset: u64,
    dest_offset: u64,
    dest_len: i64,
    /// Source of an operation between two LOBs; the LOB called is then the destination.
    source: Option<Vec<u8>>,
    amount: Option<i64>,
    charset: Option<u16>,
    flag: bool,
    scn: Option<u32>,
    data: Option<&'a [u8]>,
}

#[derive(Default)]
struct Answer {
    amount: u64,
    flag: bool,
    data: Vec<u8>,
}

fn call(conn: &Connection, locator: &mut Vec<u8>, a: Call) -> Result<Answer> {
    let mut c = conn.lock()?;
    let mut b = c.builder(op::LOB)?.int("lobops", a.code);
    let first = a.source.as_ref().unwrap_or(locator);
    b = b.data("lobsrc", first.clone()).int("lobslen", first.len() as i64);
    b = if a.source.is_some() { b.data("lobdst", locator.clone()).int("lobdlen", locator.len() as i64) } else { b.int("lobdlen", a.dest_len) };
    let wide = c.ver >= 3;
    // Before 10g, text in UTF-16 travels as a list of numbers.
    let units = !wide && first.get(6).is_some_and(|b| b & 0x80 != 0);
    if wide {
        b = b.int("lobsoff", a.offset as i64).int("lobdoff", a.dest_offset as i64);
    } else {
        b = b.int("lobsoff_oldub4", a.offset as i64).int("lobdoff_oldub4", a.dest_offset as i64);
    }
    if let Some(n) = a.amount {
        b = if wide { b.data("lobamt", Writer::new().sint(n).buf.clone()) } else { b.data("lobamt_oldub4", c.writer().ub4(n as u32).buf.clone()) };
    }
    if let Some(cs) = a.charset {
        b = b.data("lobchr", c.writer().ub2(cs).buf.clone());
    }
    if a.flag {
        b = b.out("lobnull");
    }
    if let Some(s) = a.scn {
        b = b.ub4s("lobscn", "lobscnl", &[s]);
    }
    let mut w = c.writer();
    b.encode(&mut w)?;
    if let Some(d) = a.data {
        w.u8(msg::LOB_DATA);
        if units { write_units(&mut w, d) } else { write_data(&mut w, d) }
    }
    let mut out = Answer::default();
    let end = c.rpc(op::LOB, &w.buf, &mut |c, m| {
        let r = &mut c.net;
        match m {
            msg::LOB_DATA if units => {
                let (d, wire) = (r.clr()?, r.wire());
                out.data.append(&mut read_units(&d, wire)?);
            }
            msg::LOB_DATA => out.data.append(&mut r.clr()?),
            msg::PARAMETER => {
                if let Some(s) = &a.source {
                    r.bytes(s.len())?;
                }
                r.fill(locator)?;
                if a.charset.is_some() {
                    r.ub2()?;
                }
                if a.flag {
                    out.flag = r.sb1()? != 0;
                }
                if a.amount.is_some() {
                    out.amount = if wide { r.ub8()? } else { r.ub4()? as u64 };
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    if !matches!(end.code, 0 | 1403) {
        return Err(end.error());
    }
    Ok(out)
}

/// LOB content uses 252-byte chunks rather than the 64-byte chunks of ordinary values.
fn write_data(w: &mut Writer, d: &[u8]) {
    if d.len() <= 252 {
        w.u8(d.len() as u8).raw(d);
        return;
    }
    if w.wire().big_chunks {
        w.clr(d);
        return;
    }
    w.u8(0xfe);
    for c in d.chunks(252) {
        w.u8(c.len() as u8).raw(c);
    }
    w.u8(0);
}

/// Writes text in big-endian UTF-16 as numbers of type UB2.
fn write_units(w: &mut Writer, d: &[u8]) {
    let encode = |c: &[u8]| {
        let mut n = Writer::with(w.wire());
        c.chunks_exact(2).for_each(|u| {
            n.ub2(u16::from_be_bytes([u[0], u[1]]));
        });
        n.buf
    };
    // A number takes up to three bytes.
    let chunks: Vec<Vec<u8>> = d.chunks(84 * 2).map(encode).collect();
    if let [c] = &chunks[..] {
        w.u8(c.len() as u8).raw(c);
        return;
    }
    w.u8(0xfe);
    for c in &chunks {
        w.u8(c.len() as u8).raw(c);
    }
    w.u8(0);
}

fn read_units(d: &[u8], wire: Wire) -> Result<Vec<u8>> {
    let mut r = Encoded(Slice(d), wire);
    let mut out = Vec::with_capacity(d.len());
    while !r.0.0.is_empty() {
        out.extend_from_slice(&r.ub2()?.to_be_bytes());
    }
    Ok(out)
}

/// Encodes the piggybacks that free temporary LOBs.
pub(crate) fn free_temporaries(c: &crate::rpc::Core, locators: &[Vec<u8>]) -> Result<Vec<(u8, Vec<u8>)>> {
    if c.ver < 3 {
        // 9i knows no list of locators.
        return locators.iter().map(|l| free(c, l.clone(), code::FREE_TEMP)).collect();
    }
    Ok(vec![free(c, locators.concat(), code::FREE_TEMP | code::ARRAY)?])
}

fn free(c: &crate::rpc::Core, all: Vec<u8>, ops: i64) -> Result<(u8, Vec<u8>)> {
    let n = all.len() as i64;
    let mut w = c.writer();
    c.builder(op::LOB)?.data("lobsrc", all).int("lobslen", n).int("lobops", ops).encode(&mut w)?;
    Ok((op::LOB, w.buf))
}

impl Lob {
    /// Little-endian UTF-16 has no character set id of its own in locators.
    pub(crate) const AL16UTF16LE: u16 = 2002;

    pub(crate) fn new(conn: &Connection, dty: u8, form: u8, locator: Vec<u8>, size: Option<u64>, chunk: u32, prefetched: Option<(Vec<u8>, u16)>) -> Result<Lob> {
        if locator.len() < 8 {
            return Err(Error::proto("LOB locator too short"));
        }
        Ok(Lob(Arc::new(Inner { conn: conn.clone(), dty, form, state: Mutex::new(State { locator, size, chunk, prefetched }) })))
    }
    pub(crate) fn from_locator(conn: &Connection, dty: u8, form: u8, mut locator: Vec<u8>) -> Lob {
        locator.resize(locator.len().max(8), 0);
        Lob::new(conn, dty, form, locator, None, 0, None).expect("length checked")
    }
    /// The locator has its full length, and a flag says that it is initialized.
    pub(crate) fn empty_file(conn: &Connection) -> Lob {
        const LEN: u8 = 253;
        let mut locator = vec![0; LEN as usize + 2];
        locator[1] = LEN;
        locator[4] = 8;
        Lob::from_locator(conn, 114, 0, locator)
    }
    pub(crate) fn locator(&self) -> Vec<u8> {
        self.state().locator.clone()
    }
    /// Adopts the locator returned for a PL/SQL IN OUT argument: a temporary LOB changes identity
    /// when it is written.
    pub(crate) fn adopt(&self, newer: &Lob) {
        let l = newer.0.state.lock().map(|mut s| std::mem::take(&mut s.locator)).unwrap_or_default();
        let old = std::mem::replace(&mut self.state().locator, l);
        let id = |l: &[u8]| l.get(10..20).map(<[u8]>::to_vec);
        if is_temporary(&old) && id(&old) != id(&self.locator()) {
            self.0.conn.discard_temp_lob(old);
        }
        self.modified();
    }
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Creates a temporary LOB that lives until the last clone is dropped.
    pub(crate) fn temporary(conn: &Connection, ty: &SqlType) -> Result<Lob> {
        let (dty, form) = match ty {
            SqlType::Clob => (112, 1),
            SqlType::NClob => (112, 2),
            SqlType::Blob => (113, 0),
            _ => return Err(Error::Usage("temporary LOBs are CLOB, NCLOB or BLOB".into())),
        };
        let mut locator = vec![0; 40];
        locator[1] = 84;
        const SESSION: i64 = 10;
        let a = Call {
            code: code::CREATE_TEMP,
            offset: form.max(1) as u64,
            dest_offset: dty as u64,
            dest_len: SESSION,
            source: None,
            amount: Some(SESSION),
            charset: Some(if form == 2 { conn.ncharset() } else { AL32UTF8 }),
            flag: true,
            scn: Some(1),
            data: None,
        };
        call(conn, &mut locator, a)?;
        Ok(Lob::from_locator(conn, dty, form, locator))
    }

    pub fn sql_type(&self) -> SqlType {
        SqlType::from_code(self.0.dty, self.0.form)
    }
    pub fn is_text(&self) -> bool {
        self.0.dty == 112
    }
    pub fn is_file(&self) -> bool {
        self.0.dty == 114
    }
    pub fn is_temporary(&self) -> bool {
        is_temporary(&self.state().locator)
    }

    fn call(&self, a: Call) -> Result<Answer> {
        let mut s = self.state();
        let mut l = std::mem::take(&mut s.locator);
        let r = call(&self.0.conn, &mut l, a);
        s.locator = l;
        r
    }
    fn amount(&self, code: i64) -> Result<u64> {
        Ok(self.call(Call { code, amount: Some(0), ..Default::default() })?.amount)
    }

    /// Length in bytes, or UTF-16 units for character LOBs.
    pub fn len(&self) -> Result<u64> {
        if let Some(n) = self.state().size {
            return Ok(n);
        }
        let n = self.amount(code::LENGTH)?;
        self.state().size = Some(n);
        Ok(n)
    }
    pub fn is_empty(&self) -> Result<bool> {
        Ok(self.len()? == 0)
    }
    /// Preferred write granularity.
    pub fn chunk_size(&self) -> Result<u32> {
        let known = self.state().chunk;
        if known > 0 {
            return Ok(known);
        }
        let n = self.amount(code::CHUNK_SIZE)? as u32;
        self.state().chunk = n;
        Ok(n)
    }

    /// Character set of the content on the wire.
    fn wire_charset(&self) -> u16 {
        let s = self.state();
        match (s.locator[6] & 0x80 != 0, self.0.form) {
            (true, _) if s.locator[7] & 0x40 != 0 => Lob::AL16UTF16LE,
            (true, _) => AL16UTF16,
            (_, 2) => self.0.conn.ncharset(),
            _ => AL32UTF8,
        }
    }

    fn raw_read(&self, offset: u64, amount: u64) -> Result<Vec<u8>> {
        Ok(self.call(Call { code: code::READ, offset: offset + 1, amount: Some(amount.min(i32::MAX as u64) as i64), ..Default::default() })?.data)
    }

    fn text_only(&self, yes: bool) -> Result<()> {
        if self.is_text() == yes {
            Ok(())
        } else {
            Err(Error::Usage(format!("{:?} does not hold {}", self.sql_type(), if yes { "text" } else { "bytes" })))
        }
    }

    /// Reads up to `amount` bytes of a BLOB or BFILE.
    pub fn read(&self, offset: u64, amount: u64) -> Result<Vec<u8>> {
        self.text_only(false)?;
        {
            let s = self.state();
            if let (Some((d, _)), Some(size)) = (&s.prefetched, s.size) {
                let end = (offset + amount).min(size);
                if offset >= end {
                    return Ok(vec![]);
                }
                if let Some(part) = d.get(offset as usize..end as usize) {
                    return Ok(part.to_vec());
                }
            }
        }
        if amount == 0 { Ok(vec![]) } else { self.raw_read(offset, amount) }
    }
    /// Reads up to `amount` UTF-16 units of a CLOB or NCLOB.
    pub fn read_text(&self, offset: u64, amount: u64) -> Result<String> {
        self.text_only(true)?;
        if amount == 0 {
            return Ok(String::new());
        }
        Ok(decode(&self.raw_read(offset, amount)?, self.wire_charset()))
    }

    /// Reads a whole BLOB or BFILE. A closed BFILE is opened for the duration.
    pub fn read_to_vec(&self) -> Result<Vec<u8>> {
        self.text_only(false)?;
        let opened = self.is_file() && !self.is_open()?;
        if opened {
            self.open(false)?;
        }
        let r = (|| {
            let n = self.len()?;
            let mut v = Vec::with_capacity(n.min(1 << 30) as usize);
            while (v.len() as u64) < n {
                let part = self.read(v.len() as u64, (n - v.len() as u64).min(PIECE))?;
                if part.is_empty() {
                    break;
                }
                v.extend(part);
            }
            Ok(v)
        })();
        if opened {
            self.close()?;
        }
        r
    }
    /// Reads a whole CLOB or NCLOB.
    pub fn read_to_string(&self) -> Result<String> {
        self.text_only(true)?;
        let n = self.len()?;
        if let Some((d, cs)) = &self.state().prefetched {
            let s = decode(d, *cs);
            if s.encode_utf16().count() as u64 == n {
                return Ok(s);
            }
        }
        let (mut units, mut at) = (Vec::new(), 0);
        let cs = self.wire_charset();
        while at < n {
            let want = (n - at).min(PIECE);
            let part = self.raw_read(at, want)?;
            if part.is_empty() {
                break;
            }
            // Surrogate pairs may straddle pieces, so UTF-16 is joined before decoding.
            match cs {
                AL16UTF16 | Lob::AL16UTF16LE => units.extend(part.chunks_exact(2).map(|c| if cs == AL16UTF16 { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) })),
                _ => units.extend(decode_text(&part, cs).encode_utf16()),
            }
            at += want;
        }
        Ok(String::from_utf16_lossy(&units))
    }

    fn modified(&self) {
        let mut s = self.state();
        s.size = None;
        s.prefetched = None;
    }
    fn put(&self, code: i64, offset: u64, data: &[u8], amount: u64) -> Result<()> {
        if data.is_empty() {
            return Ok(());
        }
        let r = self.call(Call { code, offset, amount: Some(amount as i64), data: Some(data), ..Default::default() });
        self.modified();
        r.map(drop)
    }
    /// Overwrites bytes from `offset`, extending the LOB as needed.
    pub fn write(&self, offset: u64, data: &[u8]) -> Result<()> {
        self.text_only(false)?;
        for (i, c) in data.chunks(PIECE as usize).enumerate() {
            self.put(code::WRITE, offset + i as u64 * PIECE + 1, c, c.len() as u64)?;
        }
        Ok(())
    }
    /// Overwrites text from `offset`.
    pub fn write_text(&self, offset: u64, text: &str) -> Result<()> {
        self.text_pieces(text, |at, d, n| self.put(code::WRITE, offset + at + 1, d, n))
    }
    pub fn append(&self, data: &[u8]) -> Result<()> {
        self.text_only(false)?;
        data.chunks(PIECE as usize).try_for_each(|c| self.put(code::WRITE_APPEND, 0, c, c.len() as u64))
    }
    pub fn append_text(&self, text: &str) -> Result<()> {
        self.text_pieces(text, |_, d, n| self.put(code::WRITE_APPEND, 0, d, n))
    }
    fn text_pieces(&self, text: &str, mut f: impl FnMut(u64, &[u8], u64) -> Result<()>) -> Result<()> {
        self.text_only(true)?;
        let cs = self.wire_charset();
        let (mut rest, mut at) = (text, 0);
        while !rest.is_empty() {
            let mut n = rest.len().min(PIECE as usize);
            while !rest.is_char_boundary(n) {
                n -= 1;
            }
            let (a, b) = rest.split_at(n);
            let units = a.encode_utf16().count() as u64;
            let data = if cs == Lob::AL16UTF16LE { a.encode_utf16().flat_map(u16::to_le_bytes).collect() } else { encode_text(a, cs)? };
            f(at, &data, units)?;
            at += units;
            rest = b;
        }
        Ok(())
    }
    /// Shortens the LOB.
    pub fn truncate(&self, len: u64) -> Result<()> {
        let r = self.call(Call { code: code::TRIM, amount: Some(len as i64), ..Default::default() });
        self.modified();
        r.map(drop)
    }

    fn transfer(&self, code: i64, src: &Lob, amount: Option<i64>, dest_offset: u64, offset: u64) -> Result<()> {
        if !self.0.conn.same_session(&src.0.conn) {
            return Err(Error::Usage("both LOBs must belong to the same connection".into()));
        }
        let r = self.call(Call { code, source: Some(src.locator()), amount, offset, dest_offset, ..Default::default() });
        self.modified();
        r.map(drop)
    }
    /// Copies `amount` units from another LOB of the same kind.
    pub fn copy_from(&self, src: &Lob, amount: u64, dest_offset: u64, src_offset: u64) -> Result<()> {
        self.transfer(code::COPY, src, Some(amount as i64), dest_offset + 1, src_offset + 1)
    }
    /// Appends the whole content of another LOB.
    pub fn append_lob(&self, src: &Lob) -> Result<()> {
        self.transfer(code::APPEND, src, None, 0, 0)
    }
    /// Fills a range with zero bytes or spaces; returns the number of units erased.
    pub fn erase(&self, offset: u64, amount: u64) -> Result<u64> {
        let r = self.call(Call { code: code::ERASE, offset: offset + 1, amount: Some(amount as i64), ..Default::default() });
        self.modified();
        Ok(r?.amount)
    }
    /// Loads `amount` bytes of an open BFILE into this LOB, without character conversion.
    pub fn load_file(&self, file: &Lob, amount: u64, dest_offset: u64, src_offset: u64) -> Result<()> {
        self.transfer(code::LOAD_FILE, file, Some(amount as i64), dest_offset + 1, src_offset + 1)
    }
    /// Largest size this LOB can grow to, in bytes.
    pub fn storage_limit(&self) -> Result<u64> {
        // The process of a 9i server fails with ORA-00600.
        if self.0.conn.protocol_version() < 3 {
            return Err(Error::Usage("the server cannot tell the storage limit; that needs 10g".into()));
        }
        self.amount(code::STORAGE_LIMIT)
    }

    /// Opens the LOB, deferring index maintenance until [`Lob::close`]. BFILEs must be open to be read.
    pub fn open(&self, writable: bool) -> Result<()> {
        if !self.is_file() && self.is_temporary() {
            // Temporary LOBs track their state in the locator.
            self.state().locator[7] |= 8 | if writable { 16 } else { 0 };
            return Ok(());
        }
        let (code, mode) = if self.is_file() { (code::FILE_OPEN, 11) } else { (code::OPEN, 1 + writable as i64) };
        self.call(Call { code, amount: Some(mode), ..Default::default() }).map(drop)
    }
    pub fn close(&self) -> Result<()> {
        if !self.is_file() && self.is_temporary() {
            self.state().locator[7] &= !(8 | 16);
            return Ok(());
        }
        let code = if self.is_file() { code::FILE_CLOSE } else { code::CLOSE };
        self.call(Call { code, ..Default::default() }).map(drop)
    }
    pub fn is_open(&self) -> Result<bool> {
        if !self.is_file() && self.is_temporary() {
            return Ok(self.state().locator[7] & 8 != 0);
        }
        let code = if self.is_file() { code::FILE_IS_OPEN } else { code::IS_OPEN };
        Ok(self.call(Call { code, flag: true, ..Default::default() })?.flag)
    }
    /// Whether the operating system file behind a BFILE exists.
    pub fn file_exists(&self) -> Result<bool> {
        if !self.is_file() {
            return Err(Error::Usage("not a BFILE".into()));
        }
        Ok(self.call(Call { code: code::FILE_EXISTS, flag: true, ..Default::default() })?.flag)
    }
    /// Directory object and file name of a BFILE.
    pub fn file_name(&self) -> Result<(String, String)> {
        let l = self.locator();
        let part = |at: usize| -> Option<(String, usize)> {
            let n = u16::from_be_bytes([*l.get(at)?, *l.get(at + 1)?]) as usize;
            Some((String::from_utf8_lossy(l.get(at + 2..at + 2 + n)?).into_owned(), at + 2 + n))
        };
        let parse = || {
            let (dir, next) = part(16)?;
            Some((dir, part(next)?.0))
        };
        if self.is_file() { parse().ok_or_else(|| Error::proto("malformed BFILE locator")) } else { Err(Error::Usage("not a BFILE".into())) }
    }

    /// Streams a BLOB or BFILE.
    pub fn reader(&self) -> LobReader {
        LobReader { lob: self.clone(), at: 0 }
    }
    /// Streams into a BLOB from `offset`.
    pub fn writer(&self, offset: u64) -> LobWriter {
        LobWriter { lob: self.clone(), at: offset }
    }
}

fn decode(b: &[u8], cs: u16) -> String {
    if cs == Lob::AL16UTF16LE {
        String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
    } else {
        decode_text(b, cs)
    }
}

impl PartialEq for Lob {
    fn eq(&self, o: &Lob) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}
impl fmt::Debug for Lob {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Lob({:?})", self.sql_type())
    }
}

/// `std::io::Read` over a BLOB or BFILE. Wrap it in a `BufReader` for small reads.
pub struct LobReader {
    lob: Lob,
    at: u64,
}
impl std::io::Read for LobReader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let d = self.lob.read(self.at, out.len() as u64).map_err(std::io::Error::other)?;
        let n = d.len().min(out.len());
        out[..n].copy_from_slice(&d[..n]);
        self.at += n as u64;
        Ok(n)
    }
}
/// `std::io::Write` into a BLOB. Wrap it in a `BufWriter` for small writes.
pub struct LobWriter {
    lob: Lob,
    at: u64,
}
impl std::io::Write for LobWriter {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.lob.write(self.at, b).map_err(std::io::Error::other)?;
        self.at += b.len() as u64;
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ttc::codec::Layout;

    #[test]
    fn text_as_numbers() {
        let text: Vec<u8> = "Größe €".encode_utf16().flat_map(u16::to_be_bytes).collect();
        for (wire, first) in [(Wire::default(), &[2, 0, b'G'][..]), (Wire { reps: Layout::X86_64.into(), ..Default::default() }, &[b'G', 0][..])] {
            for n in [1, 100] {
                let d = text.repeat(n);
                let mut w = Writer::with(wire);
                write_units(&mut w, &d);
                assert!(w.buf[if n == 1 { 1 } else { 2 }..].starts_with(first) || wire == Wire::default(), "{:?}", &w.buf[..8]);
                let body = Slice(&w.buf).clr().unwrap();
                assert_eq!(read_units(&body, wire).unwrap(), d);
            }
        }
    }
}
