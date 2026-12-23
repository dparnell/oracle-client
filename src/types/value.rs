//! Dynamic values, SQL types and conversions to and from Rust types.
use super::datetime::{IntervalDS, IntervalYM, Timestamp, Zone, ZoneRules};
use super::json::Json;
use super::number::Number;
use super::object::{Object, ObjectType};
use super::rowid::Rowid;
use crate::error::{Error, Result};
use crate::lob::Lob;
use crate::statement::Cursor;
use std::sync::Arc;

/// SQL and PL/SQL types understood by the client.
#[derive(Debug, Clone, PartialEq)]
pub enum SqlType {
    Varchar,
    NVarchar,
    Char,
    NChar,
    Long,
    Raw,
    LongRaw,
    Number,
    BinaryFloat,
    BinaryDouble,
    Date,
    Timestamp,
    TimestampTz,
    TimestampLtz,
    IntervalYM,
    IntervalDS,
    Rowid,
    URowid,
    Clob,
    NClob,
    Blob,
    Bfile,
    /// REF CURSOR or nested cursor.
    Cursor,
    /// PL/SQL BOOLEAN, as a bind since 12.1.
    Boolean,
    /// JSON type, since 21c. For older servers such binds become text.
    Json,
    /// Named object, collection, XMLTYPE or other opaque type.
    Object(Arc<ObjectType>),
    /// REF to an object of the given type.
    Ref(Arc<ObjectType>),
    /// A wire type without a dedicated representation, by number.
    Other(u8),
}

impl SqlType {
    /// Wire type number and character set form.
    pub fn code(&self) -> (u8, u8) {
        use SqlType::*;
        match self {
            Varchar => (1, 1),
            NVarchar => (1, 2),
            Char => (96, 1),
            NChar => (96, 2),
            Long => (8, 1),
            Raw => (23, 0),
            LongRaw => (24, 0),
            Number => (2, 0),
            BinaryFloat => (100, 0),
            BinaryDouble => (101, 0),
            Date => (12, 0),
            Timestamp => (180, 0),
            TimestampTz => (181, 0),
            TimestampLtz => (231, 0),
            IntervalYM => (182, 0),
            IntervalDS => (183, 0),
            Rowid => (11, 0),
            URowid => (208, 0),
            Clob => (112, 1),
            NClob => (112, 2),
            Blob => (113, 0),
            Bfile => (114, 0),
            Cursor => (102, 0),
            Boolean => (252, 0),
            Json => (119, 0),
            Object(_) => (109, 0),
            Ref(_) => (111, 0),
            Other(n) => (*n, 0),
        }
    }
    /// Type for a wire number; named types come back as [`SqlType::Other`].
    pub fn from_code(dty: u8, form: u8) -> SqlType {
        use SqlType::*;
        match (dty, form) {
            (1 | 9, 2) => NVarchar,
            (1 | 9, _) => Varchar,
            (96, 2) => NChar,
            (96, _) => Char,
            (8, _) => Long,
            (23, _) => Raw,
            (24, _) => LongRaw,
            (2 | 3 | 6, _) => Number,
            (100 | 21, _) => BinaryFloat,
            (101 | 22, _) => BinaryDouble,
            (12, _) => Date,
            (180, _) => Timestamp,
            (181, _) => TimestampTz,
            (231, _) => TimestampLtz,
            (182, _) => IntervalYM,
            (183, _) => IntervalDS,
            (11 | 104, _) => Rowid,
            (208, _) => URowid,
            (112, 2) => NClob,
            (112, _) => Clob,
            (113, _) => Blob,
            (114 | 115, _) => Bfile,
            (102 | 116, _) => Cursor,
            (252, _) => Boolean,
            (119, _) => Json,
            (n, _) => Other(n),
        }
    }
    /// Default maximum size in bytes for an OUT bind.
    pub fn default_size(&self) -> u32 {
        use SqlType::*;
        match self {
            Varchar | NVarchar | Raw => 4000,
            Char | NChar => 2000,
            Long | LongRaw => 32760,
            Number => 22,
            BinaryFloat => 4,
            BinaryDouble => 8,
            Date => 7,
            Timestamp | TimestampLtz | IntervalDS => 11,
            TimestampTz => 13,
            IntervalYM => 5,
            Rowid => 128,
            Clob | NClob | Blob | Bfile | URowid => 4000,
            Cursor | Boolean => 1,
            Json => crate::exec::JSON_SIZE,
            Object(_) => 11,
            Ref(_) => 4000,
            Other(_) => 4000,
        }
    }
    pub fn is_lob(&self) -> bool {
        matches!(self, SqlType::Clob | SqlType::NClob | SqlType::Blob | SqlType::Bfile)
    }
}

/// Any database value.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Value {
    #[default]
    Null,
    Text(String),
    Bytes(Vec<u8>),
    Number(Number),
    Float(f32),
    Double(f64),
    Timestamp(Timestamp),
    IntervalYM(IntervalYM),
    IntervalDS(IntervalDS),
    Rowid(Rowid),
    /// Universal rowid of an index-organised or foreign table, in wire form.
    URowid(Vec<u8>),
    Lob(Lob),
    Cursor(Cursor),
    Object(Object),
    /// Reference to an object, in wire form.
    Ref(Vec<u8>),
    Boolean(bool),
    Json(Json),
    Xml(Box<Xml>),
    /// PL/SQL index-by table.
    Array(Vec<Value>),
}

/// A value of type `XMLTYPE`.
#[derive(Debug, Clone, PartialEq)]
pub struct Xml {
    /// A text or, if it is long or was stored so, a CLOB.
    pub content: Value,
    /// It was composed or extracted by SQL/XML functions such as `XMLELEMENT` and may be a fragment. The tools of
    /// Oracle show such values as they are, but indent the elements of others.
    pub generated: bool,
}

impl Value {
    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }
    /// Converts to a Rust type.
    pub fn get<T: FromValue>(&self) -> Result<T> {
        T::from_value(self)
    }
    /// The bind type used when none is given.
    pub fn sql_type(&self) -> SqlType {
        match self {
            Value::Null | Value::Text(_) | Value::Rowid(_) | Value::URowid(_) => SqlType::Varchar,
            Value::Bytes(_) => SqlType::Raw,
            Value::Number(_) => SqlType::Number,
            Value::Float(_) => SqlType::BinaryFloat,
            Value::Double(_) => SqlType::BinaryDouble,
            Value::Timestamp(t) if t.zone != super::datetime::Zone::None => SqlType::TimestampTz,
            Value::Timestamp(t) if t.nanos != 0 => SqlType::Timestamp,
            Value::Timestamp(_) => SqlType::Date,
            Value::IntervalYM(_) => SqlType::IntervalYM,
            Value::IntervalDS(_) => SqlType::IntervalDS,
            Value::Lob(l) => l.sql_type(),
            Value::Cursor(_) => SqlType::Cursor,
            Value::Object(o) => SqlType::Object(o.object_type().clone()),
            Value::Ref(_) => SqlType::Other(111),
            Value::Boolean(_) => SqlType::Boolean,
            Value::Json(_) => SqlType::Json,
            Value::Xml(x) => x.content.sql_type(),
            Value::Array(v) => v.iter().find(|x| !x.is_null()).map_or(SqlType::Varchar, Value::sql_type),
        }
    }
}

fn mismatch<T>(v: &Value, want: &str) -> Result<T> {
    let mut s = format!("{v:?}");
    if s.len() > 60 {
        s = s.chars().take(57).chain("...".chars()).collect();
    }
    Err(Error::Convert(format!("cannot read {s} as {want}")))
}

/// Conversion from a database value.
pub trait FromValue: Sized {
    fn from_value(v: &Value) -> Result<Self>;
}

impl FromValue for Value {
    fn from_value(v: &Value) -> Result<Self> {
        Ok(v.clone())
    }
}
/// NULL becomes `None`.
impl<T: FromValue> FromValue for Option<T> {
    fn from_value(v: &Value) -> Result<Self> {
        if v.is_null() { Ok(None) } else { T::from_value(v).map(Some) }
    }
}
impl FromValue for Number {
    fn from_value(v: &Value) -> Result<Self> {
        match v {
            Value::Number(n) => Ok(n.clone()),
            Value::Float(f) => f.to_string().parse(),
            Value::Double(f) => Number::from_f64(*f),
            Value::Text(s) => s.parse(),
            Value::Boolean(b) => Ok((*b as u8).into()),
            _ => mismatch(v, "a number"),
        }
    }
}
macro_rules! ints { ($($t:ty)*) => { $(
    impl FromValue for $t {
        fn from_value(v: &Value) -> Result<Self> {
            Number::from_value(v)?.to_i128()?.try_into().map_err(|_| Error::Convert(format!("value out of range for {}", stringify!($t))))
        }
    }
    impl From<$t> for Value { fn from(v: $t) -> Value { Value::Number(v.into()) } }
)* } }
ints!(i8 i16 i32 i64 i128 isize u8 u16 u32 u64 usize);

impl FromValue for f64 {
    fn from_value(v: &Value) -> Result<Self> {
        match v {
            Value::Double(f) => Ok(*f),
            Value::Float(f) => Ok(*f as f64),
            _ => Ok(Number::from_value(v)?.to_f64()),
        }
    }
}
impl FromValue for f32 {
    fn from_value(v: &Value) -> Result<Self> {
        if let Value::Float(f) = v { Ok(*f) } else { Ok(f64::from_value(v)? as f32) }
    }
}
/// Non-zero numbers and the texts `Y`, `TRUE` and `1` are true.
impl FromValue for bool {
    fn from_value(v: &Value) -> Result<Self> {
        match v {
            Value::Boolean(b) => Ok(*b),
            Value::Text(s) => match s.trim().to_ascii_uppercase().as_str() {
                "Y" | "TRUE" | "1" => Ok(true),
                "N" | "FALSE" | "0" => Ok(false),
                _ => mismatch(v, "a boolean"),
            },
            _ => Ok(!Number::from_value(v)?.is_zero()),
        }
    }
}
impl FromValue for String {
    fn from_value(v: &Value) -> Result<Self> {
        Ok(match v {
            Value::Text(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            Value::Float(f) => f.to_string(),
            Value::Double(f) => f.to_string(),
            Value::Timestamp(t) => t.to_string(),
            Value::IntervalYM(i) => i.to_string(),
            Value::IntervalDS(i) => i.to_string(),
            Value::Rowid(r) => r.to_string(),
            Value::Boolean(b) => b.to_string().to_uppercase(),
            Value::Json(j) => j.as_str().map_or_else(|| j.to_string(), str::to_string),
            Value::URowid(r) => super::rowid::urowid_text(r),
            Value::Bytes(b) | Value::Ref(b) => crate::auth::hex(b),
            Value::Lob(l) if l.is_text() => l.read_to_string()?,
            Value::Xml(x) => x.content.get()?,
            _ => return mismatch(v, "text"),
        })
    }
}
impl FromValue for Vec<u8> {
    fn from_value(v: &Value) -> Result<Self> {
        match v {
            Value::Bytes(b) | Value::URowid(b) | Value::Ref(b) => Ok(b.clone()),
            Value::Lob(l) if !l.is_text() => l.read_to_vec(),
            _ => mismatch(v, "bytes"),
        }
    }
}
macro_rules! direct { ($($t:ty, $v:ident, $n:expr;)*) => { $(
    impl FromValue for $t {
        fn from_value(v: &Value) -> Result<Self> {
            if let Value::$v(x) = v { Ok(x.clone()) } else { mismatch(v, $n) }
        }
    }
    impl From<$t> for Value { fn from(v: $t) -> Value { Value::$v(v) } }
)* } }
direct! {
    Timestamp, Timestamp, "a date or timestamp";
    IntervalYM, IntervalYM, "an interval";
    IntervalDS, IntervalDS, "an interval";
    Cursor, Cursor, "a cursor";
    Object, Object, "an object";
}
impl FromValue for Lob {
    fn from_value(v: &Value) -> Result<Self> {
        match v {
            Value::Lob(l) => Ok(l.clone()),
            Value::Xml(x) => x.content.get(),
            _ => mismatch(v, "a LOB"),
        }
    }
}
impl From<Lob> for Value {
    fn from(v: Lob) -> Value {
        Value::Lob(v)
    }
}
/// Reads the JSON type, and JSON text or images in other columns.
impl FromValue for Json {
    fn from_value(v: &Value) -> Result<Self> {
        let bytes = |b: &[u8]| match std::str::from_utf8(b) {
            Ok(s) => s.parse(),
            Err(_) => Json::from_oson(b),
        };
        Ok(match v {
            Value::Json(j) => j.clone(),
            Value::Null => Json::Null,
            Value::Text(s) => s.parse()?,
            Value::Bytes(b) => bytes(b)?,
            Value::Lob(l) if l.is_text() => l.read_to_string()?.parse()?,
            Value::Lob(l) => bytes(&l.read_to_vec()?)?,
            Value::Number(n) => Json::Number(n.clone()),
            Value::Float(x) => Json::Float(*x),
            Value::Double(x) => Json::Double(*x),
            Value::Boolean(b) => Json::Bool(*b),
            Value::Timestamp(t) => Json::Timestamp(*t),
            Value::IntervalYM(i) => Json::IntervalYM(*i),
            Value::IntervalDS(i) => Json::IntervalDS(*i),
            _ => return mismatch(v, "JSON"),
        })
    }
}
impl From<Json> for Value {
    fn from(v: Json) -> Value {
        Value::Json(v)
    }
}
impl FromValue for Rowid {
    fn from_value(v: &Value) -> Result<Self> {
        match v {
            Value::Rowid(r) => Ok(*r),
            Value::URowid(b) => Rowid::from_urowid(b).map_or_else(|| mismatch(v, "a physical rowid"), Ok),
            Value::Text(s) => s.parse(),
            _ => mismatch(v, "a rowid"),
        }
    }
}
macro_rules! into_value { ($($t:ty => $v:ident;)*) => { $(impl From<$t> for Value { fn from(v: $t) -> Value { Value::$v(v.into()) } })* } }
into_value! { String => Text; &str => Text; Vec<u8> => Bytes; &[u8] => Bytes; Number => Number; f32 => Float; f64 => Double; Rowid => Rowid; }
/// Bound as NUMBER 1 or 0. For a PL/SQL BOOLEAN use [`SqlType::Boolean`] or [`Value::Boolean`].
impl From<bool> for Value {
    fn from(v: bool) -> Value {
        Value::Number((v as u8).into())
    }
}
impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(v: Option<T>) -> Value {
        v.map_or(Value::Null, Into::into)
    }
}

/// Order-preserving BINARY_FLOAT/BINARY_DOUBLE images.
pub(crate) fn float_wire(bits: u64, size: usize) -> Vec<u8> {
    let mut b = bits.to_be_bytes()[8 - size..].to_vec();
    if b[0] & 0x80 == 0 {
        b[0] |= 0x80;
    } else {
        b.iter_mut().for_each(|x| *x = !*x);
    }
    b
}
pub(crate) fn float_bits(b: &[u8], size: usize) -> Result<u64> {
    if b.len() != size {
        return Err(Error::Convert(format!("invalid binary float length {}", b.len())));
    }
    let neg = b[0] & 0x80 == 0;
    let mut v = b.iter().fold(0u64, |a, x| a << 8 | if neg { !x } else { *x } as u64);
    if !neg {
        v &= !(1 << (size * 8 - 1));
    }
    Ok(v)
}

/// Character sets of ordinary and national text, and the rules of the database's time zone
/// if they are known. TIMESTAMP WITH LOCAL TIME ZONE is stored and sent in that zone.
pub(crate) type Charsets<'a> = (u16, u16, Option<&'a ZoneRules>);

/// Adds the zone to a decoded value that has a type code of TIMESTAMP WITH LOCAL TIME ZONE.
pub(crate) fn localize(v: Value, dty: u8, zone: Option<&ZoneRules>) -> Value {
    match (v, zone) {
        (Value::Timestamp(t), Some(z)) if matches!(dty, 231 | 232) => Value::Timestamp(t.with_zone(Zone::Offset(z.at_local(&t)))),
        (v, _) => v,
    }
}

/// Encodes a scalar in its internal image.
pub(crate) fn scalar_wire(v: &Value, ty: &SqlType, cs: Charsets) -> Result<Vec<u8>> {
    use crate::ttc::charset::encode_text;
    use SqlType as T;
    let ts = || Timestamp::from_value(v);
    Ok(match ty {
        T::Varchar | T::Char | T::Long => encode_text(&String::from_value(v)?, cs.0)?,
        T::NVarchar | T::NChar => encode_text(&String::from_value(v)?, cs.1)?,
        T::Raw | T::LongRaw => Vec::from_value(v)?,
        T::Number => Number::from_value(v)?.as_wire().to_vec(),
        T::BinaryFloat => float_wire(f32::from_value(v)?.to_bits() as u64, 4),
        T::BinaryDouble => float_wire(f64::from_value(v)?.to_bits(), 8),
        T::Date => ts()?.to_date_wire(),
        T::Timestamp => ts()?.to_timestamp_wire(),
        T::TimestampLtz => match (ts()?, cs.2) {
            (t @ Timestamp { zone: Zone::Offset(_), .. }, Some(z)) => Timestamp::from_unix(t.unix_seconds(), t.nanos, Zone::Offset(z.at(t.unix_seconds())))?.to_timestamp_wire(),
            _ => return Err(Error::Convert("a value for TIMESTAMP WITH LOCAL TIME ZONE needs a time zone offset here".into())),
        },
        T::TimestampTz => ts()?.to_timestamp_tz_wire()?,
        T::IntervalYM => IntervalYM::from_value(v)?.to_wire(),
        T::IntervalDS => IntervalDS::from_value(v)?.to_wire(),
        T::Boolean => if bool::from_value(v)? { vec![1, 1] } else { vec![0] },
        T::Ref(_) | T::Other(_) => Vec::from_value(v)?,
        _ => return mismatch(v, "a scalar of the bind type"),
    })
}

/// Decodes a scalar image.
pub(crate) fn scalar_value(b: Vec<u8>, dty: u8, charset: u16) -> Result<Value> {
    use crate::ttc::charset::decode_text;
    Ok(match dty {
        1 | 5 | 8 | 9 | 96 | 155 => Value::Text(decode_text(&b, charset)),
        2 | 3 | 4 | 6 | 7 | 68 | 91 => Value::Number(Number::from_wire(&b)?),
        100 | 21 => Value::Float(f32::from_bits(float_bits(&b, 4)? as u32)),
        101 | 22 => Value::Double(f64::from_bits(float_bits(&b, 8)?)),
        12 | 156 | 180 | 181 | 187 | 188 | 231 | 232 => Value::Timestamp(Timestamp::from_wire(&b)?),
        182 | 189 => Value::IntervalYM(IntervalYM::from_wire(&b)?),
        183 | 190 => Value::IntervalDS(IntervalDS::from_wire(&b)?),
        110 | 111 => Value::Ref(b),
        208 => Value::URowid(b),
        252 => Value::Boolean(b.last() == Some(&1)),
        _ => Value::Bytes(b),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_time_zone_values_use_the_database_zone() {
        let t = Timestamp::new(2024, 3, 1, 12, 0, 0, 5).unwrap();
        let west = ZoneRules::fixed(-300);
        let encode = |t: Timestamp, z| scalar_wire(&t.into(), &SqlType::TimestampLtz, (873, 2000, z));
        // Noon in UTC is seven in the morning in a database at -05:00.
        let w = encode(t.with_zone(Zone::Offset(0)), Some(&west)).unwrap();
        let v = localize(scalar_value(w, 231, 873).unwrap(), 231, Some(&west));
        let Value::Timestamp(v) = v else { panic!("{v:?}") };
        assert_eq!((v.hour, v.nanos, v.zone, v.unix_seconds()), (7, 5, Zone::Offset(-300), t.unix_seconds()));
        assert!(encode(t, Some(&west)).is_err() && encode(t.with_zone(Zone::Offset(0)), None).is_err());
    }

    #[test]
    fn local_time_zone_with_daylight_saving() {
        let z = ZoneRules::parse("60 202003290100 120 202010250100 60").unwrap();
        for (month, hour, offset) in [(1, 13, 60), (7, 14, 120)] {
            let t = Timestamp::new(2020, month, 15, 12, 0, 0, 0).unwrap().with_zone(Zone::Offset(0));
            let w = scalar_wire(&t.into(), &SqlType::TimestampLtz, (873, 2000, Some(&z))).unwrap();
            let Value::Timestamp(v) = localize(scalar_value(w, 231, 873).unwrap(), 231, Some(&z)) else { panic!() };
            assert_eq!((v.hour, v.zone, v.unix_seconds()), (hour, Zone::Offset(offset), t.unix_seconds()));
        }
    }

    #[test]
    fn floats_round_trip_and_sort() {
        let e = |f: f64| float_wire(f.to_bits(), 8);
        for f in [0.0, 1.0, -1.0, f64::MAX, f64::MIN, 1e-300, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(f64::from_bits(float_bits(&e(f), 8).unwrap()), f);
            assert_eq!(f32::from_bits(float_bits(&float_wire((f as f32).to_bits() as u64, 4), 4).unwrap() as u32), f as f32);
        }
        assert_eq!(e(1.0), [0xbf, 0xf0, 0, 0, 0, 0, 0, 0]);
        assert!(e(-2.0) < e(-1.0) && e(-1.0) < e(0.0) && e(0.0) < e(0.5));
        assert!(float_bits(&[1], 4).is_err());
    }

    #[test]
    fn conversions() {
        let v = Value::from(42);
        assert_eq!(v.get::<i32>().unwrap(), 42);
        assert_eq!(v.get::<f64>().unwrap(), 42.0);
        assert_eq!(v.get::<String>().unwrap(), "42");
        assert!(Value::from(300).get::<u8>().is_err());
        assert!(Value::from(1.5).get::<i32>().is_err());
        assert_eq!(Value::Null.get::<Option<i32>>().unwrap(), None);
        assert!(Value::Null.get::<i32>().is_err());
        assert_eq!(Value::from("12").get::<i64>().unwrap(), 12);
        assert!(Value::from("Y").get::<bool>().unwrap());
        assert!(!Value::from(false).get::<bool>().unwrap());
        assert_eq!(Value::from(None::<i32>), Value::Null);
    }

    #[test]
    fn every_scalar_type_round_trips() {
        let t = Timestamp::new(2024, 5, 6, 7, 8, 9, 123).unwrap();
        for (v, ty) in [
            (Value::from("é"), SqlType::Varchar),
            (Value::from("é"), SqlType::NVarchar),
            (Value::from(vec![1u8, 2]), SqlType::Raw),
            (Value::from(-7), SqlType::Number),
            (Value::from(1.5f32), SqlType::BinaryFloat),
            (Value::from(-1.5f64), SqlType::BinaryDouble),
            (Value::from(t), SqlType::Timestamp),
            (Value::from(t.with_zone(super::super::datetime::Zone::Offset(60))), SqlType::TimestampTz),
            (Value::from(IntervalYM(5)), SqlType::IntervalYM),
            (Value::from(IntervalDS::from_nanos(5).unwrap()), SqlType::IntervalDS),
        ] {
            let (dty, form) = ty.code();
            let w = scalar_wire(&v, &ty, (873, 2000, None)).unwrap();
            assert_eq!(scalar_value(w, dty, if form == 2 { 2000 } else { 873 }).unwrap(), v);
            assert_eq!(SqlType::from_code(dty, form), ty);
        }
    }
}
