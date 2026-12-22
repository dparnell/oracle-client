# 7. What is verified, and what is not

Four servers were available:

* **Oracle 9.2.0.1**, Windows, 32-bit x86, AL32UTF8, field version 2;
* **Oracle 10.2.0.1**, Windows, 32-bit x86, WE8MSWIN1252, field version 4;
* **Oracle 11.2.0.1**, Linux x86-64, WE8MSWIN1252/AL16UTF16, field version 6;
* **Oracle 19.3**, Linux x86-64, AL32UTF8/AL16UTF16, field version 12.

Verified live: everything not listed here, on all as far as they have it, in the universal and in the native encoding of integers.

**Implemented from the analysis of the client libraries, never run against a real server:**

| | what is known |
|---|---|
| the type JSON (119) | needs 21c. The image format was checked against the 21.9 JDBC driver, the rest against the scripted server. JSON as text works on all servers |
| field versions 3, 5, 7 to 11 and 13 to 16 | only 2, 4, 6 and 12 occurred. The scripted server uses 16 |
| native encoding with 12.1 (version 7) | descriptors have four or eight bytes of flags there; four is assumed |
| access tokens | no server is configured for them. See [02-security](02-security.md#access-tokens) |
| logon through an HTTPS proxy | tested with a local proxy |
| `ltxid()` | the servers have no service with Transaction Guard |
| SYSDBA, SYSOPER, SYSASM, SYSBACKUP, SYSDG, SYSKM, SYSRAC and proxy logon | need accounts that were not available |
| `B152` verifier, DES logon to 8i | tested against this project's own server half only |
| server piggybacks 1 to 6 | never sent by these servers |
| machine formats other than x86-64 | big-endian, middle-endian and other pointer sizes are tested with the scripted server only. Both real servers decline them and use the universal form for those types; the mixtures that result, native integers with universal pointers and the reverse, are verified. The numbers are from JDBC's constants; the byte order 3412 of 30 and 31 is read from their names. A server that has different forms for signed and unsigned integers of one size, SB4 and SWORD, or the two kinds of pointer is refused with an error that says so; no such machine is known |
| TCPS to an Oracle server | handshake, renegotiation, name checks, wallets and interrupts work with a local TLS server. The databases have no TLS listener |
| DRCP get/release | the pool is not started on the servers |
| changing passwords | not tried, in order not to change the account |
| startup, shutdown | not tried: it would have stopped the instance. Preliminary logon neither |
| databases with a time zone other than UTC | the servers here all have UTC, so the values themselves are tested with constructed images. The rules of named zones, with daylight saving, were compared with 10.2, 11.2 and 19.3 for five zones, week by week from 1970 to 2027 |
| databases in other character sets | text on the wire is AL32UTF8 regardless; object images and direct path depend on the set. The client has tables for single-byte ISO 8859, Windows and DOS sets, knows the Unicode sets, and learns all others from the server. For 18 Japanese, Korean and Chinese sets the result was compared with the conversions of 19.3 for all characters up to U+FFFF except the private ones, without a difference. No database in such a set was available: it would be asked with `UTL_RAW.CAST_TO_VARCHAR2`, which is verified with the sets of the four servers |

**Known limits**

* What 9i does not have is refused with an error or left out, as by Oracle's client: contexts of the client, the storage limit of LOBs, module, action and client info
  in `set_client_info` (use `DBMS_APPLICATION_INFO`). Floating-point binds are sent as NUMBER, and queue notifications come without the payload. Change notification and buffered messages need 10.2, notification for queries and `Argument::has_default` 11.1.
* An old server on a small machine may refuse connections that arrive in a burst (TNS-12541); try again, or give the pool a smaller maximum.
* 9i needs `SQLNET.CRYPTO_SEED` in the server's `sqlnet.ora` for encryption and checksums. The server here has none, so these are not verified with 9i; its answer
  ORA-12645 is the same for Oracle's client.
* 10.2.0.1 returns buffered messages without their contents, also to Oracle's client. PL/SQL gets them.
* Servers on Windows notice an interrupt only when they look for one: `DBMS_LOCK.SLEEP` ends first. Oracle's client has to wait too.
* A call that sleeps in a 19.3 server is only cancelled when it wakes up. The original 21.9 client has to wait just the same there.
* 11.2.0.1 and 19.3 sometimes report a cancelled call with another code than ORA-01013, such as ORA-03111, or wrapped in ORA-00604. 11.2.0.1 even sends the number 1013 with the
  text of ORA-03111 at times; `code()` is the number.

**Unknown**: the meaning of a few fields that are always zero or are skipped. They have no name in the documents above. The same goes for the bodies of the TNS packets
CONTROL and DATA DESCRIPTOR, see [08](08-packet-types.md). Field
names in [05](05-native-call-schema.md) are those in the descriptor tables of the library.
