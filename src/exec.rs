//! Statement execution on the wire: bind and define descriptors, the execute and fetch calls,
//! describe information and row data.
use crate::connection::Connection;
use crate::error::{Error, Result};
use crate::lob::Lob;
use crate::rpc::{msg, op, Core, End};
use crate::statement::Cursor;
use crate::ttc::caps::{AL16UTF16, AL32UTF8};
use crate::ttc::codec::{Read, Wire, Writer};
use crate::types::object::ObjectType;
use crate::types::rowid::Rowid;
use crate::types::value::{localize, scalar_value, scalar_wire, Charsets, SqlType, Value};
use std::sync::Arc;

/// Execute options.
pub mod opt {
    pub const PARSE: u32 = 0x1;
    pub const BIND: u32 = 0x8;
    pub const DEFINE: u32 = 0x10;
    pub const EXECUTE: u32 = 0x20;
    pub const FETCH: u32 = 0x40;
    pub const COMMIT: u32 = 0x100;
    pub const PLSQL_BIND: u32 = 0x400;
    /// Describes without executing.
    pub const DESCRIBE: u32 = 0x2_0000;
    /// Returns exactly the requested rows instead of reading ahead.
    pub const EXACT_FETCH: u32 = 0x4_0000;
    pub const BATCH_ERRORS: u32 = 0x8_0000;
    pub const NOT_PLSQL: u32 = 0x8000;
}
/// Execution flags (tenth element of the execute parameter array).
pub mod flag {
    pub const SCROLLABLE: u32 = 0x2;
    pub const NO_CANCEL_ON_EOF: u32 = 0x80;
    /// Returns the number of rows for each iteration.
    pub const ROW_COUNTS: u32 = 0x4000;
    /// PL/SQL may return result sets without a bind variable.
    pub const IMPLICIT_RESULTS: u32 = 0x8000;
}

/// In descriptions of columns: the length of a text is defined in characters.
const FL2_CHAR_SEMANTICS: u64 = 0x1000;
const FL2_LOB_PREFETCH: u64 = 0x0200_0000;
/// Field version of 11.1.
const PREFETCH_VERSION: u8 = 5;
/// Largest value of the JSON type, all of which is sent with the row.
pub(crate) const JSON_SIZE: u32 = 32 << 20;
/// First field version with the JSON type (20c).
pub(crate) const VERSION_JSON: u8 = 14;
const FL2_TIMESTAMP: u64 = 0x0800_0000;
const COLUMN_IS_JSON: u32 = 0x100;
const ARRAY_BIND: u8 = 0x40;
const DIR_IN: u8 = 32;

/// Describes a bind, define or column on the wire.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Oac {
    pub dty: u8,
    pub flags: u8,
    pub precision: u8,
    pub scale: i32,
    pub size: u32,
    pub max_elements: u32,
    /// 64 bits wide since 12.2, which matters to the native encoding.
    pub flags2: u64,
    pub oid: Vec<u8>,
    pub version: u16,
    pub charset: u16,
    pub form: u8,
    /// Size in characters for text; the prefetch size for LOB defines.
    pub chars: u32,
    /// Collation number, since 12.2.
    pub collation: u32,
}

impl Oac {
    pub fn read(r: &mut impl Read, ver: u8) -> Result<Oac> {
        let (dty, flags, precision) = (r.u8()?, r.u8()?, r.u8()?);
        let scale = r.sb1()? as i32;
        Ok(Oac {
            dty,
            flags,
            precision,
            scale,
            size: r.ub4()?,
            max_elements: r.ub4()?,
            flags2: if ver >= 8 { r.ub8()? } else { r.ub4()? as u64 },
            oid: r.dalc()?,
            version: r.ub2()?,
            charset: r.ub2()?,
            form: r.u8()?,
            chars: if ver >= 2 { r.ub4()? } else { 0 },
            collation: if ver >= 8 { r.ub4()? } else { 0 },
        })
    }
    pub fn write(&self, w: &mut Writer, ver: u8) {
        w.u8(self.dty).u8(self.flags).u8(self.precision);
        w.sb1(self.scale as i8);
        w.ub4(self.size).ub4(self.max_elements);
        if ver >= 8 { w.ub8(self.flags2) } else { w.ub4(self.flags2 as u32) };
        w.dalc(&self.oid).ub2(self.version).ub2(self.charset).u8(self.form);
        if ver >= 2 {
            w.ub4(self.chars);
        }
        if ver >= 8 {
            w.ub4(self.collation);
        }
    }
    /// Descriptor for sending or receiving values of `ty`.
    pub fn for_type(ty: &SqlType, size: u32, ncharset: u16) -> Oac {
        let (dty, form) = ty.code();
        let mut o = Oac { dty, flags: 3, size, form, ..Default::default() };
        o.charset = match form {
            0 => 0,
            2 => ncharset,
            _ => AL32UTF8,
        };
        match ty {
            SqlType::Varchar | SqlType::NVarchar | SqlType::Char | SqlType::NChar => o.flags2 = 16,
            SqlType::Timestamp | SqlType::TimestampTz | SqlType::TimestampLtz => {
                o.scale = 9;
                o.flags2 = FL2_TIMESTAMP;
            }
            SqlType::IntervalYM | SqlType::IntervalDS => {
                o.precision = 9;
                o.scale = if dty == 183 { 9 } else { 0 };
            }
            SqlType::Json => {
                o.flags2 = FL2_LOB_PREFETCH;
                o.chars = JSON_SIZE;
            }
            SqlType::Object(t) | SqlType::Ref(t) => {
                o.oid = t.oid.clone();
                o.version = t.version;
            }
            _ => {}
        }
        o
    }
}

/// Describes one result column.
#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub name: String,
    pub nullable: bool,
    /// Type; named types are [`SqlType::Other`] 109/111 with `type_name` set.
    pub ty: SqlType,
    /// Maximum size in bytes.
    pub size: u32,
    /// Maximum size in characters, for text.
    pub char_size: u32,
    /// The length is defined in characters, as for `VARCHAR2(n CHAR)` and the national types, and not in bytes.
    pub char_semantics: bool,
    pub precision: i32,
    /// -127 for floating-point NUMBER.
    pub scale: i32,
    pub type_schema: String,
    pub type_name: String,
    /// The column has an `IS JSON` constraint.
    pub is_json: bool,
    /// Number of the collation, 0 for the default (since 12.2).
    pub collation: u32,
    pub(crate) oac: Oac,
}

impl Column {
    /// A nullable column that does not come from a server, for testing code that handles results.
    pub fn new(name: impl Into<String>, ty: SqlType, size: u32) -> Column {
        Column {
            name: name.into(),
            nullable: true,
            ty,
            size,
            char_size: size,
            char_semantics: false,
            precision: 0,
            scale: -127,
            type_schema: String::new(),
            type_name: String::new(),
            is_json: false,
            collation: 0,
            oac: Oac::default(),
        }
    }
}

fn text(b: Vec<u8>) -> String {
    String::from_utf8(b).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

fn read_column(r: &mut impl Read, ver: u8) -> Result<Column> {
    let oac = Oac::read(r, ver)?;
    let nullable = r.u8()? != 0;
    r.u8()?;
    let name = text(r.dalc()?);
    let type_schema = text(r.dalc()?);
    let type_name = text(r.dalc()?);
    if ver >= 3 {
        r.ub2()?;
    }
    let flags = if ver >= 6 { r.ub4()? } else { 0 };
    let ty = SqlType::from_code(oac.dty, oac.form);
    Ok(Column { name, nullable, ty, size: oac.size, char_size: oac.chars, char_semantics: oac.flags2 & FL2_CHAR_SEMANTICS != 0, precision: oac.precision as i32, scale: oac.scale, type_schema, type_name, is_json: flags & COLUMN_IS_JSON != 0, collation: oac.collation, oac })
}

fn read_columns(r: &mut impl Read, ver: u8, count: usize) -> Result<Vec<Column>> {
    (0..count).map(|_| read_column(r, ver)).collect()
}

/// Reads a counted column array returned as a call parameter.
pub(crate) fn read_describe_fields(r: &mut impl Read, ver: u8) -> Result<Vec<Column>> {
    let n = r.ub2()? as usize;
    read_columns(r, ver, n)
}

/// Reads describe information, after its message code.
pub fn read_describe(r: &mut impl Read, ver: u8) -> Result<Vec<Column>> {
    let n = r.u8()? as usize;
    r.bytes(n)?;
    r.ub4()?; // maximum row size
    let n = r.ub4()? as usize;
    if n > 0 {
        r.u8()?;
    }
    let cols = read_columns(r, ver, n)?;
    r.dalc()?; // date
    if ver >= 3 {
        r.ub4()?;
        r.ub4()?;
    }
    if ver >= 4 {
        r.ub4()?;
        r.ub4()?;
    }
    if ver >= 5 {
        r.dalc()?;
    }
    Ok(cols)
}

/// How a value arrives.
#[derive(Clone, Copy, PartialEq)]
enum Context {
    Row,
    /// PL/SQL OUT or DML RETURNING values are followed by an indicator.
    Out,
}

/// Reads one value.
fn read_value(conn: &Connection, c: &mut Core, o: &Oac, ctx: Context) -> Result<Value> {
    let ver = c.ver;
    let ncs = c.caps.ncharset;
    let r = &mut c.net;
    // Columns described with size zero are always null and occupy no space.
    if ctx == Context::Row && o.size == 0 && !matches!(o.dty, 8 | 24 | 208) {
        return Ok(Value::Null);
    }
    let v = match o.dty {
        8 | 24 => {
            let b = r.clr_opt()?;
            if ctx == Context::Row {
                r.ub2()?;
                r.ub2()?;
            }
            match b {
                Some(b) => scalar_value(b, o.dty, AL32UTF8)?,
                None => Value::Null,
            }
        }
        11 | 104 => {
            if matches!(r.u8()?, 0 | 0xff) {
                Value::Null
            } else {
                let id = Rowid::read(r)?;
                if id.is_null() { Value::Null } else { Value::Rowid(id) }
            }
        }
        208 => {
            if r.ub4()? == 0 {
                Value::Null
            } else {
                r.clr_opt()?.map_or(Value::Null, |b| Rowid::from_urowid(&b).map_or(Value::URowid(b), Value::Rowid))
            }
        }
        102 | 116 => {
            r.u8()?;
            let cols = read_describe_cursor(r, ver)?;
            let id = r.ub4()?;
            if id == 0 { Value::Null } else { Value::Cursor(Cursor::new(conn, id, cols.into())) }
        }
        109 => {
            let oid = r.dalc()?;
            r.dalc()?;
            r.dalc()?;
            r.ub2()?;
            let n = r.ub4()?;
            r.ub2()?;
            if n == 0 {
                Value::Null
            } else {
                // Resolved to an object once the connection is free to describe its type.
                Value::Array(vec![Value::Bytes(oid), Value::Bytes(r.clr()?)])
            }
        }
        110 | 111 => {
            r.clr_opt()?.map_or(Value::Null, Value::Ref)
        }
        112..=115 => {
            if r.ub4()? == 0 {
                Value::Null
            } else {
                let (mut size, mut chunk, mut data) = (None, 0, None);
                if o.flags2 & FL2_LOB_PREFETCH != 0 && o.dty != 114 {
                    size = Some(r.ub8()?);
                    chunk = r.ub4()?;
                    if o.chars > 0 {
                        let mut cs = 0;
                        if o.dty == 112 {
                            let wide = r.u8()? == 1;
                            if wide {
                                cs = r.ub2()?;
                            }
                            let form = r.u8()?;
                            if !wide {
                                cs = if form == 2 { ncs } else { AL32UTF8 };
                            } else if cs != AL16UTF16 {
                                cs = Lob::AL16UTF16LE;
                            }
                        }
                        data = Some((r.clr()?, cs));
                    }
                }
                let locator = r.clr()?;
                Value::Lob(Lob::new(conn, o.dty, o.form, locator, size, chunk, data)?)
            }
        }
        119 => {
            if r.ub4()? == 0 {
                Value::Null
            } else {
                let size = r.ub8()?;
                r.ub4()?;
                let image = r.clr()?;
                r.clr()?; // locator
                if (image.len() as u64) < size {
                    return Err(Error::proto("JSON value arrived incomplete"));
                }
                Value::Json(crate::types::Json::from_oson(&image)?)
            }
        }
        252 => match r.u8()? {
            0xfd => {
                r.u8()?;
                Value::Null
            }
            0 | 0xff => Value::Null,
            n => scalar_value(r.bytes(n as usize)?, 252, 0)?,
        },
        _ => r.clr_opt()?.map_or(Ok(Value::Null), |b| scalar_value(b, o.dty, if o.form == 2 { ncs } else { AL32UTF8 }).map(|v| localize(v, o.dty, conn.charsets().2)))?,
    };
    if ctx == Context::Out && c.net.sb2()? == -1 && o.dty == 252 {
        return Ok(Value::Null);
    }
    Ok(v)
}

fn read_describe_cursor(r: &mut impl Read, ver: u8) -> Result<Vec<Column>> {
    r.ub4()?;
    let n = r.ub4()? as usize;
    if n > 0 {
        r.u8()?;
    }
    let cols = read_columns(r, ver, n)?;
    r.dalc()?;
    if ver >= 3 {
        r.ub4()?;
        r.ub4()?;
    }
    if ver >= 4 {
        r.ub4()?;
        r.ub4()?;
    }
    if ver >= 5 {
        r.dalc()?;
    }
    Ok(cols)
}

/// Direction of a bind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dir {
    #[default]
    In,
    Out,
    InOut,
}

/// One bind position with the values of all iterations.
#[derive(Debug, Clone)]
pub struct Slot {
    pub ty: SqlType,
    pub dir: Dir,
    pub size: u32,
    /// Maximum elements for a PL/SQL index-by table bind.
    pub array: Option<u32>,
    /// Declared length of a text in characters.
    pub chars: Option<u32>,
    pub values: Vec<Value>,
}

impl Slot {
    fn oac(&self, ncharset: u16) -> Oac {
        let mut o = Oac::for_type(&self.ty, self.size, ncharset);
        if let Some(n) = self.array {
            o.flags |= ARRAY_BIND;
            o.max_elements = n;
        }
        if let (Some(n), SqlType::Varchar | SqlType::Char) = (self.chars, &self.ty) {
            o.chars = n;
        }
        o
    }
}

/// Encodes one bind value.
fn write_value(w: &mut Writer, v: &Value, ty: &SqlType, cs: Charsets) -> Result<()> {
    match (ty, v) {
        (SqlType::Object(_), Value::Null) => {
            w.ub4(0).ub4(0).ub4(0).ub2(0).ub4(0).ub2(1);
        }
        (SqlType::Object(_), Value::Object(o)) => {
            let image = o.image(cs)?;
            w.ub4(0).ub4(0).ub4(0).ub2(0).ub4(image.len() as u32).ub2(1).clr(&image);
        }
        (SqlType::Cursor, Value::Cursor(c)) => {
            // The number is universal in all encodings, and zero for a cursor to be opened.
            w.clr(&Writer::new().uint(c.id() as u64).buf);
        }
        (SqlType::Cursor, _) => {
            w.u8(1).u8(0);
        }
        (SqlType::Clob | SqlType::NClob | SqlType::Blob | SqlType::Bfile, Value::Null) => {
            w.ub4(0);
        }
        (SqlType::Clob | SqlType::NClob | SqlType::Blob | SqlType::Bfile, Value::Lob(l)) => {
            w.dalc(&l.locator());
        }
        (SqlType::Json, Value::Null) => {
            w.ub4(0);
        }
        (SqlType::Json, v) => {
            let image = v.get::<crate::types::Json>()?.to_oson()?;
            w.dalc(&value_locator(image.len())).clr(&image);
        }
        (SqlType::Ref(_) | SqlType::Other(111), v) => {
            if let Value::Ref(b) = v {
                w.clr(b);
            } else {
                w.u8(0);
            }
        }
        (SqlType::URowid, Value::URowid(b)) => {
            w.dalc(b);
        }
        (SqlType::URowid, _) => {
            w.ub4(0);
        }
        (SqlType::Rowid, Value::Rowid(r)) => {
            w.u8(14);
            r.write(w);
        }
        // An empty value is no NULL here, it needs the escape form.
        (SqlType::Boolean, Value::Null) => {
            w.u8(0xfd).u8(1);
        }
        (_, Value::Null) => {
            w.u8(0);
        }
        (t, v) => {
            // An empty string is NULL to Oracle and is sent the same way.
            w.clr(&scalar_wire(v, t, (AL32UTF8, cs.1, cs.2))?);
        }
    }
    Ok(())
}

/// Locator that announces a value which follows it.
fn value_locator(len: usize) -> [u8; 40] {
    let mut l = [0; 40];
    l[..10].copy_from_slice(&[0, 38, 0, 4, 0x61, 8, 0, 0, 0, 1]);
    l[10..18].copy_from_slice(&(len as u64).to_be_bytes());
    l
}

/// Encodes the row data for every iteration of an execute.
pub(crate) fn encode_rows(slots: &[Slot], iterations: usize, cs: Charsets, wire: Wire) -> Result<Vec<u8>> {
    let mut w = Writer::with(wire);
    // LONG values must follow all others.
    let long = |s: &Slot| matches!(s.ty, SqlType::Long | SqlType::LongRaw);
    let mut order: Vec<&Slot> = slots.iter().filter(|s| !long(s)).collect();
    order.extend(slots.iter().filter(|s| long(s)));
    for i in 0..iterations {
        w.u8(msg::ROW_DATA);
        for s in &order {
            let v = if s.dir == Dir::Out { &Value::Null } else { s.values.get(i).unwrap_or(&Value::Null) };
            if s.array.is_some() {
                let items: &[Value] = if let Value::Array(a) = v { a } else { &[] };
                w.ub4(items.len() as u32);
                for x in items {
                    write_value(&mut w, x, &s.ty, cs)?;
                }
            } else {
                write_value(&mut w, v, &s.ty, cs)?;
            }
        }
    }
    Ok(w.buf)
}

/// A fully specified execute call.
pub struct Execute<'a> {
    pub options: u32,
    pub cursor: u32,
    /// Sent only when parsing.
    pub sql: &'a str,
    pub is_query: bool,
    pub is_plsql: bool,
    /// Rows to fetch for queries, iterations otherwise.
    pub iterations: u32,
    pub flags: u32,
    pub slots: &'a [Slot],
    pub row_data: Vec<u8>,
    pub defines: &'a [Oac],
    /// Scroll orientation and position.
    pub scroll: (u32, i32),
    /// Change notification registration to associate the query with.
    pub registration: u64,
}

impl Execute<'_> {
    pub fn wants_row_counts(&self, ver: u8) -> bool {
        ver >= 7 && self.flags & flag::ROW_COUNTS != 0
    }
    /// The id is a hash of the text, so asking once is enough.
    pub fn wants_sql_id(&self, ver: u8) -> bool {
        ver >= 8 && self.options & opt::PARSE != 0
    }
    pub fn body(&self, c: &Core) -> Result<Vec<u8>> {
        let mut i4 = [0u32; 13];
        i4[0] = (self.options & opt::PARSE != 0) as u32;
        i4[1] = self.iterations;
        i4[7] = self.is_query as u32;
        i4[9] = self.flags;
        if !self.is_query && c.caps.implicit_results() {
            i4[9] |= flag::IMPLICIT_RESULTS;
        }
        i4[10] = self.scroll.0;
        i4[11] = self.scroll.1 as u32;
        let ncs = c.caps.ncharset;
        let mut b = c.builder(op::EXECUTE)?.int("al8opt", self.options as i64).int("al8csr", self.cursor as i64);
        if self.options & opt::PARSE != 0 {
            b = b.text("al8sqlp", "al8sqll", self.sql.as_bytes());
        }
        b = b.ub4s("al8i4", "al8i4l", &i4).int("al8mls", if self.is_plsql { 32760 } else { 0x7fff_ffff });
        if self.options & opt::BIND != 0 {
            let mut w = c.writer();
            self.slots.iter().for_each(|s| s.oac(ncs).write(&mut w, c.ver));
            b = b.data("al8bno", w.buf).int("al8bnn", self.slots.len() as i64);
        }
        if self.options & opt::DEFINE != 0 && c.ver >= 2 {
            let mut w = c.writer();
            self.defines.iter().for_each(|d| d.write(&mut w, c.ver));
            b = b.data("al8doac", w.buf).int("al8dnac", self.defines.len() as i64);
        }
        if c.ver >= 4 {
            b = b.int("al8regid", self.registration as u32 as i64).out("al8objlen");
        }
        if c.ver >= 5 {
            b = b.int("al8regid_msb", (self.registration >> 32) as i64);
        }
        if self.wants_row_counts(c.ver) {
            b = b.out("al8pidmlrc").int("al8pidmlrcbl", self.iterations as i64).out("al8pidmlrcl");
        }
        if self.wants_sql_id(c.ver) {
            b = b.out("al8sqlid").int("al8sqlidbl", 13).out("al8sqlidl");
        }
        let mut w = c.writer();
        b.encode(&mut w)?;
        w.raw(&self.row_data);
        Ok(w.buf)
    }
}

/// Everything an execute or fetch returned.
#[derive(Default)]
pub struct Reply {
    pub columns: Option<Vec<Column>>,
    pub rows: Vec<Vec<Value>>,
    /// Per bind position: OUT value, or `Array` of returned rows for RETURNING binds.
    pub out: Vec<Option<Value>>,
    pub end: End,
    /// Number of the row a scrollable cursor was moved to, if it was not named in the call.
    pub position: u32,
    /// Query id assigned to a registered query.
    pub query_id: u64,
    /// Rows affected by each iteration, if asked for.
    pub row_counts: Vec<u64>,
    pub sql_id: String,
    pub implicit: Vec<Cursor>,
}

/// Reader state shared by execute and fetch.
pub struct Receiver<'a> {
    pub conn: &'a Connection,
    pub defines: Vec<Oac>,
    pub slots: &'a [Slot],
    pub returning_from: Option<usize>,
    /// Row preceding this fetch, for duplicate-column compression.
    pub previous: Option<Vec<Value>>,
    /// The call asked for row counts and the SQL id.
    pub extras: (bool, bool),
    present: Option<Vec<u8>>,
    directions: Option<Vec<u8>>,
    cursor: u32,
    reply: Reply,
}

impl<'a> Receiver<'a> {
    pub fn new(conn: &'a Connection, defines: Vec<Oac>, slots: &'a [Slot], returning_from: Option<usize>) -> Self {
        let reply = Reply { out: vec![None; slots.len()], ..Default::default() };
        Receiver { conn, defines, slots, returning_from, previous: None, extras: (false, false), present: None, directions: None, cursor: 0, reply }
    }

    pub fn run(mut self, c: &mut Core, op: u8, body: &[u8]) -> Result<Reply> {
        let mut end = c.rpc(op, body, &mut |c, m| self.message(c, m))?;
        if end.cursor == 0 {
            end.cursor = self.cursor;
        }
        self.reply.end = end;
        Ok(self.reply)
    }

    fn message(&mut self, c: &mut Core, kind: u8) -> Result<bool> {
        match kind {
            msg::DESCRIBE => {
                let cols = read_describe(&mut c.net, c.ver)?;
                self.defines = cols.iter().map(|c| c.oac.clone()).collect();
                self.reply.columns = Some(cols);
            }
            msg::ROW_HEADER => {
                self.row_header(c)?;
            }
            msg::BIT_VECTOR => {
                c.net.ub2()?;
                let n = self.defines.len().div_ceil(8);
                self.present = Some(c.net.bytes(n)?);
            }
            msg::IMPLICIT_RESULTS => {
                for _ in 0..c.net.ub4()? {
                    let n = c.net.ub2()? as usize;
                    c.net.bytes(n)?;
                    let cols = read_describe_cursor(&mut c.net, c.ver)?;
                    let id = c.net.ub4()?;
                    self.reply.implicit.push(Cursor::new(self.conn, id, cols.into()));
                }
            }
            msg::IO_VECTOR => {
                self.row_header(c)?;
                self.directions = Some(c.net.bytes(self.slots.len())?);
            }
            msg::ROW_DATA => self.row(c)?,
            msg::PARAMETER => self.parameters(c)?,
            msg::FLUSH_OUT => return Ok(false),
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn row_header(&mut self, c: &mut Core) -> Result<()> {
        let r = &mut c.net;
        r.u8()?;
        r.ub2()?; // columns
        // Iteration and number of iterations.
        for _ in 0..2 {
            if c.ver >= 3 { r.ub4()? } else { r.ub2()? as u32 };
        }
        r.ub2()?;
        let v = r.dalc()?;
        self.present = (!v.is_empty()).then_some(v);
        r.dalc()?;
        Ok(())
    }

    fn row(&mut self, c: &mut Core) -> Result<()> {
        if let Some(from) = self.returning_from {
            for i in from..self.slots.len() {
                let o = self.slots[i].oac(c.caps.ncharset);
                let n = c.net.ub4()?;
                let mut got = vec![];
                for _ in 0..n {
                    got.push(read_value(self.conn, c, &o, Context::Out)?);
                }
                // One group per iteration accumulates into a flat list.
                match &mut self.reply.out[i] {
                    Some(Value::Array(a)) => a.append(&mut got),
                    s => *s = Some(Value::Array(got)),
                }
            }
            return Ok(());
        }
        if let Some(dirs) = self.directions.take() {
            for (i, d) in dirs.into_iter().enumerate() {
                if d == DIR_IN {
                    continue;
                }
                let s = &self.slots[i];
                let o = s.oac(c.caps.ncharset);
                let v = if s.array.is_some() {
                    let n = c.net.ub4()?;
                    let mut a = Vec::new();
                    for _ in 0..n {
                        a.push(read_value(self.conn, c, &o, Context::Out)?);
                    }
                    Value::Array(a)
                } else {
                    read_value(self.conn, c, &o, Context::Out)?
                };
                self.reply.out[i] = Some(v);
            }
            return Ok(());
        }
        let present = self.present.take();
        let mut row = Vec::with_capacity(self.defines.len());
        for i in 0..self.defines.len() {
            if present.as_ref().is_some_and(|p| p.get(i / 8).copied().unwrap_or(0) & 1 << (i % 8) == 0) {
                let prev = self.reply.rows.last().or(self.previous.as_ref()).ok_or_else(|| Error::proto("duplicate column without a previous row"))?;
                row.push(prev[i].clone());
            } else {
                row.push(read_value(self.conn, c, &self.defines[i], Context::Row)?);
            }
        }
        self.reply.rows.push(row);
        Ok(())
    }

    fn parameters(&mut self, c: &mut Core) -> Result<()> {
        let n = c.net.ub2()?;
        for i in 0..n {
            let v = c.net.ub4()?;
            match i {
                2 => self.cursor = v,
                4 => self.reply.position = v,
                _ => {}
            }
        }
        let n = c.net.ub2()? as usize;
        c.net.bytes(n)?; // transaction context
        let n = c.net.ub2()?;
        let kv = (0..n).map(|_| c.net.keyword()).collect::<Result<Vec<_>>>()?;
        c.session_properties(&kv);
        if c.ver >= 4 {
            let n = c.net.ub4()? as usize;
            let b = c.net.bytes(n)?;
            if n >= 8 {
                // The query id trails the list of registered tables: low word first.
                let t = &b[n - 8..];
                let g = |i: usize| u32::from_be_bytes(t[i..i + 4].try_into().unwrap()) as u64;
                self.reply.query_id = g(4) << 32 | g(0);
            }
        }
        if self.extras.0 {
            for _ in 0..c.net.ub4()? {
                self.reply.row_counts.push(c.net.ub8()?);
            }
        }
        if self.extras.1 {
            self.reply.sql_id = text(c.net.dalc()?);
        }
        Ok(())
    }
}

/// Define descriptors for a described result set, requesting LOB prefetch and full-size LONGs.
/// `ver` is the field version: rows from servers before 11.1 carry only the locators of LOBs.
pub fn defines_for(columns: &[Column], lob_prefetch: u32, ncharset: u16, ver: u8) -> Vec<Oac> {
    columns
        .iter()
        .map(|c| {
            let mut o = c.oac.clone();
            // Always null columns keep their zero size.
            if o.size == 0 && !matches!(o.dty, 8 | 24 | 208) {
                return o;
            }
            match o.dty {
                8 | 24 => {
                    o = Oac::for_type(&c.ty, 0x7fff_ffff, ncharset);
                }
                112 | 113 => {
                    o = Oac::for_type(&c.ty, 4000, ncharset);
                    if ver >= PREFETCH_VERSION {
                        o.flags2 = FL2_LOB_PREFETCH;
                        o.chars = lob_prefetch;
                    }
                }
                119 => o = Oac::for_type(&SqlType::Json, JSON_SIZE, ncharset),
                109 | 111 => {
                    o.flags = 3;
                    o.size = if o.dty == 109 { 11 } else { 4000 };
                }
                11 | 104 => o = Oac::for_type(&SqlType::Rowid, 128, ncharset),
                _ => {
                    o = Oac::for_type(&c.ty, o.size, ncharset);
                    if o.dty == 2 {
                        o.size = 22;
                    }
                }
            }
            o
        })
        .collect()
}

/// Type information for a bind of a named type.
pub fn named(ty: &SqlType) -> Option<&Arc<ObjectType>> {
    if let SqlType::Object(t) = ty { Some(t) } else { None }
}
