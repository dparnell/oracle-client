# 4. Data types

Unless noted, a value is a CLR and null is `00` or `FF`.

| code | type | contents |
|---|---|---|
| 1, 96 | VARCHAR2, CHAR | text; the form (1, 2) selects database or national characters |
| 2 | NUMBER | see below |
| 8, 24 | LONG, LONG RAW | text, bytes |
| 11 | ROWID | see below |
| 12 | DATE | 7 bytes |
| 23 | RAW | bytes |
| 100, 101 | BINARY_FLOAT, BINARY_DOUBLE | 4, 8 bytes, sortable IEEE form |
| 102 | cursor | ub1, description, ub4 cursor number. A bind is a CLR holding the number as a universal integer: `01 00` for a cursor to be opened |
| 109 | object, collection, opaque | see below |
| 111 | REF | |
| 112, 113, 114 | CLOB, BLOB, BFILE | locator |
| 180, 181, 231 | TIMESTAMP, WITH TIME ZONE, WITH LOCAL TIME ZONE | 7 or 11, 13, 7 or 11 bytes |
| 182, 183 | INTERVAL YEAR TO MONTH, DAY TO SECOND | 5, 11 bytes |
| 119 | JSON (21c) | see [JSON](#json) |
| 208 | UROWID | |
| 252 | BOOLEAN | in PL/SQL from version 7 on: `01 01` true, `00` false. A null is sent as `FD 01`; in a reply only the indicator −1 tells |

An empty string and null are the same thing.

**NUMBER**: one exponent byte and up to 20 base-100 digits, the most significant first. Positive: exponent byte
`C1` + e (value = digits × 100^e, one digit before the point), digits + 1. Negative: complement of that exponent byte, digits as
101 − d, and a final `66` if there are fewer than 20 digits. 0 is `80`, −∞ is `00`, +∞ is `FF 65`. Comparing the bytes compares
the numbers.

**DATE**: century + 100, year of century + 100, month, day, hour + 1, minute + 1, second + 1. Years before Christ are
negative, both parts below 100. **TIMESTAMP** adds nanoseconds, four bytes big-endian (absent if zero). **WITH TIME ZONE** holds the time in
UTC and two more bytes: hours + 20 and minutes + 60 of the offset, or, if the first has bit `80`, a region number
`(b1 & 7F) << 6 | b2 >> 2`. If both sides have bit 2 of [run-time capability 6](09-capabilities.md#run-time-capabilities), which this client does not announce,
a time with a region is local time instead, and the two lowest bits of the last byte are set. **WITH LOCAL TIME ZONE** holds the time in the
*database's* zone, without saying so. The server does not convert it to the session's zone, even if the client defines the column as
another type, so a client has to know the result of `SELECT DBTIMEZONE FROM DUAL`. That is an offset or the name of a region. With a region the value is local time by the
server's rules for that date, which end around 2040; this client has the server list the changes from 1900 to 2100 with `FROM_TZ` and `AT TIME ZONE`. Of a time that occurs twice the later one is meant. The server counts by the Julian calendar before 15 October 1582.

**INTERVAL YEAR TO MONTH**: years + 2^31 (four bytes), months + 60. **DAY TO SECOND**: days + 2^31, hours + 60,
minutes + 60, seconds + 60, nanoseconds + 2^31.

**BINARY_FLOAT, BINARY_DOUBLE**: IEEE, big-endian; positive values have the sign bit inverted, negative ones all bits.

**ROWID**: in a row, a length byte and ub4 object, ub2 file, ub1, ub4 block, ub2 row; bound with length byte 14. In text: 6, 3, 6 and 3
base-64 digits. **UROWID**: ub4 length and a CLR; a physical rowid is `01`, object (4 bytes), file (2), block (4), row (2).

**REF**: a CLR with a two-byte inner length in front, without the ub4 length that other DALC values have. A reference
that was stored loses the rowid hint at its end, so do not compare the bytes.

**LOBs in rows**: ub4 length of the locator, 0 for null. With prefetch follow ub8 total length, ub4 chunk size and, if data was
asked for: (CLOB only: ub1 "variable width"; if 1, ub2 character set; ub1 form) and a CLR with the first part. Then
the locator as a CLR. BFILEs are never prefetched. As a bind, a DALC.
A BFILE that names no file has 255 bytes: `00 fd 00 00 08` and zeros. The server returns it as it is and does not take it for NULL.

Locator bytes: `[4] & 40` or `[7] & 01`: temporary. `[6] & 80`: contents are UTF-16, little-endian if `[7] & 40`. All
other bytes should be left to the server. **After every operation the server returns the locator; use the new one.**

## JSON

*Not verified with a server*, as the type needs 21c. The layout is that of the 21.9 JDBC driver; the image format was checked in both directions against
that driver's encoder and decoder.

In a row: ub4 length of the locator, 0 for null; ub8 size; ub4 chunk; the image as a CLR; the locator as a CLR. The client asks for this with LOB prefetch
of 32 MB. As a bind: a DALC with a 40-byte locator, then the image as a CLR. The locator is
`00 26 00 04 61 08 00 00 00 01`, the length of the image in eight bytes, big-endian, and zeros.

**Image** (OSON), all numbers big-endian:

```text
FF 4A 5A 01   ub2 flags
number of names (ub1, ub2, ub4)   size of the name area (ub2, ub4)   size of the tree (ub2, ub4)   ub2 number of tiny nodes
hash of each name (ub1, ub2, ub4)   offset of each name (ub2, ub4)   name area: ub1 length and text each   tree
```

| flag | | flag | |
|---|---|---|---|
| 1 | offsets count from the start of their container | `200` | hashes are ub2; neither: ub4 |
| 8 | number of names is ub4 | `400` | number of names is ub2; neither: ub1 |
| `10` | a single scalar: only the tree's size and the tree follow | `800` | name area is larger than 64 KB: ub4 |
| `100` | hashes are ub1 | `1000` | tree is larger than 64 KB: ub4 |

Names are numbered from 1 and sorted by the lowest byte of their FNV-1a hash, then length, then bytes. A server finds a member by binary search, so the
order matters. The root is at the start of the tree. The first byte of a node:

| byte | value | byte | value |
|---|---|---|---|
| `00`–`1F` | text of that length | `39` | TIMESTAMP, 11 bytes |
| `33`, `37`, `38` | text, length ub1, ub2, ub4 | `3C`, `7D` | DATE, TIMESTAMP(0), 7 bytes |
| `30`, `31`, `32` | null, true, false | `7C` | TIMESTAMP WITH TIME ZONE |
| `20`–`2F`, `60`–`6F` | NUMBER of (low half + 1) bytes | `3D`, `3E` | intervals |
| `40`–`5F` | NUMBER of (low half) bytes | `36`, `7F` | BINARY_DOUBLE, BINARY_FLOAT |
| `34`, `74` | NUMBER, length ub1 | `3A`, `3B`, `7E` | bytes, length ub2, ub4, ub1 |
| `80`… | object | `C0`… | array |

Containers: bits `18` give the width of the number of children (0: ub1, 8: ub2, `10`: ub4), bit `20` ub4 offsets instead of ub2, bit 4 "names are not sorted".
Then follow the number of children, for objects the number of each name (as wide as needed for the number of names), and an offset for each child. With `18` an
object has no number and names of its own but the offset of an object that has the same.

Servers before 21c store JSON as text in VARCHAR2, CLOB or BLOB columns.

## Objects

A value of type 109 in a row: DALC type OID, DALC, DALC, ub2 version, ub4 length of the image, ub2 flags, then the image as
a CLR if its length is not 0. As a bind: five uints (OID, …, length) and the flag 1, then the image.

**Image**: flags, version `01`, length of the whole image, prefix (unless flag 4), data.

| flag | | | byte | |
|---|---|---|---|---|
| `80` | always | | `FF` | null |
| `10` | not in line | | `FD` | null object |
| `08` | collection | | `FC` n | null object n levels down |
| `04` | no prefix segment | | `FE` | length follows in four bytes |

Lengths up to 245 take one byte.

* **Object**: each attribute as length and value, in the formats above, characters in the *database* character set (not
  AL32UTF8). Embedded objects are not enclosed in any way: their attributes follow directly. Embedded *collections* are
  complete images with a length.
* **Collection**: prefix `01 01`, then ub1 flags (`10`: every element has a four-byte index), element count, and the elements.
  Elements of an object type are complete images with a length. A null element is `FF`.
* If the first attribute of an object is an object that is null, `FD` would be taken for the outer one. `FC` and the
  depth are written instead.
* A nested table column cannot store null objects.

**XMLTYPE** is an opaque image: ub1, four bytes of flags, then the text (flag 4) or a CLOB locator (flag 1).
Flag `400` marks what SQL/XML functions composed or extracted; SQL*Plus indents only values without it. With flag `1000` (`XMLPARSE`) a header precedes the content:
`DEADBEEF`, ub2 1, ub2 length of the header, and more. With flag `100000` (items of an XQuery sequence) four bytes do.

**ANYDATA**: `85 01`, length, `01 01 02`, kind (`02` built-in, `04` named type), ub2 type code, for named types the OID (16 bytes)
and ub2 version, null flag, four-byte length and data. All integers are fixed-size. The codes differ from those above:

| | | | | | |
|---|---|---|---|---|---|
| NUMBER 2 | VARCHAR2 9 | DATE 12 | RAW 95 | CHAR 96 | BINARY_FLOAT 100 |
| BINARY_DOUBLE 101 | CLOB 112 | BLOB 113 | BFILE 114 | TIMESTAMP 187 | … TIME ZONE 188 |
| YEAR TO MONTH 189 | DAY TO SECOND 190 | … LOCAL TIME ZONE 232 | NCHAR 286 | NVARCHAR2 287 | NCLOB 288 |
| object 108 | collection 122 | opaque 58 | | | |

The structure of a type is not part of the protocol; this client reads it from `ALL_TYPES`, `ALL_TYPE_ATTRS` and
`ALL_COLL_TYPES`.
