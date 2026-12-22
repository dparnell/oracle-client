//! Protocol and datatype negotiation.
use super::codec::{ByteOrder, Encoding, Layout, Read, Representations, Wire, Writer};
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

/// Element 4: the logon protocols of 9i and before.
const LOGON_O3: u8 = 5;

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

/// Structures of calls and replies that only servers with one-byte type numbers (up to 9i) ask about,
/// as ranges. Newer ones use numbers from 290.
const OLD_STRUCTURES: [(u16, u16); 24] = [
    (34, 38), (42, 57), (59, 67), (71, 73), (75, 75), (77, 90), (92, 93), (98, 99), (103, 103), (107, 107), (124, 135), (137, 145), (148, 151), (157, 171),
    (173, 177), (193, 194), (198, 207), (210, 230), (234, 240), (242, 246), (253, 254), (58, 58), (121, 123), (147, 147),
];
/// Older structures to use where the server lacks the one of the first number.
const OLD_FALLBACKS: [(u16, u16); 12] =
    [(124, 66), (148, 37), (194, 37), (202, 159), (203, 160), (204, 162), (205, 163), (206, 177), (207, 34), (211, 171), (227, 107), (39, 93)];

/// Integer and pointer types.
mod ty {
    pub const UB2: u16 = 25;
    pub const UB4: u16 = 26;
    pub const SB1: u16 = 27;
    pub const SB2: u16 = 28;
    pub const SB4: u16 = 29;
    pub const SWORD: u16 = 30;
    pub const UWORD: u16 = 31;
    /// Pointer to bytes.
    pub const PTRB: u16 = 32;
    /// Pointer to words.
    pub const PTRW: u16 = 33;
}

/// Code of the representation that a type has on a machine; `None` for all but integers and pointers.
fn fixed_rep(t: u16, l: Layout) -> Option<u16> {
    let by_order = |little, big, middle| match l.order {
        ByteOrder::Little => little,
        ByteOrder::Big => big,
        ByteOrder::Middle => middle,
    };
    Some(match t {
        ty::SB1 => 10,
        ty::SB2 => by_order(22, 26, 22),
        ty::SB4 | ty::SWORD => by_order(23, 27, 30),
        ty::UB2 => by_order(24, 28, 24),
        ty::UB4 | ty::UWORD => by_order(25, 29, 31),
        ty::PTRB | ty::PTRW => match l.pointer {
            2 => 11,
            4 => 10,
            8 => 12,
            16 => 13,
            _ => return None,
        },
        _ => return None,
    })
}

/// Builds the datatype negotiation request. Fixed-size representations are offered before the universal one.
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
    }
    // Older servers know only the logon with a DES key. To newer ones it is not offered, as it is weak.
    if s.field_version() < 3 {
        cc[4] |= LOGON_O3;
    }
    let layouts = enc.layouts();
    let mut w = Writer::new();
    // Flags: multi-byte characters, and text has length bytes.
    w.u8(2).u16le(AL32UTF8).u16le(AL32UTF8).u8(3);
    w.u8(cc.len() as u8).raw(&cc).u8(rc.len() as u8).raw(&rc);
    if rc[1] & 1 != 0 {
        w.raw(&[0x80, 0, 0, 0, 60, 60, 60, 0x80, 0, 0, 0]);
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
    let mut types = datatypes();
    if !wide {
        let old = |t: u16| OLD_STRUCTURES.iter().any(|&(a, b)| (a..=b).contains(&t));
        types.retain(|x| x.0 < 256 && !old(x.0));
        types.extend((1..256).filter(|&t| old(t)).map(|t| (t, Some((t, 1)))));
        // Dates and intervals as they are in PL/SQL become those of SQL.
        for x in types.iter_mut().filter(|x| (185..=190).contains(&x.0)) {
            x.1 = Some((x.0 - 7, 1));
        }
    }
    for (t, c) in types {
        put(t);
        if let Some((conv, rep)) = c {
            let mut offered = vec![];
            for r in layouts.iter().filter_map(|&l| fixed_rep(t, l)) {
                if !offered.contains(&r) {
                    put(conv);
                    put(r);
                    offered.push(r);
                }
            }
            put(conv);
            put(rep);
            if let Some(&(_, older)) = OLD_FALLBACKS.iter().find(|x| !wide && x.0 == t) {
                put(older);
                put(1);
            }
        }
        put(0);
    }
    put(0);
    w.buf
}

/// Reads the datatype reply, after its message code, and returns what the server chose from the
/// representations offered with `enc`.
pub fn read_datatypes(r: &mut impl Read, s: &ServerCaps, enc: Encoding) -> Result<Wire> {
    if cap(&s.runtime, 1) & 1 != 0 {
        r.bytes(if cap(&s.compile, 37) & 2 != 0 { 15 } else { 11 })?;
    }
    let wide = cap(&s.compile, 27) != 0;
    let layouts = enc.layouts();
    // Per type the layout chosen, `None` for the universal form.
    let mut chosen: [Option<Layout>; 9] = [None; 9];
    loop {
        let mut get = || if wide { r.u16be() } else { r.u8().map(u16::from) };
        let t = get()?;
        if t == 0 {
            break;
        }
        // Pairs of type and representation, normally one; none if the server does not have the type.
        let (mut reps, mut any) = (None, false);
        let mut universal = false;
        let mut last = 0;
        while get()? != 0 {
            last = get()?;
            any = true;
            universal |= last == 1;
            reps = reps.or_else(|| layouts.iter().copied().find(|&l| fixed_rep(t, l) == Some(last)));
        }
        if (ty::UB2..=ty::PTRW).contains(&t) && !layouts.is_empty() {
            if any && reps.is_none() && !universal {
                return Err(Error::proto(format!("the server chose representation {last} for type {t}, which was not offered")));
            }
            chosen[(t - ty::UB2) as usize] = reps;
        }
    }
    let of = |t: u16| chosen[(t - ty::UB2) as usize];
    let same = |a: u16, b: u16| -> Result<()> {
        // Compared as if both were of type `a`: signed and unsigned have different codes.
        let rep = |t| of(t).and_then(|l| fixed_rep(a, l));
        if rep(a) == rep(b) {
            return Ok(());
        }
        Err(Error::proto(format!("the server has different representations for types {a} and {b}; connect with the universal encoding")))
    };
    // Calls and replies are written without distinguishing these. On one machine they are always the same.
    same(ty::UB2, ty::SB2)?;
    same(ty::UB4, ty::SB4)?;
    same(ty::SB4, ty::SWORD)?;
    same(ty::UB4, ty::UWORD)?;
    same(ty::PTRB, ty::PTRW)?;
    let full = |t| of(t).map(Representations::from);
    let reps = Representations {
        sb1: of(ty::SB1).is_some(),
        ub2: full(ty::UB2).and_then(|r| r.ub2),
        sb2: full(ty::SB2).and_then(|r| r.sb2),
        ub4: full(ty::UB4).and_then(|r| r.ub4),
        sb4: full(ty::SB4).and_then(|r| r.sb4),
        pointer: of(ty::PTRB).map(|l| l.pointer),
    };
    Ok(Wire { reps, big_chunks: cap(&s.compile, 37) & TTC3_BIG_CHUNKS != 0 })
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
            assert_eq!(read_datatypes(&mut r, &s, Encoding::Universal).unwrap().reps.encoding(), Encoding::Universal);
            assert!(r.0.is_empty());
        }
    }

    #[test]
    fn the_server_chooses_the_encoding() {
        let s = ServerCaps { compile: vec![1; 40], runtime: vec![2, 0], ..Default::default() };
        let m = datatype_request(&s, Encoding::Native);
        // UB2 with both representations.
        assert!(m.windows(12).any(|w| w == [0, 25, 0, 25, 0, 0x18, 0, 25, 0, 1, 0, 0]));
        // A server that has the given layout for some types.
        let reply = |enc, server: Layout, has: &dyn Fn(u16) -> bool| {
            let mut w = Writer::new();
            for t in ty::UB2..=ty::PTRW {
                w.u16be(t).u16be(t).u16be(fixed_rep(t, server).filter(|_| has(t)).unwrap_or(1)).u16be(0);
            }
            w.u16be(0);
            read_datatypes(&mut Slice(&w.buf), &s, enc).map(|w| w.reps)
        };
        let x86 = Layout::X86_64;
        let agreed = |enc, server, has: &dyn Fn(u16) -> bool| reply(enc, server, has).unwrap().encoding();
        assert_eq!(agreed(Encoding::Native, x86, &|_| true), Encoding::Native);
        assert_eq!(agreed(Encoding::Native, x86, &|_| false), Encoding::Universal);
        // Integers in common, but not pointers.
        let r = reply(Encoding::Native, x86, &|t| t < ty::PTRB).unwrap();
        assert_eq!(r, Representations { pointer: None, ..x86.into() });
        // Not offered.
        let sparc = Layout { order: ByteOrder::Big, pointer: 8 };
        assert!(reply(Encoding::Native, sparc, &|_| true).is_err());
        // Two bytes in common, but not four.
        let r = reply(Encoding::Native, x86, &|t| [ty::UB2, ty::SB2].contains(&t)).unwrap();
        assert_eq!(r, Representations { ub2: Some(ByteOrder::Little), sb2: Some(ByteOrder::Little), ..Default::default() });
        // SWORD differs from SB4, signed from unsigned.
        for odd in [ty::SWORD, ty::UWORD, ty::SB2, ty::SB4, ty::PTRW] {
            assert!(reply(Encoding::Native, x86, &|t| t != odd).is_err(), "{odd}");
        }
        for l in Encoding::Any.layouts() {
            for enc in [Encoding::Any, Encoding::Fixed(l)] {
                assert_eq!(reply(enc, l, &|_| true).unwrap(), l.into(), "{l:?}");
            }
        }
    }

    #[test]
    fn all_layouts_are_offered_once() {
        let s = ServerCaps { compile: vec![1; 40], runtime: vec![2, 0], ..Default::default() };
        let m = datatype_request(&s, Encoding::Any);
        for (t, reps) in [(25, &[24, 28, 1][..]), (26, &[25, 29, 31, 1]), (27, &[10, 1]), (28, &[22, 26, 1]), (30, &[23, 27, 30, 1]), (33, &[12, 10, 11, 13, 1])] {
            let mut want = vec![0, t];
            reps.iter().for_each(|&r| want.extend([0, t, 0, r]));
            want.extend([0, 0]);
            assert!(m.windows(want.len()).any(|w| w == want), "type {t}");
        }
        // Read as a reply, the list means the first choice.
        assert_eq!(read_datatypes(&mut Slice(&m[6 + 1 + CLIENT_CCAPS.len() + 1 + CLIENT_RCAPS.len()..]), &s, Encoding::Any).unwrap().reps.encoding(), Encoding::Native);
    }

    #[test]
    fn narrow_type_ids_for_old_servers() {
        let s = ServerCaps { compile: vec![0; 20], ..Default::default() };
        let m = datatype_request(&s, Encoding::Universal);
        let list = &m[8 + CLIENT_CCAPS.len() + CLIENT_RCAPS.len()..];
        assert_eq!(&list[..4], &[1, 1, 1, 0]);
        read_datatypes(&mut Slice(list), &s, Encoding::Universal).unwrap();
        // The structures of 9i, some with an older one as second choice.
        for want in [&[34, 34, 1, 0][..], &[124, 124, 1, 66, 1, 0], &[37, 37, 1, 0], &[185, 178, 1, 0]] {
            assert!(list.windows(want.len()).any(|w| w == want), "{want:?}");
        }
        // Its logon is only announced to servers that have no other.
        let caps = |field_version: u8| {
            let mut compile = vec![1; 40];
            compile[7] = field_version;
            datatype_request(&ServerCaps { compile, ..Default::default() }, Encoding::Universal)[7 + 4]
        };
        assert_eq!(caps(2), caps(4) | LOGON_O3);
        assert_ne!(caps(2), caps(4));
    }
}
