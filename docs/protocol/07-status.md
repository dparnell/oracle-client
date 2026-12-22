# 7. What is verified, and what is not

The only server available was **Oracle 11.2.0.1, Linux x86-64, WE8MSWIN1252/AL16UTF16**.

Verified live: everything not listed here, in the universal and in the native encoding of integers.

**Implemented from the analysis of the client libraries, never run against a real server:**

| | what is known |
|---|---|
| 12c password verifier (`4815`) | tested against this project's own server half only. The server here has 11g verifiers |
| 10g and `B152` verifiers | as above; the 10g hash agrees with published values |
| server piggybacks (SPF) | never sent by this server |
| native encoding with other servers | offered and accepted with x86-64 only. A server that declines it gets the universal one; one that accepts only a part is refused with an error that says so |
| TCPS to an Oracle server | handshake, renegotiation, name checks and interrupts work with a local TLS server. The database has no TLS listener |
| REDIRECT by a listener | tested with the scripted server only |
| DRCP get/release | the pool is not started on the server |
| changing passwords | not tried, in order not to change the account |
| startup, shutdown | not tried: it would have stopped the instance. Preliminary logon neither |
| SYSDBA, SYSOPER, SYSASM and proxy logon | need accounts that were not available |
| field versions other than 6 | a 10g server uses 5 or lower, 12c and later negotiate down to 6 |
| databases with a time zone other than UTC | tested with constructed values. For a zone with daylight saving time, today's offset is used for all dates; Oracle advises against such zones |
| databases in other character sets | text on the wire is AL32UTF8 regardless; object images and direct path depend on it. The client converts single-byte ISO 8859, Windows and DOS sets, UTF8, AL32UTF8 and AL16UTF16; text in objects is not converted properly for East Asian multi-byte sets |

TNS versions above 314 (12c onwards) use longer length fields and are not implemented. Newer servers accept 314 unless
configured otherwise; the last servers known to accept an 11.2 client are 19c.

**Unknown**: the meaning of a few fields that are always zero or are skipped. They have no name in the documents above. The same goes for the bodies of the TNS packets
CONTROL and DATA DESCRIPTOR, see [08](08-packet-types.md). Field
names in [05](05-native-call-schema.md) are those in the descriptor tables of the library.
