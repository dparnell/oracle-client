# User guide

All examples assume `use oraclient::*;` and a function that returns `oraclient::Result`. Complete programs are in
[`examples/`](../examples); what is supported is in [coverage.md](coverage.md).

1. [Connecting](#connecting) · 2. [Statements](#statements) · 3. [Types](#types) · 4. [PL/SQL](#plsql) ·
5. [LOBs](#lobs) · 6. [Objects](#objects) · 7. [Transactions](#transactions) · 8. [Errors](#errors) ·
9. [Sessions and cancelling](#sessions-and-cancelling) · 10. [Pool](#pool) · 11. [Failover](#failover) ·
12. [Queues](#queues) · 13. [Change notification](#change-notification) · 14. [Direct path load](#direct-path-load) ·
15. [Describing](#describing) · 16. [Formatting](#formatting-and-arithmetic) · 17. [Administration](#administration) ·
18. [JSON](#json) · 19. [Document collections](#document-collections-soda)

## Connecting

```rust,no_run
# use oraclient::*; use std::time::Duration;
# fn main() -> Result<()> {
let conn = Connection::connect("scott", "tiger", "dbhost:1521/orcl")?;

let mut cfg = Config::new("scott", "tiger", "ORCL");   // an alias in tnsnames.ora
cfg.tns_admin = Some("C:/oracle/network/admin".into()); // otherwise TNS_ADMIN, ORACLE_HOME
cfg.connect_timeout = Some(Duration::from_secs(10));
cfg.call_timeout = Some(Duration::from_secs(60));       // ORA-03156 when it passes; the session survives
let conn = cfg.connect()?;
# Ok(()) }
```

The connect string is an [Easy Connect](#easy-connect) string, a complete `(DESCRIPTION=…)`, or an alias.
`Config` also takes the environment variables `NLS_LANG` (language and territory), `ORA_SDTZ` and `ORA_EDITION` into account.

| purpose | how |
|---|---|
| administrators | `cfg.privilege(Privilege::Sysdba)`, `Sysoper`, `Sysasm`, `Sysbackup`, `Sysdg`, `Syskm`, `Sysrac` |
| proxy users | user `proxy[client]`, `cfg.roles` |
| changing an expired password | `cfg.new_password` |
| server side pooling (DRCP) | `(SERVER=POOLED)` or `host/service:pooled`, `cfg.connection_class`, `cfg.purity` |

Dropping the last clone of a connection rolls back and logs off. `Connection` may be shared between threads; calls wait for each other.

### Easy Connect

`[tcp|tcps:][//]host[,host…][:port][,…][/service[:server][/instance]][?parameter=value&…]`

```text
dbhost/orcl
tcps://db1,db2:2484/sales?connect_timeout=10&retry_count=3&ssl_server_cert_dn="CN=db"
primary:1521;standby:1521/sales?transport_connect_timeout=2&expire_time=5
```

Hosts separated by commas are alternatives of one address list; a semicolon starts another list, tried when the first one has failed. Parameters are those of a
descriptor:

| parameter | |
|---|---|
| `connect_timeout`, `transport_connect_timeout` | seconds, or with a unit such as `500ms`, for logging on and for reaching the host |
| `retry_count`, `retry_delay`, `load_balance`, `failover` | trying again |
| `expire_time` | minutes without traffic after which the system checks that the server is still there |
| `sdu`, `recv_buf_size`, `send_buf_size` | sizes in bytes |
| `https_proxy`, `https_proxy_port` | way through a proxy |
| `wallet_location`, `ssl_server_dn_match`, `ssl_server_cert_dn` | TLS |
| `encryption_client`, `encryption_types_client`, `crypto_checksum_client`, `crypto_checksum_types_client` | native encryption |
| `pool_connection_class`, `pool_purity` | DRCP |
| `connection_id_prefix` | start of `conn.connection_id()`, which also appears in the server's network traces |

The descriptor's settings come first. For timeouts `sqlnet.ora` is next and `Config` last; for encryption `Config::security` replaces what `sqlnet.ora` says. Only the
connection class and purity in `Config` win over the descriptor.

### Encoding of integers

The messages of the protocol contain integers and pointers. `Encoding` says in which form to ask for them:

| | |
|---|---|
| `Encoding::Universal` | the default: variable length, works with every server |
| `Encoding::Native` | the memory format of x86-64, which Oracle's own client asks for there |
| `Encoding::Fixed(Layout { order, pointer })` | that of another machine: `ByteOrder::Little`, `Big` or `Middle`, and pointers of 2, 4, 8 or 16 bytes |
| `Encoding::Any` | whichever the server has itself |

Results are the same; the fixed-size forms make larger messages, so choose one to compare recordings with the original client or when a
server gives trouble with the other. A server accepts its own machine's format only, and decides for each type: what it does not have stays universal.

```rust,no_run
# use oraclient::*;
# fn main() -> Result<()> {
let mut cfg = Config::new("scott", "tiger", "dbhost/orcl");
cfg.encoding = Encoding::Native;
let conn = cfg.connect()?;
println!("{:?}", conn.encoding()?);                     // Universal if the server declined, Any for a mixture
println!("{:?}", conn.representations()?);              // type by type
# Ok(()) }
```

The examples and the live tests take it from the environment variable `ORA_ENCODING`: `universal`, `native`, `any`, or byte order and
pointer size in bits such as `big-32`.

### Protecting the connection

```rust,no_run
# use oraclient::*; use oraclient::net::security::Security;
# fn main() -> Result<()> {
let mut cfg = Config::new("scott", "tiger", "dbhost/orcl");
cfg.security = Some(Security::required());              // native encryption and checksums
let conn = cfg.connect()?;
println!("{:?}", conn.protection()?);

let mut cfg = Config::new("scott", "tiger", "tcps://dbhost:2484/orcl"); // needs the feature "tls"
cfg.tls.ca_file = Some("server-ca.pem".into());
# Ok(()) }
```

The directory of a wallet with `ewallet.pem` or `ewallet.p12` can be named with `WALLET_LOCATION`; for the latter set `cfg.tls.wallet_password`. Auto-login
wallets (`cwallet.sso`) cannot be read.

Without `cfg.security` the settings in `sqlnet.ora` apply: `SQLNET.ENCRYPTION_CLIENT`, `SQLNET.ENCRYPTION_TYPES_CLIENT`,
`SQLNET.CRYPTO_CHECKSUM_CLIENT`, `SQLNET.CRYPTO_CHECKSUM_TYPES_CLIENT`. By default the client accepts what the server asks for,
**which means no encryption with most servers**. Native encryption does not authenticate the server; use TLS against active attackers. RC4, DES and MD5 are
only there for old servers. Since 12c the server also has the checksums SHA256, SHA384 and SHA512.

**Access tokens** replace the password if the server trusts an identity service. They are only sent over TCPS:

```rust,no_run
# use oraclient::*;
# fn main() -> Result<()> {
let mut cfg = Config::new("", "", "tcps://dbhost:2484/orcl");
cfg.token = Some(AccessToken::bearer(std::fs::read_to_string("token")?));
// or, for tokens bound to a key: AccessToken::with_proof(token, |bytes| sign_with_rsa_sha256(bytes))
let conn = cfg.connect()?;
# Ok(()) }
```

This could not be tried with a real server, see [protocol/07-status.md](protocol/07-status.md).

## Statements

```rust,no_run
# use oraclient::*;
# fn main() -> Result<()> { let conn = Connection::connect("", "", "")?;
for row in conn.query("select ename, sal, comm from emp where deptno = :1", &[&10])? {
    let row = row?;
    let name: String = row.get("ename")?;        // by name or by position from 0
    let commission: Option<f64> = row.get(2)?;   // Option for columns that may be null
}

let n = conn.execute("update emp set sal = sal * :1 where deptno = :2", &(1.1, 10))?.rows;
conn.execute("insert into emp (empno, ename) values (:id, :name)", &named! { "id" => 1, "name" => "Ada" })?;
conn.commit()?;
# Ok(()) }
```

Parameters can be a tuple, a slice or array of one type, `params![…]` for mixed types, `named! {…}`, or `&()`. Use `Bind`
when the type is not evident, for example for a null of a certain type: `Bind::typed(None::<i32>, SqlType::Number)`.
A name used twice in SQL is given once.

**Many rows in one round trip:**

```rust,no_run
# use oraclient::*;
# fn main() -> Result<()> { let conn = Connection::connect("", "", "")?;
let rows = vec![(1, "Ada"), (2, "Grace")];
let r = conn.prepare("insert into people values (:1, :2)").batch_errors(true).execute_batch(&rows)?;
for e in &r.errors {
    println!("row {}: {}", e.row, e.message);  // the other rows were inserted
}
# Ok(()) }
```

With `row_counts(true)` the result also has `row_counts`, the number of rows of each iteration (12.1).

**RETURNING** gives a list, since a statement can change many rows:

```rust,no_run
# use oraclient::*;
# fn main() -> Result<()> { let conn = Connection::connect("", "", "")?;
let r = conn.execute("delete from emp where deptno = 10 returning empno into :ids", &[&Bind::out(SqlType::Number)])?;
let ids: Vec<i32> = r.out_all("ids")?;
# Ok(()) }
```

**Large results** are fetched in batches of `Config::fetch_size` or `Statement::fetch_size` rows while you iterate. A `Statement` can
be executed again and again. The connection also keeps the cursors of the last `Config::statement_cache` statements;
`set_statement_cache` changes that number later.

`sql_id()` of an executed statement is its key in `V$SQL` (12.2).

**Scrolling:** `conn.prepare(sql).query_scroll(&())?` returns rows in any order with `fetch(Scroll::Last)`, `Absolute(n)`, `Relative(n)`, ….

## Types

| Oracle | Rust types for `get` and parameters |
|---|---|
| NUMBER | integers, `f64`, `Number` (exact, 40 digits) |
| BINARY_FLOAT, BINARY_DOUBLE | `f32`, `f64` |
| VARCHAR2, CHAR, NVARCHAR2, NCHAR, LONG | `String`, `&str` |
| RAW, LONG RAW | `Vec<u8>` |
| DATE, TIMESTAMP … | `Timestamp`, whose `zone` is `None`, an offset or a region |
| INTERVAL | `IntervalYM`, `IntervalDS` |
| ROWID | `Rowid` |
| CLOB, NCLOB, BLOB, BFILE | `Lob`; the whole contents as `String` or `Vec<u8>` |
| objects, collections | `Object` |
| cursor | `Cursor` |
| BOOLEAN (PL/SQL, 12.1) | `bool` |
| JSON, or text with JSON | [`Json`](#json) |
| XMLTYPE | `String`; `Xml` as `Value`, with a flag for what SQL/XML functions made |
| anything | `Value` |

A conversion that would lose information, for example 1.5 to `i32`, is an error. Oracle does not distinguish empty strings from null.
`TIMESTAMP WITH LOCAL TIME ZONE` arrives as an exact moment with the *database's* offset as `zone`; use `to_char` or `at time zone` in SQL to have it in the
session's zone (`Config::time_zone`). When you send a timestamp without a zone, the server takes it as the session's time.
If the database's zone is a named one with daylight saving time, each value has the offset of its own date, by the rules of the server. Such databases store
local time, so of the hour that occurs twice in autumn the second one is meant.

`Column::char_semantics` says whether the length of a text is defined in characters, as in `VARCHAR2(20 CHAR)`, or in bytes. `Bind::with_chars` declares a bind that way.

Text of columns is converted by the server. Inside objects and in direct path loads the client has to do it. For most character sets it knows how;
for East Asian and other multi-byte sets except Unicode it asks the server for the conversion of every character, once per process and character set, when the first type with
text in it is used or the first text outside ASCII is loaded. That took about half a second with the server tried.

## PL/SQL

```rust,no_run
# use oraclient::*;
# fn main() -> Result<()> { let conn = Connection::connect("", "", "")?;
let r = conn.execute(
    "begin :total := payroll.raise(:dept, :pct); end;",
    &named! { "total" => Bind::out(SqlType::Number), "dept" => 10, "pct" => Bind::in_out(5, SqlType::Number) },
)?;
let total: f64 = r.out("total")?;

let r = conn.execute("begin report.open(:c); end;", &[&Bind::out(SqlType::Cursor)])?;
for row in r.out::<Cursor>(0)?.rows() {
    println!("{:?}", row?.values());
}
# Ok(()) }
```

Give OUT strings a size with `Bind::out_sized(SqlType::Varchar, 4000)`. Index-by tables are `Bind::array(type, items, maximum)` and `out_all`.
From 12.1 on `SqlType::Boolean` passes BOOLEAN parameters, and a block can return result sets without a parameter, using `DBMS_SQL.RETURN_RESULT`:

```rust,no_run
# use oraclient::*;
# fn main() -> Result<()> { let conn = Connection::connect("", "", "")?;
let r = conn.execute("begin report.all_tables(verbose => :v); end;", &[&Bind::typed(true, SqlType::Boolean)])?;
for cursor in &r.results {
    println!("{} rows", cursor.rows().count());
}
# Ok(()) }
```

`CREATE PROCEDURE` with errors succeeds, as in SQL*Plus: check `compiled_with_errors` and `USER_ERRORS`.

## LOBs

Without a locator: bind a `String` or `Vec<u8>` of any size and read the column as `String` or `Vec<u8>`. With one:

```rust,no_run
# use oraclient::*;
# fn main() -> std::result::Result<(), Box<dyn std::error::Error>> { let conn = Connection::connect("", "", "")?;
let row = conn.query_row("select scan from documents where id = :1 for update", &[&7])?.expect("exists");
let lob: Lob = row.get(0)?;
let header = lob.read(0, 100)?;                               // offsets start at 0
std::io::copy(&mut std::fs::File::open("scan.pdf")?, &mut lob.writer(0))?;
lob.truncate(std::fs::metadata("scan.pdf")?.len())?;
std::io::copy(&mut lob.reader(), &mut std::fs::File::create("copy.pdf")?)?;
conn.commit()?;

let temp = conn.create_temp_lob(&SqlType::Clob)?;             // freed when dropped
temp.write_text(0, "draft")?;
let file = conn.bfile("DATA_DIR", "input.txt")?;              // on the server
let unset = conn.empty_bfile();                               // names no file, but is not NULL
# Ok(()) }
```

Offsets and lengths of character LOBs count UTF-16 units, so 😀 counts as two. Rows must be locked (`for update`) to write to their LOBs.
`Config::lob_prefetch` sets how much of each LOB arrives with the row, which saves round trips for small ones.

## Objects

```rust,no_run
# use oraclient::*;
# fn main() -> Result<()> { let conn = Connection::connect("", "", "")?;
// create type point as object (x number, y number); create type path as table of point;
let (point, path) = (conn.object_type("POINT")?, conn.object_type("PATH")?);
let mut p = point.new_object();
p.set("x", 3)?;
p.set("y", 4)?;
let route = path.with_values(vec![p.into(), Value::Null])?;
conn.execute("insert into routes values (:1)", &[&route])?;

let r: Object = conn.query_row("select route from routes", &())?.unwrap().get(0)?;
for v in r.values() {
    let p: Option<Object> = v.get()?;
}
# Ok(()) }
```

`conn.deref(&reference, &type)` follows a REF; `conn.any_data(value)` wraps a value as ANYDATA, and reading one unwraps it.

## Transactions

Everything belongs to a transaction until `commit()`, except with `Config::autocommit`. Global transactions:

```rust,no_run
# use oraclient::*; use oraclient::txn::*;
# fn main() -> Result<()> { let conn = Connection::connect("", "", "")?;
let xid = Xid::new(1, "order-4711", "branch-1")?;
conn.xa_start(&xid, XaStart::New, XaOptions { timeout: 60, ..Default::default() })?;
conn.execute("update stock set amount = amount - 1", &())?;
conn.xa_end(&xid, false)?;
if conn.xa_prepare(&xid)? == Prepared::Ready {
    conn.xa_commit(&xid, false)?;
}
# Ok(()) }
```

## Errors

```rust,no_run
# use oraclient::*;
# fn main() -> Result<()> { let conn = Connection::connect("", "", "")?;
match conn.execute("insert into t values (1)", &()) {
    Err(e) if e.code() == Some(1) => println!("already there"),
    Err(e) if e.is_fatal() => println!("connection lost: {e}"),
    r => { r?; }
}
# Ok(()) }
```

`code()` is the ORA- or TNS- number. `Error::Db` has the message and, for syntax errors, the offset in the statement.

## Sessions and cancelling

`set_client_info`, `set_current_schema` and `set_app_context` cost no extra round trip where possible. 9i only takes the identifier of `set_client_info` and has no client contexts. `interrupt()` cancels the call that another thread is
waiting for; it fails with ORA-01013 and the session remains usable. If the network does not carry TCP urgent data, set `Config::disable_oob`; then,
and with TLS, a call that is merely waiting in the server is only cancelled when it continues. Some servers do not support urgent data at all.

`Config::call_timeout` or `set_call_timeout` limit every call. When the time is up the call is cancelled and fails with ORA-03156; the session remains usable, unless
the server does not react either.

`ClientInfo::operation` names a database operation, which groups statements in `V$SQL_MONITOR` (12.1).

## Pool

```rust,no_run
# use oraclient::*; use oraclient::pool::*;
# fn main() -> Result<()> {
let mut cfg = PoolConfig::new(Config::new("app", "secret", "dbhost/orcl"), 2, 10);
cfg.when_busy = WhenBusy::WaitFor(std::time::Duration::from_secs(5));
let pool = cfg.build()?;
let conn = pool.get()?;      // back to the pool when dropped, after a rollback
# Ok(()) }
```

`get_with(&Acquire { tag, .. })` prefers a session whose state was marked with `set_tag`. `Acquire::user` gives other credentials.

## Failover

```rust,no_run
# use oraclient::*;
# fn main() -> Result<()> {
let mut cfg = Config::new("app", "secret", "dbhost/orcl");
cfg.failover = Some(Failover::new(FailoverMode::Select).callback(|e| {
    if let FailoverEvent::End(conn) = e {
        let _ = conn.execute("alter session set nls_date_format = 'YYYY-MM-DD'", &());
    }
}));
# Ok(()) }
```

Or in the descriptor: `(CONNECT_DATA=(SERVICE_NAME=orcl)(FAILOVER_MODE=(TYPE=select)(RETRIES=10)(DELAY=2)))`.

| what was running | what happens |
|---|---|
| nothing | the next call uses a new session |
| a query, mode `Select` | it is repeated; rows already seen are skipped if they are the same, otherwise ORA-25401 |
| a query, mode `Session` | ORA-25401 |
| other statements | ORA-25408: it is unknown whether it was done |
| a transaction | every call fails with ORA-25402 until `rollback()` |

Repeating a query reads *today's* data: use `ORDER BY`. LOBs, cursors from PL/SQL and temporary data of the old session are lost.

## Queues

```rust,no_run
# use oraclient::*; use oraclient::aq::*;
# fn main() -> Result<()> { let conn = Connection::connect("", "", "")?;
let q = conn.raw_queue("JOBS");                       // or object_queue("JOBS", "JOB_TYPE")
q.enqueue(&Message::new(&b"work"[..]), &EnqueueOptions::default())?;
conn.commit()?;
if let Some(m) = q.dequeue(&DequeueOptions { wait: Some(10), ..Default::default() })? {
    println!("{:?}", m.raw());
}
conn.commit()?;
# Ok(()) }
```

`conn.listen(&agents, wait)` waits for several queues at once.

## Change notification

```rust,no_run
# use oraclient::*; use oraclient::notify::*;
# fn main() -> Result<()> { let conn = Connection::connect("", "", "")?;
let sub = conn.subscribe_changes(&SubscribeOptions { rowids: true, ..Default::default() })?;
let (rows, _query_id) = sub.register("select * from settings", &())?;
rows.for_each(drop);
loop {
    if let Event::Change(e) = sub.recv()? {
        println!("{:?}", e.tables);
    }
}
# }
```

The *server* opens a connection to this machine. Allow it in the firewall; `SubscribeOptions::host` and `port` choose the address.

## Direct path load

```rust,no_run
# use oraclient::*; use oraclient::direct::*;
# fn main() -> Result<()> { let conn = Connection::connect("", "", "")?;
let mut load = conn.direct_load("HISTORY", &["ID", "TEXT"], &DirectOptions::default())?;
for i in 0..1_000_000 {
    load.row(&[&i, &"text"])?;
}
load.finish()?;
conn.commit()?;
# Ok(()) }
```

Writes full blocks above the table's current end. The table is locked, triggers do not fire and foreign keys are not checked. Values must
have the column's type; nothing is converted by the server.

## Describing

`conn.prepare(sql).describe()` returns the columns of a query without running it, `.parse()` checks any statement (but executes DDL), `conn.describe("SCHEMA.NAME")` tables, views, types, procedures, packages and more. Columns that are declared `INVISIBLE` come from `conn.invisible_columns(owner, table)`.

## Formatting and arithmetic

```rust
# use oraclient::*;
# fn main() -> Result<()> {
let t = Timestamp::from_text("29-FEB-2024 13:05", "DD-MON-YYYY HH24:MI")?;
assert_eq!(t.add_months(12)?.to_text("Dy DD Mon YYYY HH:MI AM")?, "Fri 28 Feb 2025 01:05 PM");
let n = Number::from_text("$1,234.50", "$9,999.99")?;
assert_eq!(n.checked_mul(&2.into())?.to_text("FM999G999D00")?, "2,469.00");
assert_eq!(n.round(-2).to_string(), "1200");
# Ok(()) }
```

The format models work as in `TO_CHAR` and `TO_DATE`, with English names. `Number` has the functions of the SQL language: `sqrt`, `exp`, `ln`, `power`, `sin`, ….

## Administration

`admin::Shutdown`, `Connection::shutdown_database` and `Config::startup` stop and start an instance. These were never tried on a real server;
see [protocol/07-status.md](protocol/07-status.md).

## JSON

```rust
# use oraclient::*;
# fn main() -> Result<()> {
let v: Json = r#"{"name": "Ada", "tags": ["x", 1.5]}"#.parse()?;
assert_eq!(v["tags"][1].as_f64(), Some(1.5));
let w = Json::object([("id", Json::from(7)), ("list", Json::from(vec![1, 2]))]);
assert_eq!(w.to_string(), r#"{"id":7,"list":[1,2]}"#);
# Ok(()) }
```

A `Json` can be a parameter, and `row.get::<Json>(…)` reads columns. With a 21c server it travels in the type JSON, which also knows dates, intervals and
binary data. Older servers get text, for VARCHAR2 and CLOB columns; use `Bind::typed(v, SqlType::Blob)` for BLOB columns. If the database character set is
not Unicode, characters outside ASCII are sent as `\u…` so that none is lost. `Column::is_json` tells whether a column is known to hold JSON.

## Document collections (SODA)

Needs Oracle 18c and the role `SODA_APP`.

```rust,no_run
# use oraclient::*;
# fn main() -> Result<()> { let conn = Connection::connect("", "", "")?;
let people = conn.soda().create_collection("people", None)?;       // or opens it
let ada = people.insert(&Json::object([("name", "Ada")]).into())?;
println!("{}", ada.key);
for d in people.find().filter(&r#"{"name": {"$startsWith": "A"}}"#.parse()?).limit(10).documents()? {
    println!("{} {}", d.key, d.json()?);
}
people.find().key(&ada.key).version(&ada.version).replace(&Json::object([("name", "Ada L.")]).into())?;
people.find().key(&ada.key).remove()?;
conn.commit()?;
# Ok(()) }
```

`insert_many` saves round trips. `replace` with a `version` returns `false` if somebody else has changed the document. Creating and dropping collections commits. There are also
`count`, `create_index`, `data_guide` and `collection_names`; collections with a media type column take other contents with `Document::media`.
