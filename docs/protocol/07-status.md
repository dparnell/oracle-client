# 7. What is verified, and what is not

Two servers were available:

* **Oracle 11.2.0.1**, Linux x86-64, WE8MSWIN1252/AL16UTF16, field version 6;
* **Oracle 19.3**, Linux x86-64, AL32UTF8/AL16UTF16, field version 12.

Verified live: everything not listed here, on both as far as they have it, in the universal and in the native encoding of integers.

**Implemented from the analysis of the client libraries, never run against a real server:**

| | what is known |
|---|---|
| the type JSON (119) | needs 21c. The image format was checked against the 21.9 JDBC driver, the rest against the scripted server. JSON as text works on both servers |
| field versions 7 to 11 and 13 to 16 | only 6 and 12 occurred. The scripted server uses 16 |
| native encoding with 12.1 (version 7) | descriptors have four or eight bytes of flags there; four is assumed |
| access tokens | no server is configured for them. See [02-security](02-security.md#access-tokens) |
| logon through an HTTPS proxy | tested with a local proxy |
| `ltxid()` | the servers have no service with Transaction Guard |
| SYSDBA, SYSOPER, SYSASM, SYSBACKUP, SYSDG, SYSKM, SYSRAC and proxy logon | need accounts that were not available |
| 10g and `B152` verifiers | tested against this project's own server half only; the 10g hash agrees with published values |
| server piggybacks 1 to 6 | never sent by these servers |
| native encoding with other machines | offered and accepted with x86-64 only. A server that declines it gets the universal one; one that accepts only a part is refused with an error that says so |
| TCPS to an Oracle server | handshake, renegotiation, name checks, wallets and interrupts work with a local TLS server. The databases have no TLS listener |
| REDIRECT by a listener | tested with the scripted server only |
| DRCP get/release | the pool is not started on the servers |
| changing passwords | not tried, in order not to change the account |
| startup, shutdown | not tried: it would have stopped the instance. Preliminary logon neither |
| databases with a time zone other than UTC | tested with constructed values. For a zone with daylight saving time, today's offset is used for all dates; Oracle advises against such zones |
| databases in other character sets | text on the wire is AL32UTF8 regardless; object images and direct path depend on it. The client converts single-byte ISO 8859, Windows and DOS sets, UTF8, AL32UTF8 and AL16UTF16; text in objects is not converted properly for East Asian multi-byte sets |

**Known limits**

* A call that sleeps in a 19.3 server is only cancelled when it wakes up. The original 21.9 client has to wait just the same there.
* 11.2.0.1 and 19.3 sometimes report a cancelled call with another code than ORA-01013, such as ORA-03111, or wrapped in ORA-00604. 11.2.0.1 even sends the number 1013 with the
  text of ORA-03111 at times; `code()` is the number.

**Unknown**: the meaning of a few fields that are always zero or are skipped. They have no name in the documents above. The same goes for the bodies of the TNS packets
CONTROL and DATA DESCRIPTOR, see [08](08-packet-types.md). Field
names in [05](05-native-call-schema.md) are those in the descriptor tables of the library.
