# Coverage of the native client's features

The scope is that of OCI in the Instant Clients 11.2.0.4 and 21.9 (`oci.dll` with `oraociei11.dll` or `oraociei21.dll`). `oraclient` offers the features with a Rust API; it does not
export OCI's C functions, so it **does not replace `oci.dll` under an existing program**.

Status: ✔ verified with at least one live database of the releases 9.2, 10.2, 11.2 and 19.3 · ◐ implemented, but not verified with a live database; [details](protocol/07-status.md) ·
○ partly · ✘ not implemented.

| area | status | where |
|---|---|---|
| **Connecting** | | |
| descriptors, `tnsnames.ora`, EZConnect | ✔ | `Config` |
| Easy Connect Plus: several hosts, parameters *19* | ✔ | `Config` |
| connection identifier *21* | ✔ | `Connection::connection_id` |
| HTTPS proxy *18* | ◐ | `HTTPS_PROXY` in the address |
| keepalive (`EXPIRE_TIME`), separate transport timeout, buffer sizes | ✔ | descriptor, `sqlnet.ora` |
| address lists with connect-time failover | ✔ | descriptor |
| load balancing, retries, redirects by the listener | ◐ | descriptor |
| `sqlnet.ora`: encryption, checksums, `DISABLE_OOB` | ✔ | `Config::tns_admin` |
| TCP, large packets with 32-bit lengths *12.1* | ✔ | |
| TCPS (TLS), client certificates from PKCS#12, wallet directories | ◐ | feature `tls` |
| universal encoding of integers and those of all machines, per type | ✔ | `Config::encoding` |
| compression of network data *12.1* | ✘ | |
| native encryption and checksums, all algorithms, with SHA-2 *12.1* | ✔ | `Config::security` |
| password logon to 9i (3DES), with 10g, 11g and 12c verifiers | ✔ | |
| password logon to 8i (DES) | ◐ | |
| access tokens (OAuth 2.0, OCI IAM) *21* | ◐ | `Config::token` |
| SYSDBA, SYSOPER, SYSASM, SYSBACKUP, SYSDG, SYSKM, SYSRAC; proxy users and roles; editions | ◐ | `Config` |
| password change, also of an expired password | ◐ | `Config::new_password`, `change_password` |
| LDAP and other naming services, IPC, bequeath, named pipes | ✘ | |
| Kerberos, RADIUS, Windows (OS) logon, auto-login wallets (`cwallet.sso`) | ✘ | |
| **SQL** | | |
| prepare, bind by position and name, execute, describe | ✔ | `Statement` |
| array DML, batch errors, RETURNING | ✔ | `execute_batch`, `batch_errors` |
| prefetching, statement cache | ✔ | `Config::fetch_size`, `statement_cache` |
| scrollable cursors | ✔ | `query_scroll` |
| PL/SQL with OUT, IN OUT, index-by tables | ✔ | `Bind` |
| REF CURSOR and nested cursors | ✔ | `Cursor` |
| cancelling a call, call timeout that keeps the session *18* | ✔ | `Connection::interrupt`, `Config::call_timeout` |
| commit on success | ✔ | `Config::autocommit` |
| piecewise LONG and LONG RAW | ○ | read and written whole |
| implicit results *12.1* | ✔ | `Executed::results` |
| row counts of array DML *12.1* | ✔ | `Statement::row_counts` |
| SQL id *12.2* | ✔ | `Statement::sql_id` |
| PL/SQL BOOLEAN *12.1* | ✔ | `SqlType::Boolean` |
| client result cache | ✘ | |
| **Types** | | |
| all scalar types, NUMBER with 40 digits | ✔ | `Value`, `Number` |
| VARCHAR2 and RAW up to 32767 bytes *12.1* | ✔ | |
| collation and `IS JSON` of columns *12.2* | ✔ | `Column` |
| JSON as text | ✔ | `Json` |
| the type JSON *21* | ◐ | `Json`, `SqlType::Json` |
| date and number formatting, arithmetic and functions | ✔ | `types::format`, `Number`, `Timestamp` |
| CLOB, NCLOB, BLOB, temporary LOBs | ✔ | `Lob` |
| BFILE | ✔ | `Connection::bfile` |
| objects, VARRAYs, nested tables (final types) | ✔ | `Object` |
| REF, ANYDATA, XMLTYPE | ✔ | `deref`, `any_data` |
| pinning objects in a client object cache, type inheritance | ✘ | |
| **Transactions** | | |
| local; global (XA) with two-phase commit, suspend, resume | ✔ | `txn` |
| failover (TAF): session and select | ✔ | `Failover` |
| Fast Application Notification (ONS) | ✘ | |
| **Session** | | |
| client identifier, module, action, database operation *12.1*; current schema; application context | ✔ | `Connection` |
| logical transaction id (Transaction Guard) *12.1* | ◐ | `Connection::ltxid` |
| Application Continuity (replay), request boundaries *12.1* | ✘ | |
| sharding keys *12.2* | ✘ | |
| Real Application Security sessions *12.1* | ✘ | |
| pool, tags | ✔ | `pool` |
| pool with several users | ◐ | `Acquire::user` |
| database resident pooling (DRCP) | ◐ | `(SERVER=POOLED)` |
| several sessions on one connection | ✘ | |
| **Further interfaces** | | |
| document collections (SODA) *18* | ✔ | `soda` |
| Advanced Queuing: RAW and object payloads, options, buffered messages, listen | ✔ | `aq` |
| array enqueue and dequeue | ○ | one round trip per message |
| JSON payloads, sharded queues in memory *21* | ✘ | |
| change notification for objects and queries, queue notification | ✔ | `notify` |
| notification over a connection the client opens *19.4* | ✘ | |
| direct path load | ✔ | `direct`; scalar, LONG and LOB columns, no objects |
| direct path unload | ✘ | |
| describing schema objects | ✔ | `describe`, by dictionary queries |
| startup and shutdown | ◐ | `admin` |
| external procedures, XStream, LCRs, data cartridge callbacks | ✘ | |

Features marked with a version number in italics came after 11.2; they need a server of at least that version.

The items marked ✘ were left out either because no suitable server was available to verify them (Kerberos, RADIUS, XStream, FAN, sharding, Application
Continuity) or because
they only make sense inside the C library (cartridge and external procedure callbacks, the object cache).
