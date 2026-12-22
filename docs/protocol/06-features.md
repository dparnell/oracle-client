# 6. Feature protocols

The argument lists are in [05-native-call-schema](05-native-call-schema.md); this page has what the lists do not say.
All codes are hexadecimal unless they are call numbers.

## LOB operations (call 96)

| code | operation | code | operation |
|---|---|---|---|
| 1 | length | 110 | create temporary |
| 2 | read | 111 | free temporary |
| 4 | copy | 200 | close file |
| 8 | erase | 400 | is the file open |
| 20 | trim | 800 | does the file exist |
| 40 | write | 2000 | load from file |
| 80 | append LOB | 4000 | chunk size |
| 100 | open file | 8000, 10000, 11000 | open, close, is open |
| | | 20000 | write at the end |
| | | 40000 | largest possible size |
| | | 80000 | the locator field holds several (with 111) |

* Offsets start at 1. For character LOBs, offsets and amounts are UTF-16 code units, whatever the character set.
* Read and write move contents in LOBD messages: `0E`, then a CLR with chunks of up to 252 bytes, not 64, or [big chunks](03-ttc.md#big-chunks). A write puts the message after the arguments.
* The reply has the locator (as many bytes as were sent), then what was asked for: ub2 character set, sb1 flag, ub8 amount.
  With two LOBs the *source* comes first, in the call and in the reply.
* Create temporary: a 40-byte locator with byte 1 = 84 (decimal), source offset = form, destination offset = type (112, 113),
  destination length = amount = 10 (session duration), character set, null flag and one SCN of 1.
* Read past the end returns ORA-01403. This is not an error.
* Temporary LOBs are freed with a piggyback.
* A temporary LOB passed to PL/SQL as IN OUT comes back with another identity. 11.2.0.1 keeps counting one copy in
  `V$TEMPORARY_LOBS` until the session ends, also with the JDBC driver.

### LOBs in 9i

* Offsets and amounts are ub4.
* The contents of a LOB in UTF-16, whose locator has bit `80` in byte 6 (counted from 0), are a list of ub2 *numbers* inside the CLR: in universal form `02 00 47` for `G`, which
  gives chunks of 84 characters, and in the native form the machine's byte order, `47 00`. In universal form 9i rejects bytes with ORA-03120.
* There is no code 80000: each temporary LOB is freed by a call of its own. 9i answers with ORA-00600 otherwise. It does so for 40000 too.

## Transactions (calls 103, 104)

10g and older refuse all of this with ORA-02048 unless the client gave [its name at the logon](02-security.md#logon-o5logon).


103 attaches to a branch (operation 1) or detaches (2). An XID is a format number, the lengths of both parts and 128 bytes: global id, branch, zeros.

Flags for attaching: 1 new, 2 join, 4 resume, 8 promote, `100` read only, `400` serializable, `10000` loosely coupled.
For detaching: `100000` = suspend. The reply is a ub4 application value, ub2 length and a context of 168 bytes, which has to be sent
back with the following calls.

104 changes the state: operation 1 commit, 2 abort, 3 prepare, 4 forget, with the state wanted and in the reply the state reached.

| | operation, state sent | state returned |
|---|---|---|
| prepare | 3, 0 | 1 ready, 4 read only |
| commit after prepare | 1, 2 | 5 |
| commit in one phase | 1, 4 | 2 or 4 |
| rollback | 2, 3 | 3 |
| forget | 4, 5 | 5 |

State 8 means timed out.

## Advanced Queuing (calls 121, 122, 126)

**Message properties**: sb4 priority, delay, expiration; text correlation; sb4 attempts; text exception queue; sb4 state; date enqueue
time; text transaction group (version ≥ 3); sword number of keywords, ub1, keywords 64 sender name, 65 address, 66 protocol, 69 original
message id; from version 3 user properties; from version 4 ub4 flags, 2 = buffered. A text is a sword length and a CLR if that is not 0.

**Agents** are three keywords each, numbered 3i name, 3i+1 address, 3i+2 protocol.

**Payload type**: an OID; RAW is `…0017`. Object payloads have a header: text `00 24 02 08 ‖ OID ‖ …00010001`, two empty texts, ub2 version, ub4 image length,
ub2 flags, then the image. ORA-25228 (timeout) means that there was no message.
After that, "next message" finds nothing more in 9i, also new ones, until "first message" is asked for.
9i sends the enqueue time in a longer field; the first 7 bytes count.

**Listen** is encoded differently from its entry in the call table. Request: ptr, sword 3 × agents, sb4 seconds, two ub4
*integers* 0 in place of the result pointers, ptr (version ≥ 4), the agents, ub4 0 (version ≥ 4). A server that finds pointers there waits for
more data. Reply: agent keywords and ub4. In the reply number 0 is the queue *address* and 1 the consumer *name*, the reverse of the request. ORA-25254 is the timeout.

## Notification (call 125)

The client listens on a TCP port and registers (operation 1; 2 cancels) with its address
`(ADDRESS=(PROTOCOL=tcp)(HOST=…)(PORT=…))?PR=0`, a namespace (1 queue, 2 changes), a name (`SCHEMA.QUEUE:CONSUMER`, or empty), a context of its
choice, timeout and filters. A query is added by executing it with the registration number in `al8regid`; the reply then ends with its query id.

The registration is a structure: ub4 namespace; ub4 length and CLR for the name and for the context; ub4 payload type, ub4 options, ub4 0,
ub4 timeout, ub2 0, ub4 change filter, ub4 transaction lag, ub4 registration (all from version 4); ub1 grouping, ub4 value, ub1 type,
DALC start, sb4 repetitions, ub8 registration (version 5). Reply: ub4 n; n × ub2; n × ub4 registration; ub4 n; n × (ub8 registration and, from version 7 on, sb4 length and CLR
name). Version 7 adds two lists, ub4 n and n × DALC: names of the instance and the group.

The server connects to the client. **The client plays the server's part**: it answers CONNECT with ACCEPT and the
security negotiation with "no services", and then only reads. All integers are fixed-size, big-endian; an *item* is ub1 type, ub4 length, data.

```text
notification := ub2 version  ub4 header length  item charset  item  item  item*   (one item is the client's context)
                ub2  ub4 length  payload                    (version >= 2)
                ub2  ub4  ub1  ub4  ub2 reason              (version >= 3; reason 1 = registration ended)
change       := item "CHNF<id>"  item  ub1  ub4  ub2  ub4 id  ub4 kind  ub2 n  name of the database
                transaction (8)  ub4 scn  ub2 scn high part
                kind 6: tables      kind 7: ub2 n, n * (ub4 query id low  ub4 high  ub4 kind  tables)
tables       := ub2 n, n * (ub4 operations  ub2 n  name  ub4 object number  rows)
rows         := ub2 n, n * (ub4 operation  ub2 n  rowid as text)      (absent if operation bit 1 "all rows" is set)
queue event  := items: registration name, namespace, payload, delivery mode (since 10.2), queue, message id, consumer,
                priority sign, value, delay, expiration sign, value, attempts, enqueue time, state, exception queue, correlation
```

9i also leaves the payload empty for persistent queues; the message has to be dequeued by its id.

A sign item is 0 for positive and 1 for negative values.

Operations: 1 all rows, 2 insert, 4 update, 8 delete, `10` alter, `20` drop. Filters when registering: 1 "operations are restricted", 2, 4, 8 those operations, `10` rowids, `20` query level, `40` best effort.

## Direct path load (calls 128, 129, 130)

**Prepare (128)**, operation 1: keywords 1 table, 2 schema, 3 partition, 4 one for each column; 27 integers, of which 0 and 1 are
the versions (400; the reply has the one to use for loading in its second integer), 3 no logging, 4 parallel, 13 and 14 are 1. The reply describes the columns and has a cursor number as the fourth integer.

**Load (129)** sends a stream of row pieces, which the server puts into data blocks as they are. Therefore values must
be in storage format and text in the *database* character set.

```text
piece  := ub1 flags  [ub2 length of the piece]  ub1 number of columns  column*
column := FF (null)  |  ub1 length (up to 250)  data  |  FE ub2 length  data
flags  :  10 the header has a length, 08 first piece of the row, 04 last piece, 02 continues a column, 01 the column goes on in the next piece
```

A piece has at most 255 columns and 65520 bytes. If a LOB column is among those loaded, flag `10` must be off and the
length is left out; the server fails with ORA-00600 otherwise. LOB values are sent like any other column. In a database with a multi-byte character set,
such as AL32UTF8, the contents of CLOBs have to be UTF-16, big-endian: this is how they are stored.

#### Direct path loads in 9i

Stream version 200 has neither flag `10` nor the length of the piece, and other columns:

```text
column := FF FF (null)  |  ub2 length  data
```

UTF-16 in CLOBs has the byte order of the server's machine there. Times without a fraction must be stored as 7 bytes and not as 11: 9i does not
consider the two equal.

**Finish (130)** operations: finish, abort, save. The load belongs to the transaction and needs a commit.

## Session state (calls 135, 152, 154), DRCP (162, 163)

The piggybacks take effect with the next call; an empty ping (147) sends them right away. A connection to
`(SERVER=POOLED)` gets a server process with its first call. 9i has none of 147, 152 and 154. Of 135 it takes the client identifier alone, as keyword 278 in the first field. 163 gives it back; the server drops cursors and session state then.

## Document collections (SODA)

There is no protocol for them. The original client calls the PL/SQL package `DBMS_SODA` and the SQL functions for JSON, and so does this one.

## Startup and shutdown (calls 48, 49, 138)

A preliminary connection (logon mode `80` with SYSDBA) reaches an idle instance through a statically registered service. Call 138 makes the
instance read its parameter file. 48: 0 normal, 1 restrict, `10` force. 49: 2 immediate, 4 normal, 8 final, `40` abort, `80` transactional, `100` transactional local.
Afterwards, in new SYSDBA connections, come `ALTER DATABASE MOUNT` and `OPEN`. For a shutdown: 49 with the mode, `ALTER
DATABASE CLOSE NORMAL`, `DISMOUNT`, 49 with 8.
