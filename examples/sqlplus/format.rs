//! Turning numbers and texts into the characters of a report column.
use oraclient::Number;

/// The model of `COLUMN ... FORMAT`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Format {
    /// `A20`
    Text(usize),
    /// `$99,990.99`
    Number(String),
    /// `DATE`: a number is a Julian day.
    Date,
}

/// Longest `A` format.
const WIDEST: usize = 60000;

impl Format {
    /// Parses a format model. `None` if it is not valid.
    pub fn parse(text: &str) -> Option<Format> {
        if let Some(digits) = text.strip_prefix(['a', 'A']) {
            return digits.parse().ok().filter(|n| (1..=WIDEST).contains(n)).map(Format::Text);
        }
        if ["DATE", "D"].iter().any(|d| d.eq_ignore_ascii_case(text)) {
            return Some(Format::Date);
        }
        is_number_model(text).then(|| Format::Number(text.to_string()))
    }

    /// Characters a formatted value takes.
    pub fn width(&self) -> usize {
        match self {
            Format::Text(n) => *n,
            Format::Number(model) => format_number(&Number::zero(), unfilled(model)).chars().count(),
            Format::Date => 8,
        }
    }
}

/// The model without `FM`, whose results all have the same length.
fn unfilled(model: &str) -> &str {
    match model.get(..2) {
        Some(p) if p.eq_ignore_ascii_case("fm") => &model[2..],
        _ => model,
    }
}

/// The model with a dollar sign for the local currency symbol.
fn with_dollar(model: &str) -> String {
    if model.to_ascii_uppercase().contains("EEEE") {
        model.to_string()
    } else {
        model.replace(['L', 'l'], "$")
    }
}

fn is_number_model(model: &str) -> bool {
    unfilled(model).eq_ignore_ascii_case("rn") || Number::zero().to_text(&with_dollar(model)).is_ok()
}

/// A number according to a model, filled with `#` if it does not fit.
pub fn format_number(n: &Number, model: &str) -> String {
    n.to_text(&with_dollar(model)).unwrap_or_default()
}

/// A decimal number: `0.d1d2d3... * 10^point`.
struct Decimal {
    negative: bool,
    digits: Vec<u8>,
    point: i32,
}

impl Decimal {
    fn parse(text: &str) -> Decimal {
        let negative = text.starts_with('-');
        let (mantissa, exponent) =
            text.trim_start_matches(['-', '+']).split_once(['e', 'E']).unwrap_or((text.trim_start_matches(['-', '+']), "0"));
        let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        let mut digits: Vec<u8> = whole.bytes().chain(fraction.bytes()).map(|b| b - b'0').collect();
        let mut point = whole.len() as i32 + exponent.parse::<i32>().unwrap_or(0);
        let zeros = digits.iter().take_while(|&&d| d == 0).count();
        digits.drain(..zeros);
        point -= zeros as i32;
        let mut n = Decimal { negative, digits, point };
        n.trim();
        n
    }

    fn trim(&mut self) {
        while self.digits.last() == Some(&0) {
            self.digits.pop();
        }
    }

    /// Keeps `count` digits, rounding half up.
    fn round(&mut self, count: i32) {
        let count = count.max(-1);
        if count < 0 {
            self.digits.clear();
        } else if (count as usize) < self.digits.len() {
            let up = self.digits[count as usize] >= 5;
            self.digits.truncate(count as usize);
            if up {
                let mut i = self.digits.len();
                while i > 0 && self.digits[i - 1] == 9 {
                    i -= 1;
                }
                self.digits.truncate(i);
                match self.digits.last_mut() {
                    Some(d) => *d += 1,
                    None => {
                        self.digits.push(1);
                        self.point += 1;
                    }
                }
            }
            self.trim();
        }
    }

    fn sign(&self) -> &'static str {
        if self.negative {
            "-"
        } else {
            ""
        }
    }

    fn plain(&self) -> String {
        let digit = |i: i32| usize::try_from(i).ok().and_then(|i| self.digits.get(i)).map_or('0', |d| (b'0' + d) as char);
        let mut text = self.sign().to_string();
        text.extend((0..self.point).map(digit));
        if self.digits.len() as i32 > self.point {
            text.push('.');
            text.extend((self.point..self.digits.len() as i32).map(digit));
        }
        text
    }

    /// With an exponent, in exactly `width` characters if that is possible.
    fn scientific(mut self, width: i32) -> Option<String> {
        loop {
            let exponent = self.point - 1;
            let sign = if exponent < 0 { '-' } else { '+' };
            let suffix = format!("E{sign}{:02}", exponent.abs());
            let decimals = width - self.negative as i32 - 2 - suffix.len() as i32;
            if decimals < 1 {
                return None;
            }
            self.round(decimals + 1);
            // Rounding 9.99 up changes the exponent and maybe the room it needs.
            if self.point - 1 == exponent {
                let mut digits = self.digits.iter().map(|d| (b'0' + d) as char).chain(std::iter::repeat('0'));
                let first = digits.next().unwrap_or('0');
                let rest: String = digits.take(decimals as usize).collect();
                return Some(format!("{}{first}.{rest}{suffix}", self.sign()));
            }
        }
    }
}

/// A number in at most `width` characters, as it is shown without a format. Digits after the point are rounded as
/// needed; numbers that are too large or lose too much get an exponent, and `#` if not even that fits.
pub fn general_number(n: &Number, width: usize) -> String {
    let mut d = Decimal::parse(&n.to_string());
    if d.digits.is_empty() {
        return "0".into();
    }
    let plain = d.plain();
    if plain.len() <= width {
        return plain;
    }
    let room = width as i32 - d.negative as i32;
    let overflow = || "#".repeat(width);
    if d.point > room {
        return d.scientific(width as i32).unwrap_or_else(overflow);
    }
    // Four leading zeros are as good as an exponent.
    if d.point < -4 {
        let copy = Decimal { digits: d.digits.clone(), ..d };
        if let Some(text) = copy.scientific(width as i32) {
            // Without an exponent there may be room for the same digits.
            let plain = Decimal::parse(&text).plain();
            return if text.contains("0E") && plain.len() <= width { plain } else { text };
        }
    }
    let whole = d.point.max(0);
    let decimals = (room - whole - 1).max(0);
    d.round(d.point + decimals);
    if d.digits.is_empty() {
        return "0".into();
    }
    let text = d.plain();
    if text.len() > width {
        d.scientific(width as i32).unwrap_or_else(overflow)
    } else {
        text
    }
}

/// A binary floating-point number in at most `width` characters, always with an exponent of three digits.
pub fn general_float(v: f64, single: bool, width: usize) -> String {
    if v.is_nan() {
        return "Nan".into();
    }
    if v.is_infinite() {
        return if v < 0.0 { "-Inf".into() } else { "Inf".into() };
    }
    if v == 0.0 {
        return "0".into();
    }
    let digits = if single { 9 } else { 17 };
    let d = Decimal::parse(&format!("{:.*e}", digits - 1, v));
    d.float(width as i32)
}

impl Decimal {
    fn float(mut self, width: i32) -> String {
        for _ in 0..2 {
            let exponent = self.point - 1;
            let decimals = width - self.negative as i32 - 7;
            if decimals < 1 {
                return "#".repeat(width.max(0) as usize);
            }
            self.round(decimals + 1);
            if self.point - 1 != exponent {
                continue;
            }
            let sign = if exponent < 0 { '-' } else { '+' };
            let mut digits = self.digits.iter().map(|d| (b'0' + d) as char);
            let first = digits.next().unwrap_or('0');
            let rest: String = digits.collect();
            let rest = if rest.is_empty() { "0".into() } else { rest };
            return format!("{}{first}.{rest}E{sign}{:03}", self.sign(), exponent.abs());
        }
        "#".repeat(width.max(0) as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values, widths, and what the library of the original makes of them.
    #[test]
    fn numbers_without_a_format() {
        let mut wrong = Vec::new();
        for line in include_str!("golden/numbers.txt").lines() {
            let mut fields = line.split(' ');
            let mut next = || fields.next().expect("three fields");
            let (value, width, expected) = (next(), next(), next());
            let text = general_number(&value.parse().unwrap(), width.parse().unwrap());
            if text != expected {
                wrong.push(format!("{value} in {width}: {text} instead of {expected}"));
            }
        }
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong[..wrong.len().min(25)].join("\n"));
    }

    #[test]
    fn floats() {
        for (v, single, width, expected) in [
            (1.5, true, 10, "1.5E+000"),
            (1000.0, false, 10, "1.0E+003"),
            (0.0, true, 10, "0"),
            (f64::NAN, false, 10, "Nan"),
            (f64::NEG_INFINITY, false, 10, "-Inf"),
        ] {
            assert_eq!(general_float(v, single, width), expected);
        }
    }

    #[test]
    fn formats() {
        assert_eq!(Format::parse("a10"), Some(Format::Text(10)));
        assert_eq!(Format::parse("DATE"), Some(Format::Date));
        for (model, width) in [("999.99", 7), ("$99", 4), ("L99", 4), ("0999", 5)] {
            assert_eq!(Format::parse(model).unwrap().width(), width, "{model}");
        }
        for wrong in ["a", "a0", "99X", "9.9.9", ""] {
            assert_eq!(Format::parse(wrong), None, "{wrong}");
        }
    }
}
