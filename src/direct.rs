//! Direct path load: writes formatted rows straight into table blocks, bypassing SQL.
use crate::connection::Connection;
use crate::error::{Error, Result};
use crate::exec::read_describe_fields;
use crate::rpc::{msg, op};
use crate::statement::{Column, ToBind};
use crate::ttc::charset;
use crate::ttc::codec::Read;
use crate::types::value::scalar_wire;
use crate::types::{SqlType, Value};

/// Stream buffer flushed to the server once full.
const BUFFER: usize = 64 * 1024 - 16;

/// Row piece header flags.
const FAST: u8 = 0x10;
const FIRST: u8 = 0x08;
const LAST: u8 = 0x04;
const FROM_PREVIOUS: u8 = 0x02;
const TO_NEXT: u8 = 0x01;
/// Largest row piece, including its header.
const MAX_PIECE: usize = 0xfff0;

/// Options for [`Connection::direct_load`].
#[derive(Debug, Clone, Default)]
pub struct DirectOptions {
    pub schema: Option<String>,
    /// Loads a single partition or subpartition.
    pub partition: Option<String>,
    /// Allows several sessions to load the same segment at once.
    pub parallel: bool,
    /// Does not write redo for the loaded data.
    pub nolog: bool,
}

/// A direct path load in progress. Nothing is visible until [`DirectLoad::finish`] and a commit;
/// dropping the load aborts it.
pub struct DirectLoad {
    conn: Connection,
    cursor: u32,
    version: u32,
    columns: Vec<Column>,
    buf: Vec<u8>,
    rows: u64,
    done: bool,
}

/// Reads `ub2 count` followed by numbers.
fn numbers(r: &mut impl Read) -> Result<Vec<u32>> {
    let n = r.ub2()?;
    (0..n).map(|_| r.ub4()).collect()
}

const STREAM_VERSION: u32 = 400;
/// The last version with the row format of 9i.
const OLD_VERSION: u32 = 200;

/// Input values of the prepare call, by position.
fn prepare_values(o: &DirectOptions) -> Vec<u32> {
    let mut v = vec![0; 27];
    v[0] = STREAM_VERSION; // interface version
    v[1] = STREAM_VERSION;
    v[3] = o.nolog as u32;
    v[4] = o.parallel as u32;
    v[13] = 1;
    v[14] = 1; // wait for DML locks
    v
}

const AL16UTF16: u16 = 2000;
/// Character sets with ids from here on have characters of several bytes.
const FIRST_MULTI_BYTE: u16 = 800;

impl Connection {
    /// Starts loading `columns` of `table`. The table stays locked until the transaction ends.
    pub fn direct_load(&self, table: &str, columns: &[&str], o: &DirectOptions) -> Result<DirectLoad> {
        let mut c = self.lock()?;
        let mut kv = c.writer();
        let mut n = 0;
        let mut add = |text: &str, key: u16| {
            kv.keyword(text.as_bytes(), &[], key);
            n += 1;
        };
        add(table, 1);
        if let Some(s) = &o.schema {
            add(s, 2);
        }
        if let Some(p) = &o.partition {
            add(p, 3);
        }
        columns.iter().for_each(|c| add(c, 4));
        let b = c
            .builder(op::DIRECT_PREPARE)?
            .int("dppopc", 1)
            .data("dppiparm", kv.buf)
            .int("dppiparml", n)
            .ub4s("dppi4", "dppi4l", &prepare_values(o))
            .out("dppuds")
            .out("dpprnuds")
            .out("dppoparm")
            .out("dppoparml")
            .out("dppo4")
            .out("dppo4l");
        let mut cols = vec![];
        let mut values = vec![];
        c.call(op::DIRECT_PREPARE, b, &mut |c, m| {
            if m == msg::PARAMETER {
                let ver = c.ver;
                cols = read_describe_fields(&mut c.net, ver)?;
                for _ in 0..c.net.ub2()? {
                    c.net.keyword()?;
                }
                values = numbers(&mut c.net)?;
            }
            Ok(m == msg::PARAMETER)
        })?
        .check()?;
        let cursor = *values.get(3).ok_or_else(|| Error::proto("direct path prepare returned no cursor"))?;
        drop(c);
        // The server answers with the stream version it knows: 400 since 11.1, 300 in 10g, 200 in 9i.
        let version = values.get(1).copied().filter(|v| (1..=STREAM_VERSION).contains(v)).unwrap_or(STREAM_VERSION);
        let load = DirectLoad { conn: self.clone(), cursor, version, columns: cols, buf: vec![], rows: 0, done: false };
        if load.columns.len() != columns.len() {
            return Err(Error::proto(format!("direct path prepare described {} of {} columns", load.columns.len(), columns.len())));
        }
        Ok(load)
    }
}

/// Row formats of the stream.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Form {
    /// Row pieces with their length.
    Fast,
    /// Row pieces without, for tables with LOB columns.
    Plain,
    /// 9i, version 200: likewise without, and every column has a length of two bytes.
    Old,
}

/// Appends a column's length prefix and data.
fn put_column(out: &mut Vec<u8>, v: &[u8], form: Form) {
    if form == Form::Old {
        out.extend_from_slice(&(v.len() as u16).to_be_bytes());
    } else if v.len() <= 250 {
        out.push(v.len() as u8);
    } else {
        out.push(0xfe);
        out.extend_from_slice(&(v.len() as u16).to_be_bytes());
    }
    out.extend_from_slice(v);
}

/// Encodes one row as one or more row pieces. `None` is NULL.
fn encode_row(out: &mut Vec<u8>, row: &[Option<Vec<u8>>], form: Form) {
    let fast = form == Form::Fast;
    let base = if fast { FAST } else { 0 };
    let mut flags = base | FIRST;
    let mut start = out.len();
    let mut count = 0u8;
    let open = |out: &mut Vec<u8>| out.resize(out.len() + if fast { 4 } else { 2 }, 0);
    let close = |out: &mut Vec<u8>, start: usize, flags: u8, count: u8| {
        let len = (out.len() - start) as u16;
        out[start] = flags;
        if fast {
            out[start + 1..start + 3].copy_from_slice(&len.to_be_bytes());
        }
        out[start + if fast { 3 } else { 1 }] = count;
    };
    open(out);
    for v in row {
        let mut rest = match v {
            Some(v) if !v.is_empty() => &v[..],
            _ => {
                if count == 255 || out.len() - start + 1 > MAX_PIECE {
                    close(out, start, flags, count);
                    (flags, start, count) = (base, out.len(), 0);
                    open(out);
                }
                out.extend_from_slice(if form == Form::Old { &[0xff, 0xff] } else { &[0xff] });
                count += 1;
                continue;
            }
        };
        loop {
            let room = MAX_PIECE.saturating_sub(out.len() - start + 3);
            // Starts a new piece rather than splitting off a tiny fragment.
            if count == 255 || (rest.len() > room && room < 256) {
                close(out, start, flags, count);
                (flags, start, count) = (base, out.len(), 0);
                open(out);
                continue;
            }
            let n = rest.len().min(room);
            put_column(out, &rest[..n], form);
            count += 1;
            rest = &rest[n..];
            if rest.is_empty() {
                break;
            }
            close(out, start, flags | TO_NEXT, count);
            (flags, start, count) = (base | FROM_PREVIOUS, out.len(), 0);
            open(out);
        }
    }
    close(out, start, flags | LAST, count);
}

impl DirectLoad {
    pub fn columns(&self) -> &[Column] {
        &self.columns
    }
    pub fn rows_loaded(&self) -> u64 {
        self.rows
    }

    /// Adds one row, with values in the order of the column list.
    pub fn row(&mut self, values: &[&dyn ToBind]) -> Result<()> {
        let v = values.iter().map(|v| v.to_bind().value).collect::<Vec<_>>();
        self.row_values(&v)
    }

    pub fn row_values(&mut self, values: &[Value]) -> Result<()> {
        if self.done {
            return Err(Error::Usage("the load has already ended".into()));
        }
        if values.len() != self.columns.len() {
            return Err(Error::Usage(format!("expected {} values, got {}", self.columns.len(), values.len())));
        }
        let mut row = Vec::with_capacity(values.len());
        for (v, c) in values.iter().zip(&self.columns) {
            row.push(match v {
                Value::Null if !c.nullable => return Err(Error::Usage(format!("column {} is NOT NULL", c.name))),
                Value::Null => None,
                v => Some(self.wire(v, c)?),
            });
        }
        let form = match self.version {
            ..=OLD_VERSION => Form::Old,
            _ if self.columns.iter().any(|c| c.ty.is_lob()) => Form::Plain,
            _ => Form::Fast,
        };
        encode_row(&mut self.buf, &row, form);
        self.rows += 1;
        if self.buf.len() >= BUFFER { self.flush() } else { Ok(()) }
    }

    fn wire(&self, v: &Value, c: &Column) -> Result<Vec<u8>> {
        // Rows go into the data blocks as they are, so text must be in the database character set.
        if c.ty == SqlType::TimestampLtz {
            self.conn.db_zone()?;
        }
        let mut cs = self.conn.charsets();
        if c.ty.is_lob() {
            cs.1 = AL16UTF16;
        }
        // LOB columns take their contents in place. National text and, in databases with a multi-byte
        // character set, all text of LOBs is stored in UTF-16.
        let ty = match &c.ty {
            SqlType::Clob if cs.0 >= FIRST_MULTI_BYTE => SqlType::NVarchar,
            SqlType::Clob | SqlType::Long => SqlType::Varchar,
            SqlType::NClob => SqlType::NVarchar,
            SqlType::Blob | SqlType::LongRaw => SqlType::Raw,
            t => t.clone(),
        };
        if matches!((v, &ty), (Value::Text(t), SqlType::Varchar | SqlType::Char) if !charset::plain(t, cs.0)) {
            self.conn.prepare_text()?;
        }
        let mut w = scalar_wire(v, &ty, cs).map_err(|e| Error::Convert(format!("column {}: {e}", c.name)))?;
        if matches!(ty, SqlType::Timestamp | SqlType::TimestampLtz) && w.len() == 11 && w.ends_with(&[0; 4]) {
            // Databases store whole seconds without a fraction, and 9i takes the two forms for different times.
            w.truncate(7);
        }
        if self.version <= OLD_VERSION && c.ty.is_lob() && ty == SqlType::NVarchar && self.conn.server_is_little_endian() {
            // 9i stores this text in its own byte order.
            w.chunks_exact_mut(2).for_each(|u| u.swap(0, 1));
        }
        if c.size > 0 && w.len() > c.size as usize && matches!(ty, SqlType::Varchar | SqlType::NVarchar | SqlType::Char | SqlType::NChar | SqlType::Raw) && ty == c.ty {
            return Err(Error::Convert(format!("column {}: {} bytes exceed the maximum of {}", c.name, w.len(), c.size)));
        }
        Ok(w)
    }

    /// Sends buffered rows.
    pub fn flush(&mut self) -> Result<()> {
        if self.buf.is_empty() {
            return Ok(());
        }
        let mut c = self.conn.lock()?;
        let b = c
            .builder(op::DIRECT_LOAD)?
            .int("dplscsr", self.cursor as i64)
            .text("dplsbuf", "dplsbfl", &self.buf)
            .int("dplsvrsn", self.version as i64)
            .out("dplso4")
            .out("dplso4l");
        self.buf.clear();
        c.call(op::DIRECT_LOAD, b, &mut |c, m| {
            if m == msg::PARAMETER {
                numbers(&mut c.net)?;
            }
            Ok(m == msg::PARAMETER)
        })?
        .check()
        .map(drop)
    }

    fn operate(&mut self, opcode: i64, input: &[u32]) -> Result<()> {
        let mut c = self.conn.lock()?;
        let b = c
            .builder(op::DIRECT_OP)?
            .int("dpmopopc", opcode)
            .int("dpmopcsr", self.cursor as i64)
            .ub4s("dpmopi4", "dpmopi4l", input)
            .out("dpmopo4")
            .out("dpmopo4l");
        c.call(op::DIRECT_OP, b, &mut |c, m| {
            if m == msg::PARAMETER {
                numbers(&mut c.net)?;
            }
            Ok(m == msg::PARAMETER)
        })?
        .check()
        .map(drop)
    }

    /// Makes the rows loaded so far permanent and continues.
    pub fn save(&mut self) -> Result<()> {
        self.flush()?;
        self.operate(4, &[1])
    }

    /// Completes the load and maintains indexes. Commit the transaction afterwards.
    /// Returns the number of rows sent.
    pub fn finish(mut self) -> Result<u64> {
        self.flush()?;
        self.done = true;
        self.operate(2, &[])?;
        Ok(self.rows)
    }

    /// Discards everything since the last save.
    pub fn abort(mut self) -> Result<()> {
        self.done = true;
        self.operate(1, &[])
    }
}

impl Drop for DirectLoad {
    fn drop(&mut self) {
        if !self.done {
            let _ = self.operate(1, &[]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reassembles rows from a stream.
    fn decode(mut b: &[u8]) -> Vec<Vec<Option<Vec<u8>>>> {
        let (mut rows, mut row): (Vec<_>, Vec<Option<Vec<u8>>>) = (vec![], vec![]);
        while !b.is_empty() {
            let (f, len, n) = (b[0], u16::from_be_bytes([b[1], b[2]]) as usize, b[3]);
            let mut p = &b[4..len];
            for i in 0..n {
                let col = match p[0] {
                    0xff => {
                        p = &p[1..];
                        None
                    }
                    0xfe => {
                        let l = u16::from_be_bytes([p[1], p[2]]) as usize;
                        let v = p[3..3 + l].to_vec();
                        p = &p[3 + l..];
                        Some(v)
                    }
                    l => {
                        let v = p[1..1 + l as usize].to_vec();
                        p = &p[1 + l as usize..];
                        Some(v)
                    }
                };
                if i == 0 && f & FROM_PREVIOUS != 0 {
                    row.last_mut().unwrap().as_mut().unwrap().extend(col.unwrap());
                } else {
                    row.push(col);
                }
            }
            assert!(p.is_empty());
            if f & LAST != 0 {
                rows.push(std::mem::take(&mut row));
            }
            b = &b[len..];
        }
        rows
    }

    #[test]
    fn small_row_layout() {
        let mut b = vec![];
        encode_row(&mut b, &[Some(vec![0xc1, 2]), None, Some(b"abc".to_vec())], Form::Fast);
        assert_eq!(b, [0x1c, 0, 12, 3, 2, 0xc1, 2, 0xff, 3, b'a', b'b', b'c']);
    }

    #[test]
    fn long_and_wide_rows_split_into_pieces() {
        let big: Vec<u8> = (0..200_000u32).map(|i| i as u8).collect();
        let r1 = vec![Some(vec![1; 251]), Some(big), None, Some(vec![9])];
        let r2: Vec<_> = (0..600).map(|i| (i % 3 != 0).then(|| vec![i as u8; 300])).collect();
        let mut b = vec![];
        encode_row(&mut b, &r1, Form::Fast);
        encode_row(&mut b, &r2, Form::Fast);
        assert_eq!(decode(&b), [r1, r2]);
    }

    #[test]
    fn rows_for_9i() {
        let mut b = vec![];
        encode_row(&mut b, &[Some(vec![0xc1, 2]), None, Some(vec![b'A'; 300])], Form::Old);
        assert_eq!(b[..10], [12, 3, 0, 2, 0xc1, 2, 0xff, 0xff, 1, 44]);
        assert_eq!(b.len(), 310);
    }
}
