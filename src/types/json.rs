//! JSON values, as text and in OSON, the binary format of the JSON type.
//!
//! The type exists in databases from version 21c on. Older servers keep JSON in character or binary
//! columns with an `IS JSON` constraint; there, a [`Json`] value is sent and read as text.
use super::datetime::{IntervalDS, IntervalYM, Timestamp, Zone};
use super::number::Number;
use crate::error::{Error, Result};
use std::collections::HashMap;
use std::fmt::{self, Write as _};
use std::str::FromStr;

/// A JSON value, including the scalars that only the database type has.
///
/// ```
/// use oraclient::Json;
/// let v: Json = r#"{"name": "Ada", "tags": ["x", 1.5]}"#.parse()?;
/// assert_eq!(v["name"].as_str(), Some("Ada"));
/// assert_eq!(v["tags"][1].to_string(), "1.5");
/// # Ok::<(), oraclient::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Json {
    #[default]
    Null,
    Bool(bool),
    Number(Number),
    Float(f32),
    Double(f64),
    String(String),
    Array(Vec<Json>),
    /// Members in their original order.
    Object(Vec<(String, Json)>),
    /// Hexadecimal text in the text form, like the following ones ISO 8601 text.
    Binary(Vec<u8>),
    Timestamp(Timestamp),
    IntervalYM(IntervalYM),
    IntervalDS(IntervalDS),
}

static NULL: Json = Json::Null;
/// Deepest nesting accepted.
const DEPTH: usize = 512;

fn bad(m: impl fmt::Display) -> Error {
    Error::Convert(format!("invalid JSON: {m}"))
}

impl Json {
    /// Member of an object.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    /// Elements of an array, else nothing.
    pub fn items(&self) -> &[Json] {
        match self {
            Json::Array(v) => v,
            _ => &[],
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Number(n) => Some(n.to_f64()),
            Json::Float(f) => Some(*f as f64),
            Json::Double(f) => Some(*f),
            _ => None,
        }
    }
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Json::Number(n) => n.to_i128().ok()?.try_into().ok(),
            _ => None,
        }
    }
    /// Makes an object.
    pub fn object<K: Into<String>, V: Into<Json>>(members: impl IntoIterator<Item = (K, V)>) -> Json {
        Json::Object(members.into_iter().map(|(k, v)| (k.into(), v.into())).collect())
    }

    /// Text in which everything beyond ASCII is escaped, for databases with a small character set.
    pub fn to_ascii(&self) -> String {
        let text = self.to_string();
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            if c.is_ascii() {
                out.push(c);
            } else {
                c.encode_utf16(&mut [0; 2]).iter().for_each(|u| out.push_str(&format!("\\u{u:04x}")));
            }
        }
        out
    }
    /// Decodes OSON.
    pub fn from_oson(b: &[u8]) -> Result<Json> {
        Decoder::new(b)?.document()
    }
    /// Encodes as OSON.
    pub fn to_oson(&self) -> Result<Vec<u8>> {
        encode(self)
    }
}

/// `Null` for whatever is not there.
impl std::ops::Index<&str> for Json {
    type Output = Json;
    fn index(&self, key: &str) -> &Json {
        self.get(key).unwrap_or(&NULL)
    }
}
impl std::ops::Index<usize> for Json {
    type Output = Json;
    fn index(&self, i: usize) -> &Json {
        self.items().get(i).unwrap_or(&NULL)
    }
}

macro_rules! from { ($($t:ty => $v:ident;)*) => { $(impl From<$t> for Json { fn from(v: $t) -> Json { Json::$v(v.into()) } })* } }
from! {
    bool => Bool; i32 => Number; i64 => Number; u32 => Number; u64 => Number; Number => Number; f32 => Float; f64 => Double;
    &str => String; String => String; Timestamp => Timestamp; IntervalYM => IntervalYM; IntervalDS => IntervalDS;
}
impl<T: Into<Json>> From<Vec<T>> for Json {
    fn from(v: Vec<T>) -> Json {
        Json::Array(v.into_iter().map(Into::into).collect())
    }
}
impl<T: Into<Json>> From<Option<T>> for Json {
    fn from(v: Option<T>) -> Json {
        v.map_or(Json::Null, Into::into)
    }
}

fn quote(f: &mut fmt::Formatter<'_>, s: &str) -> fmt::Result {
    f.write_char('"')?;
    for c in s.chars() {
        match c {
            '"' => f.write_str("\\\"")?,
            '\\' => f.write_str("\\\\")?,
            '\n' => f.write_str("\\n")?,
            '\r' => f.write_str("\\r")?,
            '\t' => f.write_str("\\t")?,
            c if c < ' ' => write!(f, "\\u{:04x}", c as u32)?,
            c => f.write_char(c)?,
        }
    }
    f.write_char('"')
}

/// Fraction of a second with three, six or nine digits.
fn fraction(nanos: u32) -> String {
    match nanos {
        0 => String::new(),
        n if n % 1000 == 0 => format!(".{:06}", n / 1000),
        n => format!(".{n:09}"),
    }
}

fn iso_timestamp(t: &Timestamp) -> String {
    let mut s = format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{}", t.year, t.month, t.day, t.hour, t.minute, t.second, fraction(t.nanos));
    if let Zone::Offset(m) = t.zone {
        if m == 0 {
            s.push('Z');
        } else {
            let _ = write!(s, "{}{:02}:{:02}", if m < 0 { '-' } else { '+' }, m.abs() / 60, m.abs() % 60);
        }
    }
    s
}

fn iso_interval(parts: &[(String, bool, char)], seconds: bool) -> String {
    let mut s = String::from("P");
    for (n, zero, unit) in parts {
        if *unit == 'H' && parts.iter().skip(1).any(|p| !p.1) {
            s.push('T');
        }
        if !zero {
            let _ = write!(s, "{n}{unit}");
        }
    }
    if s.len() == 1 {
        s.push_str(if seconds { "T0S" } else { "0M" });
    }
    s
}

/// The value as JSON text.
impl fmt::Display for Json {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let float = |f: &mut fmt::Formatter<'_>, finite: bool, s: String| if finite { f.write_str(&s) } else { quote(f, &s) };
        match self {
            Json::Null => f.write_str("null"),
            Json::Bool(b) => write!(f, "{b}"),
            Json::Number(n) if n.is_infinite() => quote(f, if n.is_negative() { "-Inf" } else { "Inf" }),
            Json::Number(n) => write!(f, "{n}"),
            // Text has no notation for infinity.
            Json::Float(x) => float(f, x.is_finite(), if x.is_finite() { x.to_string() } else { special(*x as f64) }),
            Json::Double(x) => float(f, x.is_finite(), if x.is_finite() { x.to_string() } else { special(*x) }),
            Json::String(s) => quote(f, s),
            Json::Array(v) => {
                f.write_char('[')?;
                for (i, x) in v.iter().enumerate() {
                    write!(f, "{}{x}", if i > 0 { "," } else { "" })?;
                }
                f.write_char(']')
            }
            Json::Object(m) => {
                f.write_char('{')?;
                for (i, (k, x)) in m.iter().enumerate() {
                    if i > 0 {
                        f.write_char(',')?;
                    }
                    quote(f, k)?;
                    write!(f, ":{x}")?;
                }
                f.write_char('}')
            }
            Json::Binary(b) => quote(f, &crate::auth::hex(b)),
            Json::Timestamp(t) => quote(f, &iso_timestamp(t)),
            Json::IntervalYM(i) => {
                let p = |n: i32, u| (n.to_string(), n == 0, u);
                quote(f, &iso_interval(&[p(i.years(), 'Y'), p(i.months(), 'M')], false))
            }
            Json::IntervalDS(i) => {
                let p = |n: i32, u| (n.to_string(), n == 0, u);
                let sign = if i.seconds < 0 || i.nanos < 0 { "-" } else { "" };
                let fr = fraction(i.nanos.unsigned_abs());
                let s = format!("{sign}{}{}", i.seconds.unsigned_abs(), fr.trim_end_matches('0'));
                quote(f, &iso_interval(&[p(i.days, 'D'), p(i.hours as i32, 'H'), p(i.minutes as i32, 'M'), (s, i.seconds == 0 && i.nanos == 0, 'S')], true))
            }
        }
    }
}

fn special(x: f64) -> String {
    if x.is_nan() { "Nan" } else if x < 0.0 { "-Inf" } else { "Inf" }.into()
}

/// Parses JSON text.
impl FromStr for Json {
    type Err = Error;
    fn from_str(s: &str) -> Result<Json> {
        let mut p = Text { s, i: 0 };
        let v = p.value(0)?;
        p.ws();
        if p.i < s.len() {
            return p.fail("unexpected text after the value");
        }
        Ok(v)
    }
}

struct Text<'a> {
    s: &'a str,
    i: usize,
}

impl Text<'_> {
    fn fail<T>(&self, m: &str) -> Result<T> {
        Err(bad(format!("{m} at offset {}", self.i)))
    }
    fn byte(&self) -> Option<u8> {
        self.s.as_bytes().get(self.i).copied()
    }
    fn ws(&mut self) {
        while matches!(self.byte(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.i += 1;
        }
    }
    /// Skips white space and `c` if it follows.
    fn eat(&mut self, c: u8) -> bool {
        self.ws();
        let hit = self.byte() == Some(c);
        self.i += hit as usize;
        hit
    }
    fn value(&mut self, depth: usize) -> Result<Json> {
        if depth > DEPTH {
            return self.fail("nested too deeply");
        }
        self.ws();
        for (word, v) in [("null", Json::Null), ("true", Json::Bool(true)), ("false", Json::Bool(false))] {
            if self.s[self.i..].starts_with(word) {
                self.i += word.len();
                return Ok(v);
            }
        }
        match self.byte() {
            Some(b'"') => self.string().map(Json::String),
            Some(b'[') => {
                self.i += 1;
                let mut v = Vec::new();
                if self.eat(b']') {
                    return Ok(Json::Array(v));
                }
                loop {
                    v.push(self.value(depth + 1)?);
                    if self.eat(b']') {
                        return Ok(Json::Array(v));
                    }
                    if !self.eat(b',') {
                        return self.fail("expected ',' or ']'");
                    }
                }
            }
            Some(b'{') => {
                self.i += 1;
                let mut m = Vec::new();
                if self.eat(b'}') {
                    return Ok(Json::Object(m));
                }
                loop {
                    self.ws();
                    if self.byte() != Some(b'"') {
                        return self.fail("expected a name");
                    }
                    let k = self.string()?;
                    if !self.eat(b':') {
                        return self.fail("expected ':'");
                    }
                    m.push((k, self.value(depth + 1)?));
                    if self.eat(b'}') {
                        return Ok(Json::Object(m));
                    }
                    if !self.eat(b',') {
                        return self.fail("expected ',' or '}'");
                    }
                }
            }
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => self.fail("expected a value"),
        }
    }
    fn digits(&mut self) -> usize {
        let a = self.i;
        while matches!(self.byte(), Some(b'0'..=b'9')) {
            self.i += 1;
        }
        self.i - a
    }
    fn number(&mut self) -> Result<Json> {
        let a = self.i;
        self.i += (self.byte() == Some(b'-')) as usize;
        let zero = self.byte() == Some(b'0');
        let n = self.digits();
        if n == 0 || zero && n > 1 {
            return self.fail("invalid number");
        }
        if self.byte() == Some(b'.') {
            self.i += 1;
            if self.digits() == 0 {
                return self.fail("invalid number");
            }
        }
        if matches!(self.byte(), Some(b'e' | b'E')) {
            self.i += 1;
            self.i += matches!(self.byte(), Some(b'+' | b'-')) as usize;
            if self.digits() == 0 {
                return self.fail("invalid number");
            }
        }
        self.s[a..self.i].parse().map(Json::Number)
    }
    fn hex4(&mut self) -> Result<u32> {
        let h = self.s.as_bytes().get(self.i..self.i + 4).and_then(|b| std::str::from_utf8(b).ok()).filter(|h| h.bytes().all(|c| c.is_ascii_hexdigit()));
        match h {
            Some(h) => {
                self.i += 4;
                Ok(u32::from_str_radix(h, 16).unwrap_or(0))
            }
            None => self.fail("invalid \\u escape"),
        }
    }
    fn string(&mut self) -> Result<String> {
        self.i += 1;
        let mut out = String::new();
        loop {
            let rest = &self.s[self.i..];
            let n = rest.find(|c: char| c == '"' || c == '\\' || c < ' ').unwrap_or(rest.len());
            out.push_str(&rest[..n]);
            self.i += n;
            match self.byte() {
                Some(b'"') => {
                    self.i += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    let c = self.s.as_bytes().get(self.i + 1).copied();
                    self.i += 1 + c.is_some() as usize;
                    out.push(match c {
                        Some(c @ (b'"' | b'\\' | b'/')) => c as char,
                        Some(b'b') => '\u{8}',
                        Some(b'f') => '\u{c}',
                        Some(b'n') => '\n',
                        Some(b'r') => '\r',
                        Some(b't') => '\t',
                        Some(b'u') => {
                            let mut v = self.hex4()?;
                            if (0xD800..0xDC00).contains(&v) && self.s[self.i..].starts_with("\\u") {
                                self.i += 2;
                                let low = self.hex4()?;
                                if !(0xDC00..0xE000).contains(&low) {
                                    return self.fail("unpaired surrogate");
                                }
                                v = 0x10000 + ((v - 0xD800) << 10) + (low - 0xDC00);
                            }
                            match char::from_u32(v) {
                                Some(c) => c,
                                None => return self.fail("unpaired surrogate"),
                            }
                        }
                        _ => return self.fail("invalid escape"),
                    });
                }
                Some(_) => return self.fail("control character in a string"),
                None => return self.fail("unterminated string"),
            }
        }
    }
}

const MAGIC: [u8; 4] = [0xFF, 0x4A, 0x5A, 1];

/// Header flags.
mod flag {
    /// Offsets of children count from the start of their container.
    pub const RELATIVE: u16 = 0x0001;
    pub const INLINE_LEAF: u16 = 0x0002;
    pub const LENGTH_IN_CODE: u16 = 0x0004;
    pub const COUNT_UB4: u16 = 0x0008;
    pub const SCALAR: u16 = 0x0010;
    pub const HASH_UB1: u16 = 0x0100;
    pub const HASH_UB2: u16 = 0x0200;
    pub const COUNT_UB2: u16 = 0x0400;
    pub const NAMES_UB4: u16 = 0x0800;
    pub const TREE_UB4: u16 = 0x1000;
    pub const TINY_COUNT: u16 = 0x2000;
}

fn uint(b: &[u8]) -> usize {
    b.iter().fold(0, |a, &x| a << 8 | x as usize)
}

struct Decoder<'a> {
    names: Vec<String>,
    tree: &'a [u8],
    relative: bool,
    /// Values that may still be read; shared parts could otherwise multiply without bound.
    budget: usize,
}

fn cut<'a>(b: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    if b.len() < n {
        return Err(bad("binary image is truncated"));
    }
    let (x, r) = b.split_at(n);
    *b = r;
    Ok(x)
}

impl<'a> Decoder<'a> {
    fn new(mut b: &'a [u8]) -> Result<Decoder<'a>> {
        let budget = 1000 + 16 * b.len();
        let b = &mut b;
        if cut(b, 4)? != MAGIC {
            return Err(bad("not a binary image of version 1"));
        }
        let f = uint(cut(b, 2)?) as u16;
        let width = |wide: u16| if f & wide != 0 { 4 } else { 2 };
        let mut names = Vec::new();
        if f & flag::SCALAR != 0 {
            let n = uint(cut(b, width(flag::TREE_UB4))?);
            return Ok(Decoder { names, tree: cut(b, n)?, relative: false, budget });
        }
        let count = uint(cut(b, if f & flag::COUNT_UB4 != 0 { 4 } else if f & flag::COUNT_UB2 != 0 { 2 } else { 1 })?);
        let heap = uint(cut(b, width(flag::NAMES_UB4))?);
        let tree = uint(cut(b, width(flag::TREE_UB4))?);
        cut(b, 2)?; // number of very small nodes
        let hash = if f & flag::HASH_UB1 != 0 { 1 } else if f & flag::HASH_UB2 != 0 { 2 } else { 4 };
        if count > b.len() {
            return Err(bad("binary image is truncated"));
        }
        if count > 0 {
            cut(b, count * hash)?;
        }
        let w = width(flag::NAMES_UB4);
        let offsets = cut(b, count * w)?;
        let heap = cut(b, heap)?;
        for o in offsets.chunks(w) {
            let mut at = heap.get(uint(o)..).ok_or_else(|| bad("name out of range"))?;
            let n = cut(&mut at, 1)?[0] as usize;
            names.push(String::from_utf8_lossy(cut(&mut at, n)?).into_owned());
        }
        Ok(Decoder { names, tree: cut(b, tree)?, relative: f & flag::RELATIVE != 0, budget })
    }
    fn document(mut self) -> Result<Json> {
        self.node(0, 0)
    }
    /// Number of children and what follows it.
    fn count(&self, at: &mut &'a [u8], code: u8) -> Result<usize> {
        Ok(uint(cut(at, match code & 0x18 { 0 => 1, 8 => 2, _ => 4 })?))
    }
    fn node(&mut self, pos: usize, depth: usize) -> Result<Json> {
        self.budget = self.budget.checked_sub(1).filter(|_| depth <= DEPTH).ok_or_else(|| bad("binary image is nested too deeply or refers to itself"))?;
        let mut at = self.tree.get(pos..).ok_or_else(|| bad("offset out of range"))?;
        let at = &mut at;
        let code = cut(at, 1)?[0];
        if code & 0x80 != 0 {
            return self.container(pos, code, at, depth);
        }
        let mut sized = |w: usize| -> Result<&'a [u8]> {
            let n = uint(cut(at, w)?);
            cut(at, n)
        };
        let text = |b: &[u8]| Json::String(String::from_utf8_lossy(b).into_owned());
        let number = |b: &[u8]| Number::from_wire(b).map(Json::Number);
        let time = |b: &[u8]| Timestamp::from_wire(b).map(Json::Timestamp);
        Ok(match code {
            0..=0x1F => text(cut(at, code as usize)?),
            0x33 => text(sized(1)?),
            0x37 => text(sized(2)?),
            0x38 => text(sized(4)?),
            0x30 => Json::Null,
            0x31 => Json::Bool(true),
            0x32 => Json::Bool(false),
            // Numbers from decimal text, and those from decimal types.
            0x20..=0x2F | 0x60..=0x6F => number(cut(at, (code & 15) as usize + 1)?)?,
            // Those from 32-bit and 64-bit integers.
            0x40..=0x5F => number(cut(at, (code & 15) as usize)?)?,
            0x34 | 0x74 => number(sized(1)?)?,
            0x36 => Json::Double(f64::from_bits(super::value::float_bits(cut(at, 8)?, 8)?)),
            0x7F => Json::Float(f32::from_bits(super::value::float_bits(cut(at, 4)?, 4)? as u32)),
            0x39 => time(cut(at, 11)?)?,
            0x3C | 0x7D => time(cut(at, 7)?)?,
            0x7C => time(cut(at, 13)?)?,
            0x3D => Json::IntervalYM(IntervalYM::from_wire(cut(at, 5)?)?),
            0x3E => Json::IntervalDS(IntervalDS::from_wire(cut(at, 11)?)?),
            0x3A => Json::Binary(sized(2)?.to_vec()),
            0x3B => Json::Binary(sized(4)?.to_vec()),
            0x7E => Json::Binary(sized(1)?.to_vec()),
            _ => return Err(bad(format!("unknown node type {code:#04x}"))),
        })
    }
    fn container(&mut self, pos: usize, code: u8, at: &mut &'a [u8], depth: usize) -> Result<Json> {
        let w = if code & 0x20 != 0 { 4 } else { 2 };
        let array = code & 0x40 != 0;
        let id = if self.names.len() < 256 { 1 } else if self.names.len() < 65536 { 2 } else { 4 };
        let (n, ids) = if array {
            (self.count(at, code)?, &[][..])
        } else if code & 0x18 == 0x18 {
            // The names are those of another object.
            let other = uint(cut(at, w)?);
            let mut b = self.tree.get(other..).ok_or_else(|| bad("offset out of range"))?;
            let c = cut(&mut b, 1)?[0];
            if c & 0xC0 != 0x80 || c & 0x18 == 0x18 {
                return Err(bad("shared names point to no object"));
            }
            let n = self.count(&mut b, c)?;
            (n, cut(&mut b, n.saturating_mul(id))?)
        } else {
            let n = self.count(at, code)?;
            (n, cut(at, n.saturating_mul(id))?)
        };
        let base = if self.relative { pos } else { 0 };
        let offsets = cut(at, n.saturating_mul(w))?;
        let mut children = offsets.chunks(w).map(|o| base + uint(o));
        if array {
            return children.map(|o| self.node(o, depth + 1)).collect::<Result<_>>().map(Json::Array);
        }
        let mut m = Vec::with_capacity(n);
        for (i, o) in ids.chunks(id).zip(&mut children) {
            let name = uint(i).checked_sub(1).and_then(|i| self.names.get(i)).ok_or_else(|| bad("name out of range"))?.clone();
            m.push((name, self.node(o, depth + 1)?));
        }
        Ok(Json::Object(m))
    }
}

/// Lowest byte of the FNV-1a hash, by which names are ordered.
fn hash(name: &str) -> u8 {
    name.bytes().fold(0x811C_9DC5u32, |h, b| (h ^ b as u32).wrapping_mul(16_777_619)) as u8
}

fn collect<'a>(v: &'a Json, names: &mut HashMap<&'a str, usize>, depth: usize) -> Result<()> {
    if depth > DEPTH {
        return Err(bad("nested too deeply"));
    }
    match v {
        Json::Array(v) => v.iter().try_for_each(|x| collect(x, names, depth + 1)),
        Json::Object(m) => m.iter().try_for_each(|(k, x)| {
            if k.len() > 255 {
                return Err(bad("a name is longer than 255 bytes"));
            }
            names.insert(k, 0);
            collect(x, names, depth + 1)
        }),
        _ => Ok(()),
    }
}

fn encode(v: &Json) -> Result<Vec<u8>> {
    let mut ids = HashMap::new();
    collect(v, &mut ids, 0)?;
    let mut names: Vec<&str> = ids.keys().copied().collect();
    names.sort_by_key(|n| (hash(n), n.len(), *n));
    for (i, n) in names.iter().enumerate() {
        ids.insert(n, i + 1);
    }
    let mut heap = Vec::new();
    let mut offsets = Vec::new();
    for n in &names {
        offsets.push(heap.len());
        heap.push(n.len() as u8);
        heap.extend_from_slice(n.as_bytes());
    }
    let id = if names.len() < 256 { 1 } else if names.len() < 65536 { 2 } else { 4 };
    let mut e = Encoder { ids, id, w: 2, tree: Vec::new() };
    e.node(v)?;
    if e.tree.len() > 0xFFFF {
        e.w = 4;
        e.tree.clear();
        e.node(v)?;
    }
    let (Encoder { tree, w, .. }, names_w) = (e, if heap.len() > 0xFFFF { 4 } else { 2 });
    if tree.len() > u32::MAX as usize {
        return Err(bad("larger than 4 GB"));
    }
    let mut f = flag::INLINE_LEAF | flag::LENGTH_IN_CODE | if w == 4 { flag::TREE_UB4 } else { 0 };
    let mut out = MAGIC.to_vec();
    if !matches!(v, Json::Array(_) | Json::Object(_)) {
        out.extend((f | flag::SCALAR).to_be_bytes());
        put(&mut out, tree.len(), w);
        out.extend(tree);
        return Ok(out);
    }
    f |= flag::TINY_COUNT | match id { 1 => 0, 2 => flag::COUNT_UB2, _ => flag::COUNT_UB4 };
    if !names.is_empty() {
        f |= flag::HASH_UB1;
    }
    if names_w == 4 {
        f |= flag::NAMES_UB4;
    }
    out.extend(f.to_be_bytes());
    put(&mut out, names.len(), id);
    put(&mut out, heap.len(), names_w);
    put(&mut out, tree.len(), w);
    put(&mut out, 0, 2);
    out.extend(names.iter().map(|n| hash(n)));
    for o in offsets {
        put(&mut out, o, names_w);
    }
    out.extend(heap);
    out.extend(tree);
    Ok(out)
}

fn put(out: &mut Vec<u8>, n: usize, width: usize) {
    out.extend_from_slice(&(n as u32).to_be_bytes()[4 - width..]);
}

struct Encoder<'a> {
    ids: HashMap<&'a str, usize>,
    /// Width of name numbers and of offsets.
    id: usize,
    w: usize,
    tree: Vec<u8>,
}

impl Encoder<'_> {
    fn container(&mut self, code: u8, n: usize) {
        let (size, w) = if n < 256 { (0, 1) } else if n < 65536 { (8, 2) } else { (0x10, 4) };
        self.tree.push(code | size | if self.w == 4 { 0x20 } else { 0 });
        put(&mut self.tree, n, w);
    }
    /// Writes the children behind an array of their offsets.
    fn children<'b>(&mut self, n: usize, children: impl Iterator<Item = &'b Json>) -> Result<()> {
        let table = self.tree.len();
        self.tree.resize(table + n * self.w, 0);
        for (i, c) in children.enumerate() {
            let at = table + i * self.w;
            let pos = (self.tree.len() as u32).to_be_bytes();
            self.tree[at..at + self.w].copy_from_slice(&pos[4 - self.w..]);
            self.node(c)?;
        }
        Ok(())
    }
    fn sized(&mut self, codes: [(u8, usize); 3], b: &[u8]) -> Result<()> {
        let &(code, w) = codes.iter().find(|(_, w)| b.len() < 1 << (8 * w)).ok_or_else(|| bad("a value is larger than 4 GB"))?;
        self.tree.push(code);
        put(&mut self.tree, b.len(), w);
        self.tree.extend_from_slice(b);
        Ok(())
    }
    fn node(&mut self, v: &Json) -> Result<()> {
        let fixed = |t: &mut Vec<u8>, code: u8, b: &[u8]| {
            t.push(code);
            t.extend_from_slice(b);
        };
        let t = &mut self.tree;
        match v {
            Json::Null => t.push(0x30),
            Json::Bool(b) => t.push(if *b { 0x31 } else { 0x32 }),
            Json::Number(n) => match n.as_wire() {
                b if b.len() <= 16 => fixed(t, 0x20 | (b.len() - 1) as u8, b),
                b => self.sized([(0x34, 1); 3], b)?,
            },
            Json::Float(x) => fixed(t, 0x7F, &super::value::float_wire(x.to_bits() as u64, 4)),
            Json::Double(x) => fixed(t, 0x36, &super::value::float_wire(x.to_bits(), 8)),
            Json::String(s) if s.len() < 0x20 => fixed(t, s.len() as u8, s.as_bytes()),
            Json::String(s) => self.sized([(0x33, 1), (0x37, 2), (0x38, 4)], s.as_bytes())?,
            Json::Binary(b) => self.sized([(0x3A, 2), (0x3A, 2), (0x3B, 4)], b)?,
            Json::Timestamp(x) if x.zone != Zone::None => fixed(t, 0x7C, &x.to_timestamp_tz_wire()?),
            Json::Timestamp(x) if x.nanos != 0 => fixed(t, 0x39, &x.to_timestamp_wire()),
            Json::Timestamp(x) => fixed(t, 0x7D, &x.to_date_wire()),
            Json::IntervalYM(i) => fixed(t, 0x3D, &i.to_wire()),
            Json::IntervalDS(i) => fixed(t, 0x3E, &i.to_wire()),
            Json::Array(v) => {
                self.container(0xC0, v.len());
                self.children(v.len(), v.iter())?;
            }
            Json::Object(m) => {
                self.container(0x84, m.len());
                for (k, _) in m {
                    let id = self.ids[k.as_str()];
                    put(&mut self.tree, id, self.id);
                }
                self.children(m.len(), m.iter().map(|(_, v)| v))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Images made by the encoder of the original driver.
    fn vectors() -> Vec<(&'static str, Vec<u8>)> {
        include_str!("../../tests/data/oson.txt").lines().map(|l| l.split_once(' ').unwrap()).map(|(n, h)| (n, crate::auth::unhex(h.trim().as_bytes()).unwrap())).collect()
    }

    #[test]
    fn reads_images_of_the_original() {
        let text: HashMap<_, _> = vectors().iter().map(|(n, b)| (*n, Json::from_oson(b).unwrap())).collect();
        for (n, want) in [
            ("empty", "{}"),
            ("arr0", "[]"),
            ("scalar", "\"hi\""),
            ("num", "12.5"),
            ("t", "true"),
            ("nul", "null"),
            ("obj", r#"{"a":1,"name":"x","b":[true,false,null,-1.5,"yy"],"c":{"a":2}}"#),
            ("shared", r#"[{"a":1,"b":2},{"a":3,"b":4},{"b":5,"a":6}]"#),
            ("ext", r#"{"ds":"PT1H1M1.000005S","dt":"2024-02-29T01:02:03","l":123456789012,"bd":-0.001,"ts":"2024-02-29T13:14:15.123000","d":1.5,"f":2.5,"tz":"2024-02-29T13:14:15.000005+02:00","bin":"010203","ts0":"2024-02-29T13:14:15","i":7,"ym":"P1Y2M","e":""}"#),
        ] {
            let got = &text[n];
            if n == "ext" {
                let Json::Object(m) = want.parse::<Json>().unwrap() else { unreachable!() };
                for (k, v) in m {
                    assert_eq!(got[&*k].to_string(), v.to_string(), "{k}");
                }
            } else {
                assert_eq!(got.to_string(), want, "{n}");
            }
        }
        assert_eq!(text["k300"]["key299"].as_i64(), Some(299));
        assert_eq!(text["str300"][0].as_str().unwrap().len(), 300);
        assert_eq!((text["str70000"][0].as_str().unwrap().len(), text["str70000"][1].as_i64()), (70000, Some(1)));
        assert_eq!(text["longkey"]["k"].as_i64(), Some(2));
    }

    #[test]
    fn writes_images_it_reads() {
        for (n, b) in vectors() {
            let v = Json::from_oson(&b).unwrap();
            let own = v.to_oson().unwrap();
            assert_eq!(Json::from_oson(&own).unwrap(), v, "{n}");
            // Without shared names and small node counts, both encoders agree to the byte.
            if ["scalar", "num", "t", "nul"].contains(&n) {
                assert_eq!(own, b, "{n}");
            }
        }
        // Many names, numbered with two bytes, and a tree with wide offsets.
        let v = Json::object((0..70_000).map(|i| (format!("n{i}"), i)));
        assert_eq!(Json::from_oson(&v.to_oson().unwrap()).unwrap(), v);
        assert!(Json::object([("x".repeat(256), 1)]).to_oson().is_err());
    }

    #[test]
    fn survives_damaged_images() {
        for (_, b) in vectors().iter().filter(|(_, b)| b.len() < 400) {
            for i in 0..b.len() {
                let _ = Json::from_oson(&b[..i]).map(|v| v.to_string());
                for x in [0, 0x80, 0xC0, 0x9C, 0xFF] {
                    let mut c = b.clone();
                    c[i] = x;
                    let _ = Json::from_oson(&c);
                }
            }
        }
        // An array that contains itself.
        let mut b = vec![0xFF, 0x4A, 0x5A, 1, 0x20, 6, 0, 0, 0, 0, 6, 0, 0];
        b.extend([0xC0, 2, 0, 0, 0, 0]);
        assert!(Json::from_oson(&b).is_err());
    }

    #[test]
    fn text_form() {
        for s in [r#"{"a":[],"b":{},"c":"\"\\\n\u0001ü","d":-0.5,"e":1200}"#, "[[1,2],[3]]", "null", "\"\""] {
            assert_eq!(s.parse::<Json>().unwrap().to_string(), s);
        }
        assert_eq!(" [ 1.5e3 , \"\\u00e4\\ud83d\\ude00\\/\" ] ".parse::<Json>().unwrap().to_string(), "[1500,\"ä😀/\"]");
        for s in ["", "[1,]", "{\"a\"}", "{a:1}", "01", "1.", "\"\\x\"", "\"a", "[1", "\"\\ud800\"", "tru", "1 2", "\"\n\""] {
            assert!(s.parse::<Json>().is_err(), "{s}");
        }
        assert!("[".repeat(100_000).parse::<Json>().is_err());
        assert_eq!(Json::from(vec![Some(1), None]).to_string(), "[1,null]");
        assert_eq!(Json::Double(f64::INFINITY).to_string(), "\"Inf\"");
        assert_eq!(Json::IntervalDS(IntervalDS::from_nanos(-1_500_000_000).unwrap()).to_string(), "\"PT-1.5S\"");
        assert_eq!(Json::IntervalYM(IntervalYM(0)).to_string(), "\"P0M\"");
    }

    /// Prints images for checking them with the original decoder.
    #[test]
    #[ignore]
    fn print_images() {
        for (n, b) in vectors() {
            println!("OSON {n} {}", crate::auth::hex(&Json::from_oson(&b).unwrap().to_oson().unwrap()));
        }
    }

    #[test]
    fn ascii_text() {
        let v = Json::object([("é", "😀")]);
        assert_eq!(v.to_ascii(), r#"{"\u00e9":"\ud83d\ude00"}"#);
        assert_eq!(v.to_ascii().parse::<Json>().unwrap(), v);
    }
}
