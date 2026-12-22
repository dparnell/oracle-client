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
| 208 | UROWID | |

An empty string and null are the same thing.

**NUMBER**: one exponent byte and up to 20 base-100 digits, the most significant first. Positive: exponent byte
`C1` + e (value = digits × 100^e, one digit before the point), digits + 1. Negative: complement of that exponent byte, digits as
101 − d, and a final `66` if there are fewer than 20 digits. 0 is `80`, −∞ is `00`, +∞ is `FF 65`. Comparing the bytes compares
the numbers.

**DATE**: century + 100, year of century + 100, month, day, hour + 1, minute + 1, second + 1. Years before Christ are
negative, both parts below 100. **TIMESTAMP** adds nanoseconds, four bytes big-endian (absent if zero). **WITH TIME ZONE** holds the time in
UTC and two more bytes: hours + 20 and minutes + 60 of the offset, or, if the first has bit `80`, a region number
`(b1 & 7F) << 6 | b2 >> 2`. **WITH LOCAL TIME ZONE** holds the time in the
*database's* zone, without saying so. The server does not convert it to the session's zone, even if the client defines the column as
another type, so a client has to know the result of `SELECT TZ_OFFSET(DBTIMEZONE) FROM DUAL`. The server counts by the Julian calendar before 15 October 1582.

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

Locator bytes: `[4] & 40` or `[7] & 01`: temporary. `[6] & 80`: contents are UTF-16, little-endian if `[7] & 40`. All
other bytes should be left to the server. **After every operation the server returns the locator; use the new one.**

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
