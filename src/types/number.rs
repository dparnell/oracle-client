//! Oracle NUMBER: a base-100 decimal with up to 20 mantissa bytes.
use crate::error::{Error, Result};
use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;

/// An exact Oracle `NUMBER`, kept in its wire representation.
///
/// Comparison, addition, subtraction, multiplication and division follow NUMBER semantics
/// (40 significant decimal digits, half-up rounding).
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Number(Vec<u8>);

/// Sign, decimal digits (no leading or trailing zeros) and the power of ten of the last digit.
#[derive(Clone, Debug)]
struct Dec {
    neg: bool,
    digits: Vec<u8>,
    exp: i32,
}

const MAX_DIGITS: usize = 40;

impl Dec {
    fn normal(mut self) -> Dec {
        let lead = self.digits.iter().take_while(|&&d| d == 0).count();
        self.digits.drain(..lead);
        while self.digits.last() == Some(&0) {
            self.digits.pop();
            self.exp += 1;
        }
        if self.digits.is_empty() {
            self.neg = false;
            self.exp = 0;
        }
        self
    }
    /// Keeps only digits at or above 10^place.
    fn round_at(mut self, place: i32, half_up: bool) -> Dec {
        let drop = place - self.exp;
        if drop <= 0 {
            return self;
        }
        let drop = drop as usize;
        let up = half_up && drop <= self.digits.len() && self.digits[self.digits.len() - drop] >= 5;
        self.digits.truncate(self.digits.len().saturating_sub(drop));
        self.exp = place;
        if up {
            let mut i = self.digits.len();
            loop {
                if i == 0 {
                    self.digits.insert(0, 1);
                    break;
                }
                i -= 1;
                if self.digits[i] == 9 {
                    self.digits[i] = 0;
                } else {
                    self.digits[i] += 1;
                    break;
                }
            }
        }
        self.normal()
    }
    fn limit(self, max: usize) -> Dec {
        let s = self.normal();
        let over = s.digits.len() as i32 - max as i32;
        if over > 0 {
            let p = s.exp + over;
            s.round_at(p, true)
        } else {
            s
        }
    }
    /// Digits padded so that the last digit has weight 10^exp.
    fn aligned(&self, exp: i32) -> Vec<u8> {
        let mut d = self.digits.clone();
        d.resize(d.len() + (self.exp - exp) as usize, 0);
        d
    }
}

fn cmp_mag(a: &[u8], b: &[u8]) -> Ordering {
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}
fn add_mag(a: &[u8], b: &[u8]) -> Vec<u8> {
    let (mut c, mut out) = (0, Vec::new());
    for i in 0..a.len().max(b.len()) {
        let s = a.iter().rev().nth(i).unwrap_or(&0) + b.iter().rev().nth(i).unwrap_or(&0) + c;
        out.push(s % 10);
        c = s / 10;
    }
    out.push(c);
    out.reverse();
    out
}
fn sub_mag(a: &[u8], b: &[u8]) -> Vec<u8> {
    let (mut c, mut out) = (0i8, Vec::new());
    for i in 0..a.len() {
        let mut s = *a.iter().rev().nth(i).unwrap() as i8 - *b.iter().rev().nth(i).unwrap_or(&0) as i8 - c;
        c = (s < 0) as i8;
        if s < 0 {
            s += 10;
        }
        out.push(s as u8);
    }
    out.reverse();
    out
}

impl Number {
    pub fn zero() -> Number {
        Number(vec![0x80])
    }
    /// Wraps the wire representation.
    pub fn from_wire(b: &[u8]) -> Result<Number> {
        let ok = match b {
            [] => false,
            [0x80] | [0] | [0xff, 0x65] => true,
            [h, m @ ..] if h & 0x80 != 0 => m.len() <= 20 && !m.is_empty() && m.iter().all(|d| (1..=100).contains(d)),
            [_, m @ ..] => {
                let m = m.strip_suffix(&[102]).unwrap_or(m);
                m.len() <= 20 && !m.is_empty() && m.iter().all(|d| (2..=101).contains(d))
            }
        };
        if ok {
            Ok(Number(b.to_vec()))
        } else {
            Err(Error::Convert(format!("invalid NUMBER {b:02x?}")))
        }
    }
    pub fn as_wire(&self) -> &[u8] {
        &self.0
    }
    pub fn is_infinite(&self) -> bool {
        self.0 == [0] || self.0 == [0xff, 0x65]
    }
    pub fn is_zero(&self) -> bool {
        self.0 == [0x80]
    }
    pub fn is_negative(&self) -> bool {
        self.0[0] & 0x80 == 0
    }
    pub fn is_integer(&self) -> bool {
        !self.is_infinite() && self.dec().exp >= 0
    }

    fn dec(&self) -> Dec {
        let b = &self.0;
        if self.is_zero() || self.is_infinite() {
            return Dec { neg: false, digits: vec![], exp: 0 };
        }
        let neg = self.is_negative();
        let (e, m): (i32, Vec<u8>) = if neg {
            let m = b[1..].strip_suffix(&[102]).unwrap_or(&b[1..]);
            ((!b[0] & 0x7f) as i32 - 65, m.iter().map(|d| 101 - d).collect())
        } else {
            ((b[0] & 0x7f) as i32 - 65, b[1..].iter().map(|d| d - 1).collect())
        };
        let digits = m.iter().flat_map(|d| [d / 10, d % 10]).collect();
        Dec { neg, digits, exp: (e - m.len() as i32 + 1) * 2 }.normal()
    }

    fn from_dec(d: Dec) -> Result<Number> {
        let mut d = d.limit(MAX_DIGITS);
        if d.digits.is_empty() {
            return Ok(Number::zero());
        }
        // Align to base 100; a misaligned 40-digit value needs 21 bytes, so round to 39 digits.
        if d.exp.rem_euclid(2) == 1 {
            d.digits.push(0);
            d.exp -= 1;
        }
        if d.digits.len() % 2 == 1 {
            d.digits.insert(0, 0);
        }
        if d.digits.len() > MAX_DIGITS {
            return Number::from_dec(d.limit(MAX_DIGITS - 1));
        }
        let m: Vec<u8> = d.digits.chunks(2).map(|c| c[0] * 10 + c[1]).collect();
        let e = d.exp / 2 + m.len() as i32 - 1;
        if e > 62 {
            return Err(Error::Convert("numeric overflow".into()));
        }
        if e < -65 {
            return Ok(Number::zero());
        }
        let mut out = vec![(e + 65) as u8 | 0x80];
        if d.neg {
            out[0] = !out[0];
            out.extend(m.iter().map(|x| 101 - x));
            if m.len() < 20 {
                out.push(102);
            }
        } else {
            out.extend(m.iter().map(|x| x + 1));
        }
        Ok(Number(out))
    }

    pub fn abs(&self) -> Number {
        if self.is_negative() { self.neg() } else { self.clone() }
    }
    #[allow(clippy::should_implement_trait)]
    pub fn neg(&self) -> Number {
        match self.0.as_slice() {
            [0] => Number(vec![0xff, 0x65]),
            [0xff, 0x65] => Number(vec![0]),
            _ => {
                let mut d = self.dec();
                d.neg = !d.neg;
                Number::from_dec(d.normal()).expect("same magnitude")
            }
        }
    }
    fn finite(&self, o: &Number) -> Result<(Dec, Dec)> {
        if self.is_infinite() || o.is_infinite() {
            return Err(Error::Convert("arithmetic on infinite NUMBER".into()));
        }
        Ok((self.dec(), o.dec()))
    }
    pub fn checked_add(&self, o: &Number) -> Result<Number> {
        let (a, b) = self.finite(o)?;
        if a.digits.is_empty() {
            return Ok(o.clone());
        }
        if b.digits.is_empty() {
            return Ok(self.clone());
        }
        let exp = a.exp.min(b.exp);
        let (x, y) = (a.aligned(exp), b.aligned(exp));
        let (neg, digits) = if a.neg == b.neg {
            (a.neg, add_mag(&x, &y))
        } else if cmp_mag(&x, &y) != Ordering::Less {
            (a.neg, sub_mag(&x, &y))
        } else {
            (b.neg, sub_mag(&y, &x))
        };
        Number::from_dec(Dec { neg, digits, exp })
    }
    pub fn checked_sub(&self, o: &Number) -> Result<Number> {
        self.checked_add(&o.neg())
    }
    pub fn checked_mul(&self, o: &Number) -> Result<Number> {
        let (a, b) = self.finite(o)?;
        let mut acc = vec![0u32; a.digits.len() + b.digits.len()];
        for (i, x) in a.digits.iter().enumerate() {
            for (j, y) in b.digits.iter().enumerate() {
                acc[i + j + 1] += *x as u32 * *y as u32;
            }
        }
        for i in (1..acc.len()).rev() {
            acc[i - 1] += acc[i] / 10;
            acc[i] %= 10;
        }
        Number::from_dec(Dec { neg: a.neg != b.neg, digits: acc.iter().map(|&d| d as u8).collect(), exp: a.exp + b.exp })
    }
    pub fn checked_div(&self, o: &Number) -> Result<Number> {
        let (a, b) = self.finite(o)?;
        if b.digits.is_empty() {
            return Err(Error::Convert("divisor is equal to zero".into()));
        }
        // Schoolbook long division producing enough digits to round correctly.
        let want = MAX_DIGITS + 2 + b.digits.len();
        let mut num = a.digits.clone();
        let pad = want.saturating_sub(num.len());
        num.resize(num.len() + pad, 0);
        let (mut rem, mut q) = (Vec::<u8>::new(), Vec::new());
        for d in num {
            rem.push(d);
            let z = rem.iter().take_while(|&&x| x == 0).count();
            rem.drain(..z);
            let mut n = 0;
            while cmp_mag(&rem, &b.digits) != Ordering::Less {
                rem = sub_mag(&rem, &b.digits);
                let z = rem.iter().take_while(|&&x| x == 0).count();
                rem.drain(..z);
                n += 1;
            }
            q.push(n);
        }
        Number::from_dec(Dec { neg: a.neg != b.neg, digits: q, exp: a.exp - pad as i32 - b.exp })
    }
    /// Rounds half away from zero to `places` decimal places (negative rounds left of the point).
    pub fn round(&self, places: i32) -> Number {
        if self.is_infinite() { return self.clone(); }
        Number::from_dec(self.dec().round_at(-places, true)).unwrap_or_else(|_| self.clone())
    }
    /// Truncates to `places` decimal places.
    pub fn trunc(&self, places: i32) -> Number {
        if self.is_infinite() { return self.clone(); }
        Number::from_dec(self.dec().round_at(-places, false)).unwrap_or_else(|_| self.clone())
    }

    pub fn to_i128(&self) -> Result<i128> {
        let err = || Error::Convert(format!("{self} is not an integer in range"));
        if !self.is_integer() {
            return Err(err());
        }
        let d = self.dec();
        let mut v: i128 = 0;
        for x in d.aligned(0) {
            v = v.checked_mul(10).and_then(|v| v.checked_add(x as i128)).ok_or_else(err)?;
        }
        Ok(if d.neg { -v } else { v })
    }
    pub fn to_f64(&self) -> f64 {
        match self.0.as_slice() {
            [0] => f64::NEG_INFINITY,
            [0xff, 0x65] => f64::INFINITY,
            _ => {
                let d = self.dec();
                let s: String = d.digits.iter().map(|x| (b'0' + x) as char).collect();
                let v: f64 = format!("{}e{}", if s.is_empty() { "0" } else { &s }, d.exp).parse().unwrap_or(f64::NAN);
                if d.neg { -v } else { v }
            }
        }
    }
    /// Shortest decimal that round-trips the double.
    pub fn from_f64(v: f64) -> Result<Number> {
        if v.is_nan() {
            Err(Error::Convert("NaN is not a NUMBER".into()))
        } else if v.is_infinite() {
            Ok(Number(if v > 0.0 { vec![0xff, 0x65] } else { vec![0] }))
        } else {
            format!("{v:e}").parse()
        }
    }
}

const PI: &str = "3.141592653589793238462643383279502884197";
const LN_10: &str = "2.302585092994045684017991454684364207601";

/// Functions, computed with 40 digits; the last few may be off.
impl Number {
    /// Digits without sign or exponent.
    pub(crate) fn plain(&self) -> String {
        self.abs().to_string()
    }
    /// Power of ten of the first digit.
    pub(crate) fn exponent(&self) -> i32 {
        let d = self.dec();
        d.exp + d.digits.len() as i32 - 1
    }
    /// Multiplies by a power of ten.
    pub fn scale10(&self, n: i32) -> Result<Number> {
        if self.is_infinite() {
            return Ok(self.clone());
        }
        let mut d = self.dec();
        d.exp += n;
        Number::from_dec(d.normal())
    }
    pub fn pi() -> Number {
        PI.parse().expect("constant")
    }
    /// Largest integer not above the value.
    pub fn floor(&self) -> Number {
        let t = self.trunc(0);
        if t > *self { t.checked_sub(&1.into()).unwrap_or(t) } else { t }
    }
    /// Smallest integer not below the value.
    pub fn ceil(&self) -> Number {
        self.neg().floor().neg()
    }
    /// Remainder with the sign of `self`, as `MOD`; the value itself if `o` is zero.
    pub fn modulo(&self, o: &Number) -> Result<Number> {
        if o.is_zero() {
            return Ok(self.clone());
        }
        self.checked_sub(&self.checked_div(o)?.trunc(0).checked_mul(o)?)
    }
    /// Raises to an integer power.
    pub fn powi(&self, n: i32) -> Result<Number> {
        let (mut r, mut b, mut e) = (Number::from(1), self.clone(), n.unsigned_abs());
        while e > 0 {
            if e & 1 == 1 {
                r = r.checked_mul(&b)?;
            }
            e >>= 1;
            if e > 0 {
                b = b.checked_mul(&b)?;
            }
        }
        if n < 0 { Number::from(1).checked_div(&r) } else { Ok(r) }
    }
    /// Raises to any power.
    pub fn power(&self, y: &Number) -> Result<Number> {
        match y.to_i128().ok().and_then(|n| i32::try_from(n).ok()) {
            Some(n) => self.powi(n),
            None if self.is_zero() => Ok(Number::zero()),
            None => self.ln()?.checked_mul(y)?.exp(),
        }
    }
    pub fn sqrt(&self) -> Result<Number> {
        if self.is_negative() && !self.is_zero() {
            return Err(Error::Convert("square root of a negative number".into()));
        }
        if self.is_zero() || self.is_infinite() {
            return Ok(self.clone());
        }
        let half: Number = "0.5".parse()?;
        let mut y = Number::from_f64(self.to_f64().sqrt())?;
        for _ in 0..3 {
            y = y.checked_add(&self.checked_div(&y)?)?.checked_mul(&half)?;
        }
        Ok(y)
    }
    /// Sums `first`, `first·factor(1)`, … until terms no longer matter.
    fn series(first: Number, mut factor: impl FnMut(i32) -> Result<Number>) -> Result<Number> {
        let (mut sum, mut term) = (first.clone(), first);
        for i in 1..200 {
            term = term.checked_mul(&factor(i)?)?;
            if term.is_zero() || term.exponent() < sum.exponent().min(0) - 42 {
                break;
            }
            sum = sum.checked_add(&term)?;
        }
        Ok(sum)
    }
    pub fn exp(&self) -> Result<Number> {
        let ln10: Number = LN_10.parse()?;
        let k = self.checked_div(&ln10)?.round(0);
        let r = self.checked_sub(&k.checked_mul(&ln10)?)?;
        let k = k.to_i128()?;
        if k < -140 {
            return Ok(Number::zero());
        }
        Number::series(1.into(), |i| r.checked_div(&i.into()))?.scale10(k.min(1000) as i32)
    }
    /// Natural logarithm.
    pub fn ln(&self) -> Result<Number> {
        if self.is_negative() || self.is_zero() {
            return Err(Error::Convert("logarithm of a number that is not positive".into()));
        }
        if self.is_infinite() {
            return Ok(self.clone());
        }
        let e = self.exponent();
        let m = self.scale10(-e)?;
        let mut y = Number::from_f64(m.to_f64().ln())?;
        for _ in 0..2 {
            let x = y.exp()?;
            y = y.checked_add(&m.checked_sub(&x)?.checked_mul(&2.into())?.checked_div(&m.checked_add(&x)?)?)?;
        }
        y.checked_add(&LN_10.parse::<Number>()?.checked_mul(&e.into())?)
    }
    /// Logarithm to the given base.
    pub fn log(&self, base: &Number) -> Result<Number> {
        self.ln()?.checked_div(&base.ln()?)
    }
    /// Reduces an angle to at most half a turn.
    fn reduced(&self) -> Result<Number> {
        let turn = Number::pi().checked_mul(&2.into())?;
        self.checked_sub(&self.checked_div(&turn)?.round(0).checked_mul(&turn)?)
    }
    pub fn sin(&self) -> Result<Number> {
        let x = self.reduced()?;
        let q = x.checked_mul(&x)?.neg();
        Number::series(x, |i| q.checked_div(&(2 * i * (2 * i + 1)).into()))
    }
    pub fn cos(&self) -> Result<Number> {
        let x = self.reduced()?;
        let q = x.checked_mul(&x)?.neg();
        Number::series(1.into(), |i| q.checked_div(&(2 * i * (2 * i - 1)).into()))
    }
    pub fn tan(&self) -> Result<Number> {
        self.sin()?.checked_div(&self.cos()?)
    }
    pub fn atan(&self) -> Result<Number> {
        let y = Number::from_f64(self.to_f64().atan())?;
        let (s, c) = (y.sin()?, y.cos()?);
        // Tangent of the remaining error, small enough for two terms of the series.
        let z = self.checked_mul(&c)?.checked_sub(&s)?.checked_div(&c.checked_add(&self.checked_mul(&s)?)?)?;
        y.checked_add(&z)?.checked_sub(&z.powi(3)?.checked_div(&3.into())?)
    }
    /// Angle of the point (`x`, `self`).
    pub fn atan2(&self, x: &Number) -> Result<Number> {
        if x.is_zero() {
            if self.is_zero() {
                return Err(Error::Convert("angle of the origin".into()));
            }
            let q = Number::pi().checked_div(&2.into())?;
            return Ok(if self.is_negative() { q.neg() } else { q });
        }
        let a = self.checked_div(x)?.atan()?;
        match (x.is_negative(), self.is_negative()) {
            (false, _) => Ok(a),
            (true, true) => a.checked_sub(&Number::pi()),
            (true, false) => a.checked_add(&Number::pi()),
        }
    }
    pub fn asin(&self) -> Result<Number> {
        let c = Number::from(1).checked_sub(&self.checked_mul(self)?)?;
        if c.is_negative() && !c.is_zero() {
            return Err(Error::Convert("argument must be between -1 and 1".into()));
        }
        self.atan2(&c.sqrt()?)
    }
    pub fn acos(&self) -> Result<Number> {
        Number::pi().checked_div(&2.into())?.checked_sub(&self.asin()?)
    }
    /// `(e^x + sign·e^-x) / 2`
    fn hyperbolic(&self, sign: i32) -> Result<Number> {
        self.exp()?.checked_add(&self.neg().exp()?.checked_mul(&sign.into())?)?.checked_div(&2.into())
    }
    pub fn sinh(&self) -> Result<Number> {
        // Close to zero the two exponentials would cancel.
        if self.abs() < Number::from(1) {
            let q = self.checked_mul(self)?;
            return Number::series(self.clone(), |i| q.checked_div(&(2 * i * (2 * i + 1)).into()));
        }
        self.hyperbolic(-1)
    }
    pub fn cosh(&self) -> Result<Number> {
        self.hyperbolic(1)
    }
    pub fn tanh(&self) -> Result<Number> {
        self.sinh()?.checked_div(&self.cosh()?)
    }
}

impl From<i128> for Number {
    fn from(v: i128) -> Number {
        let digits = v.unsigned_abs().to_string().bytes().map(|b| b - b'0').collect();
        Number::from_dec(Dec { neg: v < 0, digits, exp: 0 }).expect("i128 fits NUMBER")
    }
}
macro_rules! from_int { ($($t:ty)*) => { $(impl From<$t> for Number { fn from(v: $t) -> Number { (v as i128).into() } })* } }
from_int!(i8 i16 i32 i64 isize u8 u16 u32 u64 usize);

impl FromStr for Number {
    type Err = Error;
    fn from_str(s: &str) -> Result<Number> {
        let bad = || Error::Convert(format!("invalid number {s:?}"));
        let t = s.trim();
        let (neg, t) = match t.as_bytes().first() {
            Some(b'-') => (true, &t[1..]),
            Some(b'+') => (false, &t[1..]),
            _ => (false, t),
        };
        let (m, e) = match t.split_once(['e', 'E']) {
            Some((m, e)) => (m, e.parse::<i32>().map_err(|_| bad())?),
            None => (t, 0),
        };
        let (i, f) = m.split_once('.').unwrap_or((m, ""));
        if i.is_empty() && f.is_empty() || !i.bytes().chain(f.bytes()).all(|b| b.is_ascii_digit()) {
            return Err(bad());
        }
        let digits = i.bytes().chain(f.bytes()).map(|b| b - b'0').collect();
        let exp = e.checked_sub(f.len() as i32).filter(|e| e.abs() < 10_000).ok_or_else(bad)?;
        Number::from_dec(Dec { neg, digits, exp })
    }
}

impl PartialOrd for Number {
    fn partial_cmp(&self, o: &Number) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Number {
    /// The wire format is order preserving.
    fn cmp(&self, o: &Number) -> Ordering {
        self.0.cmp(&o.0)
    }
}

impl fmt::Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_infinite() {
            return f.write_str(if self.is_negative() { "-~" } else { "~" });
        }
        let d = self.dec();
        let mut s: String = d.digits.iter().map(|x| (b'0' + x) as char).collect();
        if s.is_empty() {
            s.push('0');
        }
        if d.exp >= 0 {
            s.extend(std::iter::repeat_n('0', d.exp as usize));
        } else {
            let frac = -d.exp as usize;
            if s.len() <= frac {
                s.insert_str(0, &"0".repeat(frac + 1 - s.len()));
            }
            s.insert(s.len() - frac, '.');
        }
        f.pad_integral(!d.neg, "", &s)
    }
}
impl fmt::Debug for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Number({self})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> Number {
        s.parse().unwrap()
    }

    #[test]
    fn functions() {
        let near = |a: Result<Number>, b: &str| {
            let (a, b) = (a.unwrap(), n(b));
            let d = a.checked_sub(&b).unwrap().abs();
            assert!(d.is_zero() || d.exponent() < b.exponent() - 34, "{a} {b}");
        };
        near(n("2").sqrt(), "1.414213562373095048801688724209698078570");
        near(n("1").exp(), "2.718281828459045235360287471352662497757");
        near(n("2").ln(), "0.6931471805599453094172321214581765680755");
        near(n("1").sin(), "0.8414709848078965066525023216302989996226");
        near(n("1").cos(), "0.5403023058681397174009366074429766037323");
        near(n("1").atan(), "0.7853981633974483096156608458198757210493");
        near(n("0.5").asin(), "0.5235987755982988730771072305465838140329");
        near(n("1").tanh(), "0.7615941559557648881194582826047935904128");
        near(n("2").power(&n("0.5")), "1.414213562373095048801688724209698078570");
        assert_eq!(n("2").powi(-2).unwrap(), n("0.25"));
        assert_eq!((n("-1.5").floor(), n("-1.5").ceil(), n("-7").modulo(&n("3")).unwrap()), (n("-2"), n("-1"), n("-1")));
        assert!(n("-1").sqrt().is_err() && n("0").ln().is_err() && n("2").asin().is_err() && n("1000").exp().is_err());
        assert!(n("0").atan2(&n("0")).is_err());
    }

    #[test]
    fn documented_encodings() {
        // Reference values from DUMP() in the Oracle documentation and support notes.
        assert_eq!(n("0").as_wire(), [128]);
        assert_eq!(n("1").as_wire(), [193, 2]);
        assert_eq!(n("10").as_wire(), [193, 11]);
        assert_eq!(n("100").as_wire(), [194, 2]);
        assert_eq!(n("123").as_wire(), [194, 2, 24]);
        assert_eq!(n("-123").as_wire(), [61, 100, 78, 102]);
        assert_eq!(n("123456.789").as_wire(), [195, 13, 35, 57, 79, 91]);
        assert_eq!(n("0.01").as_wire(), [192, 2]);
        assert_eq!(n("-1").as_wire(), [62, 100, 102]);
    }

    #[test]
    fn text_round_trip() {
        for s in ["0", "1", "-1", "0.5", "-0.05", "123456789012345678901234567890", "0.000000000000000000000001", "99999999999999999999999999999999999999", "-123.456", "1000000"] {
            assert_eq!(n(s).to_string(), s);
            assert_eq!(Number::from_wire(n(s).as_wire()).unwrap(), n(s));
        }
        assert_eq!(n("1.50e3").to_string(), "1500");
        assert_eq!(n("+.5").to_string(), "0.5");
        for s in ["", ".", "1x", "--1", "1e", "e5"] {
            assert!(s.parse::<Number>().is_err(), "{s}");
        }
    }

    #[test]
    fn limits() {
        assert!("1e126".parse::<Number>().is_err());
        assert_eq!(n("1e125").to_f64(), 1e125);
        assert_eq!(n("1e-131"), Number::zero());
        assert_eq!(n(&"9".repeat(41)).to_string(), format!("1{}", "0".repeat(41)));
    }

    #[test]
    fn arithmetic() {
        assert_eq!(n("0.1").checked_add(&n("0.2")).unwrap(), n("0.3"));
        assert_eq!(n("1").checked_sub(&n("1.001")).unwrap(), n("-0.001"));
        assert_eq!(n("-12.5").checked_mul(&n("4")).unwrap(), n("-50"));
        assert_eq!(n("1").checked_div(&n("3")).unwrap().to_string(), format!("0.{}", "3".repeat(40)));
        assert_eq!(n("144").checked_div(&n("-12")).unwrap(), n("-12"));
        assert!(n("1").checked_div(&n("0")).is_err());
        assert_eq!(n("2.345").round(2), n("2.35"));
        assert_eq!(n("-2.345").trunc(2), n("-2.34"));
        assert_eq!(n("1250").round(-2), n("1300"));
        assert_eq!(n("0.4").round(0), n("0"));
        assert_eq!(n("99.9").round(0), n("100"));
    }

    #[test]
    fn ordering_and_conversion() {
        let mut v = [n("5"), n("-100"), n("0"), n("-1.5"), n("0.001"), n("1e20")];
        v.sort();
        assert_eq!(v.map(|x| x.to_string()), ["-100", "-1.5", "0", "0.001", "5", "100000000000000000000"]);
        assert_eq!(n("-42").to_i128().unwrap(), -42);
        assert!(n("1.5").to_i128().is_err());
        assert_eq!(Number::from(i64::MIN).to_i128().unwrap(), i64::MIN as i128);
        for f in [0.0, 1.5, -2.25e-10, 1e100, std::f64::consts::PI] {
            assert_eq!(Number::from_f64(f).unwrap().to_f64(), f);
        }
    }

    #[test]
    fn invalid_wire_is_rejected() {
        for b in [&[][..], &[193], &[193, 0], &[193, 101], &[62, 1]] {
            assert!(Number::from_wire(b).is_err(), "{b:?}");
        }
    }
}
