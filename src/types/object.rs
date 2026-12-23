//! User-defined types: objects, collections and opaque types, and their linearised image.
use super::datetime::ZoneRules;
use super::value::{localize, scalar_value, scalar_wire, Charsets, FromValue, SqlType, Value, Xml};
use crate::connection::Connection;
use crate::error::{Error, Result};
use crate::lob::Lob;
use std::sync::Arc;

const LONG_LENGTH: u8 = 254;
const ATOMIC_NULL: u8 = 253;
const EMBEDDED_NULL: u8 = 252;
const NULL: u8 = 255;
const MAX_SHORT: usize = 245;

const F_VERSION81: u8 = 0x80;
const F_DEGENERATE: u8 = 0x10;
const F_COLLECTION: u8 = 0x08;
const F_NO_PREFIX: u8 = 0x04;
/// Collection flag: every element is preceded by its index.
const C_INDEXED: u8 = 0x10;

// Flags of XML.
const X_LOCATOR: u32 = 0x1;
const X_TEXT: u32 = 0x4;
const X_GENERATED: u32 = 0x400;
const X_HEADER: u32 = 0x1000;
/// Items of an XQuery sequence have four more bytes.
const X_SEQUENCE: u32 = 0x10_0000;

/// One attribute of an object type.
#[derive(Debug, Clone, PartialEq)]
pub struct Attribute {
    pub name: String,
    pub ty: SqlType,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TypeKind {
    Object(Vec<Attribute>),
    /// Nested table or VARRAY (with its limit).
    Collection { element: SqlType, limit: Option<u32> },
    XmlType,
    /// `SYS.ANYDATA`: one value of any type.
    AnyData,
    /// Any other opaque type; values keep their raw image.
    Opaque,
}

/// Description of a named type.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectType {
    pub schema: String,
    pub name: String,
    /// 16-byte type identifier.
    pub oid: Vec<u8>,
    pub version: u16,
    pub kind: TypeKind,
}

impl ObjectType {
    pub fn full_name(&self) -> String {
        format!("{}.{}", self.schema, self.name)
    }
    /// Creates an object with every attribute NULL, or an empty collection.
    pub fn new_object(self: &Arc<Self>) -> Object {
        let values = match &self.kind {
            TypeKind::Object(a) => vec![Value::Null; a.len()],
            _ => vec![],
        };
        Object { ty: self.clone(), values }
    }
    /// Creates an object from attribute values or collection elements.
    pub fn with_values(self: &Arc<Self>, values: Vec<Value>) -> Result<Object> {
        match &self.kind {
            TypeKind::Object(a) if a.len() != values.len() => Err(Error::Usage(format!("{} has {} attributes, got {}", self.full_name(), a.len(), values.len()))),
            TypeKind::Collection { limit: Some(l), .. } if values.len() > *l as usize => Err(Error::Usage(format!("{} holds at most {l} elements", self.full_name()))),
            _ => Ok(Object { ty: self.clone(), values }),
        }
    }
}

/// An instance of a named type.
#[derive(Debug, Clone, PartialEq)]
pub struct Object {
    ty: Arc<ObjectType>,
    values: Vec<Value>,
}

impl Object {
    pub fn object_type(&self) -> &Arc<ObjectType> {
        &self.ty
    }
    /// Attribute values in declaration order, or collection elements.
    pub fn values(&self) -> &[Value] {
        &self.values
    }
    pub fn into_values(self) -> Vec<Value> {
        self.values
    }
    fn index(&self, name: &str) -> Result<usize> {
        match &self.ty.kind {
            TypeKind::Object(a) => a.iter().position(|a| a.name.eq_ignore_ascii_case(name)).ok_or_else(|| Error::Usage(format!("{} has no attribute {name}", self.ty.full_name()))),
            _ => Err(Error::Usage(format!("{} is not an object type", self.ty.full_name()))),
        }
    }
    pub fn get<T: FromValue>(&self, attribute: &str) -> Result<T> {
        self.values[self.index(attribute)?].get()
    }
    pub fn set(&mut self, attribute: &str, v: impl Into<Value>) -> Result<()> {
        let i = self.index(attribute)?;
        self.values[i] = v.into();
        Ok(())
    }
    /// Appends a collection element.
    pub fn push(&mut self, v: impl Into<Value>) -> Result<()> {
        match &self.ty.kind {
            TypeKind::Collection { limit, .. } if limit.is_some_and(|l| self.values.len() >= l as usize) => Err(Error::Usage("VARRAY limit reached".into())),
            TypeKind::Collection { .. } => {
                self.values.push(v.into());
                Ok(())
            }
            _ => Err(Error::Usage(format!("{} is not a collection", self.ty.full_name()))),
        }
    }

    /// Encodes the linearised image sent to the server.
    pub(crate) fn image(&self, cs: Charsets) -> Result<Vec<u8>> {
        let mut out = vec![];
        write_image(&mut out, self, cs)?;
        Ok(out)
    }

    /// Decodes an image received from the server.
    pub(crate) fn from_image(conn: Option<&Connection>, ty: &Arc<ObjectType>, image: &[u8], charsets: Charsets) -> Result<Object> {
        Reader { b: image, conn, charsets }.image(ty)
    }

    /// XML and ANYDATA arrive in an object wrapper of no interest to callers: unwrap the content.
    pub(crate) fn into_plain(mut self) -> Value {
        if matches!(self.ty.kind, TypeKind::XmlType | TypeKind::AnyData) { self.values.pop().unwrap_or(Value::Null) } else { Value::Object(self) }
    }
}

fn write_length(out: &mut Vec<u8>, n: usize) {
    if n <= MAX_SHORT {
        out.push(n as u8);
    } else {
        out.push(LONG_LENGTH);
        out.extend_from_slice(&(n as u32).to_be_bytes());
    }
}

fn write_image(out: &mut Vec<u8>, o: &Object, cs: Charsets) -> Result<()> {
    let start = out.len();
    let collection = matches!(o.ty.kind, TypeKind::Collection { .. });
    out.extend_from_slice(&[F_VERSION81 | if collection { F_COLLECTION } else { F_NO_PREFIX }, 1, LONG_LENGTH, 0, 0, 0, 0]);
    match &o.ty.kind {
        TypeKind::Object(_) => write_attributes(out, o, cs, 0)?,
        TypeKind::Collection { element, .. } => {
            out.extend_from_slice(&[1, 1, 0]); // prefix: inline collection; no element flags
            write_length(out, o.values.len());
            for v in &o.values {
                match v {
                    // Unlike attributes, object elements are complete images.
                    Value::Object(e) if is_struct(element) => {
                        let b = e.image(cs)?;
                        write_length(out, b.len());
                        out.extend_from_slice(&b);
                    }
                    Value::Null => out.push(NULL),
                    _ => write_member(out, v, element, cs)?,
                }
            }
        }
        TypeKind::XmlType => {
            let content = match o.values.first() {
                Some(Value::Xml(x)) => &x.content,
                other => other.unwrap_or(&Value::Null),
            };
            let (flag, b) = match content {
                Value::Null => (X_TEXT, vec![]),
                Value::Lob(l) => (X_LOCATOR, l.locator()),
                text => (X_TEXT, crate::ttc::charset::encode_text(&String::from_value(text)?, cs.0)?),
            };
            out.push(1);
            out.extend_from_slice(&flag.to_be_bytes());
            out.extend_from_slice(&b);
        }
        TypeKind::AnyData => {
            out.truncate(start);
            return write_any(out, o.values.first().unwrap_or(&Value::Null), cs);
        }
        TypeKind::Opaque => match o.values.first() {
            Some(Value::Bytes(b)) => {
                out.truncate(start);
                out.extend_from_slice(b);
                return Ok(());
            }
            _ => return Err(Error::Usage(format!("{} needs a raw image", o.ty.full_name()))),
        },
    }
    let n = (out.len() - start) as u32;
    out[start + 3..start + 7].copy_from_slice(&n.to_be_bytes());
    Ok(())
}

/// Type codes used inside ANYDATA. Unlike everywhere else, national types have codes of their own.
const ANY_CODES: &[(u16, SqlType)] = &[
    (2, SqlType::Number),
    (9, SqlType::Varchar),
    (12, SqlType::Date),
    (95, SqlType::Raw),
    (96, SqlType::Char),
    (100, SqlType::BinaryFloat),
    (101, SqlType::BinaryDouble),
    (112, SqlType::Clob),
    (113, SqlType::Blob),
    (114, SqlType::Bfile),
    (187, SqlType::Timestamp),
    (188, SqlType::TimestampTz),
    (189, SqlType::IntervalYM),
    (190, SqlType::IntervalDS),
    (232, SqlType::TimestampLtz),
    (286, SqlType::NChar),
    (287, SqlType::NVarchar),
    (288, SqlType::NClob),
];
/// ANYDATA flags: the content is a predefined type, or a named type identified by its OID.
const ANY_SCALAR: u8 = 2;
const ANY_NAMED: u8 = 4;

fn write_any(out: &mut Vec<u8>, v: &Value, cs: Charsets) -> Result<()> {
    let mut b = vec![1, 1, 2];
    let data = match v {
        Value::Object(o) => {
            b.push(ANY_NAMED);
            let code: u16 = match o.ty.kind {
                TypeKind::Object(_) => 108,
                TypeKind::Collection { .. } => 122,
                _ => 58,
            };
            b.extend_from_slice(&code.to_be_bytes());
            b.extend_from_slice(&o.ty.oid);
            b.extend_from_slice(&o.ty.version.to_be_bytes());
            Some(o.image(cs)?)
        }
        v => {
            let ty = v.sql_type();
            let code = ANY_CODES.iter().find(|c| c.1 == ty).ok_or_else(|| Error::Convert(format!("{ty:?} cannot be stored in ANYDATA")))?.0;
            b.push(ANY_SCALAR);
            b.extend_from_slice(&code.to_be_bytes());
            match v {
                Value::Null => None,
                Value::Lob(l) => Some(l.locator()),
                _ => Some(scalar_wire(v, &ty, cs)?),
            }
        }
    };
    match data {
        None => b.push(1),
        Some(d) => {
            b.push(0);
            b.extend_from_slice(&(d.len() as u32).to_be_bytes());
            b.extend_from_slice(&d);
        }
    }
    out.extend_from_slice(&[F_VERSION81 | F_NO_PREFIX | 1, 1]);
    let whole = b.len() + 3;
    if whole <= MAX_SHORT {
        out.push(whole as u8);
    } else {
        out.push(LONG_LENGTH);
        out.extend_from_slice(&(whole as u32 + 4).to_be_bytes());
    }
    out.extend_from_slice(&b);
    Ok(())
}

fn is_struct(t: &SqlType) -> bool {
    matches!(t, SqlType::Object(t) if matches!(t.kind, TypeKind::Object(_)))
}

fn write_attributes(out: &mut Vec<u8>, o: &Object, cs: Charsets, depth: u8) -> Result<()> {
    let TypeKind::Object(attrs) = &o.ty.kind else { return Err(Error::Usage("not an object".into())) };
    for (i, (a, v)) in attrs.iter().zip(&o.values).enumerate() {
        match v {
            // A null leading sub-object would be mistaken for a null parent, so it is marked with
            // the nesting depth instead.
            Value::Null if i == 0 && depth > 0 && is_struct(&a.ty) => out.extend_from_slice(&[EMBEDDED_NULL, depth]),
            Value::Object(c) if i == 0 && is_struct(&a.ty) => write_attributes(out, c, cs, depth + 1)?,
            _ => write_member(out, v, &a.ty, cs)?,
        }
    }
    Ok(())
}

fn write_member(out: &mut Vec<u8>, v: &Value, ty: &SqlType, cs: Charsets) -> Result<()> {
    let b = match (v, ty) {
        (Value::Null, t) => {
            out.push(if is_struct(t) { ATOMIC_NULL } else { NULL });
            return Ok(());
        }
        (Value::Object(o), t) if is_struct(t) => return write_attributes(out, o, cs, 1),
        (Value::Object(o), _) => o.image(cs)?,
        (Value::Lob(l), _) => l.locator(),
        (Value::Text(_) | Value::Xml(_), SqlType::Object(t)) if t.kind == TypeKind::XmlType => t.with_values(vec![v.clone()])?.image(cs)?,
        (v, t) => scalar_wire(v, t, cs)?,
    };
    write_length(out, b.len());
    out.extend_from_slice(&b);
    Ok(())
}

struct Reader<'a> {
    b: &'a [u8],
    conn: Option<&'a Connection>,
    /// Implicit and national character sets of the image.
    charsets: Charsets<'a>,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&[u8]> {
        if n > self.b.len() {
            return Err(Error::proto("truncated object image"));
        }
        let (a, b) = self.b.split_at(n);
        self.b = b;
        Ok(a)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn rest_of_length(&mut self, first: u8) -> Result<usize> {
        match first {
            LONG_LENGTH => Ok(self.u32()? as usize),
            n if n as usize <= MAX_SHORT => Ok(n as usize),
            n => Err(Error::proto(format!("bad length byte {n:#x} in object image"))),
        }
    }
    fn length(&mut self) -> Result<usize> {
        let f = self.u8()?;
        self.rest_of_length(f)
    }

    fn image(&mut self, ty: &Arc<ObjectType>) -> Result<Object> {
        let whole = self.b;
        let flags = self.u8()?;
        if flags & F_VERSION81 == 0 {
            return Err(Error::proto("unsupported object image format"));
        }
        self.u8()?;
        self.length()?;
        let mut prefix = vec![];
        if flags & F_NO_PREFIX == 0 {
            let n = self.length()?;
            prefix = self.take(n)?.to_vec();
        }
        let values = match &ty.kind {
            TypeKind::Object(attrs) => {
                let mut v = Vec::with_capacity(attrs.len());
                for a in attrs {
                    let lead = self.u8()?;
                    v.push(self.member(&a.ty, lead)?);
                }
                v
            }
            TypeKind::Collection { element, .. } => {
                if flags & F_DEGENERATE != 0 || prefix.first().is_some_and(|p| p & 1 == 0) {
                    return Err(Error::Convert("collection is stored out of line; select it with TABLE()".into()));
                }
                let cflags = self.u8()?;
                let n = self.length()?;
                let mut v = Vec::with_capacity(n.min(1 << 16));
                for _ in 0..n {
                    if cflags & C_INDEXED != 0 {
                        self.u32()?;
                    }
                    let lead = self.u8()?;
                    v.push(match element {
                        SqlType::Object(_) if lead == NULL => Value::Null,
                        SqlType::Object(t) => {
                            let n = self.rest_of_length(lead)?;
                            let b = self.take(n)?.to_vec();
                            Reader { b: &b, conn: self.conn, charsets: self.charsets }.image(t)?.into_plain()
                        }
                        _ => self.member(element, lead)?,
                    });
                }
                v
            }
            TypeKind::XmlType => {
                self.u8()?;
                let f = self.u32()?;
                // Results of XMLPARSE have a header: a magic number, a version, and the length of all of it.
                if f & X_HEADER != 0 {
                    let start = self.take(8)?;
                    let n = u16::from_be_bytes([start[6], start[7]]);
                    self.take(usize::from(n).saturating_sub(8))?;
                }
                if f & X_SEQUENCE != 0 {
                    self.take(4)?;
                }
                let content = if f & X_TEXT != 0 {
                    Value::Text(crate::ttc::charset::decode_text(self.b, self.charsets.0))
                } else if f & X_LOCATOR != 0 {
                    self.lob(112, 1, self.b.to_vec())
                } else {
                    Value::Bytes(whole.to_vec())
                };
                vec![Value::Xml(Box::new(Xml { content, generated: f & X_GENERATED != 0 }))]
            }
            TypeKind::AnyData => vec![self.any()?],
            TypeKind::Opaque => vec![Value::Bytes(whole.to_vec())],
        };
        Ok(Object { ty: ty.clone(), values })
    }

    fn any(&mut self) -> Result<Value> {
        self.take(3)?;
        let named = self.u8()? == ANY_NAMED;
        let code = u16::from_be_bytes(self.take(2)?.try_into().unwrap());
        let oid = if named { Some(self.take(18)?[..16].to_vec()) } else { None };
        if self.u8()? != 0 {
            return Ok(Value::Null);
        }
        let n = self.u32()? as usize;
        let b = self.take(n)?.to_vec();
        if let Some(oid) = oid {
            let c = self.conn.ok_or_else(|| Error::Convert("a connection is needed to decode this ANYDATA".into()))?;
            let t = c.object_type_by_oid(&oid)?;
            return Ok(Reader { b: &b, conn: self.conn, charsets: self.charsets }.image(&t)?.into_plain());
        }
        let Some((_, ty)) = ANY_CODES.iter().find(|c| c.0 == code) else {
            return Err(Error::Convert(format!("ANYDATA with type code {code} is not supported")));
        };
        let (dty, form) = ty.code();
        if ty.is_lob() {
            return Ok(self.lob(dty, form, b));
        }
        Ok(localize(scalar_value(b, dty, if form == 2 { self.charsets.1 } else { self.charsets.0 })?, dty, self.zone(dty)?))
    }

    fn lob(&self, dty: u8, form: u8, locator: Vec<u8>) -> Value {
        self.conn.map_or_else(|| Value::Bytes(locator.clone()), |c| Value::Lob(Lob::from_locator(c, dty, form, locator.clone())))
    }

    /// Reads one attribute or element whose first byte is `lead`.
    fn member(&mut self, ty: &SqlType, lead: u8) -> Result<Value> {
        if is_struct(ty) {
            let depth = if lead == EMBEDDED_NULL { self.u8()? } else { 0 };
            return self.structure(ty, lead, depth);
        }
        if lead == NULL || lead == ATOMIC_NULL {
            return Ok(Value::Null);
        }
        let n = self.rest_of_length(lead)?;
        let b = self.take(n)?.to_vec();
        let (dty, form) = ty.code();
        Ok(match ty {
            SqlType::Object(t) => {
                Reader { b: &b, conn: self.conn, charsets: self.charsets }.image(t)?.into_plain()
            }
            t if t.is_lob() => self.lob(dty, form, b),
            _ => localize(scalar_value(b, dty, if form == 2 { self.charsets.1 } else { self.charsets.0 })?, dty, self.zone(dty)?),
        })
    }

    /// The database's time zone, asked for if the type needs it.
    fn zone(&self, dty: u8) -> Result<Option<&'a ZoneRules>> {
        match self.charsets.2 {
            None => self.conn.filter(|_| dty == 231).map(Connection::db_zone).transpose(),
            z => Ok(z),
        }
    }

    fn structure(&mut self, ty: &SqlType, lead: u8, depth: u8) -> Result<Value> {
        let SqlType::Object(t) = ty else { return Err(Error::proto("bad nested null in object image")) };
        let TypeKind::Object(attrs) = &t.kind else { return Err(Error::proto("bad nested null in object image")) };
        // An ordinary null byte here belongs to the first scalar: the object itself exists.
        if lead == ATOMIC_NULL {
            return Ok(Value::Null);
        }
        let mut v = Vec::with_capacity(attrs.len());
        for (i, a) in attrs.iter().enumerate() {
            v.push(if i > 0 {
                let l = self.u8()?;
                self.member(&a.ty, l)?
            } else if lead == EMBEDDED_NULL {
                if depth <= 1 { Value::Null } else { self.structure(&a.ty, lead, depth - 1)? }
            } else if is_struct(&a.ty) {
                self.structure(&a.ty, lead, 0)?
            } else {
                self.member(&a.ty, lead)?
            });
        }
        Ok(Value::Object(Object { ty: t.clone(), values: v }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ty(name: &str, kind: TypeKind) -> Arc<ObjectType> {
        Arc::new(ObjectType { schema: "S".into(), name: name.into(), oid: vec![1; 16], version: 1, kind })
    }
    fn attrs(a: &[(&str, SqlType)]) -> TypeKind {
        TypeKind::Object(a.iter().map(|(n, t)| Attribute { name: n.to_string(), ty: t.clone() }).collect())
    }
    fn round(o: &Object) -> Object {
        Object::from_image(None, o.object_type(), &o.image((873, 2000, None)).unwrap(), (873, 2000, None)).unwrap()
    }

    #[test]
    fn flat_object_layout() {
        let t = ty("P", attrs(&[("X", SqlType::Number), ("N", SqlType::Varchar)]));
        let o = t.with_values(vec![1.into(), "ab".into()]).unwrap();
        assert_eq!(o.image((873, 2000, None)).unwrap(), [0x84, 1, 254, 0, 0, 0, 13, 2, 193, 2, 2, b'a', b'b']);
        assert_eq!(round(&o), o);
        assert_eq!(o.get::<i32>("x").unwrap(), 1);
        assert!(o.get::<i32>("nope").is_err());
    }

    #[test]
    fn text_and_times_of_the_database() {
        use crate::types::{Timestamp, Zone};
        crate::ttc::charset::tests::teach_japanese();
        // Berlin's summer of 2020.
        let zone = ZoneRules::parse("60 202003290100 120 202010250100 60").unwrap();
        let cs = (830, 2000, Some(&zone));
        let t = ty("P", attrs(&[("S", SqlType::Varchar), ("N", SqlType::NVarchar), ("T", SqlType::TimestampLtz)]));
        for (month, hour, offset) in [(1, 13, 60), (7, 14, 120)] {
            let noon = Timestamp::new(2020, month, 15, 12, 0, 0, 0).unwrap().with_zone(Zone::Offset(0));
            let image = t.with_values(vec!["日あa".into(), "日".into(), noon.into()]).unwrap().image(cs).unwrap();
            let expected = [&b"\x05\xc6\xfc\xa4\xa2a\x02\x65\xe5\x0b"[..], &[120, 120, month, 15, hour + 1, 1, 1]].concat();
            assert!(image.windows(expected.len()).any(|w| w == expected), "{image:02x?}");
            let o = Object::from_image(None, &t, &image, cs).unwrap();
            assert_eq!((o.get::<String>("s").unwrap(), o.get::<String>("n").unwrap()), ("日あa".into(), "日".into()));
            let v = o.get::<Timestamp>("t").unwrap();
            assert_eq!((v.hour, v.zone, v.unix_seconds()), (hour, Zone::Offset(offset), noon.unix_seconds()));
        }
    }

    #[test]
    fn nested_nulls() {
        let c = ty("C", attrs(&[("X", SqlType::Number)]));
        let b = ty("B", attrs(&[("C", SqlType::Object(c.clone())), ("Y", SqlType::Number)]));
        let a = ty("A", attrs(&[("B", SqlType::Object(b.clone())), ("Z", SqlType::Varchar)]));
        let cv = |v: Value| Value::Object(c.with_values(vec![v]).unwrap());
        let bv = |x: Value, y: Value| Value::Object(b.with_values(vec![x, y]).unwrap());
        for first in [Value::Null, bv(Value::Null, Value::Null), bv(Value::Null, 3.into()), bv(cv(Value::Null), Value::Null), bv(cv(5.into()), 6.into())] {
            let o = a.with_values(vec![first, "z".into()]).unwrap();
            assert_eq!(round(&o), o);
        }
    }

    #[test]
    fn collections() {
        let p = ty("P", attrs(&[("X", SqlType::Number)]));
        let nums = ty("L", TypeKind::Collection { element: SqlType::Number, limit: Some(300) });
        let objs = ty("M", TypeKind::Collection { element: SqlType::Object(p.clone()), limit: None });
        let holder = ty("H", attrs(&[("L", SqlType::Object(nums.clone())), ("S", SqlType::NVarchar)]));
        let mut l = nums.new_object();
        for i in 0..300 {
            l.push(i).unwrap();
        }
        assert!(l.push(1).is_err());
        assert_eq!(round(&l), l);
        let m = objs.with_values(vec![Value::Null, Value::Object(p.with_values(vec![2.into()]).unwrap()), Value::Object(p.new_object())]).unwrap();
        assert_eq!(round(&m), m);
        let h = holder.with_values(vec![Value::Object(l), "ü".into()]).unwrap();
        assert_eq!(round(&h), h);
        assert_eq!(round(&holder.new_object()), holder.new_object());
    }

    #[test]
    fn any_data() {
        let a = ty("ANYDATA", TypeKind::AnyData);
        let o = a.with_values(vec![42.into()]).unwrap();
        assert_eq!(o.image((873, 2000, None)).unwrap(), crate::auth::unhex(b"8501100101020200020000000002C12B").unwrap());
        let read = |h: &str| Object::from_image(None, &a, &crate::auth::unhex(h.as_bytes()).unwrap(), (873, 2000, None)).unwrap().into_plain();
        assert_eq!(read("8501110101020200090000000003616263"), "abc".into());
        assert_eq!(read("85011401010202011F0000000006006100620063"), "abc".into());
        assert_eq!(read("85010A01010202000201"), Value::Null);
        assert_eq!(read("8501160101020200650000000008BFF8000000000000"), Value::Double(1.5));
        let long = a.with_values(vec!["x".repeat(1000).into()]).unwrap();
        assert_eq!(round(&long), long);
    }

    #[test]
    fn xml_and_damage() {
        let x = ty("XMLTYPE", TypeKind::XmlType);
        let o = x.with_values(vec!["<a/>".into()]).unwrap();
        let xml = |content: &str, generated| vec![Value::Xml(Box::new(Xml { content: content.into(), generated }))];
        assert_eq!(round(&o).values(), xml("<a/>", false));
        // Some kinds have more bytes before the text.
        let img = o.image((873, 2000, None)).unwrap();
        let at = img.windows(4).position(|w| w == [0, 0, 0, 4]).unwrap();
        for head in [&[0, 0x10, 4, 4, 0, 0, 0, 0][..], &[0, 0, 0x14, 4, 0xDE, 0xAD, 0xBE, 0xEF, 0, 1, 0, 10, 7, 7]] {
            let image = [&img[..at], head, &img[at + 4..]].concat();
            assert_eq!(Object::from_image(None, &x, &image, (873, 2000, None)).unwrap().values(), xml("<a/>", true));
        }
        let t = ty("P", attrs(&[("X", SqlType::Number), ("N", SqlType::Varchar)]));
        let img = t.with_values(vec![1.into(), "abc".into()]).unwrap().image((873, 2000, None)).unwrap();
        for n in 0..img.len() {
            assert!(Object::from_image(None, &t, &img[..n], (873, 2000, None)).is_err(), "{n}");
        }
    }
}
