# 1. Transport: TNS packets

Everything here was observed on the wire or read from the 11.2 and 21.9 client libraries. "Verified" means that this
client does it successfully against Oracle 11.2.0.1 or 19.3. See [the end of this page](#how-this-was-established) for the
sources, and [07-status](07-status.md) for what could not be verified.

Oracle Net carries a byte stream over TCP (or TLS over TCP) in packets. All header integers are big-endian.

| offset | size | meaning |
|---|---|---|
| 0 | 2 | total packet length, header included. **From version 315 on 4 bytes**, once the session is accepted |
| 2 | 2 | packet checksum, 0; part of the length from version 315 on |
| 4 | 1 | packet type |
| 5 | 1 | flags |
| 6 | 2 | header checksum, 0 |
| 8 | … | body |

Every type, including those that are rare or unused, is described in [08-packet-types](08-packet-types.md).

| type | name | use |
|---|---|---|
| 1 | CONNECT | client's request |
| 2 | ACCEPT | session established |
| 4 | REFUSE | refused; the text holds `(ERR=nnnnn)` |
| 5 | REDIRECT | connect to another address |
| 6 | DATA | payload |
| 11 | RESEND | send CONNECT again |
| 12 | MARKER | break and reset |

## CONNECT

| offset | size | meaning | value sent |
|---|---|---|---|
| 8 | 2 | version | 318 |
| 10 | 2 | lowest compatible version | 300 |
| 12 | 2 | service options | `0x0401`, see [interrupts](#breaks-and-interrupts) |
| 14 | 2 | session data unit (SDU) | 8192, or `SDU` from the descriptor, at most 65535 |
| 16 | 2 | transport data unit | 32767 |
| 18 | 2 | line turnaround characteristics | `0x4f98` |
| 20 | 2 | line turnaround value | 0 |
| 22 | 2 | byte order probe: the number 1 | 1 |
| 24 | 2 | length of the connect data | |
| 26 | 2 | offset of the connect data | 74 |
| 28 | 4 | largest connect data the client can receive | 0 |
| 32 | 2 | security services flags, the same byte twice | see [02-security](02-security.md) |
| 34 | 24 | zero | |
| 58 | 4 | SDU without the limit of 65535 | |
| 62 | 4 | TDU, likewise | 2097152 |
| 66 | 8 | zero | |
| 74 | … | connect data | |

An 11.2 client sends version 314, no fields after offset 58, and its data from there. Servers of either age accept both forms.

The connect data is the descriptor with the client's identification added:

```text
(DESCRIPTION=(CONNECT_DATA=(SERVICE_NAME=orcl)(CID=(PROGRAM=app.exe)(HOST=pc)(USER=me)))(ADDRESS=(PROTOCOL=tcp)(HOST=db)(PORT=1521)))
```

A 21c client adds `(CONNECTION_ID=…)` to `CONNECT_DATA`: 16 random bytes in base 64, preceded by the text of `CONNECTION_ID_PREFIX`, if any.
Both sides write it to their traces, which is its only purpose.

Data longer than 230 bytes does not fit in the CONNECT packet. The packet then ends at offset 74, still announcing the
length, and the text follows in a DATA packet.

## Replies

**RESEND** has no body. The client sends CONNECT again on the same socket. This is normal: the listener does it when it
hands the socket to a new server process. If the connection uses TLS and the packet's flag byte has bit 8 set, the new
process expects its own TLS handshake on the same socket first.

**REDIRECT** holds a two-byte length and an address, either in the packet or in a DATA packet that follows. The client
connects there with packet flag 4 set in its CONNECT. If the text contains a zero byte, the connect data to use there
instead of the original follows it.

**REFUSE** has two reason bytes, a two-byte length and the text. `ERR` becomes the ORA-/TNS- number, for example 12514 for
an unknown service.

**ACCEPT**

| offset | size | meaning |
|---|---|---|
| 8 | 2 | version chosen |
| 10 | 2 | service options accepted |
| 12 | 2 | SDU |
| 14 | 2 | TDU |
| 16 | 2 | the server's byte order probe |
| 18 | 2 | data length |
| 20 | 2 | data offset |
| 22 | 1 | bit 4: no security services |
| 23 | 1 | bit 8: no security services |
| 32 | 4 | SDU, from version 315 on; replaces the one at 12 |
| 36 | 4 | TDU, likewise |

ACCEPT itself still has a two-byte length. All packets after it, in both directions, have four bytes if the version is 315 or more. 19c chooses
318, 11.2.0.1 314.

Unless one of those last two bits is set, or the client declined, the [security negotiation](02-security.md) follows.

## DATA

The body starts with two flag bytes. `0x0040` in an otherwise empty packet is end of file: the peer closes the session.
The payload of consecutive packets forms one stream; message boundaries have nothing to do with packet boundaries. No
packet may exceed the SDU.

## Breaks and interrupts

A MARKER body is `01 00 n`, with n = 1 break, 2 reset, 3 interrupt.

**The server reports an error while the client sends or reads.** The server sends marker 1, then marker 2. The client
throws away what it has buffered, sends marker 2 and reads on: the next DATA packet starts the error reply.

**The client cancels a call.** The client sends marker 3 while the call runs. The server answers with marker 2 *only*. The
client replies with marker 2 and must not wait for another one. The reply then carries ORA-01013.

A server process that computes looks for markers now and then. One that sleeps, as in `DBMS_LOCK.SLEEP`, does not look
until it wakes up. TCP urgent data solves this: if both sides set option `0x0400` in CONNECT and ACCEPT, the client sends
the single urgent byte `!` before marker 3. Verified: with it a sleeping call ends at once, without it only when the
sleep is over. The native Windows client does not set the option, so it has to wait. The 19.3 server here does not accept it, so
there everybody waits. Servers on Windows have no urgent data either. 10.2 declines the option, but 9.2 accepts it and then notices no interrupt at all. This client recognises such a server
by `WIN` in the banner of its PRO message and connects again without the option.

After every reset both sides restart their encryption keys, see [02-security](02-security.md). Markers themselves are
never encrypted.

## TLS

With `PROTOCOL=tcps` the socket starts with a TLS handshake and everything above runs inside it. Urgent data is not
available. `(SECURITY=(SSL_SERVER_CERT_DN="..."))` names the expected certificate subject.

## Proxy

An address with `(HTTPS_PROXY=host)(HTTPS_PROXY_PORT=port)` is reached through an HTTP proxy: the client sends `CONNECT host:port HTTP/1.1` with a
`Host` header there and goes on as usual after a `2xx` answer. Meant for TCPS, but it does not depend on it.

## How this was established

* Packets of the original `oci.dll`/`oraociei11.dll` (11.2.0.4, Windows) and `oraociei21.dll` (21.9), recorded through a TCP proxy and compared
  with those of this client.
* Static analysis of the libraries with Ghidra, above all the tables that describe every call ([05](05-native-call-schema.md)).
* The bytecode of `ojdbc6.jar` and `ojdbc8.jar` (21.9) as a second, independent description of the common part.
* Experiments with live 9.2.0.1, 10.2.0.1, 11.2.0.1 and 19.3 servers.

None of Oracle's code is reproduced in this project.
