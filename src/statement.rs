//! Prepared statements, binds, rows and cursors.
use crate::connection::Connection;
use crate::error::{BatchError, Error, Result};
use crate::failover::FailoverMode;
use crate::exec::{self, defines_for, encode_rows, flag, opt, Execute, Oac, Receiver, Reply, Slot};
use crate::rpc::op;
use crate::sql::{self, Kind, Parsed};
use crate::types::datetime::Zone;
use crate::types::rowid::Rowid;
use crate::types::value::{localize, scalar_wire, FromValue, SqlType, Value};
use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};

pub use crate::exec::{Column, Dir};

/// A bind value with optional type, direction and size.
#[derive(Debug, Clone, Default)]
pub struct Bind {
    pub ty: Option<SqlType>,
    pub dir: Dir,
    pub size: Option<u32>,
    pub value: Value,
    pub array: Option<u32>,
    /// See [`Bind::with_chars`].
    pub chars: Option<u32>,
}

impl Bind {
    /// IN bind with an explicit type.
    pub fn typed(v: impl Into<Value>, ty: SqlType) -> Bind {
        Bind { ty: Some(ty), value: v.into(), ..Default::default() }
    }
    /// OUT bind with the default maximum size of its type.
    pub fn out(ty: SqlType) -> Bind {
        Bind { ty: Some(ty), dir: Dir::Out, ..Default::default() }
    }
    /// OUT bind for up to `size` bytes.
    pub fn out_sized(ty: SqlType, size: u32) -> Bind {
        Bind { ty: Some(ty), dir: Dir::Out, size: Some(size), ..Default::default() }
    }
    /// IN OUT bind.
    pub fn in_out(v: impl Into<Value>, ty: SqlType) -> Bind {
        Bind { ty: Some(ty), dir: Dir::InOut, value: v.into(), ..Default::default() }
    }
    /// PL/SQL index-by table holding at most `max` elements.
    pub fn array<T: Into<Value>>(ty: SqlType, items: impl IntoIterator<Item = T>, max: u32) -> Bind {
        Bind { ty: Some(ty), value: Value::Array(items.into_iter().map(Into::into).collect()), array: Some(max), ..Default::default() }
    }
    /// Changes the direction.
    pub fn with_dir(mut self, d: Dir) -> Bind {
        self.dir = d;
        self
    }
    /// Sets the maximum size in bytes.
    pub fn with_size(mut self, n: u32) -> Bind {
        self.size = Some(n);
        self
    }
    /// Declares a text of at most `n` characters, like `VARCHAR2(n CHAR)`, with room for the bytes of any `n` characters.
    /// Expressions with the bind have [`Column::char_semantics`] then.
    pub fn with_chars(mut self, n: u32) -> Bind {
        self.chars = Some(n);
        self.size = Some(n.saturating_mul(4));
        self
    }
}

/// Anything usable as a statement parameter.
pub trait ToBind {
    fn to_bind(&self) -> Bind;
}
impl ToBind for Bind {
    fn to_bind(&self) -> Bind {
        self.clone()
    }
}
impl ToBind for Value {
    fn to_bind(&self) -> Bind {
        Bind { value: self.clone(), ..Default::default() }
    }
}
impl<T: ToBind + ?Sized> ToBind for &T {
    fn to_bind(&self) -> Bind {
        (**self).to_bind()
    }
}
impl<T: ToBind> ToBind for Option<T> {
    fn to_bind(&self) -> Bind {
        self.as_ref().map_or_else(Bind::default, ToBind::to_bind)
    }
}
macro_rules! to_bind { ($($t:ty)*) => { $(impl ToBind for $t { fn to_bind(&self) -> Bind { Bind { value: self.clone().into(), ..Default::default() } } })* } }
to_bind!(i8 i16 i32 i64 i128 isize u8 u16 u32 u64 usize f32 f64 bool String Vec<u8> crate::types::Number crate::types::Timestamp crate::types::IntervalYM crate::types::IntervalDS Rowid crate::lob::Lob crate::types::Object crate::types::Json Cursor);
impl ToBind for str {
    fn to_bind(&self) -> Bind {
        Bind { value: self.into(), ..Default::default() }
    }
}
impl ToBind for [u8] {
    fn to_bind(&self) -> Bind {
        Bind { value: self.into(), ..Default::default() }
    }
}

/// A parameter list.
///
/// Positional: a tuple `&(1, "x")`, an array or slice of one type `&[1, 2]`, a `Vec`, or
/// [`params!`](crate::params). Named: [`named!`](crate::named). No parameters: `&()`.
pub trait Params {
    /// Produces binds in the order of `names`.
    fn resolve(&self, names: &[String]) -> Result<Vec<Bind>>;
}
fn positional(b: Vec<Bind>, names: &[String]) -> Result<Vec<Bind>> {
    if b.len() == names.len() {
        return Ok(b);
    }
    Err(Error::Usage(format!("statement has {} bind positions, got {} values", names.len(), b.len())))
}
impl Params for () {
    fn resolve(&self, names: &[String]) -> Result<Vec<Bind>> {
        positional(vec![], names)
    }
}
impl<T: ToBind> Params for [T] {
    fn resolve(&self, names: &[String]) -> Result<Vec<Bind>> {
        positional(self.iter().map(ToBind::to_bind).collect(), names)
    }
}
impl<T: ToBind, const N: usize> Params for [T; N] {
    fn resolve(&self, names: &[String]) -> Result<Vec<Bind>> {
        self.as_slice().resolve(names)
    }
}
impl<T: ToBind> Params for Vec<T> {
    fn resolve(&self, names: &[String]) -> Result<Vec<Bind>> {
        self.as_slice().resolve(names)
    }
}
macro_rules! tuples { ($($($t:ident)+;)*) => { $(
    impl<$($t: ToBind),+> Params for ($($t,)+) {
        #[allow(non_snake_case)]
        fn resolve(&self, names: &[String]) -> Result<Vec<Bind>> {
            let ($($t,)+) = self;
            positional(vec![$($t.to_bind()),+], names)
        }
    }
)* } }
tuples! {
    A; A B; A B C; A B C D; A B C D E; A B C D E F; A B C D E F G; A B C D E F G H; A B C D E F G H I; A B C D E F G H I J;
    A B C D E F G H I J K; A B C D E F G H I J K L;
}

/// Binds by name; built by [`named!`](crate::named).
#[derive(Debug, Clone, Default)]
pub struct Named(pub Vec<(String, Bind)>);

impl Params for Named {
    fn resolve(&self, names: &[String]) -> Result<Vec<Bind>> {
        let eq = |a: &str, n: &str| a.trim_start_matches(':').eq_ignore_ascii_case(n);
        if let Some((n, _)) = self.0.iter().find(|(a, _)| !names.iter().any(|n| eq(a, n))) {
            return Err(Error::Usage(format!("statement has no bind named {n}")));
        }
        names.iter().map(|n| self.0.iter().find(|(a, _)| eq(a, n)).map(|x| x.1.clone()).ok_or_else(|| Error::Usage(format!("no value for bind :{n}")))).collect()
    }
}

/// Positional parameters of mixed types, without the tuple size limit.
#[macro_export]
macro_rules! params {
    ($($v:expr),* $(,)?) => { vec![$($crate::ToBind::to_bind(&$v)),*] as Vec<$crate::Bind> };
}
/// Named parameters: `named! { "id" => 1, "name" => "x" }`.
#[macro_export]
macro_rules! named {
    ($($n:expr => $v:expr),* $(,)?) => { $crate::statement::Named(vec![$(($n.to_string(), $crate::ToBind::to_bind(&$v))),*]) };
}

/// Server-side cursor of a parsed statement.
#[derive(Debug, Default, Clone)]
pub(crate) struct Parsing {
    pub id: u32,
    pub columns: Arc<[Column]>,
    pub defines: Vec<Oac>,
    pub defined: bool,
    pub sql_id: String,
    /// Incremented by every execution, invalidating older result sets.
    pub generation: u64,
    /// Session the cursor belongs to.
    pub epoch: u64,
}

pub(crate) struct Handle {
    conn: Connection,
    sql: String,
    parsed: Parsed,
    state: Mutex<Parsing>,
}

impl Handle {
    /// Locks the cursor state, forgetting a cursor of a session that no longer exists.
    fn state(&self) -> Result<MutexGuard<'_, Parsing>> {
        let epoch = self.conn.revive()?;
        let mut st = self.state.lock().unwrap();
        if st.epoch != epoch {
            *st = Parsing { generation: st.generation, epoch, ..Default::default() };
        }
        Ok(st)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let s = std::mem::take(self.state.get_mut().unwrap_or_else(|e| e.into_inner()));
        self.conn.release_statement(&self.sql, s, self.parsed.kind != Kind::Ddl);
    }
}

/// Orientation of a scrollable fetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scroll {
    Next,
    Prior,
    First,
    Last,
    /// Row number, starting at 1.
    Absolute(i32),
    /// Offset from the current row.
    Relative(i32),
}

/// Outcome of a DML, DDL or PL/SQL execution.
#[derive(Debug, Clone, Default)]
pub struct Executed {
    /// Rows affected.
    pub rows: u64,
    /// Rowid of the last row affected.
    pub rowid: Option<Rowid>,
    /// Failed iterations of a batch run with [`Statement::batch_errors`].
    pub errors: Vec<BatchError>,
    /// The statement was compiled with errors (`CREATE PROCEDURE` and similar).
    pub compiled_with_errors: bool,
    /// Rows affected by each iteration of a batch run with [`Statement::row_counts`].
    pub row_counts: Vec<u64>,
    /// Result sets that PL/SQL returned with `DBMS_SQL.RETURN_RESULT`, in order.
    pub results: Vec<Cursor>,
    out: Vec<Option<Value>>,
    names: Vec<String>,
}

impl Executed {
    fn find(&self, i: impl RowIndex) -> Result<&Value> {
        let i = i.position(&self.names)?;
        self.out.get(i).and_then(Option::as_ref).ok_or_else(|| Error::Usage(format!("bind {i} returned nothing")))
    }
    /// OUT value by zero-based bind position or by name.
    pub fn out<T: FromValue>(&self, i: impl RowIndex) -> Result<T> {
        self.find(i)?.get()
    }
    /// All values of a `RETURNING INTO` bind or PL/SQL table.
    pub fn out_all<T: FromValue>(&self, i: impl RowIndex) -> Result<Vec<T>> {
        match self.find(i)? {
            Value::Array(a) => a.iter().map(Value::get).collect(),
            v => Ok(vec![v.get()?]),
        }
    }
}

/// A prepared statement. Dropping it returns the server cursor to the statement cache.
pub struct Statement {
    h: Arc<Handle>,
    fetch_size: u32,
    prefetch: u32,
    lob_prefetch: u32,
    batch_errors: bool,
    row_counts: bool,
    registration: u64,
    query_id: u64,
}

impl Statement {
    pub(crate) fn new(conn: &Connection, text: &str) -> Statement {
        let parsed = sql::parse(text);
        // Trailing semicolons are only valid after PL/SQL blocks.
        let state = conn.cached_statement(text);
        let o = conn.options();
        Statement {
            h: Arc::new(Handle { conn: conn.clone(), sql: text.to_string(), parsed, state: Mutex::new(state) }),
            fetch_size: o.fetch_size,
            prefetch: 0,
            lob_prefetch: o.lob_prefetch,
            batch_errors: false,
            row_counts: false,
            registration: 0,
            query_id: 0,
        }
    }
    pub fn sql(&self) -> &str {
        &self.h.sql
    }
    pub fn kind(&self) -> Kind {
        self.h.parsed.kind
    }
    /// Names of the bind positions.
    pub fn bind_names(&self) -> &[String] {
        &self.h.parsed.binds
    }
    /// Rows transferred per round trip.
    pub fn fetch_size(&mut self, rows: u32) -> &mut Self {
        self.fetch_size = rows.max(1);
        self
    }
    /// Rows that come with the execution of a query, instead of a whole batch. The first execution then also brings
    /// rows and not only their description, which saves a round trip for small results. Zero is the default.
    pub fn prefetch(&mut self, rows: u32) -> &mut Self {
        self.prefetch = rows;
        self
    }
    /// Characters or bytes of each LOB delivered with the row.
    pub fn lob_prefetch(&mut self, n: u32) -> &mut Self {
        self.lob_prefetch = n;
        self.h.state.lock().unwrap().defined = false;
        self
    }
    /// Continue array DML past failing rows and report them in [`Executed::errors`].
    pub fn batch_errors(&mut self, on: bool) -> &mut Self {
        self.batch_errors = on;
        self
    }
    /// Reports the rows affected by each iteration of array DML in [`Executed::row_counts`]. Needs a
    /// 12.1 server; older ones report nothing.
    pub fn row_counts(&mut self, on: bool) -> &mut Self {
        self.row_counts = on;
        self
    }
    /// The `SQL_ID` of the statement in `V$SQL`, known after it was executed on a 12.2 server or later.
    pub fn sql_id(&self) -> Option<String> {
        let s = self.h.state.lock().unwrap().sql_id.clone();
        (!s.is_empty()).then_some(s)
    }
    /// Associates the query with a change notification registration.
    pub fn registration(&mut self, id: u64) -> &mut Self {
        self.registration = id;
        self
    }
    /// Query id assigned when executed under a registration for query-level notification.
    pub fn query_id(&self) -> u64 {
        self.query_id
    }

    fn slots(&self, rows: Vec<Vec<Bind>>) -> Result<Vec<Slot>> {
        let plsql = self.kind() == Kind::PlSql;
        let conn = &self.h.conn;
        let mut out = Vec::new();
        let count = self.h.parsed.binds.len();
        let mut cols: Vec<Vec<Bind>> = (0..count).map(|_| Vec::with_capacity(rows.len())).collect();
        for r in rows {
            for (c, b) in cols.iter_mut().zip(r) {
                c.push(b);
            }
        }
        for (pos, col) in cols.into_iter().enumerate() {
            let array = col.iter().filter_map(|b| b.array).max();
            let chars = col.iter().filter_map(|b| b.chars).max();
            let mut dir = col.first().map_or(Dir::In, |b| b.dir);
            if self.h.parsed.returning_from.is_some_and(|r| pos >= r) {
                dir = Dir::Out;
            }
            let mut ty = match col.iter().find_map(|b| b.ty.clone()) {
                Some(t) => t,
                None => col.iter().filter(|b| !b.value.is_null()).map(|b| b.value.sql_type()).reduce(widest).unwrap_or(SqlType::Varchar),
            };
            if ty == SqlType::Json && self.h.conn.protocol_version() < crate::exec::VERSION_JSON {
                if dir != Dir::In {
                    return Err(Error::Usage("the server has no JSON type; fetch the text instead".into()));
                }
                ty = SqlType::Varchar;
            }
            if matches!(ty, SqlType::BinaryFloat | SqlType::BinaryDouble) && self.h.conn.protocol_version() < 3 {
                ty = SqlType::Number; // 9i has no other
            }
            let mut values = Vec::with_capacity(col.len());
            let mut size = col.iter().filter_map(|b| b.size).max().unwrap_or(0);
            let mut longest = 0;
            for b in col {
                let mut v = if let Value::Xml(x) = b.value { x.content } else { b.value };
                if let (Value::Json(j), true) = (&v, ty != SqlType::Json) {
                    v = if matches!(ty, SqlType::Blob | SqlType::Raw) { Value::Bytes(j.to_string().into_bytes()) } else { Value::Text(conn.json_text(j)) };
                }
                if let (Value::Text(_) | Value::Bytes(_), true) = (&v, ty.is_lob()) {
                    v = Value::Lob(conn.temp_lob_from(&ty, &v)?);
                }
                if let (Value::Lob(l), true) = (&v, matches!(ty, SqlType::Varchar | SqlType::NVarchar | SqlType::Char | SqlType::NChar | SqlType::Raw | SqlType::Long | SqlType::LongRaw)) {
                    // Read now, because the connection is busy while the values are written.
                    v = if l.is_text() { Value::Text(l.read_to_string()?) } else { Value::Bytes(l.read_to_vec()?) };
                }
                if matches!(ty, SqlType::Varchar | SqlType::NVarchar | SqlType::Char | SqlType::NChar | SqlType::Raw) {
                    let mut measure = |v: &Value| -> Result<()> {
                        if !v.is_null() {
                            longest = longest.max(scalar_wire(v, &ty, (crate::ttc::caps::AL32UTF8, conn.ncharset(), None))?.len() as u32);
                        }
                        Ok(())
                    };
                    match &v {
                        Value::Array(a) => a.iter().try_for_each(&mut measure)?,
                        v => measure(v)?,
                    }
                }
                values.push(v);
            }
            let variable = matches!(ty, SqlType::Varchar | SqlType::NVarchar | SqlType::Char | SqlType::NChar | SqlType::Raw);
            if size == 0 {
                size = match (variable, dir) {
                    (true, Dir::In) => longest,
                    (true, _) if plsql => 32767,
                    _ => ty.default_size(),
                };
            }
            size = size.max(longest);
            if variable {
                // Rounded up so that slightly longer values later do not force a new child cursor.
                size = [32, 128, 2000, 4000, 8000, 16000, 32767].into_iter().find(|s| *s >= size).unwrap_or(size);
                if plsql && size > 32767 {
                    let lob = match ty {
                        SqlType::Raw => SqlType::Blob,
                        SqlType::NVarchar | SqlType::NChar => SqlType::NClob,
                        _ => SqlType::Clob,
                    };
                    for v in &mut values {
                        if !v.is_null() {
                            *v = Value::Lob(conn.temp_lob_from(&lob, v)?);
                        }
                    }
                    (ty, size) = (lob, 4000);
                } else if !plsql && size > 4000 && dir == Dir::In {
                    ty = if ty == SqlType::Raw { SqlType::LongRaw } else { SqlType::Long };
                    size = 0x7fff_ffff;
                }
            }
            if ty == SqlType::TimestampLtz {
                // The server converts these; the type itself would need the database's time zone.
                let zoned = |v: &Value| matches!(v, Value::Timestamp(t) if t.zone != Zone::None);
                let given = values.iter().filter(|v| matches!(v, Value::Timestamp(_))).count();
                ty = match values.iter().filter(|v| zoned(v)).count() {
                    0 if given > 0 => SqlType::Timestamp,
                    n if n == given => SqlType::TimestampTz,
                    _ => return Err(Error::Usage("give all or none of the timestamps for one bind a time zone".into())),
                };
            }
            out.push(Slot { ty, dir, size, array, chars, values });
        }
        if self.h.parsed.returning_from.is_some() {
            // Input values for RETURNING positions are ignored by the server.
            for s in out.iter_mut().filter(|s| s.dir == Dir::Out) {
                s.values.clear();
            }
        }
        Ok(out)
    }

    /// Runs the statement once, or once per row of binds for DML.
    fn run(&mut self, rows: Vec<Vec<Bind>>, flags: u32) -> Result<Reply> {
        if self.h.conn.failover_mode().is_none() {
            return self.run_once(rows, flags);
        }
        match self.run_once(rows.clone(), flags) {
            Err(e) if e.is_fatal() && !self.h.conn.is_alive() => {
                if self.kind() == Kind::Query {
                    return self.run_once(rows, flags);
                }
                // Whether the statement took effect is unknown.
                self.h.conn.revive()?;
                Err(Error::Net { code: 25408, message: format!("can not safely replay call after: {e}") })
            }
            r => r,
        }
    }

    fn run_once(&mut self, rows: Vec<Vec<Bind>>, flags: u32) -> Result<Reply> {
        let h = &self.h;
        let conn = &h.conn;
        let kind = h.parsed.kind;
        let iterations = rows.len().max(1);
        let slots = self.slots(rows)?;
        let mut st = h.state()?;
        st.generation += 1;
        let query = kind == Kind::Query;
        let plsql = kind == Kind::PlSql;
        let parse = st.id == 0 || kind == Kind::Ddl;
        let returning = h.parsed.returning_from;
        let mut options = opt::EXECUTE;
        if parse {
            options |= opt::PARSE;
        }
        if !slots.is_empty() {
            options |= opt::BIND;
        }
        if (plsql && !slots.is_empty()) || returning.is_some() {
            options |= opt::PLSQL_BIND;
        } else if !plsql {
            options |= opt::NOT_PLSQL;
        }
        if conn.options().autocommit && !query {
            options |= opt::COMMIT;
        }
        // Columns are unknown until the first execution. Without PREFETCH that one only describes; with it, the rows
        // come in the types of the description.
        let described = !parse && !st.columns.is_empty();
        let count = match (query, described) {
            (true, true) if self.prefetch > 0 => self.prefetch,
            (true, true) => self.fetch_size,
            (true, false) if flags & flag::SCROLLABLE == 0 => self.prefetch,
            _ => 0,
        };
        let fetch = described && count > 0;
        if count > 0 {
            options |= opt::FETCH;
        }
        if fetch && !st.defined {
            conn.zone_for(&st.columns)?;
            st.defines = defines_for(&st.columns, self.lob_prefetch, conn.ncharset(), conn.protocol_version());
            options |= opt::DEFINE;
        }
        if self.batch_errors {
            options |= opt::BATCH_ERRORS;
        }
        let defines = st.defines.clone();
        let mut e = Execute {
            options,
            cursor: st.id,
            sql: &h.sql,
            is_query: query,
            is_plsql: plsql,
            iterations: if query { count } else { iterations as u32 },
            flags: if self.row_counts && !query { flags | flag::ROW_COUNTS } else { flags },
            slots: &slots,
            row_data: vec![],
            defines: &defines,
            // A scrollable cursor starts at its first row.
            scroll: if flags & flag::SCROLLABLE != 0 { (1, 1) } else { (0, 0) },
            registration: self.registration,
        };
        let mut reply = {
            let mut c = conn.lock()?;
            if !slots.is_empty() {
                e.row_data = encode_rows(&slots, iterations, conn.charsets(), c.net.wire)?;
            }
            let body = e.body(&c)?;
            let mut r = Receiver::new(conn, defines.clone(), &slots, returning);
            r.extras = (e.wants_row_counts(c.ver), e.wants_sql_id(c.ver));
            r.run(&mut c, op::EXECUTE, &body)?
        };
        self.query_id = reply.query_id;
        if reply.end.cursor != 0 {
            st.id = reply.end.cursor;
        }
        if !reply.sql_id.is_empty() {
            st.sql_id = std::mem::take(&mut reply.sql_id);
        }
        if let Some(cols) = reply.columns.take() {
            // Rows that came along were read before it was known that the time zone is needed.
            if !reply.rows.is_empty() && cols.iter().any(|c| c.ty == SqlType::TimestampLtz) {
                let zone = conn.db_zone()?;
                for (v, c) in reply.rows.iter_mut().flat_map(|r| r.iter_mut().zip(&cols)).filter(|(_, c)| c.ty == SqlType::TimestampLtz) {
                    *v = localize(std::mem::take(v), c.oac.dty, Some(zone));
                }
            }
            st.columns = cols.into();
            st.defined = false;
        } else if fetch {
            st.defined = true;
        }
        // For a block this is an exception that it did not handle, otherwise the end of the rows.
        let not_found = plsql && reply.end.code == 1403;
        if not_found || !matches!(reply.end.code, 0 | 1403 | 24381) {
            // A failed parse leaves an unusable cursor behind.
            if parse {
                conn.discard_cursor(std::mem::take(&mut st.id), st.epoch);
                st.columns = Default::default();
            }
            return Err(reply.end.error());
        }
        drop(st);
        for (s, v) in slots.iter().zip(&mut reply.out) {
            if let (Some(t), Some(v)) = (exec::named(&s.ty), v.as_mut()) {
                conn.resolve_object(v, Some(t))?;
            }
            if let (Some(Value::Lob(old)), Some(Value::Lob(new))) = (s.values.first(), v.as_mut()) {
                old.adopt(new);
                *new = old.clone();
            }
        }
        Ok(reply)
    }

    fn executed(&self, r: Reply) -> Executed {
        let mut out = r.out;
        if self.h.parsed.returning_from.is_some() {
            // A single returned row reads naturally as a scalar.
            for v in out.iter_mut().flatten() {
                if let Value::Array(a) = v {
                    if a.len() == 1 {
                        *v = a.remove(0);
                    }
                }
            }
        }
        Executed {
            rows: if self.kind() == Kind::PlSql { 0 } else { r.end.rows },
            rowid: (!r.end.rowid.is_null()).then_some(r.end.rowid),
            errors: r.end.batch,
            compiled_with_errors: r.end.flags & 4 != 0 || r.end.warning & 0x20 != 0,
            row_counts: r.row_counts,
            results: r.implicit,
            out,
            names: self.h.parsed.binds.clone(),
        }
    }

    /// Executes DML, DDL or PL/SQL.
    pub fn execute(&mut self, params: &(impl Params + ?Sized)) -> Result<Executed> {
        let b = params.resolve(&self.h.parsed.binds)?;
        if self.kind() == Kind::Query {
            return Err(Error::Usage("use query() for SELECT statements".into()));
        }
        let r = self.run(vec![b], 0)?;
        Ok(self.executed(r))
    }

    /// Executes DML once per element of `rows` in a single round trip.
    pub fn execute_batch<P: Params>(&mut self, rows: &[P]) -> Result<Executed> {
        if rows.is_empty() {
            return Ok(Executed::default());
        }
        let b = rows.iter().map(|r| r.resolve(&self.h.parsed.binds)).collect::<Result<Vec<_>>>()?;
        if self.kind() == Kind::Query {
            return Err(Error::Usage("batches are for DML and PL/SQL".into()));
        }
        if self.kind() == Kind::PlSql && b.len() > 1 {
            // The server runs PL/SQL blocks with one set of binds per call.
            let mut last = Executed::default();
            for r in b {
                let r = self.run(vec![r], 0)?;
                last = self.executed(r);
            }
            return Ok(last);
        }
        let r = self.run(b, 0)?;
        Ok(self.executed(r))
    }

    /// Executes a query.
    pub fn query(&mut self, params: &(impl Params + ?Sized)) -> Result<Rows> {
        self.open(params, 0)
    }

    fn open(&mut self, params: &(impl Params + ?Sized), flags: u32) -> Result<Rows> {
        let b = params.resolve(&self.h.parsed.binds)?;
        if self.kind() != Kind::Query {
            return Err(Error::Usage("use execute() for statements that return no rows".into()));
        }
        let replay = (self.h.conn.failover_mode() == Some(FailoverMode::Select) && flags == 0).then(|| Replay { binds: b.clone(), delivered: 0, hash: 0 });
        let r = self.run(vec![b], flags)?;
        let st = self.h.state.lock().unwrap().clone();
        let mut rows = Rows {
            source: Source::Statement(self.h.clone(), st.generation),
            conn: self.h.conn.clone(),
            columns: st.columns.clone(),
            defines: st.defines.clone(),
            buffer: VecDeque::new(),
            previous: None,
            done: r.end.code == 1403,
            fetch_size: self.fetch_size,
            lob_prefetch: self.lob_prefetch,
            pending_define: !st.defined,
            replay,
        };
        rows.accept(r.rows)?;
        Ok(rows)
    }

    /// Executes a query with a scrollable cursor.
    pub fn query_scroll(&mut self, params: &(impl Params + ?Sized)) -> Result<ScrollRows> {
        // A scrollable cursor starts unfetched.
        {
            let mut st = self.h.state.lock().unwrap();
            if st.id != 0 {
                self.h.conn.discard_cursor(st.id, st.epoch);
                *st = Parsing { generation: st.generation, epoch: st.epoch, ..Default::default() };
            }
        }
        let rows = self.open(params, flag::SCROLLABLE | flag::NO_CANCEL_ON_EOF)?;
        Ok(ScrollRows { rows, position: 0, seen: 0, complete: false })
    }

    /// Parses without executing and returns the result columns.
    pub fn describe(&mut self) -> Result<Arc<[Column]>> {
        let st = self.h.state()?;
        if !st.columns.is_empty() || self.h.parsed.kind != Kind::Query {
            return Ok(st.columns.clone());
        }
        drop(st);
        self.parse()?;
        Ok(self.h.state()?.columns.clone())
    }

    /// Parses without executing, to check the statement. The server executes DDL such as `create table` nevertheless.
    pub fn parse(&mut self) -> Result<()> {
        let h = &self.h;
        let mut st = h.state()?;
        let is_query = h.parsed.kind == Kind::Query;
        let is_plsql = h.parsed.kind == Kind::PlSql;
        let e = Execute {
            options: opt::PARSE | if is_query { opt::DESCRIBE } else { 0 } | if is_plsql { 0 } else { opt::NOT_PLSQL },
            cursor: st.id,
            sql: &h.sql,
            is_query,
            is_plsql,
            iterations: 0,
            flags: 0,
            slots: &[],
            row_data: vec![],
            defines: &[],
            scroll: (0, 0),
            registration: 0,
        };
        let mut c = h.conn.lock()?;
        let body = e.body(&c)?;
        let mut r = Receiver::new(&h.conn, vec![], &[], None);
        r.extras = (false, e.wants_sql_id(c.ver));
        let r = r.run(&mut c, op::EXECUTE, &body)?;
        if r.end.code != 0 {
            return Err(r.end.error());
        }
        st.id = r.end.cursor;
        st.columns = r.columns.unwrap_or_default().into();
        st.sql_id = r.sql_id;
        Ok(())
    }
}

fn widest(a: SqlType, b: SqlType) -> SqlType {
    let rank = |t: &SqlType| match t {
        SqlType::Date => 1,
        SqlType::Timestamp => 2,
        SqlType::TimestampTz => 3,
        _ => 0,
    };
    match (&a, &b) {
        (SqlType::Number, SqlType::BinaryDouble) | (SqlType::BinaryFloat, SqlType::BinaryDouble) => b,
        _ if rank(&b) > rank(&a) && rank(&a) > 0 => b,
        _ => a,
    }
}

/// A REF CURSOR or nested cursor.
#[derive(Clone)]
pub struct Cursor(Arc<CursorInner>);

struct CursorInner {
    conn: Connection,
    epoch: u64,
    id: u32,
    columns: Arc<[Column]>,
}
impl Drop for CursorInner {
    fn drop(&mut self) {
        self.conn.discard_cursor(self.id, self.epoch);
    }
}
impl Cursor {
    pub(crate) fn new(conn: &Connection, id: u32, columns: Arc<[Column]>) -> Cursor {
        Cursor(Arc::new(CursorInner { conn: conn.clone(), epoch: conn.epoch(), id, columns }))
    }
    pub(crate) fn id(&self) -> u32 {
        self.0.id
    }
    pub fn columns(&self) -> &[Column] {
        &self.0.columns
    }
    /// Reads the cursor. Rows are consumed; a second call continues where the first stopped.
    pub fn rows(&self) -> Rows {
        let o = self.0.conn.options();
        Rows {
            conn: self.0.conn.clone(),
            columns: self.0.columns.clone(),
            defines: vec![],
            source: Source::Cursor(self.clone()),
            buffer: VecDeque::new(),
            previous: None,
            done: false,
            fetch_size: o.fetch_size,
            lob_prefetch: o.lob_prefetch,
            pending_define: true,
            replay: None,
        }
    }
}
impl PartialEq for Cursor {
    fn eq(&self, o: &Cursor) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}
impl fmt::Debug for Cursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Cursor({})", self.0.id)
    }
}

enum Source {
    Statement(Arc<Handle>, u64),
    Cursor(Cursor),
}

/// What is needed to continue a result set on another session.
struct Replay {
    binds: Vec<Bind>,
    delivered: u64,
    /// Checksum of the delivered rows.
    hash: u64,
}

impl Replay {
    fn add(&mut self, row: &[Value]) {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        self.hash.hash(&mut h);
        for v in row {
            match v {
                // Handles differ from session to session.
                Value::Lob(_) | Value::Cursor(_) | Value::Object(_) => 0u8.hash(&mut h),
                v => format!("{v:?}").hash(&mut h),
            }
        }
        self.hash = h.finish();
        self.delivered += 1;
    }
}

fn cannot_continue(why: &str) -> Error {
    Error::Net { code: 25401, message: format!("can not continue fetches: {why}") }
}

/// Rows of a query, fetched in batches as they are consumed.
pub struct Rows {
    source: Source,
    conn: Connection,
    columns: Arc<[Column]>,
    defines: Vec<Oac>,
    buffer: VecDeque<Vec<Value>>,
    previous: Option<Vec<Value>>,
    done: bool,
    fetch_size: u32,
    lob_prefetch: u32,
    pending_define: bool,
    replay: Option<Replay>,
}

impl Rows {
    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    fn accept(&mut self, mut rows: Vec<Vec<Value>>) -> Result<()> {
        if let Some(last) = rows.last() {
            self.previous = Some(last.clone());
        }
        let named: Vec<usize> = self.columns.iter().enumerate().filter(|(_, c)| c.oac.dty == 109).map(|x| x.0).collect();
        for r in &mut rows {
            for &i in &named {
                if let Value::Array(_) = r[i] {
                    let c = &self.columns[i];
                    let t = self.conn.object_type_of(&c.type_schema, &c.type_name)?;
                    self.conn.resolve_object(&mut r[i], Some(&t))?;
                }
            }
        }
        self.buffer.extend(rows);
        Ok(())
    }

    fn fetch(&mut self, scroll: Option<(u32, i32)>, count: u32) -> Result<u64> {
        let now = self.conn.revive()?;
        let id = match &self.source {
            Source::Statement(h, generation) => {
                let st = h.state.lock().unwrap();
                if st.epoch != now {
                    return Err(cannot_continue("the session was lost"));
                }
                if st.generation != *generation {
                    return Err(Error::Usage("the statement was executed again; this result set is closed".into()));
                }
                st.id
            }
            Source::Cursor(c) if c.0.epoch != now => return Err(cannot_continue("the session was lost")),
            Source::Cursor(c) => c.id(),
        };
        let define = self.pending_define;
        if define {
            self.conn.zone_for(&self.columns)?;
            self.defines = defines_for(&self.columns, self.lob_prefetch, self.conn.ncharset(), self.conn.protocol_version());
        }
        let protocol;
        let reply = {
            let mut c = self.conn.lock()?;
            protocol = c.ver;
            let mut rx = Receiver::new(&self.conn, self.defines.clone(), &[], None);
            rx.previous = self.previous.take();
            if define || scroll.is_some() {
                let e = Execute {
                    options: opt::FETCH | opt::NOT_PLSQL | if define { opt::DEFINE } else { 0 } | if scroll.is_some() { opt::EXACT_FETCH } else { 0 },
                    cursor: id,
                    sql: "",
                    is_query: true,
                    is_plsql: false,
                    iterations: count,
                    flags: if scroll.is_some() { flag::SCROLLABLE | flag::NO_CANCEL_ON_EOF } else { 0 },
                    slots: &[],
                    row_data: vec![],
                    defines: &self.defines,
                    scroll: scroll.unwrap_or((0, 0)),
                    registration: 0,
                };
                let body = e.body(&c)?;
                rx.run(&mut c, op::EXECUTE, &body)?
            } else {
                let mut w = c.writer();
                w.ub4(id).ub4(count);
                rx.run(&mut c, op::FETCH, &w.buf)?
            }
        };
        match reply.end.code {
            0 => {}
            1403 => self.done = true,
            _ => {
                self.done = true;
                return Err(reply.end.error());
            }
        }
        if define {
            self.pending_define = false;
            if let Source::Statement(h, _) = &self.source {
                let mut st = h.state.lock().unwrap();
                st.defines = self.defines.clone();
                st.defined = true;
            }
        }
        self.accept(reply.rows)?;
        // In 9i the status counts the rows fetched, here one.
        Ok(if protocol < 3 && scroll.is_some_and(|s| s.0 == LAST) { reply.position as u64 } else { reply.end.rows })
    }

    /// The next row, or `None` at the end.
    pub fn next_row(&mut self) -> Result<Option<Row>> {
        while self.buffer.is_empty() && !self.done {
            match self.fetch(None, self.fetch_size) {
                Ok(_) => {}
                Err(e) if (e.is_fatal() || e.code() == Some(25401)) && self.replay.is_some() => self.resume()?,
                Err(e) => return Err(e),
            }
        }
        let Some(values) = self.buffer.pop_front() else { return Ok(None) };
        if let Some(r) = &mut self.replay {
            r.add(&values);
        }
        Ok(Some(Row { columns: self.columns.clone(), values }))
    }

    /// Runs the query again after a failover and skips what was delivered before.
    fn resume(&mut self) -> Result<()> {
        let (Some(old), Source::Statement(h, _)) = (self.replay.take(), &self.source) else {
            return Err(cannot_continue("the session was lost"));
        };
        let mut st = Statement::new(&self.conn, &h.sql);
        st.fetch_size(self.fetch_size).lob_prefetch(self.lob_prefetch);
        let mut rows = st.open(&old.binds, 0)?;
        for _ in 0..old.delivered {
            rows.next_row()?.ok_or_else(|| cannot_continue("the data has changed"))?;
        }
        if rows.replay.as_ref().is_none_or(|r| r.hash != old.hash) {
            return Err(cannot_continue("the data has changed"));
        }
        *self = rows;
        Ok(())
    }
}

impl Iterator for Rows {
    type Item = Result<Row>;
    fn next(&mut self) -> Option<Result<Row>> {
        self.next_row().transpose()
    }
}

/// Rows of a scrollable query.
pub struct ScrollRows {
    rows: Rows,
    position: i64,
    /// Highest row number known to exist, and whether it is the last one.
    seen: i64,
    complete: bool,
}

impl ScrollRows {
    pub fn columns(&self) -> &[Column] {
        self.rows.columns()
    }
    /// Moves the cursor and returns the row there, or `None` outside the result set.
    pub fn fetch(&mut self, s: Scroll) -> Result<Option<Row>> {
        let target = match s {
            Scroll::Next => self.position + 1,
            Scroll::First => 1,
            Scroll::Last => return self.last(),
            Scroll::Prior => self.position - 1,
            Scroll::Absolute(n) => n as i64,
            Scroll::Relative(n) => self.position + n as i64,
        };
        if target < 1 {
            self.position = 0;
            return Ok(None);
        }
        if self.complete && target > self.seen {
            self.position = self.seen + 1;
            return Ok(None);
        }
        let orientation = if target == self.position + 1 { NEXT } else { ABSOLUTE };
        let (row, _) = self.go(orientation, target)?;
        if row.is_some() {
            self.seen = self.seen.max(target);
        } else if target == self.seen + 1 {
            self.complete = true;
        } else {
            // Moved past an unknown end: find it so that `Prior` returns to the last row.
            self.last()?;
        }
        self.position = if row.is_some() { target } else { self.seen + 1 };
        Ok(row)
    }

    fn last(&mut self) -> Result<Option<Row>> {
        let (row, number) = self.go(LAST, 0)?;
        self.seen = if row.is_some() { number } else { 0 };
        self.complete = true;
        self.position = self.seen;
        Ok(row)
    }

    /// Fetches one row; also returns its number.
    fn go(&mut self, orientation: u32, target: i64) -> Result<(Option<Row>, i64)> {
        self.rows.buffer.clear();
        self.rows.done = false;
        let number = self.rows.fetch(Some((orientation, target as i32)), 1)?;
        let row = self.rows.buffer.pop_front().map(|values| Row { columns: self.rows.columns.clone(), values });
        Ok((row, number as i64))
    }
}

const NEXT: u32 = 2;
const LAST: u32 = 8;
const ABSOLUTE: u32 = 0x20;

/// One result row.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    columns: Arc<[Column]>,
    values: Vec<Value>,
}

impl Row {
    pub fn columns(&self) -> &[Column] {
        &self.columns
    }
    pub fn values(&self) -> &[Value] {
        &self.values
    }
    pub fn into_values(self) -> Vec<Value> {
        self.values
    }
    /// Reads a column by zero-based index or case-insensitive name.
    pub fn get<T: FromValue>(&self, i: impl RowIndex) -> Result<T> {
        let p = i.position_in(self.columns.len(), &mut |n| self.columns.iter().position(|c| c.name.eq_ignore_ascii_case(n)))?;
        self.values[p].get().map_err(|e| match e {
            Error::Convert(m) => Error::Convert(format!("column {}: {m}", self.columns[p].name)),
            e => e,
        })
    }
}

/// Column or bind selector.
pub trait RowIndex {
    fn position_in(&self, len: usize, find: &mut dyn FnMut(&str) -> Option<usize>) -> Result<usize>;
    fn position(&self, names: &[String]) -> Result<usize> {
        self.position_in(names.len(), &mut |n| names.iter().position(|x| x.eq_ignore_ascii_case(n.trim_start_matches(':'))))
    }
}
impl RowIndex for usize {
    fn position_in(&self, len: usize, _: &mut dyn FnMut(&str) -> Option<usize>) -> Result<usize> {
        if *self < len { Ok(*self) } else { Err(Error::Usage(format!("index {self} out of range (0..{len})"))) }
    }
}
impl RowIndex for &str {
    fn position_in(&self, _: usize, find: &mut dyn FnMut(&str) -> Option<usize>) -> Result<usize> {
        find(self).ok_or_else(|| Error::Usage(format!("nothing named {self}")))
    }
}
