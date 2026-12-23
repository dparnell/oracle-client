# 8. Every packet and message type

A reference of all types, one entry each. There are two levels:

* [TNS packets](#tns-packets) carry the connection. The type is byte 4 of the packet header.
* [TTC messages](#ttc-messages) travel inside DATA packets. The type is the first byte of the message.

[01-transport](01-transport.md) and [03-ttc](03-ttc.md) explain how they work together.

**Evidence** is one of these:

* *wire*: seen in a recording of the original client (11.2 or 21.9) or of this one, with a 9.2.0.1, 10.2.0.1, 11.2.0.1 or 19.3 server.
* *library*: read from the client libraries or the JDBC driver, never seen on the wire.
* *name only*: the number is commonly known by this name, but the 11.2 client has no code for it.

→ is client to server, ← server to client.

## TNS packets

Every packet starts with the same eight bytes, big-endian: ub2 length (including these), ub2 packet checksum, ub1 type,
ub1 flags, ub2 header checksum. The checksums are 0. In sessions of version 315 and later the length has four bytes and there is no packet checksum:
`00 00 00 0D 06 00 00 00`. For example a COMMIT:

```text
00 0D 00 00 06 00 00 00   length 13, type 6 (DATA)
00 00                     data flags
03 0E 09                  TTC message FUN, function 14 (COMMIT), sequence number 9
```

Below, *body* means the bytes after the header, and offsets count from the start of the packet.

| type | name | direction | purpose | evidence | this client |
|---|---|---|---|---|---|
| 1 | [CONNECT](#1-connect) | → | asks for a session | wire | sends; answers in notification connections |
| 2 | [ACCEPT](#2-accept) | ← | session established | wire | reads; sends in notification connections |
| 3 | [ACK](#3-7-10-13-ack-null-unassigned-attention) | | acknowledgement | name only | no |
| 4 | [REFUSE](#4-refuse) | ← | session refused | wire | reads |
| 5 | [REDIRECT](#5-redirect) | ← | connect elsewhere | library | reads |
| 6 | [DATA](#6-data) | ↔ | payload | wire | both |
| 7 | [NULL](#3-7-10-13-ack-null-unassigned-attention) | | empty packet | name only | no |
| 9 | [ABORT](#9-abort) | ← | the peer gave up the session | library | reported as an unexpected packet |
| 11 | [RESEND](#11-resend) | ← | send CONNECT again | wire | reads |
| 12 | [MARKER](#12-marker) | ↔ | break, reset, interrupt | wire | both |
| 13 | [ATTENTION](#3-7-10-13-ack-null-unassigned-attention) | | urgent signal | name only | no |
| 14 | [CONTROL](#14-control) | ↔ | commands between the Net layers | library | no, needs a feature that is not requested |
| 15 | [DATA DESCRIPTOR](#15-data-descriptor) | ← | describes data that follows | library | no, as above |

The library calls them `NSPTCN`, `NSPTAC`, `NSPTRF`, `NSPTRD`, `NSPTDA`, `NSPTRS`, `NSPTMK`, `NSPTCNL` and `NSPTDD`. Once a
session exists, its receiver (`nsrdr`) selects by type from a table of 15 entries. Only 1, 6, 9, 12, 14 and 15 have an entry
of their own; all others share the one for a protocol error.

### 1 CONNECT

Asks a listener, or the server process it hands the socket to, for a session. It is the first packet on a connection and is
repeated after RESEND or REDIRECT.

Body: 50 fixed bytes, then the connect data (from offset 58). From version 315 on 66 bytes, with SDU and TDU as ub4 at the end, and data from offset 74. The
example is from an 11.2 client.

```text
01 3A  01 2C              version 314, oldest compatible 300
00 41                     service options
20 00  FF FF              SDU 8192, TDU 65535
C6 0E  00 00              line turnaround characteristics and value
01 00                     the number 1 in the sender's byte order (here little-endian)
00 C0  00 3A              192 bytes of connect data at offset 58
00 00 08 00               largest connect data accepted in return
41 41                     security services flags, twice
00 × 24
(DESCRIPTION=(CONNECT_DATA=(SERVICE_NAME=orcl)(CID=…))(ADDRESS=…))
```

These are values of the original client; [01-transport](01-transport.md#connect) lists the ones this client sends. With
more than 230 bytes of connect data, the packet ends at offset 58 and the data follows in a DATA packet.

In a notification connection the roles change: the *database* sends CONNECT to the port the client registered.

### 2 ACCEPT

Ends the search for a server. The smaller SDU and the common options are now fixed.

```text
01 3A                     version 314
00 41                     service options both sides have
20 00  7F FF              SDU 8192, TDU 32767
01 00                     the number 1 in the server's byte order
00 00  00 20              0 bytes of data at offset 32
41 41                     security services flags; bit 4 of the first or bit 8 of the second: none
00 × 8
```

Version 318 as accepted by 19c is the same with `01 3E`, and has two more fields at the end: ub4 SDU and ub4 TDU. The packets that follow have four-byte lengths.

### 4 REFUSE

The listener or server turned the client down and closes the socket. Body: ub1 reason of the user, ub1 reason of the
system, ub2 length, text. `ERR` in the text is the number to report, here TNS-12514, unknown service:

```text
22 00  00 5B
(DESCRIPTION=(TMP=)(VSNNUM=186646784)(ERR=12514)(ERROR_STACK=(ERROR=(CODE=12514)(EMFI=4))))
```

### 5 REDIRECT

Sends the client to another address, as shared servers, RAC nodes and some listeners do. Body: ub2 length, then the text; the text
may come in a DATA packet instead. It is the new address, optionally followed by a zero byte and new connect data. The client opens
that address and sends CONNECT with flag 4 in the packet header.

### 6 DATA

Carries everything after ACCEPT: the [security negotiation](#security-negotiation), then TTC messages, encrypted if so agreed.
Also long connect data and redirect texts.

Body: ub2 data flags, then a piece of the stream. Messages start and end anywhere; a long one spans many packets of SDU size.

| data flag | meaning |
|---|---|
| `0040` | end of file, in a packet without data: the sender closes the session. The last packet of a session is `00 0A 00 00 06 00 00 00  00 40` |

### 9 ABORT

The peer has given up. The library sets error 12537 (connection closed) and ends the session.

### 11 RESEND

No body: the whole packet is eight bytes. The client sends the same CONNECT again on the same socket. This happens in most connections,
as the listener hands the socket to a new process. Header flag 8 asks for a new TLS handshake first.

### 12 MARKER

Signals between the two ends, outside the data stream and never encrypted. Body: ub1 1, ub1 0, ub1 kind.

| body | kind | sender | meaning |
|---|---|---|---|
| `01 00 01` | break | ← | an error interrupts what is being sent |
| `01 00 02` | reset | ↔ | discard everything before this; the stream starts again |
| `01 00 03` | interrupt | → | cancel the running call |

A failing call looks like this. [01-transport](01-transport.md#breaks-and-interrupts) covers the variants.

```text
→ DATA    execute with an array of binds
← MARKER  01 00 01
← MARKER  01 00 02
→ MARKER  01 00 02
← DATA    OER with the error
```

### 14 CONTROL

Messages between the two Net layers themselves, not seen by TTC. Body: ub2 command, ub2 argument, then data that depends on the command
(from offset 12). The 11.2 receiver ignores the packet if the session's version is below 309, and knows commands 1 to 7. The sender
is the function `nscontrol`. It was not determined what each command does, and none was ever seen: their features (event and
timeout handling between the Net layers) have to be agreed on first.

### 15 DATA DESCRIPTOR

`NSPTDD`. The receiver recognises it and passes it to its caller without treating the body as data. The layout was not determined
and the packet was never seen.

### 3, 7, 10, 13: ACK, NULL, unassigned, ATTENTION

The numbers 3, 7 and 13 are listed by these names in public descriptions of TNS. The 11.2 client neither sends them nor
accepts them in a session, and has no name for them. 8 and 10 have no known use. Out-of-band signalling is done with one
byte of TCP urgent data instead of an ATTENTION packet.

## Security negotiation

Not a TTC message, but the first content of DATA packets unless ACCEPT ruled it out. It is recognised by its first four
bytes and always big-endian:

```text
DE AD BE EF  00 97        magic, length 151
00 00 00 00  00 04  00    version, 4 services, no error
00 04 00 03 00 00 00 00   service 4 (supervisor), 3 fields, no error
00 04 00 05 0B 20 04 00   field: 4 bytes, type 5 (version), 11.2.0.4
…
```

Services, fields and the key exchange are in [02-security](02-security.md#negotiation).

## TTC messages

A message is one byte with its type and then the fields listed here. There is no length: only knowing every field tells where the next message
starts. The [representation of integers](03-ttc.md#primitives) depends on the connection. Where it matters, examples show
**U** for universal and **N** for native.

| code | name | direction | purpose | evidence |
|---|---|---|---|---|
| 1 | [PRO](#1-pro-protocol) | ↔ | protocol version, character sets, capabilities | wire |
| 2 | [DTY](#2-dty-data-types) | ↔ | data types and representations | wire |
| 3 | [FUN](#3-fun-function-call) | → | function call | wire |
| 4 | [OER](#4-oer-end-of-call-with-error-information) | ← | end of a call that returns error information | wire |
| 6 | [RXH](#6-rxh-row-header) | ← | row header | wire |
| 7 | [RXD](#7-rxd-row-data) | ↔ | values of one row, or of binds | wire |
| 8 | [RPA](#8-rpa-return-parameters) | ← | output arguments of a call | wire |
| 9 | [STA](#9-sta-status) | ← | end of a simple call | wire |
| 11 | [IOV](#11-iov-bind-directions) | ← | directions of the binds | wire |
| 12 | [SLG](#12-slg-send-a-long) | ← | asks for the value of a LONG bind | library |
| 13 | [OAC](#13-oac) | | bind description | library |
| 14 | [LOBD](#14-lobd-lob-data) | ↔ | LOB contents | wire |
| 15 | [WRN](#15-wrn-warning) | ← | warning | library |
| 16 | [DCB](#16-dcb-describe) | ← | column descriptions | wire |
| 17 | [PFN](#17-pfn-piggyback-function) | → | function call without a reply | wire |
| 19 | [FOB](#19-fob-flush-out-binds) | ↔ | the server wants to go on sending | wire |
| 21 | [BVC](#21-bvc-bit-vector) | ← | which columns the next row contains | wire |
| 23 | [SPF](#23-spf-server-piggyback) | ← | change of session state | library, some kinds wire |
| 27 | [IMP](#27-imp-implicit-results) | ← | result sets returned by PL/SQL (12c) | wire |

5, 10, 18, 20, 22 and 24 to 26 are not used by this client: receiving one is a protocol error.

A reply is any number of messages, ended by OER or STA:

| call | usual reply |
|---|---|
| commit, log off | STA |
| logon, LOB operation | RPA, then OER |
| first execution of a query | DCB, RPA, OER |
| fetch | RXH, then RXD (each after a BVC where needed), OER |
| PL/SQL block | IOV, RXD, RPA, OER |

### 1 PRO: protocol

The first message each way. Its integers have fixed sizes, as nothing is agreed yet.

* → versions offered, ending with 0; name of the client's platform, ending with 0.
* ← version chosen, 0; platform name, 0; character set (little-endian); flags; character set elements; "FDO" with
  the national character set; compile-time and run-time capabilities.

```text
→ 01  06 05 04 03 02 01 00  "IBMPC/WIN_NT64-9.1.0" 00
← 01  06 00  "x86_64/Linux 2.4.xx" 00  B2 00  01  00 00  …      character set 178
```

### 2 DTY: data types

The second message each way. The client states its character set, capabilities and time zone data, then all data types it can handle.
The server answers with time zone data and its own list. Items are ub2, big-endian:

```text
00 02 00 02 00 0A 00 00                          NUMBER, sent as NUMBER, representation 10 (Oracle format)
00 19 00 19 00 18 00 19 00 01 00 00              UB2: native (18) preferred, universal (1) possible
00 19 00 19 00 18 00 00                          the server's answer: native
```

This decides the encoding of all following messages, see [03-ttc](03-ttc.md#choosing-the-representation).

### 3 FUN: function call

ub1 function code, ub1 sequence number, then the arguments: scalars and pointers in the order of the [schema](05-native-call-schema.md),
then the values of all pointers that are set. Some calls append RXD or LOBD messages.

```text
   03 0E 09                                                  COMMIT, no arguments
U: 03 05 0A  01 05  01 64                                    FETCH, cursor 5, 100 rows
N: 03 05 0A  05 00 00 00  64 00 00 00
```

### 4 OER: end of call, with error information

Ends the reply of every call that can fail in SQL, also when it succeeded; then the error number is 0. Fields: [03-ttc](03-ttc.md#end-of-call-oer).

```text
U: 04  01 05   01 04   00     02 03 AE  00 00  01 03   01 0B   0C        …  28 "ORA-00942: table or view does not exist\n"
       status  seq. 4  0 rows 942              cursor  offset  SQL type
```

### 6 RXH: row header

Precedes the first row of each batch: ub1 flags, ub2 columns, ub4 iteration, ub4 number of iterations, ub2 buffer
length, DALC bit vector, DALC.

```text
U: 06 22  01 02  00  01 64  00  00  00                                              2 columns, 100 rows asked for
N: 06 02  01 00  00 00 00 00  01 00 00 00  00 00  00 00 00 00  00 00 00 00          1 column
```

### 7 RXD: row data

The values one after another, without names or types: those are known from DCB or from the descriptors of the binds. ← one row,
without the columns that BVC or RXH left out, or OUT values. → one row of bind values.

```text
07  02 C1 03  06 45 64 73 67 65 72                           2, "Edsger"
07  02 C1 08  00                                             7, null
```

Values that can be split or truncated have more fields; see [Rows](03-ttc.md#rows) and [04-types](04-types.md).

### 8 RPA: return parameters

The output arguments, in the order of the schema. Its layout is different for every function code. A logon returns ub2 count
and that many key/value entries:

```text
U: 08  01 03     01 24        0C "AUTH_SESSKEY"  …           3 entries
N: 08  03 00     24 00 00 00  0C "AUTH_SESSKEY"  …
```

### 9 STA: status

Ends the reply of calls without error information. ub4 status (as in OER), ub2 sequence number.

```text
U: 09  01 05         01 0A
N: 09  05 00 00 00   0A 00
```

### 11 IOV: bind directions

After executing PL/SQL: the fields of RXH, then one byte per bind: `10` out, `20` in, `30` both. An RXD with the values that
are not IN follows; each value ends with an sb2 indicator.

```text
U: 0B 05  01 03  00  01 01  00 00 00  10 20 30   07  0C "Hello, world" 00   02 C1 2B 00
          3 binds                     out in both    first bind             third bind: 42
N: 0B 05  03 00  00 00 00 00  01 00 00 00  00 00  00 00 00 00  00 00 00 00  20 20 10  …
```

### 12 SLG: send a LONG

The server asks for a LONG bind value that the client held back. This client always sends LONG values with the
execute call, so the message does not occur; it would be a protocol error.

### 13 OAC

The structure that describes a bind or column has a message code of its own. No 11.2 call sends it as a message: the
descriptors are part of FUN and DCB. Layout: [Descriptors](03-ttc.md#descriptors).

### 14 LOBD: LOB data

→ after a LOB write call, ← before the RPA of a LOB read call. The contents as a byte string: up to 252 bytes with a length byte, else `FE`, chunks of up to 252 bytes
with a length byte each, `00`.

```text
0E 04 62 62 62 62                                            "bbbb"
```

### 15 WRN: warning

A successful call has something to tell, such as a password that expires soon. ub2 error number, ub2 text length, ub2 flags, text. The
reply goes on after it.

### 16 DCB: describe

The columns of a query or REF CURSOR: ub1 length and bytes of a cursor identification, ub4 maximum row size, ub4 number of
columns and, if not 0, ub1; the columns (descriptor, nullable, name, type name, …); DALC date; four ub4; DALC.

```text
N: 10  17 <23 bytes>  51 00 00 00  04 00 00 00  51   02 00 04 00 16 00 00 00 …  02 00 00 00  02 "ID"  …
                      row size     4 columns         descriptor: NUMBER(4), 22 bytes         name
```

The first length has four bytes if the client sets bit `20` of [compile capability 31](09-capabilities.md#31-calls-oci2), as the original does.

### 17 PFN: piggyback function

Like FUN, but placed in front of the next call in the same packet, and without a reply. Used for work that can wait: closing cursors,
setting client information, the current schema or application context, returning a pooled session.

```text
U: 11 69 04  01  01 01  01 03        03 5E 05 …              close 1 cursor, number 3; then EXECUTE
N: 11 69 04  FE FF FF FF FF FF FF FF  01 00 00 00  03 00 00 00   03 5E 05 …
```

### 19 FOB: flush out binds

Only the code. While PL/SQL runs, the server has output to deliver and waits. The client answers with the single byte `13` and
goes on reading.

### 21 BVC: bit vector

Before an RXD: ub2 number of columns in it, then one bit for every column of the query, lowest bit first. 0 means that
the value of the previous row is repeated.

```text
U: 15  01 03  0B   07 …                                      3 columns: 1, 2 and 4. Column 3 repeats
N: 15  03 00  0B   07 …
```

### 23 SPF: server piggyback

The server reports a change nobody asked for, in front of any reply. ub1 kind, then:

| kind | name in JDBC | content |
|---|---|---|
| 1 | OCQCINV | invalid entries of the client's query cache: ub2 count, ub1, the entries. Not decoded, as this client has no such cache |
| 2 | OCOSPID | process number of the server: ub2 length, ub1, bytes |
| 3 | OCTRCEVT | trace event: ub2, ub1 |
| 4 | OCSESSRET | session given by a connection pool: ub2, ub1, properties, ub4 flags, ub4 session, ub2 serial number |
| 5 | OCSSYNC | session attributes: ub2, ub1, ub4 count, ub1, keywords, ub4 flags |
| 6 | OCXSSS | security session events of XDB. Not decoded: a protocol error in this client |
| 7 | OCLTXID | DALC id of the next transaction, for Transaction Guard |
| 8 | OCAPPCONTCTL | context for repeating a request (Application Continuity): ub2, ub1, ub4, ub4, ub1, DALC. Read and ignored |
| 9 | OCXSSS2 | like 6 |
| 10 | | signatures of the session state: ub2, ub1, 3 × ub8. Read and ignored |
| 11 | OCSHRDKEY | key of the current shard. Read and ignored |

### 27 IMP: implicit results

ub4 number of results; each has an identification (ub2 length, bytes), a description as in [DCB](#16-dcb-describe) from the row size on, and a ub4 cursor
number. Only sent if element 9 of `al8i4` allows it. Details: [03-ttc](03-ttc.md#implicit-results).

```text
N: 1B  02 00 00 00  17 00 <23 bytes>  16 00 00 00  01 00 00 00  …  07 00 00 00  …
       2 results    identification     row size 22  1 column         cursor 7
```

## Notifications

The database opens its own connections to the client, with the same packets: it sends CONNECT and gets ACCEPT, the security
negotiation takes place (and is declined), and then DATA packets carry notifications in place of TTC messages. Their
integers are always fixed-size and big-endian. Layout: [06-features](06-features.md).
