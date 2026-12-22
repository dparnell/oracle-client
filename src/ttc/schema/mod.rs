//! Schema-driven encoding of native calls.
//!
//! Every call is a flat list of [`Field`]s. Scalars go inline; pointers go as a presence byte and
//! their data follows the block. In the encodings of machines it is a whole pointer instead of a byte. [`CallBuilder`] implements exactly that rule, so any function in
//! [`table`] can be issued without hand-written marshalling.
pub mod table;

use super::codec::{Wire, Writer};
use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ty {
    Chr, Num, Raw, Ub1, Ub2, Ub4, Ub8, Sb1, Sb2, Sb4, Sword, Uword, Oac,
    /// Nested structure, described by [`table::structure`].
    Struct(u16),
}

#[derive(Debug, Clone, Copy)]
pub struct Field {
    pub name: &'static str,
    pub ty: Ty,
    pub flags: u32,
    pub ver: u8,
}

impl Field {
    pub fn is_pointer(&self) -> bool {
        self.flags & 0x10 != 0
    }
    /// Pointer whose data is sent with the request.
    pub fn is_input(&self) -> bool {
        self.is_pointer() && self.flags & 0x400 != 0
    }
    /// Pointer whose data is returned in the reply.
    pub fn is_output(&self) -> bool {
        self.is_pointer() && self.flags & 0x800 != 0
    }
}

enum Arg {
    Int(i64),
    /// Pre-encoded bytes that follow the argument block.
    Data(Vec<u8>),
    /// Structure written in place within the argument block.
    Inline(Vec<u8>),
    /// Output pointer: only the presence byte is sent.
    Out,
}

/// Builds the argument block for one call. Unset fields are sent as zero or null.
pub struct CallBuilder {
    fields: &'static [Field],
    ver: u8,
    wire: Wire,
    args: Vec<Option<Arg>>,
    error: Option<String>,
}

impl CallBuilder {
    pub fn new(op: u8, ver: u8, wire: impl Into<Wire>) -> Result<Self> {
        let fields = table::call(op).ok_or_else(|| Error::proto(format!("no schema for function {op}")))?;
        Ok(Self { fields, ver, wire: wire.into(), args: fields.iter().map(|_| None).collect(), error: None })
    }

    fn set(mut self, name: &str, a: Arg) -> Self {
        match self.fields.iter().position(|f| f.name == name) {
            Some(i) if self.fields[i].is_pointer() == matches!(a, Arg::Int(_)) => {
                self.error = Some(format!("field {name}: scalar/pointer mismatch"))
            }
            Some(i) => self.args[i] = Some(a),
            None => self.error = Some(format!("unknown field {name}")),
        }
        self
    }
    /// Sets a scalar.
    pub fn int(self, name: &str, v: i64) -> Self {
        self.set(name, Arg::Int(v))
    }
    /// Sets an input pointer to already encoded data.
    pub fn data(self, name: &str, v: impl Into<Vec<u8>>) -> Self {
        self.set(name, Arg::Data(v.into()))
    }
    /// Sets a structure passed by value.
    pub fn embed(mut self, name: &str, v: Vec<u8>) -> Self {
        match self.fields.iter().position(|f| f.name == name && !f.is_pointer()) {
            Some(i) => self.args[i] = Some(Arg::Inline(v)),
            None => self.error = Some(format!("{name} is not an embedded structure")),
        }
        self
    }
    /// Requests an output pointer.
    pub fn out(self, name: &str) -> Self {
        self.set(name, Arg::Out)
    }
    /// Sets an input byte string and its length field; empty input stays null.
    pub fn text(self, ptr: &str, len: &str, v: &[u8]) -> Self {
        if v.is_empty() {
            return self;
        }
        // Character data is length-prefixed because the client announces length conversion in the
        // datatype negotiation; binary data is sent as is.
        let chr = self.fields.iter().any(|f| f.name == ptr && f.ty == Ty::Chr);
        let d = if chr { Writer::with(self.wire).clr(v).buf.clone() } else { v.to_vec() };
        self.data(ptr, d).int(len, v.len() as i64)
    }
    /// Sets an input array of UB4 values and its count field.
    pub fn ub4s(self, ptr: &str, len: &str, v: &[u32]) -> Self {
        if v.is_empty() {
            return self;
        }
        let mut w = Writer::with(self.wire);
        v.iter().for_each(|x| {
            w.ub4(*x);
        });
        self.data(ptr, w.buf).int(len, v.len() as i64)
    }

    /// Appends the encoded block and trailing data to `w`.
    pub fn encode(self, w: &mut Writer) -> Result<()> {
        if let Some(e) = self.error {
            return Err(Error::proto(e));
        }
        let live = || self.fields.iter().zip(&self.args).filter(|(f, _)| f.ver <= self.ver);
        for (f, a) in live() {
            match (f.is_pointer(), a) {
                (true, a) => {
                    w.ptr(a.is_some());
                }
                (false, Some(Arg::Inline(v))) => {
                    w.raw(v);
                }
                (false, a) => {
                    let v = if let Some(Arg::Int(v)) = a { *v } else { 0 };
                    match f.ty {
                        Ty::Ub1 => w.u8(v as u8),
                        Ty::Sb1 => w.sb1(v as i8),
                        Ty::Ub2 => w.ub2(v as u16),
                        Ty::Sb2 => w.sb2(v as i16),
                        Ty::Sb4 | Ty::Sword => w.sb4(v as i32),
                        Ty::Ub4 | Ty::Uword => w.ub4(v as u32),
                        Ty::Ub8 => w.ub8(v as u64),
                        Ty::Struct(_) if v == 0 => return Err(Error::proto(format!("structure {} is missing", f.name))),
                        t => return Err(Error::proto(format!("field {} of type {t:?} cannot be a number", f.name))),
                    };
                }
            }
        }
        for (_, a) in live() {
            if let Some(Arg::Data(d)) = a {
                w.raw(d);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::codec::Encoding;
    use super::*;

    #[test]
    fn version_call_matches_known_layout() {
        let mut w = Writer::new();
        CallBuilder::new(59, 6, Encoding::Universal).unwrap().out("vertxt").int("vertxtl", 256).out("vertxtr").out("vernump").encode(&mut w).unwrap();
        assert_eq!(w.buf, [1, 2, 1, 0, 1, 1]);
    }

    #[test]
    fn fields_newer_than_the_negotiated_version_are_omitted() {
        let len = |ver| {
            let mut w = Writer::new();
            CallBuilder::new(104, ver, Encoding::Universal).unwrap().encode(&mut w).unwrap();
            w.buf.len()
        };
        assert_eq!(len(4), len(3) + 1); // txnflg
    }

    #[test]
    fn input_data_follows_block_in_field_order() {
        let mut w = Writer::new();
        CallBuilder::new(152, 6, Encoding::Universal).unwrap().text("scsschema", "scsschemal", b"HR").encode(&mut w).unwrap();
        assert_eq!(w.buf, [1, 1, 2, 2, b'H', b'R']);
    }

    #[test]
    fn native_call_matches_the_original_client() {
        // Direct path finish, as recorded from oci.dll.
        let mut w = Writer::with(Encoding::Native);
        CallBuilder::new(130, 6, Encoding::Native).unwrap().int("dpmopopc", 2).int("dpmopcsr", 6).out("dpmopo4").out("dpmopo4l").encode(&mut w).unwrap();
        let mut want = vec![2, 0, 0, 0, 6, 0, 0, 0];
        want.extend([0; 12]);
        want.extend([0xfe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff].repeat(2));
        assert_eq!(w.buf, want);
    }

    #[test]
    fn misuse_is_reported() {
        assert!(CallBuilder::new(1, 6, Encoding::Universal).is_err());
        assert!(CallBuilder::new(59, 6, Encoding::Universal).unwrap().int("nope", 1).encode(&mut Writer::new()).is_err());
        assert!(CallBuilder::new(59, 6, Encoding::Universal).unwrap().int("vertxt", 1).encode(&mut Writer::new()).is_err());
    }

    #[test]
    fn every_schema_is_well_formed() {
        for op in 0..=255u8 {
            for f in table::call(op).unwrap_or(&[]) {
                assert!(!f.name.is_empty());
                assert!(f.ver <= 16, "{op} {}", f.name);
                if let Ty::Struct(id) = f.ty {
                    assert!(f.is_pointer() || table::structure(id).is_some(), "{op} {}", f.name);
                }
            }
        }
    }
}
