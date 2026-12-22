# Coverage of the native client's features

The scope is that of OCI in `oci.dll`/`oraociei11.dll` 11.2.0.4. `oraclient` offers the features with a Rust API; it does not
export OCI's C functions, so it **does not replace `oci.dll` under an existing program**.

Status: ✔ verified with a live 11.2.0.1 database · ◐ implemented, but not verified with a live database; [details](protocol/07-status.md) ·
○ partly · ✘ not implemented.

| area | status | where |
|---|---|---|
| **Connecting** | | |
| descriptors, `tnsnames.ora`, EZConnect | ✔ | `Config` |
| address lists with connect-time failover | ✔ | descriptor |
| load balancing, retries, redirects by the listener | ◐ | descriptor |
| `sqlnet.ora`: encryption, checksums, `DISABLE_OOB` | ✔ | `Config::tns_admin` |
| TCP | ✔ | |
| TCPS (TLS), client certificates from PKCS#12 | ◐ | feature `tls` |
| universal and native encoding of integers | ✔ | `Config::encoding` |
| native encryption and checksums, all algorithms | ✔ | `Config::security` |
| password logon with 11g verifier | ✔ | |
| password logon with 10g and 12c verifiers | ◐ | |
| SYSDBA, SYSOPER, SYSASM; proxy users and roles; editions | ◐ | `Config` |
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
| cancelling a call | ✔ | `Connection::interrupt` |
| commit on success | ✔ | `Config::autocommit` |
| piecewise LONG and LONG RAW | ○ | read and written whole |
| implicit results | – | not in 11.2 |
| client result cache | ✘ | |
| **Types** | | |
| all scalar types, NUMBER with 40 digits | ✔ | `Value`, `Number` |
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
| client identifier, module, action; current schema; application context | ✔ | `Connection` |
| pool, tags | ✔ | `pool` |
| pool with several users | ◐ | `Acquire::user` |
| database resident pooling (DRCP) | ◐ | `(SERVER=POOLED)` |
| several sessions on one connection | ✘ | |
| **Further interfaces** | | |
| Advanced Queuing: RAW and object payloads, options, buffered messages, listen | ✔ | `aq` |
| array enqueue and dequeue | ○ | one round trip per message |
| change notification for objects and queries, queue notification | ✔ | `notify` |
| direct path load | ✔ | `direct`; scalar, LONG and LOB columns, no objects |
| direct path unload | ✘ | |
| describing schema objects | ✔ | `describe`, by dictionary queries |
| startup and shutdown | ◐ | `admin` |
| external procedures, XStream, LCRs, data cartridge callbacks | ✘ | |

The items marked ✘ were left out either because no suitable server was available to verify them (Kerberos, RADIUS, XStream, FAN) or because
they only make sense inside the C library (cartridge and external procedure callbacks, the object cache).
