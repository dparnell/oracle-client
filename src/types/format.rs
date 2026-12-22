//! Client-side conversion between values and text with Oracle format models, and date arithmetic:
//! the counterparts of `OCIDateToText`, `OCINumberToText`, `OCIDateAddMonths` and friends.
//!
//! Names are English, as with `NLS_LANGUAGE=AMERICAN`; `D` is `.` and `G` is `,`.
use super::datetime::{civil_from_days, days_from_civil, leap, IntervalDS, IntervalYM, Timestamp, Zone};
use super::number::Number;
use crate::error::{Error, Result};

const MONTHS: [&str; 12] = ["JANUARY", "FEBRUARY", "MARCH", "APRIL", "MAY", "JUNE", "JULY", "AUGUST", "SEPTEMBER", "OCTOBER", "NOVEMBER", "DECEMBER"];
const DAYS: [&str; 7] = ["SUNDAY", "MONDAY", "TUESDAY", "WEDNESDAY", "THURSDAY", "FRIDAY", "SATURDAY"];
const ROMAN: [&str; 12] = ["I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI", "XII"];
/// Julian day number of 1970-01-01.
const JULIAN_EPOCH: i64 = 2_440_588;

/// Date elements, longest first where one is a prefix of another.
const ELEMENTS: &[&str] = &[
    "SYYYY", "Y,YYY", "YYYY", "RRRR", "IYYY", "MONTH", "SSSSS", "A.M.", "P.M.", "A.D.", "B.C.", "HH24", "HH12", "YYY", "IYY", "DDD", "DAY", "MON", "TZH", "TZM", "SCC", "YY", "RR", "IY", "MM",
    "RM", "DD", "DY", "HH", "MI", "SS", "FF", "AM", "PM", "AD", "BC", "IW", "WW", "CC", "Y", "I", "Q", "D", "J", "W", "X",
];

fn bad(what: impl std::fmt::Display) -> Error {
    Error::Convert(what.to_string())
}

enum Token<'a> {
    Element(&'static str, &'a str),
    Literal(&'a str),
    /// `FM`: no padding.
    Fill,
    /// `FX`: exact matching.
    Exact,
    /// `TH` after a number.
    Ordinal,
}

fn tokens(f: &str) -> Result<Vec<Token<'_>>> {
    let mut v = vec![];
    let mut rest = f;
    while let Some(c) = rest.chars().next() {
        let up = rest.get(..rest.len().min(6)).unwrap_or(&rest[..c.len_utf8()]).to_ascii_uppercase();
        let len;
        if c == '"' {
            let end = rest[1..].find('"').ok_or_else(|| bad("unbalanced quote in date format"))?;
            v.push(Token::Literal(&rest[1..1 + end]));
            len = end + 2;
        } else if up.starts_with("FM") {
            v.push(Token::Fill);
            len = 2;
        } else if up.starts_with("FX") {
            v.push(Token::Exact);
            len = 2;
        } else if up.starts_with("TH") && matches!(v.last(), Some(Token::Element(..))) {
            v.push(Token::Ordinal);
            len = 2;
        } else if let Some(e) = ELEMENTS.iter().find(|e| up.starts_with(*e)) {
            // FF may carry a precision.
            len = e.len() + (*e == "FF" && up.as_bytes().get(2).is_some_and(|b| (b'1'..=b'9').contains(b))) as usize;
            v.push(Token::Element(e, &rest[..len]));
        } else if c.is_ascii_alphanumeric() {
            return Err(bad(format!("date format element {rest:?} not recognised")));
        } else {
            len = c.len_utf8();
            v.push(Token::Literal(&rest[..len]));
        }
        rest = &rest[len..];
    }
    Ok(v)
}

/// Gives a name the capitalisation of its format element.
fn cased(name: &str, element: &str) -> String {
    let mut c = element.chars().filter(|c| c.is_ascii_alphabetic());
    let (a, b) = (c.next().unwrap_or('A'), c.next().unwrap_or('A'));
    match (a.is_ascii_uppercase(), b.is_ascii_uppercase()) {
        (true, true) => name.to_string(),
        (true, false) => name[..1].to_string() + &name[1..].to_ascii_lowercase(),
        _ => name.to_ascii_lowercase(),
    }
}

impl Timestamp {
    fn day_number(&self) -> i64 {
        Timestamp { hour: 0, minute: 0, second: 0, nanos: 0, zone: Zone::None, ..*self }.unix_seconds().div_euclid(86400)
    }
    /// 0 for Sunday to 6 for Saturday.
    pub fn weekday(&self) -> u8 {
        (self.day_number() + 4).rem_euclid(7) as u8
    }
    /// 1 to 366.
    pub fn day_of_year(&self) -> u16 {
        (self.day_number() - Timestamp { month: 1, day: 1, ..*self }.day_number() + 1) as u16
    }
    /// ISO 8601 year and week.
    fn iso_week(&self) -> (i64, i64) {
        let thursday = self.day_number() - (self.weekday() as i64 + 6) % 7 + 3;
        let year = civil_from_days(thursday).0;
        (year.abs(), (thursday - days_from_civil(year, 1, 1)) / 7 + 1)
    }
    /// Last day of the month, keeping the time of day (`LAST_DAY`).
    pub fn last_day(&self) -> Timestamp {
        let day = match self.month {
            2 if leap(self.year as i64) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
        Timestamp { day, ..*self }
    }
    /// Adds months; the last day of a month stays the last day (`ADD_MONTHS`).
    pub fn add_months(&self, n: i32) -> Result<Timestamp> {
        let m = self.year as i64 * 12 + self.month as i64 - 1 + n as i64;
        let year = i16::try_from(m.div_euclid(12)).map_err(|_| bad("year out of range"))?;
        let t = Timestamp { year, month: m.rem_euclid(12) as u8 + 1, day: 1, ..*self };
        if !(-4712..=9999).contains(&year) || year == 0 {
            return Err(bad("year out of range"));
        }
        let end = t.last_day().day;
        Ok(Timestamp { day: if self.day == self.last_day().day { end } else { self.day.min(end) }, ..t })
    }
    /// Adds an exact span of time.
    pub fn add_interval(&self, i: &IntervalDS) -> Result<Timestamp> {
        let n = self.nanos as i128 + i.total_nanos();
        let secs = self.unix_seconds() as i128 + n.div_euclid(1_000_000_000);
        Timestamp::from_unix(i64::try_from(secs).map_err(|_| bad("date out of range"))?, n.rem_euclid(1_000_000_000) as u32, self.zone)
    }
    /// Adds years and months without adjusting the day; fails if the day does not exist.
    pub fn add_year_month(&self, i: &IntervalYM) -> Result<Timestamp> {
        let t = self.add_months(i.0)?;
        if t.last_day().day < self.day {
            return Err(bad("day of month must be between 1 and last day of month"));
        }
        Ok(Timestamp { day: self.day, ..t })
    }
    /// Time elapsed since `o`.
    pub fn since(&self, o: &Timestamp) -> Result<IntervalDS> {
        let n = (self.unix_seconds() - o.unix_seconds()) as i128 * 1_000_000_000 + self.nanos as i128 - o.nanos as i128;
        IntervalDS::from_nanos(n)
    }
    /// Date of the next given weekday (0 = Sunday), as `NEXT_DAY`.
    pub fn next_weekday(&self, day: u8) -> Result<Timestamp> {
        let ahead = (day as i64 + 6 - self.weekday() as i64).rem_euclid(7) + 1;
        self.add_interval(&IntervalDS::from_nanos(ahead as i128 * 86_400_000_000_000)?)
    }

    /// Formats with a date format model, e.g. `DD-MON-YYYY HH24:MI:SS.FF3`.
    pub fn to_text(&self, format: &str) -> Result<String> {
        let mut out = String::new();
        let mut fill = true;
        let mut lower = false;
        for t in tokens(format)? {
            let (e, raw) = match t {
                Token::Literal(l) => {
                    out.push_str(l);
                    continue;
                }
                Token::Fill => {
                    fill = !fill;
                    continue;
                }
                Token::Exact => continue,
                Token::Ordinal => {
                    let digits: Vec<u8> = out.bytes().rev().take_while(u8::is_ascii_digit).collect();
                    let (last, ten) = (digits.first().copied().unwrap_or(b'0'), digits.get(1) == Some(&b'1'));
                    let th = match last {
                        b'1' if !ten => "ST",
                        b'2' if !ten => "ND",
                        b'3' if !ten => "RD",
                        _ => "TH",
                    };
                    out.push_str(&if lower { th.to_lowercase() } else { th.to_string() });
                    continue;
                }
                Token::Element(e, raw) => (e, raw),
            };
            lower = raw[raw.len().min(2) - 1..].starts_with(|c: char| c.is_lowercase());
            let y = self.year as i64;
            let ay = y.abs();
            let h12 = (self.hour + 11) % 12 + 1;
            let mut num = |v: i64, w: usize| out.push_str(&if fill { format!("{v:0w$}") } else { v.to_string() });
            let name = |s: &str, w: usize| if fill { format!("{:w$}", cased(s, raw)) } else { cased(s, raw) };
            match e {
                "YYYY" | "RRRR" => num(ay, 4),
                "SYYYY" => {
                    let s = if fill { format!("{ay:04}") } else { ay.to_string() };
                    out.push_str(if y < 0 { "-" } else if fill { " " } else { "" });
                    out.push_str(&s);
                }
                "Y,YYY" => out.push_str(&if fill || ay >= 1000 { format!("{},{:03}", ay / 1000, ay % 1000) } else { ay.to_string() }),
                "YYY" => num(ay % 1000, 3),
                "YY" | "RR" => num(ay % 100, 2),
                "Y" => num(ay % 10, 1),
                "IYYY" => num(self.iso_week().0, 4),
                "IYY" => num(self.iso_week().0 % 1000, 3),
                "IY" => num(self.iso_week().0 % 100, 2),
                "I" => num(self.iso_week().0 % 10, 1),
                "IW" => num(self.iso_week().1, 2),
                "WW" => num((self.day_of_year() as i64 - 1) / 7 + 1, 2),
                "W" => num((self.day as i64 - 1) / 7 + 1, 1),
                "CC" => num((ay + 99) / 100, 2),
                "SCC" => {
                    out.push_str(if y < 0 { "-" } else if fill { " " } else { "" });
                    out.push_str(&if fill { format!("{:02}", (ay + 99) / 100) } else { ((ay + 99) / 100).to_string() });
                }
                "Q" => num((self.month as i64 + 2) / 3, 1),
                "MM" => num(self.month as i64, 2),
                "MONTH" => out.push_str(&name(MONTHS[self.month as usize - 1], 9)),
                "MON" => out.push_str(&name(&MONTHS[self.month as usize - 1][..3], 3)),
                "RM" => out.push_str(&name(ROMAN[self.month as usize - 1], 4)),
                "DDD" => num(self.day_of_year() as i64, 3),
                "DD" => num(self.day as i64, 2),
                "D" => num(self.weekday() as i64 + 1, 1),
                "DAY" => out.push_str(&name(DAYS[self.weekday() as usize], 9)),
                "DY" => out.push_str(&name(&DAYS[self.weekday() as usize][..3], 3)),
                "J" => num(self.day_number() + JULIAN_EPOCH, 7),
                "HH24" => num(self.hour as i64, 2),
                "HH" | "HH12" => num(h12 as i64, 2),
                "MI" => num(self.minute as i64, 2),
                "SS" => num(self.second as i64, 2),
                "SSSSS" => num(self.hour as i64 * 3600 + self.minute as i64 * 60 + self.second as i64, 5),
                "FF" => {
                    // Without a number the precision is that of the type, which is not known here.
                    let n = raw.as_bytes().get(2).map_or(9, |b| (b - b'0') as usize);
                    out.push_str(&format!("{:09}", self.nanos)[..n]);
                }
                "X" => out.push('.'),
                "AM" | "PM" => out.push_str(&cased(if self.hour < 12 { "AM" } else { "PM" }, raw)),
                "A.M." | "P.M." => {
                    let s = if self.hour < 12 { "A.M." } else { "P.M." };
                    out.push_str(&if raw.starts_with(|c: char| c.is_lowercase()) { s.to_lowercase() } else { s.to_string() });
                }
                "AD" | "BC" => out.push_str(&cased(if y < 0 { "BC" } else { "AD" }, raw)),
                "A.D." | "B.C." => {
                    let s = if y < 0 { "B.C." } else { "A.D." };
                    out.push_str(&if raw.starts_with(|c: char| c.is_lowercase()) { s.to_lowercase() } else { s.to_string() });
                }
                "TZH" | "TZM" => {
                    let m = match self.zone {
                        Zone::Offset(m) => m,
                        Zone::None => 0,
                        Zone::Region(_) => return Err(bad("the offset of a named time zone is only known to the server")),
                    };
                    if e == "TZH" {
                        out.push_str(&format!("{}{:02}", if m < 0 { '-' } else { '+' }, m.abs() / 60));
                    } else {
                        out.push_str(&format!("{:02}", m.abs() % 60));
                    }
                }
                _ => unreachable!("every element is handled"),
            }
        }
        Ok(out)
    }

    /// Parses text with a date format model. Missing parts default to midnight on the first day of
    /// the month; as the client has no session date, year and month must be present.
    pub fn from_text(text: &str, format: &str) -> Result<Timestamp> {
        let toks = tokens(format)?;
        let mut p = Parser { s: text };
        let (mut year, mut month, mut day, mut hour, mut half) = (None::<i64>, None::<i64>, 1i64, 0i64, None::<bool>);
        let (mut minute, mut second, mut nanos) = (0i64, 0i64, 0u32);
        let (mut of_year, mut julian, mut of_day, mut bc) = (None::<i64>, None::<i64>, None::<i64>, false);
        let (mut zone_hour, mut zone_minute) = (None::<i64>, 0i64);
        let mut exact = false;
        for (i, t) in toks.iter().enumerate() {
            let (e, raw) = match t {
                Token::Literal(l) => {
                    p.literal(l, exact)?;
                    continue;
                }
                Token::Exact => {
                    exact = true;
                    continue;
                }
                Token::Fill => continue,
                Token::Ordinal => return Err(bad("format code cannot appear in date input format")),
                Token::Element(e, raw) => (*e, *raw),
            };
            if !exact {
                p.blanks();
            }
            // Out of input: the remaining elements keep their defaults.
            if p.s.is_empty() && !exact && i > 0 {
                break;
            }
            match e {
                "YYYY" => year = Some(p.number(4)?),
                "SYYYY" => {
                    let neg = p.sign();
                    year = Some(if neg { -p.number(4)? } else { p.number(4)? });
                }
                "RRRR" | "RR" => {
                    let start = p.s.len();
                    let v = p.number(4)?;
                    // Two digits select the century nearest to the present one (2000 to 2049 assumed).
                    year = Some(if start - p.s.len() <= 2 { if v < 50 { 2000 + v } else { 1900 + v } } else { v });
                }
                "YY" => year = Some(2000 + p.number(2)?),
                "MM" => month = Some(p.number(2)?),
                "MON" | "MONTH" => {
                    let full = p.name(&MONTHS).or_else(|| p.name(&MONTHS.map(|m| &m[..3])));
                    month = Some(full.ok_or_else(|| bad("not a valid month"))? as i64 + 1);
                }
                "RM" => {
                    let mut by_len: Vec<usize> = (0..12).collect();
                    by_len.sort_by_key(|&i| std::cmp::Reverse(ROMAN[i].len()));
                    let hit = by_len.into_iter().find(|&i| p.word(ROMAN[i]));
                    month = Some(hit.ok_or_else(|| bad("not a valid month"))? as i64 + 1);
                }
                "DAY" | "DY" => {
                    p.name(&DAYS).or_else(|| p.name(&DAYS.map(|m| &m[..3]))).ok_or_else(|| bad("not a valid day of the week"))?;
                }
                "DD" => day = p.number(2)?,
                "DDD" => of_year = Some(p.number(3)?),
                "J" => julian = Some(p.number(7)?),
                "HH24" => hour = p.number(2)?,
                "HH" | "HH12" => {
                    hour = p.number(2)?;
                    if !(1..=12).contains(&hour) {
                        return Err(bad("hour must be between 1 and 12"));
                    }
                    half = half.or(Some(false));
                }
                "MI" => minute = p.number(2)?,
                "SS" => second = p.number(2)?,
                "SSSSS" => of_day = Some(p.number(5)?),
                "FF" => {
                    let max = raw.as_bytes().get(2).map_or(9, |b| (b - b'0') as usize);
                    let start = p.s;
                    p.number(max)?;
                    let d = &start[..start.len() - p.s.len()];
                    nanos = format!("{d:0<9}").parse().map_err(bad)?;
                }
                "X" => p.literal(".", true)?,
                "AM" | "PM" | "A.M." | "P.M." => {
                    let pm = if p.word("A.M.") || p.word("AM") { false } else if p.word("P.M.") || p.word("PM") { true } else { return Err(bad("AM/A.M. or PM/P.M. required")) };
                    half = Some(pm);
                }
                "AD" | "BC" | "A.D." | "B.C." => {
                    bc = if p.word("A.D.") || p.word("AD") { false } else if p.word("B.C.") || p.word("BC") { true } else { return Err(bad("BC/B.C. or AD/A.D. required")) };
                }
                "TZH" => {
                    let neg = p.sign();
                    let v = p.number(2)?;
                    zone_hour = Some(if neg { -v } else { v });
                    if neg && v == 0 {
                        zone_minute = -1; // remembered for TZM
                    }
                }
                "TZM" => {
                    let v = p.number(2)?;
                    let neg = zone_hour.is_some_and(|h| h < 0) || zone_minute < 0;
                    zone_minute = if neg { -v } else { v };
                    zone_hour = zone_hour.or(Some(0));
                }
                _ => return Err(bad(format!("format code {raw} cannot appear in date input format"))),
            }
        }
        p.blanks();
        if !p.s.is_empty() {
            return Err(bad("date format picture ends before converting entire input string"));
        }
        if let Some(pm) = half {
            hour = hour % 12 + if pm { 12 } else { 0 };
        }
        if let Some(s) = of_day {
            (hour, minute, second) = (s / 3600, s / 60 % 60, s % 60);
        }
        let base = |n: i64| Timestamp::from_unix(n * 86400, 0, Zone::None);
        let mut t = if let Some(j) = julian {
            base(j - JULIAN_EPOCH)?
        } else {
            let y = year.ok_or_else(|| bad("the year is missing"))?;
            let y = if bc { -y } else { y };
            let y = i16::try_from(y).map_err(bad)?;
            let small = |v: i64| u8::try_from(v).map_err(bad);
            match of_year {
                Some(d) if (1..=366).contains(&d) => {
                    let t = base(Timestamp::date(y, 1, 1)?.day_number() + d - 1)?;
                    if t.year != y {
                        return Err(bad("day of year must be between 1 and 365 (366 for leap year)"));
                    }
                    t
                }
                Some(_) => return Err(bad("day of year must be between 1 and 365 (366 for leap year)")),
                None => Timestamp::date(y, small(month.ok_or_else(|| bad("the month is missing"))?)?, small(day)?)?,
            }
        };
        t = Timestamp::new(t.year, t.month, t.day, hour.min(255) as u8, minute.min(255) as u8, second.min(255) as u8, nanos)?;
        if let Some(h) = zone_hour {
            let m = h * 60 + if zone_minute == -1 && h == 0 { 0 } else { zone_minute };
            t.zone = Zone::Offset(m as i16);
        }
        Ok(t)
    }
}

struct Parser<'a> {
    s: &'a str,
}

impl Parser<'_> {
    fn blanks(&mut self) {
        self.s = self.s.trim_start();
    }
    fn number(&mut self, max: usize) -> Result<i64> {
        let n = self.s.bytes().take(max).take_while(u8::is_ascii_digit).count();
        let v = self.s[..n].parse().map_err(|_| bad("a non-numeric character was found where a numeric was expected"))?;
        self.s = &self.s[n..];
        Ok(v)
    }
    fn sign(&mut self) -> bool {
        let neg = self.s.starts_with('-');
        self.s = self.s.strip_prefix(['+', '-']).unwrap_or(self.s);
        neg
    }
    fn word(&mut self, w: &str) -> bool {
        let hit = self.s.get(..w.len()).is_some_and(|s| s.eq_ignore_ascii_case(w));
        if hit {
            self.s = &self.s[w.len()..];
        }
        hit
    }
    fn name(&mut self, names: &[&str]) -> Option<usize> {
        names.iter().position(|n| self.word(n))
    }
    /// Punctuation matches any punctuation unless `exact`; it may also be missing before a digit.
    fn literal(&mut self, l: &str, exact: bool) -> Result<()> {
        if let Some(r) = self.s.strip_prefix(l) {
            self.s = r;
            return Ok(());
        }
        if exact {
            return Err(bad("literal does not match format string"));
        }
        for c in l.chars() {
            if c.is_whitespace() {
                self.blanks();
                continue;
            }
            match self.s.chars().next() {
                Some(d) if d.is_ascii_punctuation() && c.is_ascii_punctuation() || d.is_whitespace() => self.s = &self.s[d.len_utf8()..],
                None => {}
                Some(d) if d.is_ascii_alphanumeric() && c.is_ascii_punctuation() => {}
                _ => return Err(bad("literal does not match format string")),
            }
        }
        Ok(())
    }
}

/// A parsed number format model.
#[derive(Default)]
struct NumberFormat {
    /// `9`, `0`, `,` before the decimal point.
    int: Vec<char>,
    frac: Vec<char>,
    point: bool,
    fill: bool,
    dollar: bool,
    blank_zero: bool,
    sign_first: bool,
    sign_last: bool,
    minus: bool,
    brackets: bool,
    exponent: bool,
    shift: i32,
    hex: Option<(usize, bool, bool)>,
}

impl NumberFormat {
    fn parse(f: &str) -> Result<NumberFormat> {
        let err = || bad(format!("invalid number format model {f:?}"));
        let mut n = NumberFormat { fill: true, ..Default::default() };
        let mut s = f;
        if let Some(r) = s.strip_prefix("FM").or(s.strip_prefix("fm")) {
            n.fill = false;
            s = r;
        }
        if !s.is_empty() && s.trim_start_matches('0').chars().all(|c| c == 'X' || c == 'x') && s.contains(['X', 'x']) {
            n.hex = Some((s.len(), s.starts_with('0'), s.contains('x')));
            return Ok(n);
        }
        let up = s.to_ascii_uppercase();
        let mut s = up.as_str();
        if let Some(r) = s.strip_prefix('S') {
            n.sign_first = true;
            s = r;
        }
        if let Some(r) = s.strip_suffix("MI") {
            n.minus = true;
            s = r;
        } else if let Some(r) = s.strip_suffix("PR") {
            n.brackets = true;
            s = r;
        } else if let Some(r) = s.strip_suffix('S') {
            n.sign_last = true;
            s = r;
        }
        if n.sign_first && (n.sign_last || n.minus || n.brackets) {
            return Err(err());
        }
        if let Some(r) = s.strip_suffix("EEEE") {
            n.exponent = true;
            s = r;
        }
        let mut v = false;
        for c in s.chars() {
            match c {
                '9' | '0' if v => {
                    n.shift += 1;
                    n.int.push('0');
                }
                '9' | '0' if n.point => n.frac.push(c),
                '9' | '0' => n.int.push(c),
                ',' | 'G' if !n.point && !n.int.is_empty() && !n.exponent => n.int.push(','),
                '.' | 'D' if !n.point && !v => n.point = true,
                'V' if !v && !n.point => v = true,
                '$' if !n.dollar => n.dollar = true,
                'B' if !n.blank_zero => n.blank_zero = true,
                _ => return Err(err()),
            }
        }
        if n.int.is_empty() && n.frac.is_empty() {
            return Err(err());
        }
        Ok(n)
    }
}

impl NumberFormat {
    /// Removes trailing zeros from positions marked 9.
    fn trim(&self, frac: &mut String) {
        let keep = self.frac.iter().rposition(|c| *c == '0').map_or(0, |p| p + 1);
        while frac.len() > keep && frac.ends_with('0') {
            frac.pop();
        }
    }
}

/// Splits the plain decimal text of a non-negative number.
fn split(n: &Number, places: usize) -> (String, String) {
    let s = n.plain();
    let (a, b) = s.split_once('.').unwrap_or((&s, ""));
    (if a == "0" { String::new() } else { a.to_string() }, format!("{b:0<places$}"))
}

impl Number {
    /// Formats with a number format model such as `FM999G990D00`, `$9,999.99`, `S9.99EEEE` or
    /// `0XXX`. Like the server, fills the field with `#` if the value does not fit.
    pub fn to_text(&self, format: &str) -> Result<String> {
        if matches!(format.to_ascii_uppercase().as_str(), "TM" | "TM9") {
            let s = self.to_string();
            return Ok(match s.strip_prefix("0.") {
                Some(r) => format!(".{r}"),
                None => s.replacen("-0.", "-.", 1),
            });
        }
        let f = NumberFormat::parse(format)?;
        if let Some((width, zero, lower)) = f.hex {
            let v = self.round(0).to_i128().ok().filter(|v| *v >= 0);
            let s = v.map(|v| if lower { format!("{v:x}") } else { format!("{v:X}") }).filter(|s| s.len() <= width);
            let Some(s) = s else { return Ok("#".repeat(width + 1)) };
            let s = if zero { format!("{s:0>width$}") } else { s };
            return Ok(if f.fill { format!("{s:>w$}", w = width + 1) } else { s });
        }
        let places = f.frac.len();
        let width = f.int.len() + f.point as usize + places + f.dollar as usize + if f.exponent { 5 } else { 0 };
        let mut neg = self.is_negative() && !self.is_zero();
        // Total width with the sign position.
        let total = width + if f.brackets { 2 } else { 1 };
        let overflow = || Ok("#".repeat(total));
        if self.is_infinite() {
            return overflow();
        }
        let mut body;
        let mut rounded = self.abs();
        if f.exponent {
            let e = if self.is_zero() { 0 } else { rounded.exponent() };
            let mut m = rounded.scale10(-e)?.round(places as i32);
            let mut e = e;
            if m >= Number::from(10) {
                m = m.scale10(-1)?;
                e += 1;
            }
            let (a, mut b) = split(&m, places);
            if !f.fill {
                f.trim(&mut b);
            }
            body = format!("{}{}{}E{}{:02}", if a.is_empty() && !f.fill { "0" } else { &a }, if f.point { "." } else { "" }, b, if e < 0 { '-' } else { '+' }, e.abs());
        } else {
            rounded = rounded.scale10(f.shift)?.round(places as i32);
            let (a, mut b) = split(&rounded, places);
            let digits = f.int.iter().filter(|c| **c != ',').count();
            if a.len() > digits {
                return overflow();
            }
            let zero_from = f.int.iter().filter(|c| **c != ',').position(|c| *c == '0').unwrap_or(digits);
            // A lone zero shows up only if nothing follows the point or the last places are zero.
            let mut i = 0;
            body = String::new();
            for c in &f.int {
                if *c == ',' {
                    if !body.is_empty() {
                        body.push(',');
                    }
                    continue;
                }
                if i + a.len() >= digits {
                    body.push(a.as_bytes()[i + a.len() - digits] as char);
                } else if i >= zero_from {
                    body.push('0');
                }
                i += 1;
            }
            if !f.fill {
                // Without fill, zeros in positions marked 9 disappear from the end.
                f.trim(&mut b);
            }
            if body.is_empty() && !f.int.is_empty() && (!f.point || f.frac.is_empty() || rounded.is_zero() && b.is_empty()) {
                body.push('0');
            }
            if f.point {
                body.push('.');
                body.push_str(&b);
            }
            if f.blank_zero && rounded.is_zero() {
                body = String::new();
                neg = false;
            }
        }
        if f.dollar {
            body.insert(0, '$');
        }
        let s = if f.sign_first {
            format!("{}{body}", if neg { '-' } else { '+' })
        } else if f.sign_last {
            format!("{body}{}", if neg { '-' } else { '+' })
        } else if f.minus {
            format!("{body}{}", if neg { "-" } else if f.fill { " " } else { "" })
        } else if f.brackets {
            if neg { format!("<{body}>") } else if f.fill { format!(" {body} ") } else { body }
        } else if neg {
            format!("-{body}")
        } else {
            body
        };
        Ok(if f.fill { format!("{s:>total$}") } else { s })
    }

    /// Parses text with a number format model.
    pub fn from_text(text: &str, format: &str) -> Result<Number> {
        let f = NumberFormat::parse(format)?;
        let invalid = || bad(format!("{text:?} does not match number format {format:?}"));
        let mut s = text.trim();
        if let Some((width, ..)) = f.hex {
            if s.len() > width {
                return Err(invalid());
            }
            return i128::from_str_radix(s, 16).map(Number::from).map_err(|_| invalid());
        }
        let mut neg = false;
        if f.brackets {
            if let Some(r) = s.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
                (neg, s) = (true, r);
            }
        } else if f.sign_last || f.minus {
            if let Some(r) = s.strip_suffix(['-', '+']) {
                neg = s.ends_with('-');
                s = r.trim_end();
            }
        } else if let Some(r) = s.strip_prefix(['-', '+']) {
            neg = s.starts_with('-');
            s = r;
        }
        if f.dollar {
            s = s.strip_prefix('$').unwrap_or(s);
        }
        let (mantissa, _) = if f.exponent { s.split_once(['E', 'e']).ok_or_else(invalid)? } else { (s, "") };
        let (a, b) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        let room = f.int.iter().filter(|c| **c != ',').count();
        let digits = a.bytes().filter(u8::is_ascii_digit).count();
        if a.contains(',') && !f.int.contains(&',') || (digits > room && !f.exponent) || b.len() > f.frac.len() || mantissa.contains('.') && !f.point {
            return Err(invalid());
        }
        let n: Number = s.replace(',', "").parse()?;
        let n = n.scale10(-f.shift)?;
        Ok(if neg { n.neg() } else { n })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> Number {
        s.parse().unwrap()
    }

    #[test]
    fn dates_to_text() {
        let t = Timestamp::new(2024, 3, 1, 15, 4, 9, 120_000_000).unwrap();
        for (f, want) in [
            ("DD-MON-YYYY HH24:MI:SS", "01-MAR-2024 15:04:09"),
            ("fmDay, Month dd, yyyy", "Friday, March 1, 2024"),
            ("Day|MONTH|", "Friday   |MARCH    |"),
            ("HH:MI a.m. FF3 SSSSS", "03:04 p.m. 120 54249"),
            ("IYYY-\"W\"IW D DDD Q WW W CC RM J", "2024-W09 6 061 1 09 1 21 III  2460371"),
            ("DDTH Ddth", "01ST 01st"),
        ] {
            assert_eq!(t.to_text(f).unwrap(), want, "{f}");
        }
        assert_eq!(t.with_zone(Zone::Offset(-210)).to_text("TZH:TZM").unwrap(), "-03:30");
        assert!(t.to_text("DD ZZ").is_err());
        assert!(t.to_text("\"open").is_err());
    }

    #[test]
    fn dates_from_text() {
        let p = |s: &str, f: &str| Timestamp::from_text(s, f);
        assert_eq!(p("01-mar-2024", "DD-MON-YYYY").unwrap(), Timestamp::date(2024, 3, 1).unwrap());
        assert_eq!(p("1 March 24 3.04 PM", "DD Month RR HH.MI AM").unwrap(), Timestamp::new(2024, 3, 1, 15, 4, 0, 0).unwrap());
        assert_eq!(p("99", "RR").unwrap_err().to_string(), "conversion error: the month is missing");
        assert_eq!(p("20240301", "YYYYMMDD").unwrap(), Timestamp::date(2024, 3, 1).unwrap());
        assert_eq!(p("2024/03/01 04:05:06.7 -01:30", "YYYY-MM-DD HH24:MI:SS.FF TZH:TZM").unwrap(), Timestamp::new(2024, 3, 1, 4, 5, 6, 700_000_000).unwrap().with_zone(Zone::Offset(-90)));
        assert_eq!(p("2024 366", "YYYY DDD").unwrap(), Timestamp::date(2024, 12, 31).unwrap());
        for (s, f) in [("2023 366", "YYYY DDD"), ("31-02-2024", "DD-MM-YYYY"), ("2024-01-01x", "YYYY-MM-DD"), ("13:00", "HH:MI"), ("a", "YYYY")] {
            assert!(p(s, f).is_err(), "{s}");
        }
    }

    #[test]
    fn date_arithmetic() {
        let d = |y, m, dd| Timestamp::date(y, m, dd).unwrap();
        assert_eq!(d(2024, 1, 31).add_months(1).unwrap(), d(2024, 2, 29));
        assert_eq!(d(2024, 2, 29).add_months(12).unwrap(), d(2025, 2, 28));
        assert_eq!(d(2025, 2, 28).add_months(-12).unwrap(), d(2024, 2, 29));
        assert!(d(2024, 1, 31).add_year_month(&IntervalYM(1)).is_err());
        assert_eq!(d(2024, 3, 1).next_weekday(5).unwrap(), d(2024, 3, 8));
        assert_eq!(d(2024, 3, 1).next_weekday(0).unwrap(), d(2024, 3, 3));
        let i = d(2024, 3, 1).since(&Timestamp::new(2024, 2, 28, 12, 0, 0, 5).unwrap()).unwrap();
        assert_eq!(Timestamp::new(2024, 2, 28, 12, 0, 0, 5).unwrap().add_interval(&i).unwrap(), d(2024, 3, 1));
        assert!(d(9999, 12, 31).add_months(1).is_err());
        // The Julian calendar ended on 4 October 1582.
        let day = IntervalDS::from_nanos(86_400_000_000_000).unwrap();
        assert_eq!(d(1582, 10, 4).add_interval(&day).unwrap(), d(1582, 10, 15));
        assert_eq!(d(1, 1, 1).to_text("DY J").unwrap(), "SAT 1721424");
    }

    #[test]
    fn numbers_to_text() {
        for (v, f, want) in [
            ("1234.567", "9,999.99", " 1,234.57"),
            ("-1234.5", "9G999D00", "-1,234.50"),
            ("0.5", "990.00", "   0.50"),
            ("0.5", "FM999.99", ".5"),
            ("5", "FM999.99", "5."),
            ("12345", "999", "####"),
            ("-7", "999PR", "  <7>"),
            ("-7", "999MI", "  7-"),
            ("7", "S999", "  +7"),
            ("255", "FMxxxx", "ff"),
            ("1234", "9.99EEEE", "  1.23E+03"),
            ("12", "$999", "  $12"),
            ("0", "B999", "    "),
            ("1.5", "99V99", "  150"),
            ("0", "FM.99", "."),
            ("-1", "XXXX", "#####"),
        ] {
            assert_eq!(n(v).to_text(f).unwrap(), want, "{v} {f}");
        }
        assert!(n("1").to_text("9.9.9").is_err());
        assert!(n("1").to_text("").is_err());
    }

    #[test]
    fn numbers_from_text() {
        for (s, f, want) in [(" 1,234.5", "9,999.99", "1234.5"), ("<12>", "999PR", "-12"), ("12-", "999MI", "-12"), ("-$3", "$99", "-3"), ("fF", "XXXX", "255"), ("1.5E+03", "9.9EEEE", "1500")] {
            assert_eq!(Number::from_text(s, f).unwrap(), n(want), "{s}");
        }
        for (s, f) in [("1234", "999"), ("1.234", "9.99"), ("a", "9"), ("1,0", "99")] {
            assert!(Number::from_text(s, f).is_err(), "{s}");
        }
    }
}
