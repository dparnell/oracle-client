//! Tests against a real database. They are skipped unless `ORA_CONNECT`, `ORA_USER` and
//! `ORA_PASSWORD` are set. `ORA_ENCODING` runs them with another encoding, such as `native` or `any`.
//!
//! Every object created is named `ORACLIENT_...` and dropped again. Some tests need the CREATE TYPE,
//! AQ administrator or CHANGE NOTIFICATION privileges.
use std::time::{Duration, Instant};

use oraclient::aq::{Agent, Delivery, DequeueOptions, EnqueueOptions, Message, Visibility};
use oraclient::describe::{Detail, MethodKind};
use oraclient::direct::DirectOptions;
use oraclient::notify::{operation, Event, EventKind, SubscribeOptions};
use oraclient::pool::{Acquire, PoolConfig};
use oraclient::txn::{Prepared, XaOptions, XaStart, Xid};
use oraclient::{named, params, Bind, ByteOrder, ClientInfo, Config, Connection, Cursor, Encoding, IntervalDS, IntervalYM, Json, Layout, Lob, Number, Object, Representations, Rowid, Scroll, SqlType, Timestamp, TypeKind, Value, Zone};

fn config() -> Option<Config> {
    let v = |k: &str| std::env::var(k).ok();
    let mut c = Config::new(&v("ORA_USER")?, &v("ORA_PASSWORD")?, &v("ORA_CONNECT")?);
    c.call_timeout = Some(Duration::from_secs(v("ORA_TIMEOUT").and_then(|t| t.parse().ok()).unwrap_or(30)));
    if let Some(e) = v("ORA_ENCODING") {
        c.encoding = e.parse().unwrap();
    }
    Some(c)
}

macro_rules! connect {
    () => {
        match config() {
            Some(c) => c.connect().unwrap(),
            None => return eprintln!("skipped: no database configured"),
        }
    };
}

/// Runs a statement on creation and its counterpart when dropped, even after a failure.
struct Fixture(Connection, String);

impl Fixture {
    fn new(c: &Connection, create: &str, undo: &str) -> Fixture {
        // There is no recycle bin before 10g.
        let undo = if c.server_version()[0] < 10 { undo.trim_end_matches(" purge") } else { undo };
        let _ = c.execute(undo, &());
        c.execute(create, &()).unwrap_or_else(|e| panic!("{create}: {e}"));
        Fixture(c.clone(), undo.into())
    }
    fn table(c: &Connection, name: &str, columns: &str) -> Fixture {
        Self::new(c, &format!("create table oraclient_{name} ({columns})"), &format!("drop table oraclient_{name} purge"))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.0.rollback();
        if let Err(e) = self.0.execute(&self.1, &()) {
            eprintln!("cleanup {}: {e}", self.1);
        }
    }
}

/// Keeps the server busy for longer than any test waits.
fn work(c: &Connection) -> oraclient::Result<()> {
    if c.protocol_version() < 5 {
        // Queries of old servers do not always look for interrupts, and one that was given up would go on for hours.
        return c.execute("declare t date := sysdate; n number := 0; begin while sysdate < t + 20 / 86400 loop n := n + 1; end loop; end;", &()).map(drop);
    }
    c.query_row("select count(*) from all_objects a, all_objects b, all_objects d", &()).map(drop)
}

/// `sys_context('userenv', 'sid')` is empty before 10g.
const SID: &str = "select sid from v$mystat where rownum = 1";

fn one<T: oraclient::FromValue>(c: &Connection, sql: &str) -> T {
    c.query_row(sql, &()).unwrap().unwrap().get(0).unwrap()
}

#[test]
fn scalar_types_round_trip() {
    let c = connect!();
    let float = if c.protocol_version() < 3 { "number" } else { "binary_float" };
    let double = if c.protocol_version() < 3 { "number" } else { "binary_double" };
    let _t = Fixture::table(
        &c,
        "types",
        &format!(
            "id number, v varchar2(100), nv nvarchar2(100), ch char(5), n number(38,10), bf {float}, bd {double}, d date, ts timestamp(9), tz timestamp(9) with time zone, \
             ym interval year(4) to month, ds interval day(9) to second(9), r raw(200), rid rowid"
        ),
    );
    let when = Timestamp::new(1999, 12, 31, 23, 59, 58, 123_456_789).unwrap();
    let day = Timestamp::new(-44, 3, 15, 12, 0, 0, 0).unwrap();
    let rid: Rowid = one(&c, "select rowid from dual");
    let number: Number = "-1234567890123456789012345678.0123456789".parse().unwrap();
    let mut values = vec![
        Value::from("naïve €uro"),
        "日本語 Žižka".into(),
        "ab".into(),
        number.clone().into(),
        1.5f32.into(),
        Value::Double(-2.25e300),
        day.into(),
        when.into(),
        when.with_zone(Zone::Offset(-330)).into(),
        IntervalYM::new(-1234, 0).into(),
        IntervalDS::from_nanos(-987_654_321_123_456_789).unwrap().into(),
        vec![0u8, 255, 1].into(),
        rid.into(),
    ];
    let mut types = [
        SqlType::Varchar, SqlType::NVarchar, SqlType::Char, SqlType::Number, SqlType::BinaryFloat, SqlType::BinaryDouble, SqlType::Date, SqlType::Timestamp, SqlType::TimestampTz, SqlType::IntervalYM,
        SqlType::IntervalDS, SqlType::Raw, SqlType::Rowid,
    ];
    if c.protocol_version() < 3 {
        values[4] = Number::from(1).into();
        values[5] = Number::from(-2).into();
        types[4] = SqlType::Number;
        types[5] = SqlType::Number;
    }
    let binds: Vec<Bind> = values.iter().zip(&types).map(|(v, t)| Bind::typed(v.clone(), t.clone())).collect();
    c.execute("insert into oraclient_types values (1, :1, :2, :3, :4, :5, :6, :7, :8, :9, :10, :11, :12, :13)", &binds).unwrap();
    // Same again with every value NULL.
    let nulls: Vec<Bind> = types.iter().map(|t| Bind::typed(Value::Null, t.clone())).collect();
    c.execute("insert into oraclient_types values (2, :1, :2, :3, :4, :5, :6, :7, :8, :9, :10, :11, :12, :13)", &nulls).unwrap();
    let rows: Vec<_> = c.query("select v, nv, ch, n, bf, bd, d, ts, tz, ym, ds, r, rid from oraclient_types order by id", &()).unwrap().map(Result::unwrap).collect();
    let mut expect = values;
    expect[2] = "ab   ".into();
    for ((got, want), t) in rows[0].values().iter().zip(&expect).zip(&types) {
        assert_eq!(got, want, "{t:?}");
    }
    assert!(rows[1].values().iter().all(Value::is_null), "{:?}", rows[1].values());
}

#[test]
fn numbers_agree_with_the_server() {
    let c = connect!();
    for s in ["0", "1", "-1", "100", "0.01", "-0.001", "123456789.987654321", "1e125", "-1e-130", "99999999999999999999999999999999999999"] {
        let n: Number = s.parse().unwrap();
        let r = c.query_row("select case when to_number(:1, '999999999999999999999999999999999999999D9999999999', 'nls_numeric_characters=''.,''') = :2 then 1 else 0 end from dual", &params![s, n.clone()]);
        // Exponent notation has no matching format; echo the value instead.
        if let Ok(Some(r)) = r {
            assert_eq!(r.get::<i32>(0).unwrap(), 1, "{s}");
        }
        assert_eq!(c.query_row("select :1 + 0 from dual", &[&n]).unwrap().unwrap().get::<Number>(0).unwrap(), n, "{s}");
    }
}

#[test]
fn many_rows_in_batches() {
    let c = connect!();
    let _t = Fixture::table(&c, "many", "id number primary key, name varchar2(40), pad varchar2(200)");
    let rows: Vec<(i64, String, Option<String>)> = (0..5000).map(|i| (i, format!("name {}", i / 7), (i % 3 != 0).then(|| "x".repeat(i as usize % 200 + 1)))).collect();
    let binds: Vec<_> = rows.iter().map(|r| (r.0, r.1.clone(), r.2.clone())).collect();
    let done = c.prepare("insert into oraclient_many values (:1, :2, :3)").execute_batch(&binds).unwrap();
    assert_eq!(done.rows, 5000);
    c.commit().unwrap();
    for size in [1, 7, 1000] {
        let mut s = c.prepare("select * from oraclient_many where id < 700 or :1 = 1000 order by id");
        s.fetch_size(size);
        let got: Vec<(i64, String, Option<String>)> = s.query(&[&size]).unwrap().map(|r| r.map(|r| (r.get(0).unwrap(), r.get(1).unwrap(), r.get(2).unwrap()))).collect::<Result<_, _>>().unwrap();
        assert_eq!(got.len(), if size == 1000 { 5000 } else { 700 });
        assert!(got.iter().eq(rows.iter().take(got.len())), "fetch size {size}");
    }
    // Abandoning a result set must not disturb later statements.
    drop(c.query("select * from oraclient_many", &()).unwrap().next());
    assert_eq!(one::<i64>(&c, "select count(*) from oraclient_many"), 5000);
}

#[test]
fn batch_errors_are_collected() {
    let c = connect!();
    let _t = Fixture::table(&c, "berr", "id number(3) primary key");
    let mut s = c.prepare("insert into oraclient_berr values (:1)");
    s.batch_errors(true);
    let r = s.execute_batch(&[(1,), (2,), (2,), (99999,), (3,)]).unwrap();
    assert_eq!(r.rows, 3);
    let e: Vec<_> = r.errors.iter().map(|e| (e.row, e.code)).collect();
    assert_eq!(e, [(2, 1), (3, 1438)]);
    assert!(r.errors[0].message.contains("ORA-00001"), "{:?}", r.errors);
    // Without the option the first failure ends the batch.
    assert_eq!(c.prepare("insert into oraclient_berr values (:1)").execute_batch(&[(10,), (1,), (11,)]).unwrap_err().code(), Some(1));
}

#[test]
fn returning_clause() {
    let c = connect!();
    let _t = Fixture::table(&c, "ret", "id number, name varchar2(20)");
    let r = c.execute("insert into oraclient_ret values (:1, :2) returning id * 2, name into :3, :4", &(21, "abc", Bind::out(SqlType::Number), Bind::out_sized(SqlType::Varchar, 20))).unwrap();
    assert_eq!((r.out::<i64>(2).unwrap(), r.out::<String>(3).unwrap()), (42, "abc".into()));
    c.execute("insert into oraclient_ret values (22, 'def')", &()).unwrap();
    let r = c.execute("update oraclient_ret set id = id + 1 returning id into :x", &[&Bind::out(SqlType::Number)]).unwrap();
    assert_eq!(r.out_all::<i64>("x").unwrap(), [22, 23]);
}

#[test]
fn plsql_blocks() {
    let c = connect!();
    let r = c
        .execute(
            "begin :o := upper(:i) || '!'; :io := :io * 2; :nul := null; end;",
            &named! { "o" => Bind::out_sized(SqlType::Varchar, 50), "i" => "hi", "io" => Bind::in_out(21, SqlType::Number), "nul" => Bind::out(SqlType::Date) },
        )
        .unwrap();
    assert_eq!((r.out::<String>("o").unwrap(), r.out::<i64>("io").unwrap(), r.out::<Option<Timestamp>>("nul").unwrap()), ("HI!".into(), 42, None));
    // Index-by tables in both directions.
    let sql = "declare type t is table of number index by binary_integer; a t := :a; b t; begin for i in 1..a.count loop b(i) := a(i) * a(i); end loop; :b := b; end;";
    let r = c.execute(sql, &(Bind::array(SqlType::Number, [1, 2, 3], 10), Bind::array(SqlType::Number, Vec::<i32>::new(), 10).with_dir(oraclient::Dir::Out)));
    match r {
        Ok(r) => assert_eq!(r.out_all::<i64>(1).unwrap(), [1, 4, 9]),
        Err(e) => panic!("{e}"),
    }
    let e = c.execute("begin raise_application_error(-20001, 'custom'); end;", &()).unwrap_err();
    assert_eq!(e.code(), Some(20001));
    // Compilation errors are a warning, not a failure.
    let r = c.execute("create or replace procedure oraclient_bad as begin nonsense; end;", &()).unwrap();
    c.execute("drop procedure oraclient_bad", &()).unwrap();
    assert!(r.compiled_with_errors);
}

#[test]
fn cursors_from_plsql_and_queries() {
    let c = connect!();
    // Without the outer query 9i ends such a query after the first fetch, for Oracle's client too.
    let r = c.execute("begin open :c for select * from (select level n, 'row ' || level t from dual connect by level <= 250); end;", &[&Bind::out(SqlType::Cursor)]).unwrap();
    let cur: Cursor = r.out(0).unwrap();
    assert_eq!(cur.columns()[1].name, "T");
    let got: Vec<i64> = cur.rows().map(|r| r.unwrap().get(0).unwrap()).collect();
    assert_eq!((got.len(), got.last()), (250, Some(&250)));
    assert_eq!(got, (1..=250).collect::<Vec<_>>());
    let row = c.query_row("select 7, cursor(select level l from dual connect by level < 4) from dual", &()).unwrap().unwrap();
    let nested: Cursor = row.get(1).unwrap();
    assert_eq!(nested.rows().map(|r| r.unwrap().get::<i64>(0).unwrap()).sum::<i64>(), 6);
}

#[test]
fn large_objects() {
    let c = connect!();
    let _t = Fixture::table(&c, "lobs", "id number, c clob, n nclob, b blob");
    let text = "Größe € ".repeat(20_000);
    let ntext = "日本語😀".repeat(10_000);
    let bytes: Vec<u8> = (0..300_000u32).map(|i| (i * 7) as u8).collect();
    c.execute(
        "insert into oraclient_lobs values (1, :1, :2, :3)",
        &(Bind::typed(text.as_str(), SqlType::Clob), Bind::typed(ntext.as_str(), SqlType::NClob), Bind::typed(bytes.clone(), SqlType::Blob)),
    )
    .unwrap();
    c.execute("insert into oraclient_lobs values (2, 'short', empty_clob(), null)", &()).unwrap();
    for prefetch in [0, 4000] {
        let mut s = c.prepare("select c, n, b from oraclient_lobs order by id");
        s.lob_prefetch(prefetch);
        let rows: Vec<_> = s.query(&()).unwrap().map(Result::unwrap).collect();
        assert!(rows[0].get::<String>(0).unwrap() == text, "clob, prefetch {prefetch}");
        assert!(rows[0].get::<String>(1).unwrap() == ntext, "nclob, prefetch {prefetch}");
        assert!(rows[0].get::<Vec<u8>>(2).unwrap() == bytes, "blob, prefetch {prefetch}");
        assert_eq!((rows[1].get::<String>(0).unwrap(), rows[1].get::<String>(1).unwrap(), rows[1].get::<Option<Lob>>(2).unwrap()), ("short".into(), "".into(), None));
    }
    let row = c.query_row("select c, b from oraclient_lobs where id = 1 for update", &()).unwrap().unwrap();
    let (cl, bl): (Lob, Lob) = (row.get(0).unwrap(), row.get(1).unwrap());
    assert_eq!(cl.len().unwrap(), 160_000);
    assert_eq!(cl.read_text(8, 6).unwrap(), "Größe ");
    cl.write_text(0, "KLEIN").unwrap();
    cl.append_text("ENDE€").unwrap();
    assert_eq!((cl.read_text(0, 8).unwrap(), cl.len().unwrap(), cl.read_text(159_999, 9).unwrap()), ("KLEIN € ".into(), 160_005, " ENDE€".into()));
    bl.truncate(10).unwrap();
    bl.write(5, &[9; 70_000]).unwrap();
    assert_eq!((bl.len().unwrap(), bl.read(3, 4).unwrap()), (70_005, vec![21, 28, 9, 9]));
    assert!(bl.chunk_size().unwrap() > 1000);
    bl.open(true).unwrap();
    assert!(bl.is_open().unwrap());
    bl.close().unwrap();
}

#[test]
fn temporary_lobs_and_files() {
    let c = connect!();
    let count = || one::<i64>(&c, &format!("select nvl(sum(cache_lobs + nocache_lobs), 0) from v$temporary_lobs where sid = ({SID})"));
    let t = c.create_temp_lob(&SqlType::Clob).unwrap();
    t.write_text(0, "temporär").unwrap();
    assert_eq!(count(), 1);
    drop(t);
    assert_eq!(count(), 0);
    let t = c.create_temp_lob(&SqlType::Clob).unwrap();
    t.write_text(0, "temporär").unwrap();
    assert!(t.is_temporary());
    let r = c.execute("begin dbms_lob.writeappend(:1, 1, '!'); :2 := dbms_lob.getlength(:1); end;", &(t.clone(), Bind::out(SqlType::Number)));
    assert_eq!(r.unwrap().out::<i64>(1).unwrap(), 9);
    assert_eq!(t.read_to_string().unwrap(), "temporär!");
    let copy = c.create_temp_lob(&SqlType::Clob).unwrap();
    copy.append_lob(&t).unwrap();
    assert_eq!(copy.read_to_string().unwrap(), "temporär!");
    copy.copy_from(&t, 3, 7, 0).unwrap();
    assert_eq!(copy.erase(1, 2).unwrap(), 2);
    assert_eq!(copy.read_to_string().unwrap(), "t  porätem");
    if c.protocol_version() < 3 {
        assert!(copy.storage_limit().is_err());
    } else {
        assert!(copy.storage_limit().unwrap() > 1 << 40);
    }
    // An 11.2 server goes on counting a temporary LOB that PL/SQL modified, even after it is freed.
    // Oracle's JDBC driver leaves the same remainder.
    drop((t, copy));
    assert!(count() <= 1);
    // Written by the installation; absent on some servers.
    let f = c.bfile("DATA_PUMP_DIR", "dp.log").unwrap();
    if f.file_exists().unwrap_or(false) {
        let all = f.read_to_vec().unwrap();
        assert_eq!(all.len() as u64, f.len().unwrap());
        let b = c.create_temp_lob(&SqlType::Blob).unwrap();
        f.open(false).unwrap();
        b.load_file(&f, all.len() as u64, 0, 0).unwrap();
        f.close().unwrap();
        assert_eq!(b.read_to_vec().unwrap(), all);
    }
    let f: Lob = one(&c, "select bfilename('ORACLIENT_NO_DIR', 'x.txt') from dual");
    assert_eq!(f.file_name().unwrap(), ("ORACLIENT_NO_DIR".into(), "x.txt".into()));
    assert!(f.file_exists().is_err() || !f.file_exists().unwrap());
    // No file is not NULL.
    let row = c.query_row("select :f, nvl2(:f, 1, 0) from dual", &oraclient::named! { "f" => c.empty_bfile() }).unwrap().unwrap();
    assert_eq!(row.get::<Lob>(0).unwrap().file_name().unwrap(), (String::new(), String::new()));
    assert_eq!(row.get::<i64>(1).unwrap(), 1);
}

#[test]
fn long_columns() {
    let c = connect!();
    let _t = Fixture::table(&c, "longs", "id number, l long");
    let big = "0123456789".repeat(10_000);
    c.execute("insert into oraclient_longs values (1, :1)", &[&big]).unwrap();
    c.execute("insert into oraclient_longs values (2, null)", &()).unwrap();
    c.execute("insert into oraclient_longs values (3, 'z')", &()).unwrap();
    let got: Vec<Option<String>> = c.query("select l, id from oraclient_longs order by id", &()).unwrap().map(|r| r.unwrap().get(0).unwrap()).collect();
    assert_eq!(got.iter().map(|g| g.as_ref().map(String::len)).collect::<Vec<_>>(), [Some(100_000), None, Some(1)]);
}

#[test]
fn object_types_and_collections() {
    let c = connect!();
    let _a = Fixture::new(&c, "create type oraclient_point as object (x number, y number, label varchar2(20), made date)", "drop type oraclient_point force");
    let _b = Fixture::new(&c, "create type oraclient_points as table of oraclient_point", "drop type oraclient_points force");
    let _d = Fixture::new(&c, "create type oraclient_nums as varray(5) of number", "drop type oraclient_nums force");
    let _e = Fixture::new(&c, "create type oraclient_shape as object (name varchar2(20), pts oraclient_points, w oraclient_nums, origin oraclient_point)", "drop type oraclient_shape force");
    let _t = Fixture::new(&c, "create table oraclient_shapes (id number, s oraclient_shape) nested table s.pts store as oraclient_shapes_pts", "drop table oraclient_shapes purge");
    let (point, points, nums, shape) = (
        c.object_type("ORACLIENT_POINT").unwrap(),
        c.object_type("ORACLIENT_POINTS").unwrap(),
        c.object_type("ORACLIENT_NUMS").unwrap(),
        c.object_type("ORACLIENT_SHAPE").unwrap(),
    );
    assert!(matches!(nums.kind, TypeKind::Collection { limit: Some(5), .. }));
    let p = |x: i64, l: &str| point.with_values(vec![x.into(), (x * 2).into(), l.into(), Value::Null]).unwrap();
    let pts = points.with_values(vec![p(1, "one").into(), Value::Null, p(2, "zwei ü").into()]).unwrap();
    let w = nums.with_values(vec![5.into(), Value::Null, 7.into()]).unwrap();
    let s = shape.with_values(vec!["tri".into(), pts.into(), w.into(), p(9, "o").into()]).unwrap();
    // Selected straight back, then through a table (whose nested tables cannot hold null objects).
    let echo = c.query_row("select :1 from dual", &[&s]).unwrap().unwrap();
    assert_eq!(echo.get::<Object>(0).unwrap(), s);
    let made = "select oraclient_shape('tri', oraclient_points(oraclient_point(1, 2, 'one', null), null, oraclient_point(2, 4, 'zwei ü', null)), oraclient_nums(5, null, 7), oraclient_point(9, 18, 'o', null)) from dual";
    assert_eq!(c.query_row(made, &()).unwrap().unwrap().get::<Object>(0).unwrap(), s);
    let mut s = s;
    s.set("pts", points.with_values(vec![p(1, "one").into(), p(2, "zwei ü").into()]).unwrap()).unwrap();
    c.execute("insert into oraclient_shapes values (1, :1)", &[&s]).unwrap();
    c.execute("insert into oraclient_shapes values (2, null)", &()).unwrap();
    let n: i64 = one(&c, "select sum(t.x) from oraclient_shapes o, table(o.s.pts) t where o.id = 1");
    assert_eq!(n, 3);
    let rows: Vec<_> = c.query("select s from oraclient_shapes order by id", &()).unwrap().map(Result::unwrap).collect();
    let got: Object = rows[0].get(0).unwrap();
    assert_eq!((got.get::<String>("name").unwrap(), got.get::<Object>("origin").unwrap()), ("tri".into(), p(9, "o")));
    assert_eq!(got.get::<Object>("w").unwrap(), s.get::<Object>("w").unwrap());
    assert!(rows[1].values()[0].is_null());
    let r = c.execute("begin :1 := oraclient_point(3, 4, 'out', date '2020-02-29'); end;", &[&Bind::out(SqlType::Object(point.clone()))]).unwrap();
    assert_eq!(r.out::<Object>(0).unwrap().get::<Timestamp>("made").unwrap(), Timestamp::date(2020, 2, 29).unwrap());
}

#[test]
fn prefetched_rows() {
    let c = connect!();
    let count = |sql: &str, prefetch: u32, fetch: u32| {
        let mut st = c.prepare(sql);
        st.prefetch(prefetch).fetch_size(fetch);
        // The second execution knows the columns.
        [(); 2].map(|_| st.query(&()).unwrap().map(|r| r.unwrap().get::<i64>(0).unwrap()).sum::<i64>())
    };
    let numbers = "select level from dual connect by level <= 10";
    for (prefetch, fetch) in [(1, 3), (4, 3), (10, 5), (20, 5)] {
        assert_eq!(count(numbers, prefetch, fetch), [55, 55], "{prefetch} {fetch}");
    }
    assert_eq!(count("select 1 from dual where 1 = 0", 1, 5), [0, 0]);
    // The first row comes without defines, the others with them.
    let mut st = c.prepare("select to_clob('c' || level), systimestamp, cast(systimestamp as timestamp with local time zone), rowid from dual connect by level <= 3");
    let rows: Vec<_> = st.prefetch(1).query(&()).unwrap().map(|r| r.unwrap()).collect();
    let texts: Vec<String> = rows.iter().map(|r| r.get(0).unwrap()).collect();
    assert_eq!(texts, ["c1", "c2", "c3"]);
    for column in 1..4 {
        assert_eq!(rows[0].values()[column], rows[2].values()[column]);
    }
}

#[test]
fn xml_values() {
    let c = connect!();
    let items = c.query("select column_value from xmltable('for $i in (1, 2) return <a>{$i}</a>')", &()).unwrap();
    let items: Vec<String> = items.map(|r| r.unwrap().get(0).unwrap()).collect();
    assert_eq!(items, ["<a>1</a>", "<a>2</a>"]);
    // Each has an image of its own kind.
    for (sql, generated) in [
        ("xmlparse(content '<a/>')", true),
        ("xmlparse(document '<a/>')", false),
        ("xmltype('<b><a/></b>').extract('/b/a')", true),
    ] {
        let row = c.query_row(&format!("select {sql} from dual"), &()).unwrap().unwrap();
        assert_eq!(row.get::<String>(0).unwrap().trim_end(), "<a/>", "{sql}");
        assert!(matches!(&row.values()[0], Value::Xml(x) if x.generated == generated), "{sql}: {:?}", row.values());
    }
    let row = c.query_row("select xmltype('<a><b>1</b></a>') from dual", &()).unwrap().unwrap();
    assert!(row.get::<String>(0).unwrap().replace(['\n', ' '], "").contains("<a><b>1</b></a>"), "{:?}", row.values());
    // Values can be sent back, whether they are texts or LOBs.
    let ty = c.object_type("sys.xmltype").unwrap();
    for sql in ["xmltype('<a>1</a>')", "xmlparse(document '<a>1</a>')"] {
        let row = c.query_row(&format!("select {sql} from dual"), &()).unwrap().unwrap();
        let object = Value::Object(ty.with_values(row.into_values()).unwrap());
        let row = c.query_row("select extractvalue(:1, '/a') from dual", &(object,)).unwrap().unwrap();
        assert_eq!(row.get::<i32>(0).unwrap(), 1, "{sql}");
    }
}

#[test]
fn scrollable_cursor() {
    let c = connect!();
    let mut r = c.prepare("select * from (select level from dual connect by level <= 100)").query_scroll(&()).unwrap();
    let mut at = |s| r.fetch(s).unwrap().map(|r| r.get::<i32>(0).unwrap());
    assert_eq!(at(Scroll::Last), Some(100));
    assert_eq!(at(Scroll::First), Some(1));
    assert_eq!(at(Scroll::Next), Some(2));
    assert_eq!(at(Scroll::Absolute(50)), Some(50));
    assert_eq!(at(Scroll::Relative(-10)), Some(40));
    assert_eq!(at(Scroll::Prior), Some(39));
    assert_eq!(at(Scroll::Absolute(500)), None);
    assert_eq!(at(Scroll::Prior), Some(100));
    assert_eq!(at(Scroll::Next), None);
    assert_eq!(at(Scroll::Absolute(0)), None);
    assert_eq!(at(Scroll::Next), Some(1));
}

#[test]
fn a_running_call_can_be_interrupted() {
    let c = connect!();
    let other = c.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(700));
        other.interrupt().unwrap();
    });
    let start = Instant::now();
    let e = work(&c).unwrap_err();
    assert_eq!(e.code(), Some(1013));
    assert!(start.elapsed() < Duration::from_secs(10));
    t.join().unwrap();
    assert_eq!(one::<i32>(&c, "select 5 from dual"), 5);
}

/// A server process that sleeps only notices urgent data, and on Windows or since 12c not before it wakes
/// up (Oracle's own client waits just as long).
#[test]
fn a_waiting_call_can_be_interrupted() {
    let c = connect!();
    let early = c.server_version()[0] < 12 && !one::<String>(&c, "select dbms_utility.port_string from dual").contains("WIN");
    for _ in 0..3 {
        let other = c.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            other.interrupt().unwrap();
        });
        let start = Instant::now();
        let e = c.execute("begin dbms_lock.sleep(4); end;", &()).unwrap_err();
        assert_eq!(e.code(), Some(1013));
        if early {
            assert!(start.elapsed() < Duration::from_secs(3), "{:?}", start.elapsed());
        }
        t.join().unwrap();
        assert_eq!(one::<i32>(&c, "select 5 from dual"), 5);
    }
}

/// Interrupts arrive at any point of a call or between calls; none may affect a later call.
#[test]
fn interrupts_at_any_time() {
    let c = connect!();
    let other = c.clone();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let done = stop.clone();
    let t = std::thread::spawn(move || {
        for i in 0u64.. {
            if done.load(std::sync::atomic::Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(Duration::from_micros(300 + i * 7919 % 9000));
            other.interrupt().unwrap();
        }
    });
    let (mut interrupted, mut completed) = (0, 0);
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(4) {
        // Every third statement fails by itself, which also makes the server send a marker.
        let sql = if (interrupted + completed) % 3 == 0 { "select 1/0 from dual" } else { "select count(*) from all_users connect by level <= 2 and rownum < 200" };
        match c.query_row(sql, &()) {
            Ok(_) => completed += 1,
            Err(e) if e.code() == Some(1476) => completed += 1,
            // Recursive SQL reports it within ORA-00604, and 11.2 a break that finds it idle as ORA-03111,
            // sometimes only in the text and with the number 1013.
            Err(e) => {
                assert!(e.to_string().contains("ORA-01013") || matches!(e.code(), Some(1013 | 3111)), "{:?}: {e}", e.code());
                interrupted += 1;
            }
        }
    }
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    t.join().unwrap();
    for i in 0..5 {
        assert_eq!(c.query_row("select :1 from dual", &(i,)).unwrap().unwrap().get::<i32>(0).unwrap(), i);
    }
    println!("{interrupted} interrupted, {completed} completed");
    assert!(interrupted > 0);
}

#[test]
fn errors_have_positions() {
    let c = connect!();
    let oraclient::Error::Db(e) = c.query("select dummy, nothere from dual", &()).map(|_| ()).unwrap_err() else { panic!() };
    assert_eq!((e.code, e.offset), (904, 14));
    assert_eq!(one::<i32>(&c, "select 1 from dual"), 1);
}

#[test]
fn cached_statements_survive_ddl() {
    let c = connect!();
    let _t = Fixture::table(&c, "ddl", "a number");
    c.execute("insert into oraclient_ddl values (1)", &()).unwrap();
    let cols = |c: &Connection| c.query("select * from oraclient_ddl", &()).unwrap().map(|r| r.unwrap().values().len()).next().unwrap();
    assert_eq!((cols(&c), cols(&c)), (1, 1));
    c.execute("alter table oraclient_ddl add (b varchar2(10) default 'x')", &()).unwrap();
    assert_eq!(cols(&c), 2);
}

#[test]
fn statement_cache_can_be_changed() {
    let c = connect!();
    let parses = || one::<i64>(&c, &format!("select value from v$sesstat natural join v$statname where name = 'parse count (total)' and sid = ({SID})"));
    let parsed = || {
        let before = parses();
        for _ in 0..10 {
            assert_eq!(one::<i32>(&c, "select 4711 from dual"), 4711);
        }
        parses() - before
    };
    parsed();
    let cached = parsed();
    c.set_statement_cache(0);
    let uncached = parsed();
    assert!(cached < 5 && uncached >= 10, "{cached} {uncached}");
}

#[test]
fn session_attributes() {
    let c = connect!();
    c.set_client_info(ClientInfo { identifier: Some("ident".into()), module: Some("mod".into()), action: Some("act".into()), info: Some("inf".into()), ..Default::default() }).unwrap();
    let env = |k: &str| one::<Option<String>>(&c, &format!("select sys_context('userenv', '{k}') from dual"));
    assert_eq!(env("client_identifier").as_deref(), Some("ident"));
    if c.protocol_version() >= 3 {
        assert_eq!((env("module"), env("action"), env("client_info")), (Some("mod".into()), Some("act".into()), Some("inf".into())));
    }
    c.set_current_schema("OUTLN").unwrap();
    assert_eq!(env("current_schema").as_deref(), Some("OUTLN"));
    if c.protocol_version() < 3 {
        assert!(c.set_app_context("CLIENTCONTEXT", &[("COLOUR", Some("blue"))]).is_err());
        return;
    }
    c.set_app_context("CLIENTCONTEXT", &[("COLOUR", Some("blue"))]).unwrap();
    let ctx = || one::<Option<String>>(&c, "select sys_context('clientcontext', 'colour') from dual");
    assert_eq!(ctx().as_deref(), Some("blue"));
    c.clear_app_context("CLIENTCONTEXT").unwrap();
    assert_eq!(ctx(), None);
}

#[test]
fn global_transactions() {
    let c = connect!();
    let d = config().unwrap().connect().unwrap();
    let _t = Fixture::table(&c, "xa", "id number");
    let gid = format!("oraclient-{}", std::process::id());
    let x = |b: &str| Xid::new(0x4f52, gid.clone().into_bytes(), b.as_bytes().to_vec()).unwrap();
    let (a, b, l) = (x("a"), x("b"), x("late"));
    c.xa_start(&a, XaStart::New, XaOptions { timeout: 60, ..Default::default() }).unwrap();
    c.execute("insert into oraclient_xa values (1)", &()).unwrap();
    c.xa_end(&a, true).unwrap();
    // Another session finishes the work.
    d.xa_start(&a, XaStart::Resume, XaOptions { timeout: 5, ..Default::default() }).unwrap();
    d.execute("insert into oraclient_xa values (2)", &()).unwrap();
    d.xa_end(&a, false).unwrap();
    assert_eq!(d.xa_prepare(&a).unwrap(), Prepared::Ready);
    d.xa_commit(&a, false).unwrap();
    c.xa_start(&b, XaStart::New, XaOptions::default()).unwrap();
    c.execute("insert into oraclient_xa values (3)", &()).unwrap();
    c.xa_end(&b, false).unwrap();
    c.xa_rollback(&b).unwrap();
    c.xa_start(&l, XaStart::New, XaOptions::default()).unwrap();
    c.execute("insert into oraclient_xa values (4)", &()).unwrap();
    c.xa_end(&l, false).unwrap();
    c.xa_commit(&l, true).unwrap();
    let ids: Vec<i32> = c.query("select id from oraclient_xa order by id", &()).unwrap().map(|r| r.unwrap().get(0).unwrap()).collect();
    assert_eq!(ids, [1, 2, 4]);
}

fn queue(c: &Connection, name: &str, payload: &str) -> Fixture {
    Fixture::new(
        c,
        &format!(
            "begin dbms_aqadm.create_queue_table('ORACLIENT_{name}T', '{payload}'); dbms_aqadm.create_queue('ORACLIENT_{name}', 'ORACLIENT_{name}T'); dbms_aqadm.start_queue('ORACLIENT_{name}'); end;"
        ),
        &format!("begin dbms_aqadm.drop_queue_table('ORACLIENT_{name}T', force => true); end;"),
    )
}

#[test]
fn raw_queue() {
    let c = connect!();
    let _q = queue(&c, "RQ", "RAW");
    let q = c.raw_queue("ORACLIENT_RQ");
    let agents = [Agent { address: "ORACLIENT_RQ".into(), ..Default::default() }];
    assert_eq!(c.listen(&agents, Some(0)).unwrap(), None);
    assert_eq!(q.dequeue(&DequeueOptions::no_wait()).unwrap(), None);
    let mut m = Message::new(&b"first"[..]);
    m.correlation = "c1".into();
    m.priority = 3;
    let id = q.enqueue(&m, &EnqueueOptions::default()).unwrap();
    q.enqueue(&Message::new(vec![7; 20_000]), &EnqueueOptions::default()).unwrap();
    c.commit().unwrap();
    let found = c.listen(&agents, Some(0)).unwrap().unwrap();
    assert!(found.address.ends_with(".ORACLIENT_RQ"), "{found:?}");
    // To 9i, "next" continues the search that has just come to its end.
    let got = q.dequeue(&DequeueOptions { navigation: oraclient::aq::Navigation::First, ..DequeueOptions::no_wait() }).unwrap().unwrap();
    assert_eq!((got.raw(), got.correlation.as_str(), got.priority, &got.id), (Some(&b"first"[..]), "c1", 3, &id));
    assert_eq!(q.dequeue(&DequeueOptions::no_wait()).unwrap().unwrap().raw().unwrap().len(), 20_000);
    c.commit().unwrap();
}

#[test]
fn object_queue() {
    let c = connect!();
    let _t = Fixture::new(&c, "create type oraclient_msg as object (id number, body varchar2(100))", "drop type oraclient_msg force");
    let _q = queue(&c, "OQ", "ORACLIENT_MSG");
    let q = c.object_queue("ORACLIENT_OQ", "ORACLIENT_MSG").unwrap();
    let o = q.payload_type().unwrap().with_values(vec![5.into(), "body".into()]).unwrap();
    q.enqueue(&Message::new(o.clone()), &EnqueueOptions::default()).unwrap();
    assert_eq!(q.dequeue(&DequeueOptions::no_wait()).unwrap().unwrap().object(), Some(&o));
    c.commit().unwrap();
}

#[test]
fn direct_path() {
    let c = connect!();
    let _t = Fixture::table(&c, "dp", "id number not null, name varchar2(4000), at date, r raw(10), c clob");
    let mut l = c.direct_load("ORACLIENT_DP", &["ID", "NAME", "AT", "R", "C"], &DirectOptions::default()).unwrap();
    let at = Timestamp::date(2001, 2, 3).unwrap();
    for i in 0..3000 {
        l.row_values(&[i.into(), "é".repeat(i as usize % 2000).into(), at.into(), if i % 2 == 0 { Value::Null } else { vec![i as u8; 3].into() }, if i == 5 { "é".repeat(3000).into() } else { Value::Null }]).unwrap();
    }
    assert_eq!(l.finish().unwrap(), 3000);
    c.commit().unwrap();
    let r = c.query_row("select count(*), sum(id), sum(length(name)), count(r), min(at) from oraclient_dp", &()).unwrap().unwrap();
    let lens: i64 = (0..3000).map(|i| i % 2000).sum();
    assert_eq!((r.get::<i64>(0).unwrap(), r.get::<i64>(1).unwrap(), r.get::<i64>(2).unwrap(), r.get::<i64>(3).unwrap(), r.get::<Timestamp>(4).unwrap()), (3000, 4498500, lens, 1500, at));
    let clob: String = one(&c, "select c from oraclient_dp where id = 5");
    assert!(clob == "é".repeat(3000));
    // Tables with LOB columns use another row format, here with values larger than a row piece.
    let _u = Fixture::table(&c, "dpl", "id number, c clob, b blob, l long");
    let (text, bytes) = ("Größe".repeat(30_000), (0..200_000u32).map(|i| i as u8).collect::<Vec<_>>());
    let mut l = c.direct_load("ORACLIENT_DPL", &["ID", "C", "B", "L"], &DirectOptions::default()).unwrap();
    l.row(&[&1, &text, &bytes, &"long"]).unwrap();
    l.row(&[&2, &None::<String>, &vec![1u8, 2], &None::<String>]).unwrap();
    assert_eq!(l.finish().unwrap(), 2);
    c.commit().unwrap();
    let r = c.query_row("select c, b, l from oraclient_dpl where id = 1", &()).unwrap().unwrap();
    assert!(r.get::<String>(0).unwrap() == text && r.get::<Vec<u8>>(1).unwrap() == bytes && r.get::<String>(2).unwrap() == "long");
    // Aborted loads leave nothing behind.
    let mut l = c.direct_load("ORACLIENT_DP", &["ID"], &DirectOptions::default()).unwrap();
    l.row(&[&1]).unwrap();
    l.abort().unwrap();
    c.rollback().unwrap();
    assert_eq!(one::<i64>(&c, "select count(*) from oraclient_dp"), 3000);
}

#[test]
fn describe_objects() {
    let c = connect!();
    let _t = Fixture::table(&c, "desc", "id number(5) not null, name varchar2(30 char), amount number(9,2)");
    let d = c.describe("oraclient_desc").unwrap();
    let Detail::Table { columns, temporary, .. } = d.detail else { panic!() };
    assert_eq!((columns.len(), temporary, columns[0].nullable, columns[1].length, columns[2].scale), (3, false, false, 30, Some(2)));
    let Detail::Package(p) = c.describe("dbms_lob.getlength").unwrap().detail else { panic!() };
    assert_eq!((p.len(), p[0].arguments[0].name.as_str()), (3, ""));
    // Without arguments, which ALL_ARGUMENTS does not list since 18c.
    let Detail::Package(p) = c.describe("dbms_output.disable").unwrap().detail else { panic!() };
    assert_eq!((p.len(), p[0].name.as_str(), p[0].arguments.len()), (1, "DISABLE", 0));
    let Detail::Type { methods, .. } = c.describe("sys.xmltype").unwrap().detail else { panic!() };
    let method = |name: &str| methods.iter().find(|m| m.subprogram.name == name).unwrap();
    assert_eq!(method("XMLTYPE").kind, MethodKind::Constructor);
    let text = method("GETSTRINGVAL");
    assert_eq!((text.kind, text.subprogram.arguments[0].data_type.as_str()), (MethodKind::Member, "VARCHAR2"));
    assert!(c.describe("oraclient_nowhere").is_err());
    let cols = c.prepare("select * from oraclient_desc").describe().unwrap();
    c.prepare("insert into oraclient_desc select * from oraclient_desc").parse().unwrap();
    c.prepare("begin raise no_data_found; end;").parse().unwrap();
    // Not to be taken for the end of a query's rows.
    assert_eq!(c.execute("begin raise no_data_found; end;", &()).unwrap_err().code(), Some(1403));
    c.execute("insert into oraclient_desc select * from oraclient_desc where 1 = 0", &()).unwrap();
    // Only the execution finds that the format is wrong.
    let mut alter = c.prepare("alter session set nls_date_format='qqq'");
    alter.parse().unwrap();
    assert_eq!(alter.execute(&()).unwrap_err().code(), Some(1820));
    assert_eq!(c.prepare("alter session set nosuch=1").parse().unwrap_err().code(), Some(2248));
    assert_eq!((cols[0].precision, cols[0].nullable, cols[1].char_size, cols[2].scale), (5, false, 30, 2));
}

#[test]
fn lengths_in_characters() {
    let c = connect!();
    let column = |sql: &str, b: Option<Bind>| {
        let mut st = c.prepare(sql);
        let rows = match b { Some(b) => st.query(&(b,)), None => st.query(&()) };
        let k = rows.unwrap().columns()[0].clone();
        (k.char_semantics, k.char_size)
    };
    let text = || Bind::typed(Value::Text("abcdef".into()), SqlType::Varchar);
    // Different texts, because the server shares the description of a cursor.
    assert_eq!(column("select substr(:1, 1, 3) bytes from dual", Some(text().with_size(20))), (false, 3));
    assert_eq!(column("select substr(:1, 1, 3) chars from dual", Some(text().with_chars(20))), (true, 3));
    assert_eq!(column("select cast('a' as varchar2(5 char)) from dual", None), (true, 5));
    assert!(!column("select cast('a' as varchar2(5 byte)) from dual", None).0);
    // Values of the full length, whatever their characters.
    let r = c.execute("begin :1 := :1 || rpad('é', 19, 'é'); end;", &(Bind::in_out(Value::Text("😀".into()), SqlType::Varchar).with_chars(20),)).unwrap();
    assert_eq!(r.out::<String>(0usize).unwrap(), format!("😀{}", "é".repeat(19)));
}

#[test]
fn describe_invisible_columns() {
    let c = connect!();
    if c.server_version()[0] < 12 {
        return;
    }
    let _t = Fixture::table(&c, "hidden", "a number, b varchar2(7) invisible, c number(3) invisible not null, d date");
    let d = c.describe("oraclient_hidden").unwrap();
    let Detail::Table { columns, .. } = d.detail else { panic!() };
    assert_eq!(columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["A", "D"]);
    let hidden = c.invisible_columns(&d.owner, &d.name).unwrap();
    assert_eq!(hidden.iter().map(|c| (c.name.as_str(), c.data_type.as_str(), c.nullable)).collect::<Vec<_>>(), [("B", "VARCHAR2", true), ("C", "NUMBER", false)]);
}

#[test]
fn last_login() {
    let c = connect!();
    if c.server_version()[0] < 12 {
        return;
    }
    let before = c.last_login().expect("a time");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    // The clocks may differ a little.
    assert!(before.zone == Zone::Offset(0) && before.unix_seconds() < now + 300, "{before}");
}

/// PL/SQL returns a text beyond 32767 bytes as a LOB.
#[test]
fn lob_for_a_text_bind() {
    let c = connect!();
    let r = c.execute("begin :1 := 'abc'; end;", &(Bind::typed(Value::Null, SqlType::Varchar).with_dir(oraclient::Dir::InOut).with_size(40000),)).unwrap();
    let v: Value = r.out(0usize).unwrap();
    let length = c.query_row("select length(:1) from dual", &(Bind::typed(v, SqlType::Varchar),)).unwrap().unwrap();
    assert_eq!(length.get::<i32>(0).unwrap(), 3);
}

#[test]
fn pooling() {
    let Some(cfg) = config() else { return };
    let p = PoolConfig::new(cfg, 1, 3).build().unwrap();
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let p = p.clone();
            std::thread::spawn(move || (0..5).map(|_| one::<i64>(&p.get().unwrap(), SID)).collect::<Vec<_>>())
        })
        .collect();
    let mut sids: Vec<i64> = threads.into_iter().flat_map(|t| t.join().unwrap()).collect();
    sids.sort();
    sids.dedup();
    assert!((1..=3).contains(&sids.len()), "{sids:?}");
    assert_eq!(p.status().busy, 0);
}

/// Usually events take a second or two. One server process delivers those of all clients, though, and waits
/// for listeners of tests that have ended.
const EVENT_WAIT: Duration = Duration::from_secs(50);

#[test]
fn change_notification() {
    let c = connect!();
    let _t = Fixture::table(&c, "cqn", "id number, v varchar2(10)");
    if c.protocol_version() < 4 {
        assert!(matches!(c.subscribe_changes(&SubscribeOptions::default()), Err(oraclient::Error::Usage(_))));
        return assert!(c.is_alive());
    }
    c.execute("insert into oraclient_cqn values (1, 'a')", &()).unwrap();
    c.commit().unwrap();
    let s = c.subscribe_changes(&SubscribeOptions { rowids: true, timeout: 120, ..Default::default() }).unwrap();
    assert!(s.id() > 0);
    s.register("select id, v from oraclient_cqn", &()).unwrap().0.for_each(drop);
    let d = config().unwrap().connect().unwrap();
    d.execute("insert into oraclient_cqn values (2, 'b')", &()).unwrap();
    d.commit().unwrap();
    match s.recv_timeout(EVENT_WAIT).unwrap() {
        Some(Event::Change(e)) => {
            assert_eq!(e.kind, EventKind::ObjectChange);
            assert!(e.tables[0].table.ends_with("ORACLIENT_CQN"));
            assert_eq!(e.tables[0].rows[0].operation & operation::INSERT, operation::INSERT);
        }
        // A firewall between the database host and this machine has the same effect.
        r => panic!("no change event in time, got {r:?}; can the server reach this machine on port {}?", s.port()),
    }
    s.unsubscribe().unwrap();
}

/// Logs on with the given algorithms and exercises both directions.
fn protected(mut cfg: Config, e: oraclient::net::security::Encryption, k: oraclient::net::security::Checksum) {
    use oraclient::net::security::{Level, Security};
    let text = "x".repeat(30_000);
    cfg.security = Some(Security { encryption: Level::Required, encryption_types: vec![e], checksum: Level::Required, checksum_types: vec![k] });
    let c = cfg.connect().unwrap_or_else(|x| panic!("{e:?} {k:?}: {x}"));
    assert_eq!(c.protection().unwrap(), (Some(e), Some(k)));
    for _ in 0..3 {
        // An error restarts the key streams on both sides.
        assert_eq!(c.query("select * from oraclient_missing", &()).err().unwrap().code(), Some(942), "{e:?}");
        let r = c.execute("begin :o := length(:i); end;", &params![Bind::out(SqlType::Number), text]).unwrap();
        assert_eq!(r.out::<i64>(0usize).unwrap(), 30_000, "{e:?}");
    }
    let s: Vec<String> = c.query("select rpad('a', 2000, 'b') from dual connect by level <= 40", &()).unwrap().map(|r| r.unwrap().get(0).unwrap()).collect();
    assert!(s.len() == 40 && s.iter().all(|s| s.len() == 2000));
}

#[test]
fn implicit_results() {
    let c = connect!();
    if c.protocol_version() < 7 {
        return;
    }
    let sql = "declare c1 sys_refcursor; c2 sys_refcursor; begin
        open c1 for select level n, 'row ' || level t from dual connect by level <= 250; dbms_sql.return_result(c1);
        open c2 for select sysdate d from dual where :1 = 0; dbms_sql.return_result(c2); :2 := 'done'; end;";
    let r = c.execute(sql, &params![1, Bind::out(SqlType::Varchar)]).unwrap();
    assert_eq!((r.results.len(), r.out::<String>(1).unwrap().as_str()), (2, "done"));
    let rows = r.results[0].rows().collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!((rows.len(), rows[249].get::<i32>("N").unwrap(), rows[249].get::<String>("T").unwrap().as_str()), (250, 250, "row 250"));
    assert_eq!(r.results[1].columns()[0].ty, SqlType::Date);
    assert_eq!(r.results[1].rows().count(), 0);
    assert!(c.execute("begin null; end;", &()).unwrap().results.is_empty());
}

#[test]
fn plsql_booleans() {
    let c = connect!();
    if c.protocol_version() < 7 {
        return;
    }
    let mut s = c.prepare("declare a boolean := :1; begin :2 := not a; :3 := a and null; :4 := case when a is null then 'null' when a then 'true' else 'false' end; end;");
    for (v, not, and, text) in [(Some(true), Some(false), None, "true"), (Some(false), Some(true), Some(false), "false"), (None, None, None, "null")] {
        let r = s.execute(&params![Bind::typed(v, SqlType::Boolean), Bind::out(SqlType::Boolean), Bind::out(SqlType::Boolean), Bind::out(SqlType::Varchar)]).unwrap();
        assert_eq!((r.out::<Option<bool>>(1).unwrap(), r.out::<Option<bool>>(2).unwrap(), r.out::<String>(3).unwrap().as_str()), (not, and, text));
    }
}

#[test]
fn row_counts_and_sql_id() {
    let c = connect!();
    let _t = Fixture::table(&c, "rc", "n number");
    c.execute("insert into oraclient_rc select mod(level, 3) from dual connect by level <= 10", &()).unwrap();
    let mut s = c.prepare("delete from oraclient_rc where n = :1");
    let r = s.row_counts(true).execute_batch(&[(0,), (1,), (7,), (2,)]).unwrap();
    assert_eq!(r.rows, 10);
    assert_eq!(r.row_counts, if c.protocol_version() < 7 { vec![] } else { vec![3, 4, 0, 3] });
    let sql = "select 'oraclient sql id' from dual";
    let mut q = c.prepare(sql);
    q.query(&()).unwrap().for_each(drop);
    if c.protocol_version() >= 8 {
        assert_eq!(q.sql_id().unwrap(), one::<String>(&c, "select max(sql_id) from v$sql where sql_text = 'select ''oraclient sql id'' from dual'"));
    } else {
        assert_eq!(q.sql_id(), None);
    }
}

#[test]
fn a_timeout_keeps_the_session() {
    let c = connect!();
    let sid = c.session_id();
    c.set_call_timeout(Some(Duration::from_millis(600))).unwrap();
    let start = Instant::now();
    let e = work(&c).unwrap_err();
    assert!(e.code() == Some(3156) && !e.is_fatal(), "{e}");
    assert!(start.elapsed() < Duration::from_secs(5));
    assert!(c.is_alive());
    assert_eq!(one::<i32>(&c, "select 5 from dual"), 5);
    assert_eq!(c.session_id(), sid);
}

#[test]
fn database_operations_are_named() {
    let c = connect!();
    c.set_client_info(ClientInfo { operation: Some("ORACLIENT_OP".into()), ..Default::default() }).unwrap();
    let sql = "select max(dbop_name) from v$sql_monitor where dbop_name = 'ORACLIENT_OP'";
    // The operation shows up while it runs long enough to be monitored.
    if c.protocol_version() >= 7 {
        let _: i64 = one(&c, "select /*+ monitor */ count(*) from dual");
        assert_eq!(one::<Option<String>>(&c, sql).as_deref(), Some("ORACLIENT_OP"));
    } else {
        c.ping().unwrap();
    }
}

#[test]
fn native_encryption() {
    use oraclient::net::security::{Checksum::*, Encryption::*, Level, Security};
    let Some(cfg) = config() else { return };
    let mut one = cfg.clone();
    one.security = Some(Security { checksum: Level::Required, ..Default::default() });
    if matches!(one.connect(), Err(e) if e.code() == Some(12645)) {
        return eprintln!("skipped: the server's sqlnet.ora lacks a parameter; Oracle's client fails likewise");
    }
    let all = [
        (Aes256, Sha1), (Aes192, Md5), (Aes128, Sha1), (TripleDes168, Sha1), (TripleDes112, Md5), (Rc4_256, Sha1),
        (Rc4_128, Md5), (Rc4_56, Sha1), (Rc4_40, Md5), (Des56, Sha1), (Des40, Md5),
        // Since 12.1.
        (Aes256, Sha256), (Aes256, Sha384), (Aes128, Sha512),
    ];
    let known = if cfg.connect().unwrap().server_version()[0] < 12 { all.len() - 3 } else { all.len() };
    let all = &all[..known];
    std::thread::scope(|s| {
        for group in all.chunks(2) {
            let cfg = &cfg;
            s.spawn(move || group.iter().for_each(|(e, k)| protected(cfg.clone(), *e, *k)));
        }
        // One protection without the other.
        for (e, k) in [(Level::Rejected, Level::Required), (Level::Required, Level::Rejected)] {
            let mut cfg = cfg.clone();
            s.spawn(move || {
                cfg.security = Some(Security { encryption: e, checksum: k, ..Default::default() });
                let p = cfg.connect().unwrap().protection().unwrap();
                assert_eq!((p.0.is_some(), p.1.is_some()), (e == Level::Required, k == Level::Required));
            });
        }
    });
}

#[test]
fn references() {
    let c = connect!();
    let _t = Fixture::new(&c, "create or replace type oraclient_rt as object (x number, n varchar2(10))", "drop type oraclient_rt force");
    let _a = Fixture::new(&c, "create table oraclient_ra of oraclient_rt", "drop table oraclient_ra purge");
    let _b = Fixture::table(&c, "rb", "id number, r ref oraclient_rt");
    c.execute("insert into oraclient_ra values (7, 'seven')", &()).unwrap();
    let row = c.query_row("select ref(t) from oraclient_ra t", &()).unwrap().unwrap();
    assert_eq!(row.columns()[0].type_name, "ORACLIENT_RT");
    let t = &c.object_type("oraclient_rt").unwrap();
    let r = row.values()[0].clone();
    assert!(matches!(r, Value::Ref(_)));
    let o = c.deref(&r, t).unwrap().unwrap();
    assert_eq!((o.get::<i32>("x").unwrap(), o.get::<String>("n").unwrap()), (7, "seven".into()));
    let ins = "insert into oraclient_rb values (:1, :2)";
    c.execute(ins, &params![1, Bind::typed(r.clone(), SqlType::Ref(t.clone()))]).unwrap();
    c.execute(ins, &params![2, Bind::typed(Value::Null, SqlType::Ref(t.clone()))]).unwrap();
    let rows: Vec<_> = c.query("select id, r, b.r.x from oraclient_rb b order by id", &()).unwrap().map(|r| r.unwrap().into_values()).collect();
    assert_eq!((&rows[0][2], &rows[1][1]), (&Value::from(7), &Value::Null));
    // The stored reference lacks the rowid hint, but leads to the same object.
    assert_eq!(c.deref(&rows[0][1], t).unwrap().unwrap(), o);
    // The target of a dangling reference is gone.
    c.execute("delete from oraclient_ra", &()).unwrap();
    assert_eq!(c.deref(&r, t).unwrap(), None);
}

#[test]
fn any_data() {
    let c = connect!();
    let _t = Fixture::new(&c, "create or replace type oraclient_at as object (x number, n varchar2(10))", "drop type oraclient_at force");
    let _s = Fixture::table(&c, "ad", "id number, a sys.anydata");
    let o = c.object_type("oraclient_at").unwrap().with_values(vec![5.into(), "fünf".into()]).unwrap();
    let old = c.protocol_version() < 3;
    let _l = old.then(|| Fixture::new(&c, "create or replace type oraclient_al as varray(5) of number", "drop type oraclient_al force"));
    let list_type = if old { "SYSTEM.ORACLIENT_AL" } else { "SYS.ODCINUMBERLIST" };
    let list = c.object_type(if old { "oraclient_al" } else { list_type }).unwrap().with_values(vec![1.into(), 2.into()]).unwrap();
    let ts = Timestamp::new(2020, 1, 2, 3, 4, 5, 6000).unwrap();
    let mut id = 0;
    for (v, name) in [
        (Value::from(3), "SYS.NUMBER"),
        ("grün".into(), "SYS.VARCHAR2"),
        (Value::Bytes(vec![1, 2]), "SYS.RAW"),
        (Value::Double(1.25), "SYS.BINARY_DOUBLE"),
        (ts.into(), "SYS.TIMESTAMP"),
        ("y".repeat(3000).into(), "SYS.VARCHAR2"),
        (Value::Object(o), "SYSTEM.ORACLIENT_AT"),
        (Value::Object(list), list_type),
    ] {
        if old && name == "SYS.BINARY_DOUBLE" {
            continue;
        }
        id += 1;
        let a = c.any_data(v.clone()).unwrap();
        c.execute("insert into oraclient_ad values (:1, :2)", &params![id, Value::Object(a)]).unwrap_or_else(|e| panic!("{name}: {e}"));
        let r = c.query_row("select a, x.a.gettypename() from oraclient_ad x where id = :1", &[id]).unwrap().unwrap();
        let user: String = c.query_row("select user from dual", &()).unwrap().unwrap().get(0).unwrap();
        assert_eq!(r.get::<String>(1).unwrap(), name.replace("SYSTEM.", &format!("{user}.")));
        assert_eq!(r.values()[0], v);
    }
}

/// The client's formatting and arithmetic must agree with the server's.
#[test]
fn formats_agree_with_the_server() {
    let c = connect!();
    let mut wrong = vec![];
    let nums: Vec<Number> = ["0", "1", "-1", "0.5", "-0.5", "0.004", "-0.004", "9.995", "1234.567", "-1234567.891", "999999", "0.1", "100", "12.3", "1e20", "-1e-20", "255"].iter().map(|s| s.parse().unwrap()).collect();
    for f in [
        "999", "9999.99", "9,999,999.99", "0000", "FM999", "FM9990.00", "FM999.99", "FM0.99", "999G990D00", "S9999.9", "9999.9S", "9999.9MI", "9999.9PR", "FM9999.9PR", "FM9999.9MI",
        "$9999.99", "FM$9999.99", "B9999.9", "B999", "9.99EEEE", "FM9.999EEEE", "999V99", "XXXX", "FMXXXX", "0XXX", "FM0xxx", ".99", "FM.99", "TM9", "9999.", "0.0", "FM09,999", "90.9", "FM90.90",
    ] {
        for n in &nums {
            let r = c.query_row("select to_char(:1, :2) from dual", &params![n.clone(), f]);
            let (server, client) = (r.map(|r| r.unwrap().get::<Option<String>>(0).unwrap().unwrap_or_default()), n.to_text(f));
            if !matches!((&server, &client), (Ok(a), Ok(b)) if a == b) && !(server.is_err() && client.is_err()) {
                wrong.push(format!("{n} {f:?}: server {:?}, client {:?}", server.ok(), client.ok()));
            }
        }
    }
    let t = |y, mo, d, h, mi, s, n| Timestamp::new(y, mo, d, h, mi, s, n).unwrap();
    let times = [t(2024, 2, 29, 0, 0, 0, 0), t(1999, 12, 31, 23, 59, 59, 999_999_999), t(2021, 1, 3, 12, 0, 1, 5_000_000), t(2020, 12, 28, 1, 2, 3, 120_000_000), t(1, 1, 1, 13, 0, 0, 0), t(-44, 3, 15, 0, 30, 0, 0)];
    for f in [
        "DD-MON-YYYY HH24:MI:SS.FF9", "Day, DD Month YYYY", "fmDay, DD Month YYYY", "dy DAY Dy mon Mon", "HH:MI:SS AM", "hh12 p.m. P.M. Am", "D DDD J Q W WW IW IYYY IYY IY I", "SYYYY SCC CC BC b.c. YYY YY Y",
        "Y,YYY RM fmRM MM", "FF1 FF3 FF6", "SSSSS", "DDTH MMTH", "YYYY-MM-DD\"T\"HH24:MI:SSXFF3", "fmDD.MM.YY fmDD.MM.YY", "DDth Ddth", "RR RRRR",
    ] {
        for v in &times {
            let r = c.query_row("select to_char(:1, :2) from dual", &params![Bind::typed(*v, SqlType::Timestamp), f]);
            let (server, client) = (r.map(|r| r.unwrap().get::<String>(0).unwrap()), v.to_text(f));
            if !matches!((&server, &client), (Ok(a), Ok(b)) if a == b) {
                wrong.push(format!("{v} {f:?}: server {:?}, client {:?}", server.map_err(|e| e.to_string()), client.ok()));
            }
        }
    }
    for v in &times[..5] {
        for (sql, client) in [
            ("add_months(:1, 1)", v.add_months(1)), ("add_months(:1, 13)", v.add_months(13)), ("last_day(:1)", Ok(v.last_day())),
            ("next_day(:1, 'MON')", v.next_weekday(1)), ("next_day(:1, 'SUNDAY')", v.next_weekday(0)),
        ] {
            let server: Timestamp = c.query_row(&format!("select {sql} from dual"), &[Bind::typed(*v, SqlType::Date)]).unwrap().unwrap().get(0).unwrap();
            let client = Timestamp { nanos: 0, ..client.unwrap() };
            if server != client {
                wrong.push(format!("{v} {sql}: server {server}, client {client}"));
            }
        }
    }
    let x: Vec<Number> = ["0.3", "2.5", "17", "0.0001"].iter().map(|s| s.parse().unwrap()).collect();
    for x in &x {
        for (f, client) in [("sqrt", x.sqrt()), ("exp", x.exp()), ("ln", x.ln()), ("sin", x.sin()), ("cos", x.cos()), ("tan", x.tan()), ("atan", x.atan()), ("sinh", x.sinh()), ("cosh", x.cosh()), ("tanh", x.tanh())] {
            let server: Number = c.query_row(&format!("select {f}(:1) from dual"), &params![x.clone()]).unwrap().unwrap().get(0).unwrap();
            let d = (client.unwrap().checked_div(&server).unwrap().checked_sub(&1.into()).unwrap().to_f64()).abs();
            // The server itself is only right to about 33 digits.
            if d > 1e-33 {
                wrong.push(format!("{f}({x}): off by {d:e}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{} differences\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn failover() {
    use oraclient::{Failover, FailoverEvent, FailoverMode};
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    let admin = connect!();
    let _t = Fixture::table(&admin, "fo", "id number");
    let kill = |c: &Connection| {
        let (sid, serial) = c.session_id().unwrap();
        let _ = admin.execute(&format!("alter system disconnect session '{sid},{serial}' immediate"), &());
        std::thread::sleep(Duration::from_millis(300));
    };
    static ENDS: AtomicU32 = AtomicU32::new(0);
    let mut cfg = config().unwrap();
    cfg.failover = Some(Failover::new(FailoverMode::Select).callback(|e| {
        if let FailoverEvent::End(c) = e {
            ENDS.fetch_add(1, SeqCst);
            c.execute("alter session set nls_date_format = 'YYYY'", &()).unwrap();
        }
    }));
    let c = cfg.connect().unwrap();
    // A result set continues where it stopped, on a new session prepared by the callback.
    let mut st = c.prepare("select * from (select level from dual connect by level <= :1)");
    let mut rows = st.fetch_size(10).query(&[35]).unwrap();
    let mut got: Vec<i64> = (0..15).map(|_| rows.next_row().unwrap().unwrap().get(0).unwrap()).collect();
    let before = c.session_id();
    kill(&c);
    got.extend(rows.map(|r| r.unwrap().get::<i64>(0).unwrap()));
    assert_eq!(got, (1..=35).collect::<Vec<_>>());
    assert_ne!(c.session_id(), before);
    assert_eq!(ENDS.load(SeqCst), 1);
    assert_eq!(c.query_row("select to_char(date '2024-01-01') from dual", &()).unwrap().unwrap().get::<String>(0).unwrap(), "2024");
    // Changed data must not go unnoticed. The killed session's statement is reusable, too.
    admin.execute("insert into oraclient_fo select level from dual connect by level <= 30", &()).unwrap();
    admin.commit().unwrap();
    let mut st = c.prepare("select id from oraclient_fo order by id");
    let mut rows = st.fetch_size(10).query(&()).unwrap();
    for _ in 0..10 {
        rows.next_row().unwrap();
    }
    kill(&c);
    admin.execute("update oraclient_fo set id = id + 1", &()).unwrap();
    admin.commit().unwrap();
    let e = std::iter::from_fn(|| Some(rows.next_row())).take(30).find_map(Result::err).unwrap();
    assert_eq!(e.code(), Some(25401));
    assert_eq!(st.query(&()).unwrap().count(), 30);
    // An open transaction has to be rolled back first.
    c.execute("delete from oraclient_fo", &()).unwrap();
    kill(&c);
    let ins = |c: &Connection| c.execute("insert into oraclient_fo values (99)", &());
    let codes: Vec<_> = (0..2).map(|_| ins(&c).unwrap_err().code()).collect();
    assert!(codes.iter().all(|c| matches!(c, Some(25402 | 25408))), "{codes:?}");
    assert_eq!(c.commit().unwrap_err().code(), Some(25402));
    c.rollback().unwrap();
    assert_eq!(ins(&c).unwrap().rows, 1);
    c.rollback().unwrap();
    // Closing is final.
    c.close().unwrap();
    assert_eq!(c.ping().unwrap_err().code(), Some(3114));
}

#[test]
fn names_and_lossy_conversions() {
    let c = connect!();
    let r = c.query_row("select :x + :y + :x, 1.5 from dual", &named! { "x" => 1, "y" => 10 }).unwrap().unwrap();
    assert_eq!(r.get::<i32>(0).unwrap(), 12);
    assert!(r.get::<i32>(1).is_err());
}

#[test]
fn floating_point_binds() {
    let c = connect!();
    let r = c.query_row("select :a + 0, :b + 0, :c + 0 from dual", &params![5100.5f64, 0.25f32, None::<f64>]).unwrap().unwrap();
    assert_eq!((r.get::<f64>(0).unwrap(), r.get::<f32>(1).unwrap(), r.get::<Option<f64>>(2).unwrap()), (5100.5, 0.25, None));
    let r = c.execute("begin :o := :i * 2; end;", &named! { "o" => Bind::out(SqlType::BinaryDouble), "i" => 1.25 }).unwrap();
    assert_eq!(r.out::<f64>("o").unwrap(), 2.5);
}

#[test]
fn queue_notification() {
    let c = connect!();
    let _q = queue(&c, "NQ", "RAW");
    let user: String = one(&c, "select user from dual");
    let s = c.subscribe_queue(&format!("{user}.ORACLIENT_NQ"), &SubscribeOptions { payload: true, timeout: 120, ..Default::default() }).unwrap();
    let mut m = Message::new(&b"ping"[..]);
    (m.correlation, m.priority) = ("c9".into(), 4);
    let id = c.raw_queue("ORACLIENT_NQ").enqueue(&m, &EnqueueOptions::default()).unwrap();
    c.commit().unwrap();
    match s.recv_timeout(EVENT_WAIT).unwrap() {
        Some(Event::Queue(e)) => {
            assert!(e.queue.contains("ORACLIENT_NQ"), "{e:?}");
            // 9i sends no contents of persistent messages.
            let payload = if c.protocol_version() < 3 { &b""[..] } else { b"ping" };
            assert_eq!((&e.message_id, &e.payload[..], e.correlation.as_str(), e.priority), (&id, payload, "c9", 4));
        }
        r => panic!("no queue event in time, got {r:?}"),
    }
    s.unsubscribe().unwrap();
}

#[test]
fn query_change_notification() {
    let c = connect!();
    // Since 11.1; older servers only watch whole tables.
    if c.protocol_version() < 5 {
        return;
    }
    let _t = Fixture::table(&c, "qcn", "id number, v varchar2(10)");
    c.execute("insert into oraclient_qcn values (1, 'a')", &()).unwrap();
    c.commit().unwrap();
    let s = c.subscribe_changes(&SubscribeOptions { query_level: true, rowids: true, timeout: 120, ..Default::default() }).unwrap();
    let (rows, id) = s.register("select v from oraclient_qcn where id = 1", &()).unwrap();
    rows.for_each(drop);
    assert!(id > 0);
    // Only the second change concerns the query's result.
    c.execute("insert into oraclient_qcn values (2, 'b')", &()).unwrap();
    c.commit().unwrap();
    c.execute("update oraclient_qcn set v = 'z' where id = 1", &()).unwrap();
    c.commit().unwrap();
    match s.recv_timeout(EVENT_WAIT).unwrap() {
        Some(Event::Change(e)) => {
            assert_eq!((e.kind, e.queries.len(), e.queries[0].query_id), (EventKind::QueryChange, 1, id), "{e:?}");
            assert_eq!(e.queries[0].tables[0].rows[0].operation & operation::UPDATE, operation::UPDATE, "{e:?}");
        }
        r => panic!("no query event in time, got {r:?}"),
    }
    s.unsubscribe().unwrap();
}

#[test]
fn encoding_is_negotiated() {
    let Some(mut cfg) = config() else { return };
    // The server takes its own format from all that exist, and none of a machine unlike it.
    cfg.encoding = Encoding::Any;
    let own = cfg.connect().unwrap().representations().unwrap();
    assert_ne!(own, Representations::default());
    // The client's format is accepted in full only by a server on such a machine.
    let same = own == Layout::X86_64.into();
    for (e, agreed) in [(Encoding::Universal, true), (Encoding::Native, same)] {
        cfg.encoding = e;
        assert_eq!(cfg.connect().unwrap().encoding().unwrap() == e, agreed, "{own:?}");
    }
    // Logging on takes long, so a few at a time.
    std::thread::scope(|threads| {
        for pointer in [2, 4, 8, 16] {
            let mut cfg = cfg.clone();
            threads.spawn(move || {
                for order in [ByteOrder::Little, ByteOrder::Big, ByteOrder::Middle] {
                    let l = Layout { order, pointer };
                    cfg.encoding = Encoding::Fixed(l);
                    let c = cfg.connect().unwrap();
                    let (got, all) = (c.representations().unwrap(), Representations::from(l));
                    assert_eq!(got.ub4, all.ub4.filter(|_| all.ub4 == own.ub4), "{l:?}");
                    assert_eq!(got.pointer, all.pointer.filter(|_| all.pointer == own.pointer), "{l:?}");
                    assert_eq!(c.query_row("select 70000 from dual", &()).unwrap().unwrap().get::<i64>(0).unwrap(), 70000, "{l:?}");
                }
            });
        }
    });
}

#[test]
fn autocommit_and_time_zones() {
    let Some(mut cfg) = config() else { return };
    let c = cfg.connect().unwrap();
    let _t = Fixture::table(&c, "ac", "t timestamp with local time zone");
    cfg.autocommit = true;
    cfg.time_zone = Some("+05:30".into());
    let a = cfg.connect().unwrap();
    a.execute("insert into oraclient_ac values (timestamp '2024-03-01 12:00:00 +00:00')", &()).unwrap();
    assert_eq!(one::<i64>(&c, "select count(*) from oraclient_ac"), 1, "visible to others without a commit");
    let noon = Timestamp::new(2024, 3, 1, 12, 0, 0, 0).unwrap().with_zone(Zone::Offset(0));
    let same = |t: Timestamp| t.zone != Zone::None && t.unix_seconds() == noon.unix_seconds();
    let t: Timestamp = one(&a, "select t from oraclient_ac");
    assert!(same(t), "{t}");
    // Every way to send one: with a zone, and without one in the session's time.
    let local = Timestamp::new(2024, 3, 1, 17, 30, 0, 0).unwrap();
    let mut l = a.direct_load("ORACLIENT_AC", &["T"], &DirectOptions::default()).unwrap();
    l.row(&[&t]).unwrap();
    assert!(l.row(&[&local]).is_err(), "the zone would be a guess");
    l.finish().unwrap();
    a.commit().unwrap();
    for v in [Bind::typed(t, SqlType::TimestampTz), Bind::typed(t, SqlType::TimestampLtz), Bind::typed(local, SqlType::Timestamp), Bind::typed(local, SqlType::TimestampLtz)] {
        a.execute("insert into oraclient_ac values (:1)", &[&v]).unwrap();
    }
    assert_eq!(one::<i64>(&c, "select count(*) from oraclient_ac where t = timestamp '2024-03-01 12:00:00 +00:00'"), 6);
    let r = a.execute("begin open :1 for select t from oraclient_ac; end;", &[&Bind::out(SqlType::Cursor)]).unwrap();
    assert!(r.out::<Cursor>(0).unwrap().rows().all(|r| same(r.unwrap().get(0).unwrap())));
    let r = a.execute("begin select max(t) into :1 from oraclient_ac; end;", &[&Bind::out(SqlType::TimestampLtz)]).unwrap();
    assert!(same(r.out(0).unwrap()));
    let _o = Fixture::new(&c, "create type oraclient_ltz as object (t timestamp with local time zone)", "drop type oraclient_ltz force");
    let mut o = a.object_type("ORACLIENT_LTZ").unwrap().new_object();
    o.set("t", t).unwrap();
    let r = a.query_row("select x, to_char(treat(x as oraclient_ltz).t, 'HH24:MI') from (select :1 x from dual)", &[&o]).unwrap().unwrap();
    assert!(same(r.get::<Object>(0).unwrap().get("t").unwrap()));
    assert_eq!(r.get::<String>(1).unwrap(), "17:30");
}

#[test]
fn buffered_messages_and_tags() {
    let Some(cfg) = config() else { return };
    let c = cfg.connect().unwrap();
    let _q = queue(&c, "BQ", "RAW");
    let q = c.raw_queue("ORACLIENT_BQ");
    if c.protocol_version() < 4 {
        return eprintln!("skipped: buffered messages need 10.2");
    }
    let e = EnqueueOptions { buffered: true, visibility: Visibility::Immediate, ..Default::default() };
    q.enqueue(&Message::new(&b"fleeting"[..]), &e).unwrap();
    let d = DequeueOptions { delivery: Delivery::Buffered, visibility: Visibility::Immediate, ..DequeueOptions::no_wait() };
    let m = q.dequeue(&d).unwrap().unwrap();
    // 10.2.0.1 hands the content out to PL/SQL only.
    let raw = if c.protocol_version() < 5 { &b""[..] } else { b"fleeting" };
    assert_eq!((m.raw(), m.buffered), (Some(raw), true));
    let p = PoolConfig::new(cfg, 2, 2).build().unwrap();
    let mut s = p.get().unwrap();
    s.set_tag("german");
    let sid: i64 = one(&s, SID);
    drop(s);
    let again = p.get_with(&Acquire { tag: "german".into(), ..Default::default() }).unwrap();
    assert_eq!(one::<i64>(&again, SID), sid);
}

#[test]
fn json_values() {
    let c = connect!();
    let v: Json = r#"{"name":"Zoë 😀 ✓","list":[1,2.5,null,true],"sub":{"x":"y"}}"#.parse().unwrap();
    let _t = Fixture::table(&c, "json", "id number, v varchar2(4000), c clob, b blob");
    // Longer than a VARCHAR2 of older servers.
    let big = Json::from((0..3000).collect::<Vec<i32>>());
    let sql = "insert into oraclient_json values (:1, :2, :3, :4)";
    c.execute(sql, &(1, v.clone(), v.clone(), Bind::typed(v.clone(), SqlType::Blob))).unwrap();
    c.execute(sql, &(2, None::<Json>, Bind::typed(big.clone(), SqlType::Clob), None::<Json>)).unwrap();
    let r = c.query_row("select v, c, b from oraclient_json where id = 1", &()).unwrap().unwrap();
    for i in 0..3 {
        assert_eq!(r.get::<Json>(i).unwrap(), v);
    }
    let r = c.query_row("select v, c from oraclient_json where id = 2", &()).unwrap().unwrap();
    assert_eq!((r.get::<Option<Json>>(0).unwrap(), r.get::<Json>(1).unwrap()), (None, big));
    if c.server_version()[0] >= 12 {
        c.execute("alter table oraclient_json add constraint oraclient_json_c check (c is json)", &()).unwrap();
        let rows = c.query("select v, c from oraclient_json", &()).unwrap();
        assert_eq!(rows.columns().iter().map(|c| c.is_json).collect::<Vec<_>>(), [false, true]);
    }
    if c.protocol_version() >= 14 {
        let r = c.query_row("select json(:1), json_scalar(sysdate) from dual", &[&v]).unwrap().unwrap();
        assert_eq!(r.get::<Json>(0).unwrap(), v);
        assert!(matches!(r.get::<Json>(1).unwrap(), Json::Timestamp(_)));
    }
}

#[test]
fn soda_collections() {
    let c = connect!();
    if c.server_version()[0] < 18 {
        return eprintln!("skipped: needs 18c");
    }
    let s = c.soda();
    let name = "ORACLIENT_docs";
    let _ = s.drop_collection(name);
    let _ = s.drop_collection("ORACLIENT_other");
    assert!(s.open_collection(name).unwrap().is_none());
    let p = s.create_collection(name, None).unwrap();
    assert!(s.collection_names("ORACLIENT").unwrap().contains(&name.to_string()));
    assert_eq!(p.metadata()["tableName"].as_str(), Some(name));

    let person = |n: &str, age: i32| Json::object([("name", Json::from(n)), ("age", age.into())]);
    let ada = p.insert(&person("Ada", 36).into()).unwrap();
    assert_eq!(ada.json().unwrap(), person("Ada", 36));
    assert!(!ada.version.is_empty() && ada.created_on.is_some() && ada.last_modified.is_some());
    // One is too large for the group.
    let mut docs: Vec<_> = (0..250).map(|i| person(&format!("n{i}"), i).into()).collect();
    docs.insert(100, person(&"x".repeat(50_000), -1).into());
    let keys = p.insert_many(&docs).unwrap();
    assert_eq!(keys.len(), 251);
    assert_eq!(p.find().key(&keys[100]).one().unwrap().unwrap().json().unwrap()["age"].as_i64(), Some(-1));
    assert_eq!(p.find().key(&keys[250]).one().unwrap().unwrap().json().unwrap()["name"].as_str(), Some("n249"));

    let old: Json = r#"{"$query": {"age": {"$gte": 240}}, "$orderby": {"age": -1}}"#.parse().unwrap();
    let found = p.find().filter(&old).documents().unwrap();
    let ages: Vec<_> = found.iter().map(|d| d.json().unwrap()["age"].as_i64().unwrap()).collect();
    assert_eq!(ages, (240..250).rev().collect::<Vec<_>>());
    let page = p.find().filter(&old).skip(2).limit(3).documents().unwrap();
    assert_eq!(page.iter().map(|d| d.key.clone()).collect::<Vec<_>>(), found[2..5].iter().map(|d| d.key.clone()).collect::<Vec<_>>());
    assert_eq!(p.find().count().unwrap(), 252);
    assert_eq!(p.find().keys(&keys[..3]).count().unwrap(), 3);
    assert_eq!(p.find().keys(Vec::<String>::new()).count().unwrap(), 0);

    assert!(p.find().key(&ada.key).version(&ada.version).replace(&person("Ada", 37).into()).unwrap());
    // The version has changed.
    assert!(!p.find().key(&ada.key).version(&ada.version).replace(&person("Ada", 38).into()).unwrap());
    assert_eq!(p.find().key(&ada.key).one().unwrap().unwrap().json().unwrap()["age"].as_i64(), Some(37));
    assert_eq!(p.find().keys(&keys[..5]).remove().unwrap(), 5);
    assert!(p.find().replace(&ada).is_err());
    c.commit().unwrap();

    // Other content types, and keys given by the client.
    for ty in ["CLOB", "VARCHAR2"] {
        let m = format!(r#"{{"keyColumn":{{"assignmentMethod":"CLIENT"}},"contentColumn":{{"name":"DOC","sqlType":"{ty}"}}}}"#);
        let q = s.create_collection("ORACLIENT_other", Some(&m.parse().unwrap())).unwrap();
        let d = q.insert(&oraclient::soda::Document::from(person("Bob", 5)).with_key("k1")).unwrap();
        assert_eq!((d.key.as_str(), d.json().unwrap()), ("k1", person("Bob", 5)));
        c.commit().unwrap();
        assert!(s.drop_collection("ORACLIENT_other").unwrap());
    }
    // Groups of documents in a CLOB column.
    let m = r#"{"contentColumn":{"name":"DOC","sqlType":"CLOB"}}"#.parse().unwrap();
    let q = s.create_collection("ORACLIENT_other", Some(&m)).unwrap();
    assert_eq!(q.insert_many(&[person("Öc", 1).into(), person("d", 2).into()]).unwrap().len(), 2);
    assert_eq!(q.find().filter(&r#"{"name": "Öc"}"#.parse().unwrap()).documents().unwrap().len(), 1);
    c.rollback().unwrap();
    assert!(s.drop_collection("ORACLIENT_other").unwrap());
    p.create_index(&r#"{"name": "ORACLIENT_AGE", "fields": [{"path": "age", "datatype": "number"}]}"#.parse().unwrap()).unwrap();
    assert!(p.drop_index("ORACLIENT_AGE").unwrap());
    assert!(s.drop_collection(name).unwrap());
    assert!(!s.drop_collection(name).unwrap());
    assert!(p.find().count().is_err());
}

#[test]
fn easy_connect_parameters() {
    let Some(mut c) = config() else { return eprintln!("skipped: no database configured") };
    if c.connect_string.contains(['(', '?']) || !c.connect_string.contains('/') {
        return;
    }
    // The first address answers nothing.
    c.connect_string = format!("127.0.0.1:1,{}?connect_timeout=20&transport_connect_timeout=5&expire_time=1&sdu=16384&connection_id_prefix=ORACLIENT-", c.connect_string.trim_start_matches("//"));
    let conn = c.connect().unwrap();
    let id = conn.connection_id();
    assert!(id.starts_with("ORACLIENT-") && id.len() == 34, "{id}");
    assert_eq!(one::<i32>(&conn, "select 1 from dual"), 1);
    assert_eq!(conn.ltxid(), None);
}
