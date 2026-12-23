# 9. Capabilities, bit by bit

Each side describes itself with two byte arrays: **compile-time capabilities**, what the program was built with, and **run-time capabilities**, what
the installation or session allows. The server sends its arrays in [PRO](08-packet-types.md#1-pro-protocol), the client in
[DTY](03-ttc.md#setup), each with a length byte in front. After that nothing is negotiated: whoever wants to use a feature looks into
the other side's array, and often its own. Elements beyond the end of a shorter array count as 0, so arrays only ever grow.

An element is one of three things: a set of bits, a switch (0 or 1), or a version number, of which the lower of both sides counts. Element numbers below are
decimal and start at 0, values and bits are hexadecimal.

## Where this comes from

Oracle publishes no description. The column *source* says how each meaning was found:

| source | meaning |
|---|---|
| **M** | measured. The original client was run with this bit cleared in its own table and the traffic compared with normal runs: 21.9 against 19.3 and, for most of the elements it has, 11.2 against 11.2 |
| **N** | read in the native client library, 11.2 or 21.9: the function that tests the bit, and what it does otherwise |
| **J** | name of the constant in the JDBC driver (`KPCCAP_…`, `KOLE_…`, `KZTVOV_KPCLOG_…`), 21.9 |
| **P** | name of the constant in python-oracledb (`TNS_CCAP_…`, `TNS_RCAP_…`), given where JDBC has none |
| **H** | named in the header `oci.h` of the client's SDK |
| **?** | a side sets it, but its meaning was not found; see [what is still unknown](#still-unknown) |

J or P without M or N means that only the name is known, and the description is an interpretation of it. The library shows what a client does with the *server's* bits. What a
server does with the client's bits shows only in M. The measurement cleared one bit at a time, also in the run-time array and in some of the server's elements on their way to the client,
and compared about 65 kinds of work: logon, queries, LOBs, objects, XML, PL/SQL, batches, direct path, descriptions, scrolling, queues, distributed transactions, errors and more. It did not
cover pools, notification, replication, failover and database links. Element 4 was left alone. Of the bits without M, those that 21.9 or 11.2 sets had no visible effect in all that; the others could not be tried.

## The arrays as seen

`--` is beyond the end of the array.

The first four are clients, the others database servers.

| compile-time | original 11.2 | original 21.9 | JDBC 21.9 | this client | 9.2 | 10.2 | 11.2 | 19.3 |
|---|---|---|---|---|---|---|---|---|
| 0 | 06 | 06 | 06 | 06 | 06 | 06 | 06 | 06 |
| 1 | 01 | 01 | 01 | 01 | 01 | 01 | 01 | 01 |
| 2 | 01 | 01 | 00 | 00 | 01 | 01 | 01 | 01 |
| 3 | 01 | 01 | 00 | 00 | 01 | 01 | 01 | 01 |
| 4 | 0F | 6F | 6A | 2A | 05 | 0D | 0D | 6F |
| 5 | 01 | 07 | 01 | 01 | 01 | 01 | 01 | 01 |
| 6 | 01 | 01 | 01 | 01 | 01 | 01 | 01 | 01 |
| 7 | 06 | 10 | 0E | 10 | 02 | 04 | 06 | 0C |
| 8 | 01 | 01 | 01 | 01 | 01 | 01 | 01 | 01 |
| 9 | 01 | 01 | 01 | 01 | 01 | 01 | 01 | 01 |
| 10 | 01 | 01 | 01 | 01 | 01 | 01 | 01 | 01 |
| 11 | 01 | 01 | 01 | 01 | 01 | 01 | 01 | 01 |
| 12 | 01 | 01 | 01 | 01 | 01 | 01 | 01 | 01 |
| 13 | 01 | 01 | 01 | 01 | 01 | 01 | 01 | 01 |
| 14 | 01 | 01 | 00 | 00 | 01 | 01 | 01 | 01 |
| 15 | 7F | 7F | 29 | 29 | 3F | FF | 7F | 7F |
| 16 | FF | FF | 90 | 90 | 0F | FF | FF | FF |
| 17 | 03 | 03 | 03 | 03 | 03 | 03 | 03 | 03 |
| 18 | 0A | 10 | 07 | 07 | 06 | 08 | 0A | 0E |
| 19 | 03 | 03 | 03 | 03 | 03 | 03 | 03 | 03 |
| 20 | 07 | 03 | 00 | 00 | 00 | 00 | 03 | 03 |
| 21 | 01 | 01 | 01 | 01 | -- | 01 | 01 | 01 |
| 22 | 01 | 01 | 00 | 00 | -- | 00 | 00 | 01 |
| 23 | 7F | FF | CF | CF | -- | 3F | 7F | FF |
| 24 | 01 | 01 | 01 | 01 | -- | 01 | 01 | 01 |
| 25 | 7F | FF | 37 | 37 | -- | 07 | 7F | FF |
| 26 | FF | FF | 04 | 04 | -- | 3F | FF | FF |
| 27 | 01 | 01 | 01 | 01 | -- | 01 | 01 | 01 |
| 28 | 09 | 0B | 00 | 00 | -- | 01 | 05 | 0B |
| 29 | 01 | 01 | 00 | 00 | -- | 01 | 01 | 01 |
| 30 | 01 | 01 | 00 | 00 | -- | 01 | 01 | 01 |
| 31 | BF | FF | 1C | 0C | -- | 03 | 3F | FF |
| 32 | 01 | 01 | 00 | 00 | -- | 01 | 01 | 01 |
| 33 | 05 | 06 | 00 | 00 | -- | -- | 03 | 06 |
| 34 | 06 | 0C | 0B | 0B | -- | -- | 06 | 0A |
| 35 | 00 | E6 | A0 | 00 | -- | -- | 00 | E2 |
| 36 | 01 | 01 | 03 | 03 | -- | -- | 01 | 01 |
| 37 | 07 | 7F | B3 | BB | -- | -- | 03 | 7F |
| 38 | 04 | 05 | 00 | 00 | -- | -- | 01 | 05 |
| 39 | -- | 0F | 0F | 00 | -- | -- | -- | 00 |
| 40 | -- | 7F | 56 | 00 | -- | -- | -- | 0F |
| 41 | -- | 0D | 00 | 00 | -- | -- | -- | 0D |
| 42 | -- | 03 | 01 | 01 | -- | -- | -- | -- |
| 43 | -- | 00 | 00 | -- | -- | -- | -- | -- |
| 44 | -- | 01 | -- | -- | -- | -- | -- | -- |

| run-time | original 11.2 | original 21.9 | JDBC 21.9 | this client | 9.2 | 10.2 | 11.2 | 19.3 |
|---|---|---|---|---|---|---|---|---|
| 0 | 02 | 02 | 02 | 02 | 02 | 02 | 02 | 02 |
| 1 | 01 | 01 | 01 | 01 | 01 | 01 | 01 | 01 |
| 2 | 00 | 00 | 00 | 00 | -- | 00 | 00 | 00 |
| 3 | 00 | 00 | 00 | 00 | -- | 01 | 01 | 01 |
| 4 | 18 | 18 | 00 | 00 | -- | 18 | 18 | 18 |
| 5 | 00 | 00 | 00 | 00 | -- | -- | 00 | 00 |
| 6 | 03 | 87 | 04 | 04 | -- | -- | 03 | 7F |

JDBC sets bit 4 of run-time element 6 only if values of 32767 bytes are allowed, and bit 1 if zero copy is configured.

## Compile-time capabilities

### 0 to 14: basics

| element | bit | name | meaning | source |
|---|---|---|---|---|
| 0 | number | SQL version | 6 is version 6 and later. Limits the language flag of a parse | N P |
| 1 | switch | | form in which the identifier of a distributed transaction is passed | N |
| 2 | switch | | ? Set by everyone, no use found | ? |
| 3 | switch | | tested before describing or calling remote procedures; without it an older way is taken | N |
| 4 | 1 | O3L | logon of version 7 to 9i, see [02-security](02-security.md#logon-to-9i-and-older-o3logon) | J N |
| 4 | 2 | O5L_NP | a variant of O5LOGON, going by the name with a session key that is not padded | J N |
| 4 | 4 | O4L | second logon form of 9i and older | J N |
| 4 | 8 | O5L | O5LOGON with the 11g verifier (SHA-1) | J N |
| 4 | 10 | O6L | tested in the key exchange of 11.2. No array here has it | J N |
| 4 | 20 | O7L_MR | 12c verifier (PBKDF2 and SHA-512) | J P |
| 4 | 40 | O8L_LI | long identifiers, names of up to 128 bytes | J P |
| 4 | 80 | | passwords of up to 1024 bytes, from 23ai | P |
| 5 | 1, 2, 4 | | ? 21.9 sends all three, others only 1 | ? |
| 5 | 8 | CTB_IMPLICIT_POOL | implicit connection pooling | P |
| 5 | 10 | CTB_OAUTH_MSG_ON_ERR | server sends an OAuth message when logon fails | P |
| 6 | switch | | ? Set by everyone, no use found | ? |
| 7 | number | field version | which fields calls and replies have, see [03-ttc](03-ttc.md#field-versions). If the 11.2 client claims 5 instead of 6, it fails with ORA-03146 because the server then leaves fields out | M N |
| 8 | switch | SERVER_DEFINE_CONV | the server converts columns to the type of the client's define. Cleared: other calls and replies for LOBs, XML arrives in a longer form | M N P |
| 9 | switch | DEQUEUE_WITH_SELECTOR | dequeue with a condition on message properties | P |
| 10 | switch | | versions of object types are compared; if they differ, a describe reports ORA-22337 | N |
| 11 | switch | | ? Set by everyone, no use found | ? |
| 12 | switch | | client identifier may be sent as a piggyback | N |
| 13 | switch | | creating a temporary LOB takes one more argument. Cleared: the call is refused with ORA-03137 in 19.3 and ends the connection in 11.2 | M N |
| 14 | switch | | statement is described on its own if the program asks for an attribute before executing it. JDBC and this client send 0 | N |

### 15: calls and rows, `TTC1`

| bit | name | meaning | source |
|---|---|---|---|
| 1 | EOCS | the end of a reply, STA or OER, begins with the ub4 status. Cleared: the server leaves these 4 bytes out and the original client waits for it forever | M N J |
| 2 | PBLB | ? No effect seen | J |
| 4 | FNTY | null function types and object data in the form of the original client. Cleared: 19.3 rejects the data types 58, 121 to 123, 245 and 246 in DTY, and the original client fails with ORA-03115 when it fetches a collection or `XMLTYPE`. JDBC and this client do without it | M N J |
| 8 | INRC | indicator and return code are *left out* after each value of a row. Cleared: the server adds both, 4 bytes in native form, and the client fails with ORA-03106 because it does not expect them | M N J |
| 10 | FCSC | fast character set conversion; client uses the ratios both sides computed for the sizes of converted text | N J |
| 20 | FBVC | a value that is the same as in the previous row is left out, and a bit vector tells which ones are there. Cleared: all values are sent | M N J |
| 40 | NTEC | the list of expected columns goes as an array of numbers in native form | N J |
| 80 | RSHP | ? Only 10.2 sets it | J |

### 16: calls, `OCI1`

| bit | name | meaning | source |
|---|---|---|---|
| 1 | DTME | logon and `ALTER SESSION` include the datetime settings and time zone | N J |
| 2 | NOMIP | ? | J |
| 4 | PDFC | closing cursors can wait and go as a piggyback in front of the next call | N J |
| 8 | FEXF | execute and fetch in one call | N J |
| 10 | FSAP | session attributes such as module, action and client identifier go in one common piggyback, and the end of a reply has their ub2 sequence number after the status. Cleared: the server leaves these 2 bytes out and the original client waits for them forever | M N J |
| 20 | BFLTDBL | `BINARY_FLOAT` and `BINARY_DOUBLE` | N J |
| 40 | CPSSDML | ? | J |
| 80 | APCTX | application context as a piggyback | N J |

### 17 to 22, 24: versions and distributed calls

| element | bit | name | meaning | source |
|---|---|---|---|---|
| 17 | number | TDS | version of type descriptions and object images. Below 3 the older form is used | N P |
| 18 | number | RPC_VERSION | version of calls to PL/SQL in another database. The lower one is used | N P |
| 19 | number | RPC_SIG | version of signatures of remote procedures, going by the name | P |
| 20 | 1 | | data types are negotiated by a list, as in DTY; without it the client gives up or takes a default | N |
| 20 | 2 | | ? | ? |
| 20 | 4 | | in distributed calls a `BINARY_DOUBLE` travels in another form. 11.2 client only | N |
| 21 | switch | DBF_VERSION | description of columns has additional data on object types | N P |
| 22 | switch | | used by the PL/SQL compiler for ranges of types in another database | N |
| 24 | switch | | server knows call `8B`, which switches to a "native net" connection past the normal transport. Also needs run-time 2 | N |

### 23: LOBs

| bit | name | meaning | source |
|---|---|---|---|
| 1 | UB8_SIZE | sizes and offsets have 8 bytes. Cleared: LOB calls fail, with ORA-03137 in 19.3 and ORA-00600 in 11.2 | M N J |
| 2 | ENCS | the character set of LOB text follows a rule both sides know. Cleared: 21.9 returned wrong text for a CLOB | M N J |
| 4 | DIL | data of small LOBs can be inside the locator | N J |
| 8 | TMPLOC_SZ | temporary locators have 40 bytes instead of 86 | N J |
| 10 | | ? | ? |
| 20 | ARRAY | several LOBs in one read or write call; else ORA-01010 | N |
| 40 | PRFCH | length, chunk size and first data come with the locator. Cleared: they are missing and 21.9 fails with ORA-03120 | M N J |
| 80 | 12C | LOBs made by SQL functions can be "abstract", bound to the query (`ABSTRACT_LOBS` in `V$TEMPORARY_LOBS`). Cleared: they are ordinary cached temporary LOBs, with other flags in the locator | M J |

### 25: queues and notification

| bit | name | meaning | source |
|---|---|---|---|
| 1 | PROP_DQA | array dequeue in propagation, going by the name. That is work between databases, so a client has no use for it | J |
| 2 | BUFQ | buffered messages; else ORA-25301 | N J |
| 4 | BPROP_RCV | receives propagated buffered messages, going by the name. Also between databases | J |
| 8 | ENQ_OPT | enqueuing an array of messages has another layout. Cleared in the client: it sends 22 bytes more for the same two messages, and 19.3 and 11.2 fail with ORA-00600 [kwqierow2aqe:msgtype] | M N J |
| 10 | NTFN_QPT | subscriptions have additional options | N J |
| 20 | NTFN_GRP | grouping of notifications; else ORA-24916 | N J |
| 40 | | ? | ? |
| 80 | | calls for sharded queues, from 12c; else ORA-25301 | N |

### 26: calls, `TTC2`

| bit | name | meaning | source |
|---|---|---|---|
| 1 | | national character set is sent after DTY. Cleared: the original client waits for it forever | M N |
| 2 | | ? | ? |
| 4 | ZLNP | logon returns details of database, instance and service (`AUTH_DBNAME`, `AUTH_SC_…`, `AUTH_INSTANCENAME`, …). Cleared: they are missing. The name suggests null values of length zero | M N J |
| 8 | | ? | ? |
| 10 | | notification of failures (HA events) | N |
| 20 | | more than 65535 iterations in one execute; else ORA-24381 | N |
| 40 | | sizes of columns are computed for the largest possible character size | N |
| 80 | | columns can be fetched by position in a list | N |

### 27 to 30, 32, 33, 38: types and replication

| element | bit | name | meaning | source |
|---|---|---|---|---|
| 27 | switch | UB2DTY | type numbers in DTY have two bytes. Cleared: the two sides misunderstand each other and the connection breaks (ORA-28547) | M N J |
| 28 | number | | version of logical change records (LCR) in Streams, XStream and GoldenGate. From `A` some calls for redo logs exist | N |
| 29 | switch | | ? No use found | ? |
| 30 | switch | | changes a flag of the call that changes a password | N |
| 32 | switch | | a session pool may grow by switching to another way of logging on | N |
| 33 | number | | version of XStream In: 3 attach, 4 settings of the session, 5 buffered LCRs | N |
| 38 | number | | version of XStream Out: 1 attach, 2 and 3 options, 4 capture by GoldenGate, 5 sending data | N |

### 31: calls, `OCI2`

| bit | name | meaning | source |
|---|---|---|---|
| 1 | SCTAF | scrollable cursors survive failover; else ORA-25401. The reply to a scroll then has a row number in OER, from which the client can continue. Cleared: it is 0 | M N J |
| 2 | FTHDR | ? | J |
| 4 | CQC | result cache in the client | N J |
| 8 | EDITION | editions; else ORA-38802 | N |
| 10 | SRVCP | pool of servers in the database (DRCP); else ORA-56609 | N J |
| 20 | | the first length of [DCB](08-packet-types.md#16-dcb-describe) is a ub4 instead of one byte. If it is cleared, the original client reads the columns wrongly | M N |
| 40 | | object types are looked up by full name, with version | N |
| 80 | | list of data types in DTY goes up to 655 instead of 585 for field version 5 | N |

### 34, 35: server to client

| element | bit | name | meaning | source |
|---|---|---|---|---|
| 34 | number | CLIENT_FN | highest [server piggyback](08-packet-types.md#ttc-messages) the sender understands. With 0, the server sends no session settings (NLS) at logon and none of these messages later | M P |
| 35 | 2, 4 | | ? | ? |
| 35 | 20 | OCSSYNC | settings of the session arrive with the logon. Cleared: they come only with the reply to the next statement | M J |
| 35 | 40 | | the information the client fetches to prepare failover contains one more number; without the bit the client takes it as −1 | N |
| 35 | 80 | APPCONT_AUTO | automatic application continuity | J |

### 36: XML

| bit | name | meaning | source |
|---|---|---|---|
| 1 | CSXXMLT | binary XML is understood; else the value is converted first | N J |
| 2 | LOBSTR_IMG_ONLY | XML only as a LOB or string. JDBC sets it, and the 21.9 client assumes it when the banner says that the other side is Java | N J |
| 4 | | another form of XML images, from 21c | N |

### 37: calls, `TTC3`

| bit | name | meaning | source |
|---|---|---|---|
| 1 | COLMETADATA | ? Additional description of columns, going by the name | J |
| 2 | TZVER | version of the time zone file is in DTY. Cleared: the server closes the connection | M N J |
| 4 | | ? | ? |
| 8 | LTXID | logical transaction identifiers, for transaction guard | J |
| 10 | IMPLRES | implicit results. Cleared: `DBMS_SQL.RETURN_RESULT` fails with ORA-29481 | M J |
| 20 | BIGCHUNK_CLR | [big chunks](03-ttc.md#big-chunks). Cleared: logon fails with ORA-03146 | M N J |
| 40 | | ? | ? |
| 80 | KEEP_OUT_ORDER | output values keep the order of their binds, going by the name | J |

### 39 to 45, 52 to 54: from 18c

| element | bit | name | meaning | source |
|---|---|---|---|---|
| 39 | number | DTYSESSSIGN_REC_VSN | version of session state templates and signatures; the client sends them from `F` | N J |
| 40 | 1 | | ? | ? |
| 40 | 2 | FASTRENEG | shorter repeated negotiation | J P |
| 40 | 4 | INBAND_NOTIFICATION | server announces its shutdown inside the connection | J P |
| 40 | 8 | | system change numbers with 8 bytes, if the field version is at least 8 | N |
| 40 | 10 | BIG_TZTC | ? | J |
| 40 | 20 | END_OF_RESPONSE | end of a reply is marked | N P |
| 40 | 40 | EXPL_BOUND | program marks where requests begin and end | J P |
| 41 | number | | longest SQL id, 13 | N |
| 42 | 1 | QUASI | LOB values may be sent behind a locator that belongs to no stored LOB; else ORA-24823 | N J |
| 42 | 2 | | ? | ? |
| 42 | 4 | 2GB_PREFETCH | up to 2 GB with the locator | P |
| 43 | 1 | SHRD_KEYS | keys for sharding | J |
| 44 | 1 | | returned data come with length and character set of their own | N |
| 44 | 2 | TOKEN | tokens of a pipeline | P |
| 44 | 4 | PIPELINING_SUPPORT | several calls without waiting for replies | P |
| 44 | 8 | VECTOR | type `VECTOR` | P |
| 44 | 10 | PIPELINING_BREAK | a pipeline can be interrupted | P |
| 44 | 20 | SESSIONLESS_TXNS | transactions independent of a session | P |
| 45 | 1 | TXN_PRIORITY | priority of transactions | P |
| 45 | 2 | END_USER_SEC_CTX_PIGGYBACK | security context of the end user as a piggyback | P |
| 45 | 20 | …_PIGGYBACK_HASH | the same with a hash | P |
| 52 | 1 | VECTOR_BINARY | binary vectors | P |
| 52 | 2 | VECTOR_SPARSE | sparse vectors | P |
| 54 | 4 | HA_READINESS | ? | P |

None of the servers here has elements 42 and later. What 21c and 23ai send there is unknown.

## Run-time capabilities

| element | bit | name | meaning | source |
|---|---|---|---|---|
| 0 | number | COMPAT | format of object images: 1 is that of 8.0, 2 that of 8.1 and later. With 1, the server sends descriptions of types in a longer form | M N P |
| 1 | switch | RT_TZ | time zones: DTY contains time zone data and datetimes are converted between time zones. If the two sides disagree, DTY is misread and the connection breaks (ORA-28547) | M N J |
| 2 | 1 | | "native net" connection is available, see compile-time 24. No array here has it | N |
| 3 | number | INST_TYPE | type of the instance, which programs read as attribute `OCI_ATTR_INST_TYPE`: 0 unknown, 1 database, 2 ASM and others. Clients send 0 | M N H |
| 4 | number | | byte order of the machine, as its [representation of UB2](03-ttc.md#machine-formats): `18` (24) is little-endian. If both sides have the same, rows in the server's internal format, as in replication, need no conversion. JDBC sends 0 | N |
| 5 | switch | ASM_VOL_SPRT | the instance supports ASM volumes, read as attribute `OCI_ATTR_ASM_VOL_SPRT`. No array here has it | M N H |
| 6 | 1 | ZCPY | LOB data goes past the buffers of the session (zero copy) | N J |
| 6 | 2 | | a `TIMESTAMP WITH TIME ZONE` with a *named* zone travels in local time, marked by the two lowest bits of its last byte. Without it, it travels [in UTC](04-types.md). If only one side assumes it, times are shifted or fail with ORA-01891. The server also adds `AUTH_TSTZ_ERROR_CHECK` to its reply to the logon | M N |
| 6 | 4 | 32K | VARCHAR2 and RAW up to 32767 bytes. A server has it with `MAX_STRING_SIZE = EXTENDED`. Without the server's bit, the original client binds a long text as LONG, and inserting it into two LOB columns fails with ORA-01461 | M N J |
| 6 | 8 | | statement that sets up the session also restores container and service (`CONTAINER=`, `SERVICE=`) | N |
| 6 | 10 | SESSSTATEOPS | client may send operations on the session state | N J |
| 6 | 20 | FEATURE_TRACK | client reports which features a program uses | N J |
| 6 | 40 | | session state templates as a piggyback, see compile-time 39 | N |
| 6 | 80 | | the client need not keep a checksum of the rows it fetched. Without it, it does if failover is configured, to find out whether a repeated query returns the same rows. That the server does this instead is an assumption | N |
| 12 | 1 | OPENTELEMETRY | tracing data | P |

## Still unknown

These bits are set by some side, but neither code nor measurement shows what they are for:

* 2, 5 (bits 1, 2, 4), 6, 11, 29
* 15 bits 2 (PBLB) and `80` (RSHP); 16 bits 2 (NOMIP) and `40` (CPSSDML); 20 bit 2
* 23 bit `10`; 25 bit `40`; 26 bits 2 and 8; 31 bit 2 (FTHDR); 35 bits 2 and 4
* 37 bits 1 (COLMETADATA), 4 and `40`; 40 bits 1 and `10` (BIG_TZTC); 42 bit 2

What can be said about them:

* No place was found where the original client looks at them in the server's array. The search covered 11.2 and 21.9, including indirect reads and those of several elements at once.
* Clearing them in the client's array changed no message and no result in the work listed [above](#where-this-comes-from), with 21.9 against 19.3 and 11.2 against 11.2. That does not hold for 15 bit `80`, which these clients do not set, and says little about 40 bit `10` and 42 bit 2, which 19.3 lacks too.
* The drivers JDBC, python-oracledb, node-oracledb and go-ora have no meaning for them, at most a name.

They may matter to the server in work that was not measured, between two databases, or no longer at all. This client leaves them 0 except for
5 bit 1, 6, 11 and 37 bit 1, and its tests pass that way. The code of a server would be needed to know more.

## What this client announces

A bit must not be set just because a server might like it: it changes what the server sends. `oraclient` therefore announces less than the original, in
`CLIENT_CCAPS` and `CLIENT_RCAPS` of [caps.rs](../../src/ttc/caps.rs). Before setting or clearing one, check what changes. Those that change the
format of messages, and so need matching code, are 13, 15 bits 1, 4, 8 and `20`, 16 bit `10`, 25 bit 8, 26 bit 1, 27, 31 bit `20`, 35 bit `20` and 37 bits 2 and `20`,
and of the run-time array 0, 1 and 6 bit 2. Raising 7 or 34 needs code as well.
