//! Physical and universal rowids.
use crate::error::{Error, Result};
use crate::ttc::codec::{Read, Writer};
use std::fmt;
use std::str::FromStr;

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// An extended physical rowid (18 characters in text form).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub struct Rowid {
    /// Data object number.
    pub object: u32,
    /// Relative file number.
    pub file: u16,
    pub block: u32,
    pub row: u16,
}

impl Rowid {
    pub fn is_null(&self) -> bool {
        *self == Rowid::default()
    }
    /// Reads the five wire fields.
    pub fn read(r: &mut impl Read) -> Result<Rowid> {
        let object = r.ub4()?;
        let file = r.ub2()?;
        r.u8()?;
        Ok(Rowid { object, file, block: r.ub4()?, row: r.ub2()? })
    }
    pub fn write(&self, w: &mut Writer) {
        w.ub4(self.object).ub2(self.file).u8(0).ub4(self.block).ub2(self.row);
    }
    /// Decodes the 13-byte universal rowid image of a physical rowid.
    pub fn from_urowid(b: &[u8]) -> Option<Rowid> {
        (b.len() == 13 && b[0] == 1).then(|| {
            let g = |i: usize| u32::from_be_bytes(b[i..i + 4].try_into().unwrap());
            let h = |i: usize| u16::from_be_bytes([b[i], b[i + 1]]);
            Rowid { object: g(1), file: h(5), block: g(7), row: h(11) }
        })
    }
}

impl fmt::Display for Rowid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut s = String::with_capacity(18);
        for (v, n) in [(self.object, 6), (self.file as u32, 3), (self.block, 6), (self.row as u32, 3)] {
            for i in (0..n).rev() {
                s.push(B64[(v as u64 >> (6 * i) & 63) as usize] as char);
            }
        }
        f.pad(&s)
    }
}

impl FromStr for Rowid {
    type Err = Error;
    fn from_str(s: &str) -> Result<Rowid> {
        let bad = || Error::Convert(format!("invalid rowid {s:?}"));
        let b = s.as_bytes();
        if b.len() != 18 {
            return Err(bad());
        }
        let g = |r: std::ops::Range<usize>| b[r].iter().try_fold(0u64, |a, c| B64.iter().position(|x| x == c).map(|p| a << 6 | p as u64)).ok_or_else(bad);
        let e = |_| bad();
        Ok(Rowid {
            object: g(0..6)?.try_into().map_err(e)?,
            file: g(6..9)?.try_into().map_err(e)?,
            block: g(9..15)?.try_into().map_err(e)?,
            row: g(15..18)?.try_into().map_err(e)?,
        })
    }
}

/// Text form of a universal rowid: `*` plus base64 for logical rowids.
pub fn urowid_text(b: &[u8]) -> String {
    if let Some(r) = Rowid::from_urowid(b) {
        return r.to_string();
    }
    let mut s = String::from("*");
    for c in b.get(1..).unwrap_or(&[]).chunks(3) {
        let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            s.push(B64[(v >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ttc::codec::Slice;

    #[test]
    fn text_form() {
        let r: Rowid = "AAAR3sAAEAAAACXAAA".parse().unwrap();
        assert_eq!(r, Rowid { object: 73196, file: 4, block: 151, row: 0 });
        assert_eq!(r.to_string(), "AAAR3sAAEAAAACXAAA");
        for bad in ["", "AAAR3sAAEAAAACXAA", "AAAR3sAAEAAAACXAA!", "//////////////////"] {
            assert!(bad.parse::<Rowid>().is_err(), "{bad}");
        }
    }

    #[test]
    fn wire_form() {
        let r = Rowid { object: 1, file: 2, block: 70000, row: 3 };
        let mut w = Writer::new();
        r.write(&mut w);
        assert_eq!(Rowid::read(&mut Slice(&w.buf)).unwrap(), r);
        assert_eq!(Rowid::from_urowid(&[1, 0, 0, 0, 1, 0, 2, 0, 1, 0x11, 0x70, 0, 3]), Some(r));
    }

    #[test]
    fn logical_rowid_text() {
        assert_eq!(urowid_text(&[2, 1, 0, 0]), "*AQAA");
    }
}
