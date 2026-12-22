# 2. Security: network services and logon

## Native network encryption

This layer needs no certificates. Its key exchange is anonymous, so it protects against listeners but **not against an
active attacker in the middle**. Use TLS where that matters.

### Announcement

Bytes 32 and 33 of CONNECT: `04` = the client wants no services, `01` = available, `11` = required.

### Negotiation

Four services are negotiated in ordinary DATA packets right after ACCEPT, one message each way, then one more from the
client if keys are needed.

```text
message := DEADBEEF  ub2 total length  ub4 version (0A200100)  ub2 service count  ub1 0  service*
service := ub2 id  ub2 field count  ub4 error  field*
field   := ub2 length  ub2 type  data
```

Field types: 0 text, 1 raw, 2 ub1, 3 ub2, 4 ub4, 5 version, 6 status. All integers are fixed-size, big-endian.

The client sends, in this order:

| service | fields after the version |
|---|---|
| 4 supervisor | raw 8-byte random id; raw list `DEADBEEF 0003 00000004 0004 0001 0002 0003` |
| 1 authentication | ub2 `E0E1`; status `FCFF` (no external authentication) |
| 2 encryption | raw list of algorithm ids |
| 3 integrity | raw list of algorithm ids |

An id 0 in a list means "none". The four levels of `sqlnet.ora` are expressed by its place:

| level | list |
|---|---|
| ACCEPTED | 0, then the algorithms |
| REQUESTED | the algorithms, then 0 |
| REQUIRED | the algorithms only |
| REJECTED | 0 only |

The server answers with the chosen id as ub1 in services 2 and 3, and status `FBFF` for authentication (`FAFF` if it chose
a method). An error field of 12650 means that there is no common algorithm.

If anything was chosen, the integrity service has eight fields: version, id, ub2 exponent bits, ub2 modulus bits,
raw generator, raw modulus, raw public value of the server, raw IV. The client computes a Diffie-Hellman secret and
sends a message with service 3 and one raw field, its own public value. All numbers have the length of the modulus. The
secret, as long as the modulus, is the key material.

| encryption | id | key bytes | | checksum | id |
|---|---|---|---|---|---|
| RC4_40 | 1 | 5 | | MD5 | 1 |
| DES | 2 | 8 | | SHA1 | 3 |
| DES40 | 3 | 8 (weakened) | | | |
| RC4_256 | 6 | 32 | | | |
| RC4_56 | 8 | 7 | | SHA512 | 4 |
| RC4_128 | 10 | 16 | | SHA256 | 5 |
| 3DES112 | 11 | 16 | | SHA384 | 6 |
| 3DES168 | 12 | 24 | | | |
| AES128, 192, 256 | 15, 16, 17 | 16, 24, 32 | | | |

### Protected packets

After the two flag bytes, each DATA packet holds `encrypt(data ‖ checksum) ‖ 00`. Without encryption it is
`data ‖ checksum ‖ 00`. The last zero says that the key was not changed. Empty packets are sent as they are.

* **Stream ciphers** append one more zero byte.
* **Block ciphers** use CBC. The input is padded with zeros to the block size and one byte is appended: the number of
  padding bytes plus one. Keys are the first bytes of the secret.
* **AES** starts each packet with an IV of zeros.
* **DES and 3DES** start with IV `0123456789ABCDEF`, and the last ciphertext block is the IV of the next packet *in either
  direction*. The first operation after (re)keying fixes whether the block *encryption* or *decryption* function is used
  for both directions from then on. This looks like an old mistake that both sides share.
* **DES40** weakens the key k to `(DES[6762AEDA74EBA4A9](k') xor DES[58D21A890700C5BC](k')) and 0EFE0EFE0EFE0EFE`,
  where k' = k and FEFE…. Every re-keying weakens the current key once more.

**Checksum** = H(data ‖ next bytes of a key stream), as many bytes as H returns. For MD5 and SHA1 the key stream is RC4 with a 5-byte key. The SHA-2 family is [different](#salts-of-the-sha-2-checksums).

**RC4 keys** come from a generator: RC4 with the key `last n bytes of secret ‖ X ‖ IV`, X = `7B` for encryption and `FF`
for checksums. It encrypts an n-byte block of 15 zeros followed by blanks (`20`); the result k gives the two directions:

| | to the server | to the client |
|---|---|---|
| encryption | k | k with its last byte xor `AA` |
| checksum | k ‖ `5A` | k ‖ `B4` |

#### Salts of the SHA-2 checksums

They are part of 12c and later. Three AES-128-CBC chains, whose IV always continues from the last block they encrypted, make the salts:

1. The master has the key `first 5 bytes of the secret ‖ FF ‖ 00…` and the first 16 bytes of the negotiated IV.
2. It encrypts 32 zero bytes. The result is a key k and an IV for the two others. Their keys are k with byte 5 replaced: `5A` for the direction to the
   server, `B4` to the client.
3. The salt of a direction begins as zeros, as long as the checksum. For each packet it is encrypted by its chain; the result is the salt of this packet and
   the input for the next.

Re-keying repeats step 2 with the continued master; the salts are *not* set to zero again.

**Re-keying** happens on both sides after every break/reset. The generators continue where they were and produce new keys.
DES returns to its first IV and forgets the fixed function.

All eleven ciphers and all five checksums are verified, with errors in between.

## Logon (O5LOGON)

Two calls, 118 (session key) and 115 (logon), each with a list of key/value/flag entries. Binary values travel as
upper-case hex text.

1. The client sends the user name, mode flag 1, and `AUTH_TERMINAL`, `AUTH_PROGRAM_NM`, `AUTH_MACHINE`, `AUTH_PID`, `AUTH_SID`.
2. The server returns `AUTH_SESSKEY`, its encrypted session key, and `AUTH_VFR_DATA`, the salt. The *flag* of the latter
   is the verifier type.
3. The client decrypts the session key with the password hash, makes its own of the same length, derives the common key
   and sends `AUTH_SESSKEY` and `AUTH_PASSWORD` with the session settings, mode flags 1 and `0x100`.
4. The server returns the session properties and `AUTH_SVR_RESPONSE`. Decrypted, its bytes 16 to 31 are
   `SERVER_TO_CLIENT`. This proves that the server knows the verifier; the client must check it.

| verifier | type | password hash (AES key for the session keys) |
|---|---|---|
| 10g | 2361 | two DES-CBC passes over upper-case UTF-16BE `user ‖ password`, zero padded: the first with key `0123456789ABCDEF`, the second with the last block of the first. Last block, padded with zeros to 16 bytes |
| 11g | `B152`, `1B25` | SHA1(password ‖ salt), padded with zeros to 24 bytes |
| 12c | `4815` | first 32 bytes of SHA512(p ‖ salt), p = PBKDF2-HMAC-SHA512(password, salt ‖ `AUTH_PBKDF2_SPEEDY_KEY`, `AUTH_PBKDF2_VGEN_COUNT`, 64) |

Both session keys are encrypted with AES-CBC, IV zero, no padding. An 11g server uses 40 random bytes and eight bytes `08`
and expects the same shape from the client. If the server's key ends that way, the client's must too, otherwise the logon
fails with ORA-01017 although the password is right.

**Common key.** With S and C the decrypted keys: x = S[16..] xor C[16..]; the key is MD5(x[0..16]) for 10g, and
MD5(x[0..16]) ‖ MD5(x[16..24]), cut to 24 bytes, for 11g. With `AUTH_PBKDF2_CSK_SALT` (12c) it is
PBKDF2-HMAC-SHA512(hex(C ‖ S), salt, `AUTH_PBKDF2_SDER_COUNT`, 32), and the client also proves p in
`AUTH_PBKDF2_SPEEDY_KEY`.

**Passwords** (`AUTH_PASSWORD`, `AUTH_NEWPASSWORD`) are AES-CBC(common key, IV 0, 16 random bytes ‖ password) with PKCS#7
padding.

### Logon to 9i and older (O3LOGON)

The same two calls, but the client has no session key of its own: it sends no `AUTH_SESSKEY`, and the server returns neither `AUTH_VFR_DATA` nor
a proof. A server accepts it only from clients that announce it in [compile capability 4](03-ttc.md#setup), otherwise the first call already
ends with ORA-01017. This client announces it only to servers of field version 1 and 2, because it is weak: whoever has the 10g hash needs nothing else.

The hash is the one of the 10g verifier, 8 bytes. The length of the server's session key tells the variant.

**16 bytes (9i).** `D(secret, label)` stands for h₁ ‖ h₂, 40 bytes, with h₁ = SHA1(secret ‖ label) and h₂ = SHA1(secret ‖ h₁' ‖ label), where h₁' is
h₁ with `02` as its first byte. The cipher is 3DES-EDE-CBC with the first 24 bytes of D as key and the IV `80 20 40 04 08 02 10 01`.

* The session key is decrypted with D(hash, L₁), L₁ = `A2FBE6AD4C7D1E3D6EB0B76C97EFFF8444710284ACF13B295C0F0CB18775EF`.
* The password is encrypted with D(session key, L₂), L₂ = `F2FF9787153707760727E27FA3B1D6733F2FD152ABACC0`, padded first as follows.

The padding is random, at least 5 bytes, and makes the whole a multiple of 8 and at least 16. Its n bytes, taken from the *last* one, are paired with bytes 24, 25, … of D.
Each padding byte xor its partner has even parity, except for the first padding byte, where it is odd: so the server finds the end of the password.
Finally the first four bytes of the block change places with the last four.

**8 bytes (8i).** DES-CBC with IV zero throughout: the session key is decrypted with the hash, and the password, padded with zeros to a multiple of 8, is encrypted with
the session key. One more digit after the hex text is the number of zeros. *Not verified* with a server.

Other entries of the second call:

| key | meaning |
|---|---|
| `AUTH_ALTER_SESSION` (flag 1) | `ALTER SESSION SET NLS_LANGUAGE=… NLS_TERRITORY=…` with a final zero byte |
| `AUTH_ACL` | `8800` |
| `AUTH_INTERNALNAME`, `AUTH_EXTERNALNAME` (with a final zero byte) | name of the client's side in global transactions. 10g and older refuse those without it (ORA-02048), whatever it is. The original client leaves it to the application (`OCI_ATTR_INTERNAL_NAME`); this one sends `oraclient` |
| `PROXY_CLIENT_NAME`, `INITIAL_CLIENT_ROLE` | proxy logon |
| `AUTH_ORA_EDITION` | edition |
| `AUTH_TOKEN`, `AUTH_HEADER`, `AUTH_SIGNATURE` | see [tokens](#access-tokens) |
| `AUTH_KPPL_CONN_CLASS`, `AUTH_KPPL_PURITY` | connection class and purity for DRCP |
| `SESSION_CLIENT_CHARSET` | 873 |
| `SESSION_CLIENT_LOBATTR` | 1: rows may carry LOB lengths and contents |
| `SESSION_CLIENT_DRIVER_NAME`, `SESSION_CLIENT_VERSION` | shown in `V$SESSION_CONNECT_INFO` |

The original client also sends `AUTH_COPYRIGHT`, a legal text claiming to be Oracle's software. This client leaves it out;
the server does not ask for it.

| mode flag | meaning | | mode flag | meaning |
|---|---|---|---|---|
| 1 | logon | | `40` | SYSOPER |
| 2 | change password | | `80` | preliminary (instance not started) |
| `20` | SYSDBA | | `100` | password present |
| `1000000` | SYSBACKUP (12.1) | | `400000` | SYSASM |
| `2000000` | SYSDG (12.1) | | `8000000` | SYSRAC (12.2) |
| `4000000` | SYSKM (12.1) | | `20000000` | access token |

Useful properties returned: `AUTH_VERSION_NO` (11.2.0.1.0 is `0B200100`), `AUTH_SESSION_ID`, `AUTH_SERIAL_NUM`,
`AUTH_DBNAME`, `AUTH_SC_SERVER_HOST`, `AUTH_SC_INSTANCE_NAME`.

### Access tokens

Newer servers can trust an identity service. The client then makes a single call 115 without a session key or password, over TCPS only:

| key | value |
|---|---|
| `AUTH_TOKEN` | the token, a JWT |
| `AUTH_HEADER` | for tokens bound to a private key: `date: <HTTP date>\n(request-target): <service>\nhost: <address>:<port>` |
| `AUTH_SIGNATURE` | its RSA signature, PKCS #1 v1.5 with SHA-256, in base 64 |

*Not verified*: no server with this configuration was available, and the mode flag is not from the libraries analysed here but from public descriptions.
