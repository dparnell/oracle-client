//! TTC primitive encodings.
//!
//! Integers and pointers have a universal representation and those of machines, see [`Encoding`]. In the
//! universal one an integer is a length byte (high bit set for negative values) followed by that many
//! big-endian magnitude bytes, and zero is the single byte `00`. In the others it has a fixed size. Client
//! and server agree on one for each type, see [`Representations`].
//! Byte strings use CLR ("chunked length raw") or DALC (integer length followed by CLR).
use crate::error::{Error, Result};

/// Longest value written as a single CLR chunk, and longest chunk of the old format.
const CLR_SHORT: usize = 64;
/// Longest chunk where chunks have a UB4 length.
const CLR_CHUNK: usize = 32767;

/// Order of the bytes of an integer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ByteOrder {
    /// Lowest byte first: x86, Alpha, Itanium with Linux or Windows.
    Little,
    /// Highest byte first: SPARC, POWER with AIX, PA-RISC, z/Architecture.
    Big,
    /// Little-endian 16-bit words, the higher one first: PDP-11.
    Middle,
}

/// How a machine lays out integers and pointers in memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Layout {
    pub order: ByteOrder,
    /// Size of a pointer in bytes: 2, 4, 8 or 16.
    pub pointer: u8,
}

impl Layout {
    /// What the original client uses on Windows and Linux.
    pub const X86_64: Layout = Layout { order: ByteOrder::Little, pointer: 8 };
}

/// Representation of integers and pointers to ask for. Whatever is asked for, the server may choose
/// the universal one instead, for all types or for some. 64-bit integers are always universal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Encoding {
    /// Variable-length integers and one-byte pointers. Works with every server.
    #[default]
    Universal,
    /// The memory format of x86-64, [`Layout::X86_64`], as asked for by the original client there.
    Native,
    /// The memory format of some other machine. A server accepts only its own.
    Fixed(Layout),
    /// The memory format of the server, whatever that is. As the result of a negotiation: a mixture.
    Any,
}

impl Encoding {
    /// Memory formats to offer, the preferred one first.
    pub(crate) fn layouts(self) -> Vec<Layout> {
        match self {
            Encoding::Universal => vec![],
            Encoding::Native => vec![Layout::X86_64],
            Encoding::Fixed(l) => vec![l],
            Encoding::Any => {
                let orders = [ByteOrder::Little, ByteOrder::Big, ByteOrder::Middle];
                [8, 4, 2, 16].into_iter().flat_map(|pointer| orders.map(|order| Layout { order, pointer })).collect()
            }
        }
    }
}

/// `universal`, `native`, `any`, or byte order and pointer size in bits such as `big-32`.
impl std::str::FromStr for Encoding {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        let bad = || Error::Config(format!("unknown encoding {s:?}"));
        Ok(match s {
            "universal" => Encoding::Universal,
            "native" => Encoding::Native,
            "any" => Encoding::Any,
            _ => {
                let (order, bits) = s.split_once('-').ok_or_else(bad)?;
                let order = match order {
                    "little" => ByteOrder::Little,
                    "big" => ByteOrder::Big,
                    "middle" => ByteOrder::Middle,
                    _ => return Err(bad()),
                };
                let pointer = match bits {
                    "16" => 2,
                    "32" => 4,
                    "64" => 8,
                    "128" => 16,
                    _ => return Err(bad()),
                };
                Encoding::Fixed(Layout { order, pointer })
            }
        })
    }
}

/// Representation of each type, as agreed for a connection. `None` is the universal one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Representations {
    /// Whether SB1 is a plain byte.
    pub sb1: bool,
    pub ub2: Option<ByteOrder>,
    pub sb2: Option<ByteOrder>,
    /// UB4 and UWORD.
    pub ub4: Option<ByteOrder>,
    /// SB4 and SWORD.
    pub sb4: Option<ByteOrder>,
    /// Size of a pointer in bytes.
    pub pointer: Option<u8>,
}

impl From<Layout> for Representations {
    fn from(l: Layout) -> Self {
        // Within a word, middle-endian is little-endian.
        let two = Some(if l.order == ByteOrder::Middle { ByteOrder::Little } else { l.order });
        let four = Some(l.order);
        Representations { sb1: true, ub2: two, sb2: two, ub4: four, sb4: four, pointer: Some(l.pointer) }
    }
}

impl Representations {
    /// The encoding all types have in common, [`Encoding::Any`] if they differ.
    pub fn encoding(&self) -> Encoding {
        if *self == Self::default() {
            return Encoding::Universal;
        }
        match (self.ub4, self.pointer) {
            (Some(order), Some(pointer)) if *self == Layout { order, pointer }.into() => match (Layout { order, pointer }) {
                Layout::X86_64 => Encoding::Native,
                l => Encoding::Fixed(l),
            },
            _ => Encoding::Any,
        }
    }
}

/// How a connection writes values: agreed during the datatype negotiation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Wire {
    pub reps: Representations,
    /// Chunks of long byte strings have a UB4 instead of a one-byte length (since 12.1).
    pub big_chunks: bool,
}

impl From<Representations> for Wire {
    fn from(reps: Representations) -> Wire {
        Wire { reps, big_chunks: false }
    }
}

/// For [`Encoding::Any`], which leaves the choice to the server, this is the universal form.
impl From<Encoding> for Wire {
    fn from(encoding: Encoding) -> Wire {
        match encoding {
            Encoding::Universal | Encoding::Any => Wire::default(),
            Encoding::Native => Representations::from(Layout::X86_64).into(),
            Encoding::Fixed(l) => Representations::from(l).into(),
        }
    }
}

fn ordered4(v: u32, o: ByteOrder) -> [u8; 4] {
    match o {
        ByteOrder::Little => v.to_le_bytes(),
        ByteOrder::Big => v.to_be_bytes(),
        ByteOrder::Middle => v.rotate_left(16).to_le_bytes(),
    }
}
/// The inverse of [`ordered4`].
fn number4(b: [u8; 4], o: ByteOrder) -> u32 {
    match o {
        ByteOrder::Little => u32::from_le_bytes(b),
        ByteOrder::Big => u32::from_be_bytes(b),
        ByteOrder::Middle => u32::from_le_bytes(b).rotate_left(16),
    }
}
fn ordered2(v: u16, o: ByteOrder) -> [u8; 2] {
    if o == ByteOrder::Big { v.to_be_bytes() } else { v.to_le_bytes() }
}

/// Builds an outgoing TTC message.
#[derive(Default, Debug, Clone)]
pub struct Writer {
    pub buf: Vec<u8>,
    wire: Wire,
}

impl Writer {
    /// Writes universal integers.
    pub fn new() -> Self {
        Self::default()
    }
    pub fn with(wire: impl Into<Wire>) -> Self {
        Writer { buf: vec![], wire: wire.into() }
    }
    pub fn wire(&self) -> Wire {
        self.wire
    }
    pub fn sb1(&mut self, v: i8) -> &mut Self {
        if self.wire.reps.sb1 { self.u8(v as u8) } else { self.sint(v as i64) }
    }
    pub fn ub2(&mut self, v: u16) -> &mut Self {
        match self.wire.reps.ub2 {
            Some(o) => self.raw(&ordered2(v, o)),
            None => self.uint(v as u64),
        }
    }
    pub fn sb2(&mut self, v: i16) -> &mut Self {
        match self.wire.reps.sb2 {
            Some(o) => self.raw(&ordered2(v as u16, o)),
            None => self.sint(v as i64),
        }
    }
    /// UB4 and UWORD.
    pub fn ub4(&mut self, v: u32) -> &mut Self {
        match self.wire.reps.ub4 {
            Some(o) => self.raw(&ordered4(v, o)),
            None => self.uint(v as u64),
        }
    }
    /// SB4 and SWORD.
    pub fn sb4(&mut self, v: i32) -> &mut Self {
        match self.wire.reps.sb4 {
            Some(o) => self.raw(&ordered4(v as u32, o)),
            None => self.sint(v as i64),
        }
    }
    /// UB8 and SB8 are always universal.
    pub fn ub8(&mut self, v: u64) -> &mut Self {
        self.uint(v)
    }
    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.buf.push(v);
        self
    }
    pub fn raw(&mut self, v: &[u8]) -> &mut Self {
        self.buf.extend_from_slice(v);
        self
    }
    pub fn u16le(&mut self, v: u16) -> &mut Self {
        self.raw(&v.to_le_bytes())
    }
    pub fn u16be(&mut self, v: u16) -> &mut Self {
        self.raw(&v.to_be_bytes())
    }
    /// Unsigned integer in universal form, whatever the encoding.
    pub fn uint(&mut self, v: u64) -> &mut Self {
        let n = (64 - v.leading_zeros() as usize).div_ceil(8);
        self.buf.push(n as u8);
        self.buf.extend_from_slice(&v.to_be_bytes()[8 - n..]);
        self
    }
    /// Signed integer in universal form, whatever the encoding.
    pub fn sint(&mut self, v: i64) -> &mut Self {
        let at = self.buf.len();
        self.uint(v.unsigned_abs());
        if v < 0 {
            self.buf[at] |= 0x80;
        }
        self
    }
    /// Pointer: only whether it is null matters.
    pub fn ptr(&mut self, present: bool) -> &mut Self {
        match (self.wire.reps.pointer, present) {
            (None, p) => self.u8(p as u8),
            // As sent by the original client, though any other bits would do.
            (Some(n), true) => self.u8(0xfe).raw(&[0xff; 15][..n.clamp(1, 16) as usize - 1]),
            (Some(n), false) => self.raw(&[0; 16][..n.clamp(1, 16) as usize]),
        }
    }
    /// CLR: length-prefixed bytes, split into chunks when long.
    pub fn clr(&mut self, v: &[u8]) -> &mut Self {
        if v.len() <= CLR_SHORT {
            self.u8(v.len() as u8).raw(v);
        } else if self.wire.big_chunks {
            self.u8(0xfe);
            for c in v.chunks(CLR_CHUNK) {
                self.ub4(c.len() as u32).raw(c);
            }
            self.ub4(0);
        } else {
            self.u8(0xfe);
            for c in v.chunks(CLR_SHORT) {
                self.u8(c.len() as u8).raw(c);
            }
            self.u8(0);
        }
        self
    }
    /// DALC: integer length, then CLR when non-empty.
    pub fn dalc(&mut self, v: &[u8]) -> &mut Self {
        self.ub4(v.len() as u32);
        if !v.is_empty() {
            self.clr(v);
        }
        self
    }
    /// Key/value/flags triple used by the authentication calls.
    pub fn key_value(&mut self, k: &[u8], v: &[u8], flags: u32) -> &mut Self {
        self.dalc(k).dalc(v).ub4(flags)
    }
    /// Entry of a keyword list: text value, binary value and number.
    pub fn keyword(&mut self, text: &[u8], binary: &[u8], key: u16) -> &mut Self {
        self.dalc(text).dalc(binary).ub2(key)
    }
}

/// Decoding primitives over any byte source.
pub trait Read {
    /// Reads exactly `out.len()` bytes.
    fn fill(&mut self, out: &mut [u8]) -> Result<()>;

    fn wire(&self) -> Wire {
        Wire::default()
    }

    fn u8(&mut self) -> Result<u8> {
        let mut b = [0];
        self.fill(&mut b)?;
        Ok(b[0])
    }
    fn bytes(&mut self, n: usize) -> Result<Vec<u8>> {
        // Guard against absurd lengths from a desynchronised stream.
        if n > 1 << 30 {
            return Err(Error::proto(format!("implausible length {n}")));
        }
        let mut v = vec![0; n];
        self.fill(&mut v)?;
        Ok(v)
    }
    fn u16le(&mut self) -> Result<u16> {
        let mut b = [0; 2];
        self.fill(&mut b)?;
        Ok(u16::from_le_bytes(b))
    }
    fn u16be(&mut self) -> Result<u16> {
        let mut b = [0; 2];
        self.fill(&mut b)?;
        Ok(u16::from_be_bytes(b))
    }
    /// Signed integer in universal form, whatever the encoding.
    fn sint(&mut self) -> Result<i64> {
        let l = self.u8()?;
        let n = (l & 0x7f) as usize;
        if n > 8 {
            return Err(Error::proto(format!("integer length {n} out of range")));
        }
        let mut b = [0; 8];
        self.fill(&mut b[8 - n..])?;
        let v = u64::from_be_bytes(b);
        Ok(if l & 0x80 != 0 { (v as i64).wrapping_neg() } else { v as i64 })
    }
    /// Integer of four or two bytes.
    fn fixed(&mut self, size: usize, o: ByteOrder) -> Result<u32> {
        if size == 4 {
            let mut b = [0; 4];
            self.fill(&mut b)?;
            Ok(number4(b, o))
        } else if o == ByteOrder::Big {
            self.u16be().map(u32::from)
        } else {
            self.u16le().map(u32::from)
        }
    }
    /// UB8 and SB8, which are always universal.
    fn ub8(&mut self) -> Result<u64> {
        Ok(self.sint()? as u64)
    }
    /// UB4 and UWORD.
    fn ub4(&mut self) -> Result<u32> {
        match self.wire().reps.ub4 {
            Some(o) => self.fixed(4, o),
            None => Ok(self.sint()? as u32),
        }
    }
    /// SB4 and SWORD.
    fn sb4(&mut self) -> Result<i32> {
        match self.wire().reps.sb4 {
            Some(o) => Ok(self.fixed(4, o)? as i32),
            None => Ok(self.sint()? as i32),
        }
    }
    fn ub2(&mut self) -> Result<u16> {
        match self.wire().reps.ub2 {
            Some(o) => Ok(self.fixed(2, o)? as u16),
            None => Ok(self.sint()? as u16),
        }
    }
    fn sb2(&mut self) -> Result<i16> {
        match self.wire().reps.sb2 {
            Some(o) => Ok(self.fixed(2, o)? as i16),
            None => Ok(self.sint()? as i16),
        }
    }
    fn sb1(&mut self) -> Result<i8> {
        if self.wire().reps.sb1 { Ok(self.u8()? as i8) } else { Ok(self.sint()? as i8) }
    }
    /// CLR value; `None` for the null markers `00` and `ff`.
    fn clr_opt(&mut self) -> Result<Option<Vec<u8>>> {
        match self.u8()? {
            0 | 0xff => Ok(None),
            0xfe => {
                let mut out = Vec::new();
                loop {
                    let n = if self.wire().big_chunks { self.ub4()? as usize } else { self.u8()? as usize };
                    if n == 0 {
                        return Ok(Some(out));
                    }
                    if n > 1 << 30 {
                        return Err(Error::proto(format!("implausible chunk length {n}")));
                    }
                    let at = out.len();
                    out.resize(at + n, 0);
                    self.fill(&mut out[at..])?;
                }
            }
            n => self.bytes(n as usize).map(Some),
        }
    }
    fn clr(&mut self) -> Result<Vec<u8>> {
        Ok(self.clr_opt()?.unwrap_or_default())
    }
    fn dalc(&mut self) -> Result<Vec<u8>> {
        if self.ub4()? == 0 {
            Ok(Vec::new())
        } else {
            self.clr()
        }
    }
    fn key_value(&mut self) -> Result<(Vec<u8>, Vec<u8>, u32)> {
        Ok((self.dalc()?, self.dalc()?, self.ub4()?))
    }
    fn keyword(&mut self) -> Result<(Vec<u8>, Vec<u8>, u16)> {
        Ok((self.dalc()?, self.dalc()?, self.ub2()?))
    }
    /// Zero-terminated text.
    fn cstr(&mut self, max: usize) -> Result<Vec<u8>> {
        let mut v = Vec::new();
        loop {
            match self.u8()? {
                0 => return Ok(v),
                b => v.push(b),
            }
            if v.len() > max {
                return Err(Error::proto("unterminated text"));
            }
        }
    }
}

/// Reader over a byte slice.
pub struct Slice<'a>(pub &'a [u8]);

impl Read for Slice<'_> {
    fn fill(&mut self, out: &mut [u8]) -> Result<()> {
        if self.0.len() < out.len() {
            return Err(Error::proto("unexpected end of data"));
        }
        let (a, b) = self.0.split_at(out.len());
        out.copy_from_slice(a);
        self.0 = b;
        Ok(())
    }
}

/// Reads another source with the given encoding.
pub struct Encoded<R>(pub R, pub Wire);

impl<R: Read> Read for Encoded<R> {
    fn fill(&mut self, out: &mut [u8]) -> Result<()> {
        self.0.fill(out)
    }
    fn wire(&self) -> Wire {
        self.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers() {
        let enc = |v| Writer::new().sint(v).buf.clone();
        assert_eq!(enc(0), [0]);
        assert_eq!(enc(5), [1, 5]);
        assert_eq!(enc(256), [2, 1, 0]);
        assert_eq!(enc(-5), [0x81, 5]);
        for v in [0, 1, -1, 255, 256, 65535, 65536, i32::MAX as i64, i64::MAX, -i64::MAX] {
            assert_eq!(Slice(&enc(v)).sint().unwrap(), v);
        }
        assert_eq!(Slice(&Writer::new().ub8(u64::MAX).buf).ub8().unwrap(), u64::MAX);
        assert!(Slice(&[9, 0]).sint().is_err());
    }

    #[test]
    fn native_integers_have_fixed_sizes() {
        let mut w = Writer::with(Encoding::Native);
        w.sb1(-127).ub2(0x1234).ub4(0x0102_0304).sb4(-2).ub8(300).ptr(true).ptr(false).dalc(b"ab").keyword(&[], &[7], 9);
        #[rustfmt::skip]
        assert_eq!(w.buf, [
            0x81, 0x34, 0x12, 4, 3, 2, 1, 0xfe, 0xff, 0xff, 0xff, 2, 1, 0x2c,
            0xfe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0, 0, 0, 0, 0,
            2, 0, 0, 0, 2, b'a', b'b', 0, 0, 0, 0, 1, 0, 0, 0, 1, 7, 9, 0,
        ]);
        let mut r = Encoded(Slice(&w.buf), Encoding::Native.into());
        assert_eq!((r.sb1().unwrap(), r.ub2().unwrap(), r.ub4().unwrap(), r.sb4().unwrap(), r.ub8().unwrap()), (-127, 0x1234, 0x0102_0304, -2, 300));
        r.bytes(16).unwrap();
        assert_eq!((r.dalc().unwrap(), r.keyword().unwrap()), (b"ab".to_vec(), (vec![], vec![7], 9)));
        assert!(r.0.0.is_empty());
    }

    #[test]
    fn every_byte_order_and_pointer_size() {
        use ByteOrder::*;
        let (two, four) = ([0x34, 0x12], [0x0d, 0x0c, 0x0b, 0x0a]);
        for (order, two, four) in [(Little, two, four), (Big, [0x12, 0x34], [0x0a, 0x0b, 0x0c, 0x0d]), (Middle, two, [0x0b, 0x0a, 0x0d, 0x0c])] {
            for pointer in [2, 4, 8, 16] {
                let e = Encoding::Fixed(Layout { order, pointer });
                let mut w = Writer::with(e);
                w.ub2(0x1234).ub4(0x0a0b_0c0d).sb1(-1).sb2(-2).sb4(-3).ub8(300);
                assert_eq!((&w.buf[..2], &w.buf[2..6]), (&two[..], &four[..]), "{e:?}");
                let mut r = Encoded(Slice(&w.buf), e.into());
                assert_eq!((r.ub2().unwrap(), r.ub4().unwrap()), (0x1234, 0x0a0b_0c0d));
                assert_eq!((r.sb1().unwrap(), r.sb2().unwrap(), r.sb4().unwrap(), r.ub8().unwrap()), (-1, -2, -3, 300));
                assert!(r.0.0.is_empty());
                let ptr = |p| Writer::with(e).ptr(p).buf.clone();
                assert_eq!((ptr(true).len(), ptr(false)), (pointer as usize, vec![0; pointer as usize]));
                assert_ne!(ptr(true), ptr(false));
            }
        }
    }

    #[test]
    fn a_mixture_treats_each_type_by_itself() {
        // A 32-bit x86 server: it has the client's integers but not its pointers.
        let mut reps = Representations::from(Layout::X86_64);
        reps.pointer = None;
        assert_eq!(reps.encoding(), Encoding::Any);
        assert_eq!(Writer::with(reps).ub4(1).ptr(true).ptr(false).buf, [1, 0, 0, 0, 1, 0]);
        let reps = Representations { ub4: Some(ByteOrder::Big), ..Default::default() };
        let mut w = Writer::with(reps);
        w.ub2(5).ub4(5).sb4(-5).sb2(-5).sb1(-5);
        assert_eq!(w.buf, [1, 5, 0, 0, 0, 5, 0x81, 5, 0x81, 5, 0x81, 5]);
        let mut r = Encoded(Slice(&w.buf), reps.into());
        assert_eq!((r.ub2().unwrap(), r.ub4().unwrap(), r.sb4().unwrap(), r.sb2().unwrap(), r.sb1().unwrap()), (5, 5, -5, -5, -5));
    }

    #[test]
    fn encodings_have_names() {
        for (s, e) in [
            ("universal", Encoding::Universal),
            ("native", Encoding::Native),
            ("any", Encoding::Any),
            ("big-64", Encoding::Fixed(Layout { order: ByteOrder::Big, pointer: 8 })),
            ("middle-16", Encoding::Fixed(Layout { order: ByteOrder::Middle, pointer: 2 })),
        ] {
            assert_eq!(s.parse::<Encoding>().unwrap(), e);
            if e != Encoding::Any {
                assert_eq!(Wire::from(e).reps.encoding(), e);
            }
        }
        for s in ["", "big", "big-48", "Native", "huge-64"] {
            assert!(s.parse::<Encoding>().is_err(), "{s}");
        }
        assert_eq!(Wire::from(Encoding::Fixed(Layout::X86_64)).reps.encoding(), Encoding::Native);
    }

    #[test]
    fn clr_chunking() {
        for n in [0usize, 1, 64, 65, 128, 1000] {
            let v: Vec<u8> = (0..n).map(|i| i as u8).collect();
            let w = Writer::new().clr(&v).buf.clone();
            assert_eq!(w[0], if n > 64 { 0xfe } else { n as u8 });
            assert_eq!(Slice(&w).clr().unwrap(), v);
            let d = Writer::new().dalc(&v).buf.clone();
            assert_eq!(Slice(&d).dalc().unwrap(), v);
        }
        assert_eq!(Slice(&[0xff]).clr_opt().unwrap(), None);
    }

    #[test]
    fn truncated_input_is_an_error() {
        assert!(Slice(&[4, 1, 2]).clr().is_err());
        assert!(Slice(&[2, 1]).ub4().is_err());
    }
}
