# oraclient

An Oracle Database client written from scratch in Rust. It speaks Oracle's network protocol itself: no `oci.dll`, no Instant Client, no Java.

```rust
let conn = oraclient::Connection::connect("scott", "tiger", "dbhost:1521/orcl")?;
for row in conn.query("select ename, sal from emp where deptno = :1", &[&10])? {
    let row = row?;
    println!("{} earns {}", row.get::<String>("ename")?, row.get::<f64>("sal")?);
}
```

| | |
|---|---|
| [docs/guide.md](docs/guide.md) | how to use every feature |
| [docs/coverage.md](docs/coverage.md) | the native client's features: what is there, what is not |
| [docs/protocol/](docs/protocol/01-transport.md) | the network protocol: [transport](docs/protocol/01-transport.md), [security](docs/protocol/02-security.md), [calls](docs/protocol/03-ttc.md), [types](docs/protocol/04-types.md), [call schema](docs/protocol/05-native-call-schema.md), [features](docs/protocol/06-features.md), [status](docs/protocol/07-status.md), [every packet type](docs/protocol/08-packet-types.md), [every capability bit](docs/protocol/09-capabilities.md) |
| [examples/](examples) | a program for each feature |

This is a Rust library with its own API, not a drop-in replacement for `oci.dll`. Tested with Oracle 9.2, 10.2, 11.2 and 19c; it also has what the 21c client added, as far as [that could be done](docs/coverage.md).

## Examples

They read the database from the environment and remove what they create (names start with `ORACLIENT_DEMO_`):

```powershell
$env:ORA_USER = "scott"; $env:ORA_PASSWORD = "..."; $env:ORA_CONNECT = "dbhost:1521/orcl"
cargo run --example queries
```

`connect` `sql` `queries` `plsql` `lobs` `objects` `transactions` `queues` `direct_load` `pool` `notifications` `encryption` `failover` `describe` `session` `json` `soda` `newer_servers` `admin`

`sqlplus` is a complete program: SQL\*Plus, with the commands, settings, prompts, messages and report layout of release 11.2. It takes the
same command line (`cargo run --example sqlplus -- scott/tiger@//localhost:1521/XEPDB1`). What releases up to 21 added is there too:
`SET MARKUP CSV`, `HISTORY`, `SET FEEDBACK ONLY` and `SQL_ID`, `SET ROWLIMIT`, `VARIABLE n NUMBER = 5`, `SET LINESIZE WINDOW`, the fast
settings of `-F`, `SHOW PDBS`, `STARTUP PLUGGABLE DATABASE` and more. Its [documentation](examples/sqlplus/README.md) describes all commands and
settings.

`admin stop` shuts the database down. The others are harmless, but some need extra rights (queues, types, `ALTER SYSTEM`, the role `SODA_APP`).

## Tests

```powershell
cargo test
```

runs the unit tests and those against a scripted server. With the variables above set, `tests/live.rs` also runs against the database; it creates and drops objects named
`ORACLIENT_…`. `ORA_TIMEOUT` limits each call in seconds. `cargo test --features tls` adds the TLS tests.
