//! Protocol and datatype negotiation.
use super::codec::{Encoding, Read, Wire, Writer};
use crate::error::{Error, Result};

/// Database character set ids the client handles itself.
pub const AL32UTF8: u16 = 873;
pub const UTF8: u16 = 871;
pub const AL16UTF16: u16 = 2000;

/// Highest TTC field version implemented: 6 is 11.2, 7 12.1, 8 12.2, 10 18c, 12 19c, 14 20c and 16 21c.
pub const FIELD_VERSION: u8 = 16;

/// Bits of compile capability 37.
const TTC3_TZ_VERSION: u8 = 2;
const TTC3_LTXID: u8 = 8;
const TTC3_IMPLICIT_RESULTS: u8 = 0x10;
const TTC3_BIG_CHUNKS: u8 = 0x20;

/// Element 34 is the highest server piggyback understood.
/// Element 23 is about LOBs, 42 announces that values like JSON may travel without a stored LOB.
const CLIENT_CCAPS: [u8; 43] = [
    6, 1, 0, 0, 0x2a, 1, 1, FIELD_VERSION, 1, 1, 1, 1, 1, 1, 0, 41, 0x90, 3, 7, 3, 0, 1, 0, 0xcf, 1, 55, 4, 1, 0, 0, 0, 12, 0, 0, 11, 0, 3, 0x81 | TTC3_TZ_VERSION | TTC3_LTXID | TTC3_IMPLICIT_RESULTS | TTC3_BIG_CHUNKS,
    0, 0, 0, 0, 1,
];
/// Element 6, bit 2: values of 32767 bytes.
const CLIENT_RCAPS: [u8; 7] = [2, 1, 0, 0, 0, 0, 4];

/// What the server said about itself.
#[derive(Debug, Clone, Default)]
pub struct ServerCaps {
    pub banner: String,
    pub charset: u16,
    pub ncharset: u16,
    pub compile: Vec<u8>,
    pub runtime: Vec<u8>,
}

fn cap(c: &[u8], i: usize) -> u8 {
    c.get(i).copied().unwrap_or(0)
}

impl ServerCaps {
    /// Field version both sides understand.
    pub fn field_version(&self) -> u8 {
        cap(&self.compile, 7).min(FIELD_VERSION)
    }
    /// True if the server can return result sets without a bind variable.
    pub fn implicit_results(&self) -> bool {
        cap(&self.compile, 37) & TTC3_IMPLICIT_RESULTS != 0
    }
    /// True when every reply ends with an end-of-call status word.
    pub fn end_of_call_status(&self) -> bool {
        cap(&self.compile, 15) & 1 != 0
    }
}

pub fn protocol_request() -> Vec<u8> {
    let mut v = vec![1, 6, 5, 4, 3, 2, 1, 0];
    v.extend_from_slice(concat!("oraclient-rs ", env!("CARGO_PKG_VERSION"), "\0").as_bytes());
    v
}

/// Reads the protocol reply, after its message code.
pub fn read_protocol(r: &mut impl Read) -> Result<ServerCaps> {
    let v = r.u8()?;
    if !(4..=6).contains(&v) {
        return Err(Error::proto(format!("unsupported TTC protocol version {v}")));
    }
    r.u8()?;
    let banner = String::from_utf8_lossy(&r.cstr(256)?).into_owned();
    let charset = r.u16le()?;
    let _flags = r.u8()?;
    let n = r.u16le()? as usize;
    r.bytes(n * 5)?;
    let n = r.u16be()? as usize;
    let fdo = r.bytes(n)?;
    let i = 6 + cap(&fdo, 5) as usize + cap(&fdo, 6) as usize;
    let ncharset = u16::from_be_bytes([cap(&fdo, i + 3), cap(&fdo, i + 4)]);
    let n = r.u8()? as usize;
    let compile = r.bytes(n)?;
    let n = r.u8()? as usize;
    let runtime = r.bytes(n)?;
    Ok(ServerCaps { banner, charset, ncharset, compile, runtime })
}

/// Datatypes in native form: `(type, representation)`; `None` means unsupported.
fn datatypes() -> Vec<(u16, Option<(u16, u16)>)> {
    let mut v: Vec<(u16, Option<(u16, u16)>)> = Vec::with_capacity(330);
    let ranges: &[(u16, u16)] = &[
        (1, 1), (8, 8), (10, 11), (23, 33), (40, 41), (96, 96), (100, 102), (106, 106), (109, 109), (111, 115), (117, 117), (119, 120), (146, 146),
        (178, 183), (185, 190), (208, 208), (231, 231), (233, 233), (252, 252), (290, 294), (298, 313), (315, 323), (327, 329), (331, 331), (333, 346), (348, 349),
        (354, 355), (359, 359), (363, 363), (380, 391), (393, 401), (404, 407), (413, 427), (429, 433), (449, 450), (454, 463), (466, 486), (490, 496),
        (498, 502), (509, 510), (513, 514), (516, 564), (566, 605), (611, 617), (622, 653), (655, 655),
    ];
    for &(a, b) in ranges {
        v.extend((a..=b).map(|t| (t, Some((t, 1)))));
    }
    v.extend([(2, 2), (12, 12), (3, 2), (4, 2), (6, 2), (7, 2), (68, 2), (91, 2), (152, 2), (153, 2), (154, 2), (172, 2), (156, 12), (184, 12)].map(|(t, c)| (t, Some((c, 10)))));
    v.extend(
        [(5, 1), (9, 1), (94, 1), (155, 1), (15, 23), (95, 23), (39, 120), (97, 96), (104, 11), (108, 109), (110, 111), (116, 102), (195, 112), (196, 113), (197, 114), (198, 119), (232, 231), (241, 109)]
            .map(|(t, c)| (t, Some((c, 1)))),
    );
    v.extend([13, 14, 16, 17, 18, 19, 20, 21, 22, 58, 69, 70, 74, 76, 105, 118, 121, 122, 123, 136, 147, 191, 192, 209, 250, 251, 515].map(|t| (t, None)));
    v.sort_by_key(|x| x.0);
    v
}

/// Integer and pointer types, UB2 to PTRW, with their representation on a little-endian 64-bit machine.
const NATIVE_REPS: [(u16, u16); 9] = [(25, 0x18), (26, 0x19), (27, 0x0a), (28, 0x16), (29, 0x17), (30, 0x17), (31, 0x19), (32, 0x0c), (33, 0x0c)];

fn native_rep(t: u16) -> Option<u16> {
    NATIVE_REPS.iter().find(|r| r.0 == t).map(|r| r.1)
}

/// Builds the datatype negotiation request. For the native encoding, the universal one is offered as
/// the second choice.
pub fn datatype_request(s: &ServerCaps, enc: Encoding) -> Vec<u8> {
    let mut cc = CLIENT_CCAPS;
    let mut rc = CLIENT_RCAPS;
    let wide = cap(&s.compile, 27) != 0;
    if !wide {
        cc[27] = 0;
    }
    if cap(&s.runtime, 1) & 1 == 0 {
        rc[1] = 0;
    }
    if cap(&s.compile, 37) & 2 == 0 {
        cc[37] &= !2;
        rc[1] &= !1;
    }
    let mut w = Writer::new();
    w.u8(2).u16le(AL32UTF8).u16le(AL32UTF8).u8(3);
    w.u8(cc.len() as u8).raw(&cc).u8(rc.len() as u8).raw(&rc);
    if rc[1] & 1 != 0 {
        w.raw(&[0x80, 0, 0, 0, 60, 60, 0x80, 0, 0, 0, 0]);
        if cc[37] & 2 != 0 {
            w.raw(&[0; 4]);
        }
    }
    let mut put = |v: u16| {
        if wide {
            w.u16be(v);
        } else {
            w.u8(v as u8);
        }
    };
    for (t, c) in datatypes() {
        if !wide && t > 255 {
            continue;
        }
        put(t);
        if let Some((conv, rep)) = c {
            if let Some(native) = native_rep(t).filter(|_| enc == Encoding::Native) {
                put(conv);
                put(native);
            }
            put(conv);
            put(rep);
        }
        put(0);
    }
    put(0);
    w.buf
}

/// Reads the datatype reply, after its message code, and returns the encoding the server chose.
pub fn read_datatypes(r: &mut impl Read, s: &ServerCaps) -> Result<Wire> {
    if cap(&s.runtime, 1) & 1 != 0 && cap(&s.compile, 37) & 2 != 0 {
        r.bytes(15)?;
    }
    let wide = cap(&s.compile, 27) != 0;
    let mut native = 0;
    loop {
        let mut get = || if wide { r.u16be() } else { r.u8().map(u16::from) };
        let t = get()?;
        if t == 0 {
            break;
        }
        if get()? != 0 {
            let rep = get()?;
            native += (native_rep(t) == Some(rep)) as usize;
            get()?;
        }
    }
    match native {
        0 => Ok(Encoding::Universal),
        n if n == NATIVE_REPS.len() => Ok(Encoding::Native),
        _ => Err(Error::proto("the server accepts only some native integers; connect with the universal encoding")),
    }
    .map(|encoding| Wire { encoding, big_chunks: cap(&s.compile, 37) & TTC3_BIG_CHUNKS != 0 })
}

/// Builds server-side replies, for tests against a scripted server.
#[doc(hidden)]
pub fn server_protocol_reply(compile: &[u8], runtime: &[u8]) -> Vec<u8> {
    let mut w = Writer::new();
    w.u8(1).u8(6).u8(0).raw(b"x86_64/Mock 2.4.xx\0").u16le(AL32UTF8).u8(1).u16le(0);
    w.u16be(11).raw(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 7, 0xd0]);
    w.u8(compile.len() as u8).raw(compile).u8(runtime.len() as u8).raw(runtime);
    w.buf
}

#[cfg(test)]
mod tests {
    use super::super::codec::Slice;
    use super::*;

    #[test]
    fn protocol_reply() {
        let m = server_protocol_reply(&[1; 40], &[2, 1]);
        let s = read_protocol(&mut Slice(&m[1..])).unwrap();
        assert_eq!((s.charset, s.ncharset, s.field_version()), (873, 2000, 1));
        assert!(s.banner.starts_with("x86_64"));
        assert!(read_protocol(&mut Slice(&[9, 0])).is_err());
    }

    #[test]
    fn datatype_list_round_trips_through_the_reader() {
        for (c37, rc1) in [(3, 1), (0, 1), (3, 0)] {
            let mut compile = vec![1; 40];
            compile[37] = c37;
            let s = ServerCaps { compile, runtime: vec![2, rc1], ..Default::default() };
            let m = datatype_request(&s, Encoding::Universal);
            // Skip code, charsets, flags and capabilities: the rest has the shape of a reply.
            let mut r = Slice(&m[6 + 1 + CLIENT_CCAPS.len() + 1 + CLIENT_RCAPS.len()..]);
            assert_eq!(read_datatypes(&mut r, &s).unwrap().encoding, Encoding::Universal);
            assert!(r.0.is_empty());
        }
    }

    #[test]
    fn the_server_chooses_the_encoding() {
        let s = ServerCaps { compile: vec![1; 40], runtime: vec![2, 0], ..Default::default() };
        let m = datatype_request(&s, Encoding::Native);
        // UB2 with both representations.
        assert!(m.windows(12).any(|w| w == [0, 25, 0, 25, 0, 0x18, 0, 25, 0, 1, 0, 0]));
        let reply = |n: usize| {
            let mut w = Writer::new();
            for (i, (t, rep)) in NATIVE_REPS.into_iter().enumerate() {
                w.u16be(t).u16be(t).u16be(if i < n { rep } else { 1 }).u16be(0);
            }
            w.u16be(0);
            read_datatypes(&mut Slice(&w.buf), &s)
        };
        assert_eq!((reply(9).unwrap().encoding, reply(0).unwrap().encoding), (Encoding::Native, Encoding::Universal));
        assert!(reply(3).is_err());
    }

    #[test]
    fn narrow_type_ids_for_old_servers() {
        let s = ServerCaps { compile: vec![0; 20], ..Default::default() };
        let m = datatype_request(&s, Encoding::Universal);
        let list = &m[8 + CLIENT_CCAPS.len() + CLIENT_RCAPS.len()..];
        assert_eq!(&list[..4], &[1, 1, 1, 0]);
        read_datatypes(&mut Slice(list), &s).unwrap();
    }
}
