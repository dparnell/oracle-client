# 3. TTC: calls and replies

The Two-Task Common layer runs inside the DATA stream.

## Primitives

Integers and pointers have a universal encoding and those of machines. The client offers some
[when it connects](#choosing-the-representation) and the server decides, for each type by itself. The table shows the machine
format of x86-64; others differ in [byte order and pointer size](#machine-formats).

| name | universal | native (x86-64) |
|---|---|---|
| **ub1** | one byte | one byte |
| **sb1** | as sb4 | one byte |
| **ub2**, **sb2** | as ub4, sb4 | 2 bytes, little-endian |
| **ub4**, **uword** | one length byte, then that many big-endian bytes without leading zeros. 0 is `00`; 300 is `02 01 2C` | 4 bytes, little-endian |
| **sb4**, **sword** | the same, with bit 7 of the length byte set for negative values. -1 is `81 01` | 4 bytes, two's complement |
| **ub8**, **sb8** | the same | *universal form* |
| **ptr** | one byte, 1 if the value follows later in the message, 0 if absent | 8 bytes, `FE FF FF FF FF FF FF FF` or zeros |

There is no alignment. Everything else is built from these and otherwise the same in all encodings:

| name | encoding |
|---|---|
| **CLR** | bytes. Up to 64: a length byte, then the data. Longer: `FE`, chunks of at most 64 bytes with a length byte each, `00`. `00` and `FF` alone are null. See [big chunks](#big-chunks) for newer servers |
| **DALC** | ub4 length; if not zero, a CLR. The two lengths may differ after character set conversion: the CLR's is right |
| **keyword** | DALC text, DALC binary, ub2 number |
| **key/value** | DALC key, DALC value, ub4 flags |

#### Big chunks

If both sides set bit `20` of compile capability 37, the chunks after `FE` have a ub4 length instead of a byte, and may be larger; a ub4 0 ends them. This
also applies to LOB data and to the lists of batch errors. Values of up to 252 bytes keep the short form.

In universal form the width of a field does not show, so a wrong one goes unnoticed. The widths in these documents are those of the
native form and were checked with it. Values of columns and binds, such as NUMBER or DATE, are not integers in this sense: they
are CLRs with [their own formats](04-types.md). Two integers inside rows stay universal in every encoding because they are
part of a CLR: the number of a REF CURSOR sent as a bind, and LOB sizes, which are ub8.

## Setup

1. **PRO (1)**, client: `01`, the versions it speaks `06 05 04 03 02 01 00`, its name, `00`.
   Server: `01`, version, `00`, banner and `00`, database character set (two bytes, *little*-endian), flags, a list of
   character set elements (count little-endian, 5 bytes each), the "FDO" (its length big-endian; the national character
   set is in there), then two capability arrays, each with a length byte: compile-time and run-time.
2. **DTY (2)**, client: character set twice (little-endian, 873 = AL32UTF8), flags `03`, its capability arrays, time zone data, and the
   list of data types: type, type to use, representation (1 = universal, 10 = Oracle format), `0`. Items are two bytes each
   if the server's compile capability 27 is set, else one. The server answers with its own list. See
   [below](#choosing-the-representation).
3. Logon, see [02-security](02-security.md).

Character data is AL32UTF8 in both directions; the server converts. National character data stays in the national
character set.

### Choosing the representation

An entry of the DTY list may offer several pairs of type and representation, the preferred first. For the native encoding the client
offers these pairs before the universal one, for example `0019 0019 0018 0019 0001 0000` for UB2. The server's list names the one it
picked. The new encoding is in force from the first message after the server's DTY.

#### Machine formats

The number of a representation stands for size, signedness and byte order. In decimal:

| type | id | little-endian | big-endian | middle-endian |
|---|---|---|---|---|
| UB2 | 25 | **24** | 28 | 24 |
| UB4, UWORD | 26, 31 | **25** | 29 | 31 |
| SB1 | 27 | **10** | 10 | 10 |
| SB2 | 28 | **22** | 26 | 22 |
| SB4, SWORD | 29, 30 | **23** | 27 | 30 |

| size of a pointer (types 32 and 33) | 2 | 4 | 8 | 16 |
|---|---|---|---|---|
| representation | 11 | 10 | **12** | 13 |

Bold is what the x86-64 client has in its table `osnrep`. A build of the original client or server knows exactly two forms of each type: that of its
own machine, from this table, and the universal one. So the two sides use a machine's form for the types where their machines agree and the universal
one for the rest: with 32-bit x86, for example, integers are native and pointers are not. This client can offer any format, or all at once,
in which case a server finds its own among them.

The other numbers come from the constants of `oracle.jdbc.driver.T4CTypeRep`, whose names spell the byte order: `REPIU14` = 25 is an unsigned
integer with bytes 1 to 4 in memory, `REPIU41` = 29 one with bytes 4 to 1, `REPIU32` = 31 one that begins with byte 3 and ends with byte 2 (3, 4, 1, 2).
JDBC itself always uses the universal form. The class also names 32 to 35 for 64-bit integers, which the 11.2 client never offers, and
the numbers 11 to 21 of an older scheme, marked `OLD`.

#### Servers with one-byte type numbers

9i asks about the structures of calls and replies under numbers from 34 to 254, where newer servers have numbers from 290. Without them it breaks the
connection at the first call. For some of them the original client offers an older structure as second choice, such as 66 for 124; this client does the same.
The original client also offers representation 10 for the types 1 and 8. If the server takes it, which it does when both sides have the same character set, text in the arguments of calls has
no length byte of its own. This client only offers 1, with length bytes.

### Capabilities

The elements that decide how messages look. All elements and bits, and what each release sends: [09-capabilities](09-capabilities.md).

| compile capability | meaning |
|---|---|
| 4 | logon protocols the client knows: bits 1 and 4 for [those of 9i and older](02-security.md#logon-to-9i-and-older-o3logon) |
| 7 | [**field version**](#field-versions). Many calls have fields that exist only from some version on. Both sides use the lower one |
| 15, bit 1 | replies end with a status word |
| 15, bit 8 | indicator and return code are left out in rows |
| 15, bit `20` | repeated values are left out in rows |
| 23 | LOB features; `CF` is what a client with JSON support sends |
| 27 | two-byte type codes |
| 31, bit `20` | first length of DCB is a ub4. This client does not set it |
| 34 | highest server piggyback understood |
| 37, bit 2 | newer time zone data |
| 37, bit 8 | logical transaction ids in server piggybacks |
| 37, bit `10` | implicit results |
| 37, bit `20` | [big chunks](#big-chunks) |
| 42, bit 1 | LOB values may be sent behind a locator that belongs to no stored LOB |
| run-time 6, bit 4 | VARCHAR2 and RAW up to 32767 bytes |

### Field versions

| version | release | | version | release |
|---|---|---|---|---|
| 1, 2 | 8.2, 9.2 | | 8, 9 | 12.2 |
| 3, 4 | 10.1, 10.2 | | 10, 11 | 18.1 |
| 5 | 11.1 | | 12, 13 | 19.1, 19.3 |
| 6 | 11.2 | | 14, 15 | 20.1 |
| 7 | 12.1 | | 16 | 21 |

The names come from the JDBC driver, except the last. The 19.3 server here announces 12. Clients announce the version of their release; 21.9 sends 16, as this client does.

What the versions change besides the [arguments of the calls](05-native-call-schema.md):

| from | change |
|---|---|
| 3 (or 4; no 10.1 server was available) | iteration and number of iterations in the row header are ub4, before that ub2; text of LOBs in UTF-16 is bytes, before that [numbers](06-features.md#lobs-in-9i); the calls PING, for the current schema and for client contexts, and all of call 135 but the identifier; a list of locators to free; the transaction group of queue messages; two more numbers after the columns of a description, one for each column, and one in STA |
| 5 | rows carry size and contents of LOBs, before that only locators; stream version 400 of direct path loads, before that 300, in 9i [200](06-features.md#direct-path-loads-in-9i); `DEFAULTED` in `ALL_ARGUMENTS`; notifications for queries |
| 7 | OER has the full error number and row count; the reply to a subscription has more lists; a row count for each iteration |
| 8 | descriptors have eight bytes of flags and a collation; the server returns SQL ids |
| 14 | OER has SQL type and checksum; the type JSON |
| 16 | shard numbers in queue calls |

## Messages

Each one is described with examples in [08-packet-types](08-packet-types.md#ttc-messages).

| code | name | direction | meaning |
|---|---|---|---|
| 3 | FUN | → | call: function code, sequence number, arguments |
| 17 | PFN | → | the same, sent *in front of* the next call, without a reply of its own ("piggyback") |
| 4 | OER | ← | end of call, with the error |
| 9 | STA | ← | end of call, status only: ub4 status, ub2 sequence |
| 8 | RPA | ← | output arguments |
| 16 | DCB | ← | column descriptions |
| 6 | RXH | ← | row header |
| 7 | RXD | ↔ | row data or bind values |
| 21 | BVC | ← | which columns follow, see [compression](#rows) |
| 11 | IOV | ← | directions of the binds |
| 14 | LOBD | ↔ | LOB contents |
| 12 | SLG | ← | the server asks for a LONG value (not met with 11.2) |
| 15 | WRN | ← | warning: ub2 code, ub2 length, ub2 flags, CLR text |
| 19 | FOB | ← | the server wants to continue sending; the client answers with `13` (19) |
| 23 | SPF | ← | server piggyback: session state changes |
| 27 | IMP | ← | [implicit results](#implicit-results) |

A reply is any sequence of messages, ended by OER or STA. The sequence number runs from 1 to 255 and starts again at 1.

How arguments are encoded for each of the calls is listed in [05-native-call-schema](05-native-call-schema.md):
scalars and pointers first, then the values of all pointers that are present.

## End of call (OER)

In order:

| field | type | |
|---|---|---|
| status | ub4 | bit 2: a transaction is open. If bit 8 is set an sb8 follows |
| sequence | ub2 | |
| rows | ub4 | rows processed, or number of the last row fetched |
| error | ub2 | ORA- number, 0 for success. 1403 = no more rows |
| array error row, code | ub2, ub2 | |
| cursor | ub2 | |
| error position | sb2 | offset in the statement |
| SQL type, fatal | ub1, sb1 | |
| flags | sb1 | |
| cursor options | sb1 | |
| UPI parameter | ub1 | |
| warning | ub1 | bit `20`: compiled with errors |
| rowid | | ub4 object, ub2 file, ub1, ub4 block, ub2 row |
| OS error | sword | |
| statement, call number | ub1, ub1 | |
| padding | ub2 | |
| iterations | ub4 | |
| logical rowid | ub2 length; if not 0, a CLR | |
| batch codes | ub4 n; if n > 0, n × ub2 as a list | |
| batch rows | ub4 n; if n > 0, n × ub4 as a list | |
| batch messages | ub4 n; if n > 0: ub1, n × keyword | |
| error | ub4 | version ≥ 7: the same number; the first one cannot exceed 65535 |
| rows | ub8 | version ≥ 7: the same count |
| SQL type, checksum | ub4, ub4 | version ≥ 14 |
| message | CLR | only if error ≠ 0 |

A list is, in universal form, a byte (`FE` or a count) and the numbers; after `FE` each has one more length byte in front and a `00` ends the
list. In native form it is one CLR holding all numbers. Batch errors come newest first.

## Execute (94)

One call parses, binds, executes, describes and fetches in any combination. Options and flags are hexadecimal here:

| option | | option | |
|---|---|---|---|
| `1` | parse | `100` | commit on success |
| `8` | binds follow | `400` | PL/SQL binds, or RETURNING |
| `10` | defines follow | `8000` | not PL/SQL |
| `20` | execute | `20000` | describe only |
| `40` | fetch | `40000` | exactly the rows asked for |
| | | `80000` | collect batch errors |

Its array `al8i4` has 13 elements; those in use:

| element | meaning |
|---|---|
| 0 | 1 when parsing |
| 1 | rows to fetch, or iterations |
| 7 | 1 for queries |
| 9 | flags: 2 scrollable, `80` keep open at the end, `4000` count the rows of each iteration, `8000` implicit results are welcome |
| 10, 11 | scroll orientation and row |

Usual sequences:

* **Query, first time**: `1|8|20|8000` returns DCB. Then `10|40|8000` with defines returns the rows.
* **Query, cursor known**: `8|10|20|40|8000`, rows in the first reply. Later batches use FETCH (5), arguments cursor and
  number of rows.
* **DML**: `1|8|20|8000`, iterations = rows; one RXD with the values of each row.
* **PL/SQL**: `1|8|20|400`. The reply has IOV with a direction byte per bind (16 out, 32 in, 48 both) and one RXD with the
  values that are not IN. The server sends FOB if it needs more input.
* **DML with RETURNING**: option `400`. For each iteration an RXD with, per returned bind, ub4 count and the values.
* **REF CURSOR and nested cursors** arrive as a description and a cursor number; they are defined and fetched like queries.

The fifth ub4 at the start of the reply's RPA is the row number reached by orientation 8 (last). Since 10g the row count in OER says the same.
The RPA of the reply ends, if asked for, with: the change notification's query id (version ≥ 4), the row counts (ub4 n, n × ub8; version ≥ 7), the SQL id
as a DALC (version ≥ 8).

Cursors are closed with piggyback 105, a list of cursor numbers.

### Implicit results

PL/SQL may return result sets with `DBMS_SQL.RETURN_RESULT`. They arrive before the end of the call:

```text
1B  ub4 number of results
    each: ub2 length, bytes (a cursor identification)
          ub4 maximum row size, ub4 number of columns, ub1 if not 0, columns, DALC, 4 * ub4, DALC      (as in DCB)
          ub4 cursor number
```

The cursors are then defined and fetched like a REF CURSOR.

**Scrolling**: execute with flags `82` and position (1, 1). Each fetch is an execute with options `40040|8000`, the same
flags, an orientation (2 next, 8 last, `20` absolute) and a row number. Other movements are computed by the client.

### Descriptors

Binds, defines and columns share one structure: ub1 type, ub1 flags (3; `40` for PL/SQL tables), ub1 precision, sb1 scale,
ub4 size in bytes, ub4 table elements, ub4 flags (ub8 from version 8 on), DALC type OID, ub2 type version, ub2 character set, ub1 form (1 database, 2 national),
ub4 size in characters, ub4 collation (version ≥ 8).

The second *flags* field asks for LOB prefetch with
`2000000`; the size in characters is then the number of units wanted with each row.

A column (DCB) adds ub1 nullable, ub1, and DALC name, type schema and type name, ub2 position, ub4 flags. Flags: `100` the column has an `IS JSON`
constraint, `800` its contents are binary JSON.

### Rows

RXH: ub1 flags, ub2 columns, ub4 iteration, ub4 rows, ub2, DALC bit vector, DALC.

A column equal to that of the row before is left out. A bit vector, in RXH or BVC, has a bit for every column (lowest
bit first): 1 = present, 0 = copy the previous row's. The vector applies to the next row only. The row before the first
one of a batch is the last one of the previous batch.

Columns described with size 0 are always null and take no space. LONG columns are followed by an ub2 indicator and an ub2
length. PL/SQL and RETURNING values are followed by an sb2 indicator.

For binds, LONG values go after all others of the row.

## Other calls used

| code | | code | |
|---|---|---|---|
| 5 | fetch | 122 | dequeue |
| 9 | log off | 125 | subscribe |
| 14, 15 | commit, roll back | 126 | listen |
| 48, 49 | startup, shutdown | 128–130 | direct path |
| 59 | version | 135 | client info (piggyback) |
| 96 | LOB operations | 138 | server parameter file |
| 103, 104 | global transactions | 147 | ping |
| 105 | close cursors (piggyback) | 152 | current schema (piggyback) |
| 115, 118 | logon | 154 | application context (piggyback) |
| 119 | describe | 162, 163 | DRCP session get, release |
| 121 | enqueue | | |

Client info has its flags at the end: 1 identifier, 8 module, 16 action, 256 client info, 512 database operation (version ≥ 7). An empty text with its pointer
present clears an attribute.

## Server piggybacks (SPF)

ub1 kind, then: 1, 3 = ub2, ub1; 2 = ub2 length, ub1, bytes; 4 = session state of a DRCP connection (ub2, ub1, properties,
ub4 flags, ub4 session, ub2 serial; flag 4: it is a new session); 5 = ub2, ub1, ub4 count, ub1, keywords, ub4.
Since 12c: 7 = DALC logical transaction id (Transaction Guard); 8 = replay context of Application Continuity (ub2, ub1, ub4, ub4, ub1, DALC); 10 = session
signatures (ub2, ub1, 3 × ub8); 11 = sharding key.
