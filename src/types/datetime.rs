//! DATE, TIMESTAMP and INTERVAL types.
use crate::error::{Error, Result};
use std::fmt;

/// Zone information attached to a timestamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Zone {
    /// Plain `DATE`/`TIMESTAMP`.
    None,
    /// Fixed offset east of UTC, in minutes.
    Offset(i16),
    /// Named region, by Oracle region id. The fields hold UTC.
    Region(u16),
}

/// A `DATE` or `TIMESTAMP [WITH [LOCAL] TIME ZONE]` value. Fields are local to `zone`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Timestamp {
    pub year: i16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub nanos: u32,
    pub zone: Zone,
}

/// The offsets of a time zone over the years.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ZoneRules {
    /// Unix time from which an offset in minutes applies, in order; the first one applies before that too.
    from: Vec<(i64, i16)>,
}

impl ZoneRules {
    pub(crate) fn fixed(minutes: i16) -> ZoneRules {
        ZoneRules { from: vec![(i64::MIN, minutes)] }
    }
    /// Reads `offset {YYYYMMDDHH24MI offset}`, times in UTC, as [`ZONE_QUERY`] returns it.
    pub(crate) fn parse(s: &str) -> Option<ZoneRules> {
        let mut words = s.split_ascii_whitespace();
        let mut from = vec![(i64::MIN, words.next()?.parse().ok()?)];
        while let Some(t) = words.next() {
            let n = |r: std::ops::Range<usize>| t.get(r)?.parse::<i16>().ok();
            let t = Timestamp::new(n(0..4)?, n(4..6)? as u8, n(6..8)? as u8, n(8..10)? as u8, n(10..12)? as u8, 0, 0).ok()?;
            from.push((t.unix_seconds(), words.next()?.parse().ok()?));
        }
        Some(ZoneRules { from })
    }
    /// The offset at a moment.
    pub(crate) fn at(&self, unix: i64) -> i16 {
        self.from[self.from.partition_point(|f| f.0 <= unix).max(1) - 1].1
    }
    /// The offset at a local time. Of a time that occurs twice the second one is meant, as in the server.
    pub(crate) fn at_local(&self, t: &Timestamp) -> i16 {
        let local = t.with_zone(Zone::None).unix_seconds();
        self.from.iter().rev().find(|f| local.saturating_sub(f.1 as i64 * 60) >= f.0).unwrap_or(&self.from[0]).1
    }
}

/// Block that lists the offsets of the time zone `:z` in `:o`. The server knows its own rules best: they
/// depend on its release and end around 2040. Its data has moments that it cannot convert (ORA-01878); these are passed over.
pub(crate) const ZONE_QUERY: &str = "declare z varchar2(100) := :z; r varchar2(32767); d date := date '1900-01-01'; p number; o number; a number; b number; m number; \
    function f(t date) return number is x timestamp with time zone; bad exception; pragma exception_init(bad, -1878); \
    begin x := from_tz(cast(t as timestamp), '+00:00') at time zone z; return extract(timezone_hour from x) * 60 + extract(timezone_minute from x); \
    exception when bad then return null; end; \
    begin while d < date '2100-01-01' loop o := f(d); \
    if p is null then r := o; p := o; \
    elsif o <> p then a := 0; b := 1440; \
    while b - a > 1 loop m := trunc((a + b) / 2); if f(d - 1 + m / 1440) = o then b := m; else a := m; end if; end loop; \
    r := r || ' ' || to_char(d - 1 + b / 1440, 'YYYYMMDDHH24MI') || ' ' || o; p := o; end if; \
    d := d + 1; end loop; :o := r; end;";

pub(super) fn leap(y: i64) -> bool {
    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0 || y < 1583)
}

/// First day of the Gregorian calendar, 1582-10-15, relative to 1970-01-01.
const GREGORIAN: i64 = -141_427;

/// Days since 1970-01-01. Like the server, counts by the Julian calendar before 15 October 1582.
pub(super) fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    if (y, m, d) < (1582, 10, 15) {
        let y = if m <= 2 { y - 1 } else { y };
        let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
        return y * 365 + y.div_euclid(4) + doy - 719_470;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}
pub(super) fn civil_from_days(z: i64) -> (i64, u8, u8) {
    if z < GREGORIAN {
        let z = z + 719_470;
        let y = (4 * z + 3).div_euclid(1461);
        let doy = z - (365 * y + y.div_euclid(4));
        let mp = (5 * doy + 2) / 153;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        return (y + (m <= 2) as i64, m as u8, (doy - (153 * mp + 2) / 5 + 1) as u8);
    }
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m as u8, (doy - (153 * mp + 2) / 5 + 1) as u8)
}

impl Timestamp {
    pub fn date(year: i16, month: u8, day: u8) -> Result<Timestamp> {
        Self::new(year, month, day, 0, 0, 0, 0)
    }
    pub fn new(year: i16, month: u8, day: u8, hour: u8, minute: u8, second: u8, nanos: u32) -> Result<Timestamp> {
        let t = Timestamp { year, month, day, hour, minute, second, nanos, zone: Zone::None };
        t.check()?;
        Ok(t)
    }
    fn check(&self) -> Result<()> {
        let dim = match self.month {
            2 => 28 + leap(self.year as i64) as u8,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
        let ok = (-4712..=9999).contains(&self.year) && self.year != 0 && (1..=12).contains(&self.month) && (1..=dim).contains(&self.day)
            && self.hour < 24 && self.minute < 60 && self.second < 60 && self.nanos < 1_000_000_000;
        if ok { Ok(()) } else { Err(Error::Convert(format!("invalid date/time {self:?}"))) }
    }
    pub fn with_zone(mut self, z: Zone) -> Timestamp {
        self.zone = z;
        self
    }
    /// Seconds since the Unix epoch, treating a zoneless value as UTC.
    pub fn unix_seconds(&self) -> i64 {
        let off = if let Zone::Offset(m) = self.zone { m as i64 * 60 } else { 0 };
        days_from_civil(self.year as i64, self.month as i64, self.day as i64) * 86400
            + self.hour as i64 * 3600 + self.minute as i64 * 60 + self.second as i64 - off
    }
    /// Builds a value from Unix time in the given zone.
    pub fn from_unix(secs: i64, nanos: u32, zone: Zone) -> Result<Timestamp> {
        let off = if let Zone::Offset(m) = zone { m as i64 * 60 } else { 0 };
        let s = secs + off;
        let (y, month, day) = civil_from_days(s.div_euclid(86400));
        let t = s.rem_euclid(86400);
        let year = i16::try_from(y).map_err(|_| Error::Convert("year out of range".into()))?;
        let v = Timestamp { year, month, day, hour: (t / 3600) as u8, minute: (t / 60 % 60) as u8, second: (t % 60) as u8, nanos, zone };
        v.check()?;
        Ok(v)
    }

    fn date_bytes(&self) -> [u8; 7] {
        let (c, y) = (self.year / 100, self.year % 100);
        [(c + 100) as u8, (y + 100) as u8, self.month, self.day, self.hour + 1, self.minute + 1, self.second + 1]
    }
    /// 7-byte DATE image; fractional seconds and zone are dropped.
    pub fn to_date_wire(&self) -> Vec<u8> {
        self.date_bytes().to_vec()
    }
    /// 11-byte TIMESTAMP image.
    pub fn to_timestamp_wire(&self) -> Vec<u8> {
        let mut v = self.date_bytes().to_vec();
        v.extend_from_slice(&self.nanos.to_be_bytes());
        v
    }
    /// 13-byte TIMESTAMP WITH TIME ZONE image (fields in UTC, then the zone).
    pub fn to_timestamp_tz_wire(&self) -> Result<Vec<u8>> {
        let (z, utc) = match self.zone {
            Zone::Region(id) => ([0x80 | (id >> 6) as u8, (id << 2) as u8], *self),
            z => {
                let m = if let Zone::Offset(m) = z { m } else { 0 };
                ([(m / 60 + 20) as u8, (m % 60 + 60) as u8], Timestamp::from_unix(self.unix_seconds(), self.nanos, Zone::None)?)
            }
        };
        let mut v = utc.to_timestamp_wire();
        v.extend_from_slice(&z);
        Ok(v)
    }
    /// Decodes a 7, 11 or 13 byte image.
    pub fn from_wire(b: &[u8]) -> Result<Timestamp> {
        if !matches!(b.len(), 7 | 11 | 13) {
            return Err(Error::Convert(format!("invalid date length {}", b.len())));
        }
        let t = Timestamp {
            year: (b[0] as i16 - 100) * 100 + b[1] as i16 - 100,
            month: b[2],
            day: b[3],
            hour: b[4].wrapping_sub(1),
            minute: b[5].wrapping_sub(1),
            second: b[6].wrapping_sub(1),
            nanos: b.get(7..11).map_or(0, |n| u32::from_be_bytes(n.try_into().unwrap())),
            zone: Zone::None,
        };
        t.check()?;
        match b.get(11..13) {
            None => Ok(t),
            Some(z) if z[0] & 0x80 != 0 => Ok(t.with_zone(Zone::Region(((z[0] & 0x7f) as u16) << 6 | (z[1] >> 2) as u16))),
            Some(z) => Timestamp::from_unix(t.unix_seconds(), t.nanos, Zone::Offset((z[0] as i16 - 20) * 60 + z[1] as i16 - 60)),
        }
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02} {:02}:{:02}:{:02}", self.year, self.month, self.day, self.hour, self.minute, self.second)?;
        if self.nanos != 0 {
            write!(f, ".{}", format!("{:09}", self.nanos).trim_end_matches('0'))?;
        }
        match self.zone {
            Zone::None => Ok(()),
            Zone::Offset(m) => write!(f, " {}{:02}:{:02}", if m < 0 { '-' } else { '+' }, m.abs() / 60, m.abs() % 60),
            Zone::Region(id) => write!(f, " UTC (region {id})"),
        }
    }
}

/// `INTERVAL YEAR TO MONTH`, as a signed number of months.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IntervalYM(pub i32);

impl IntervalYM {
    pub fn new(years: i32, months: i32) -> Self {
        Self(years * 12 + months)
    }
    pub fn years(&self) -> i32 {
        self.0 / 12
    }
    pub fn months(&self) -> i32 {
        self.0 % 12
    }
    pub fn to_wire(&self) -> Vec<u8> {
        let mut v = (self.years() as u32).wrapping_add(0x8000_0000).to_be_bytes().to_vec();
        v.push((self.months() + 60) as u8);
        v
    }
    pub fn from_wire(b: &[u8]) -> Result<Self> {
        let [a, c, d, e, m] = *b else { return Err(Error::Convert("invalid INTERVAL YEAR TO MONTH".into())) };
        let y = u32::from_be_bytes([a, c, d, e]).wrapping_sub(0x8000_0000) as i32;
        y.checked_mul(12).and_then(|x| x.checked_add(m as i32 - 60)).map(Self).ok_or_else(|| Error::Convert("interval out of range".into()))
    }
}
impl fmt::Display for IntervalYM {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{:02}-{:02}", if self.0 < 0 { '-' } else { '+' }, self.years().abs(), self.months().abs())
    }
}

/// `INTERVAL DAY TO SECOND`. All fields carry the same sign.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct IntervalDS {
    pub days: i32,
    pub hours: i8,
    pub minutes: i8,
    pub seconds: i8,
    pub nanos: i32,
}

impl IntervalDS {
    pub fn from_nanos(n: i128) -> Result<Self> {
        let s = n / 1_000_000_000;
        Ok(Self {
            days: i32::try_from(s / 86400).map_err(|_| Error::Convert("interval out of range".into()))?,
            hours: (s / 3600 % 24) as i8,
            minutes: (s / 60 % 60) as i8,
            seconds: (s % 60) as i8,
            nanos: (n % 1_000_000_000) as i32,
        })
    }
    pub fn total_nanos(&self) -> i128 {
        ((self.days as i128 * 24 + self.hours as i128) * 3600 + self.minutes as i128 * 60 + self.seconds as i128) * 1_000_000_000 + self.nanos as i128
    }
    pub fn to_wire(&self) -> Vec<u8> {
        let mut v = (self.days as u32).wrapping_add(0x8000_0000).to_be_bytes().to_vec();
        v.extend_from_slice(&[self.hours, self.minutes, self.seconds].map(|x| (x + 60) as u8));
        v.extend_from_slice(&(self.nanos as u32).wrapping_add(0x8000_0000).to_be_bytes());
        v
    }
    pub fn from_wire(b: &[u8]) -> Result<Self> {
        if b.len() != 11 {
            return Err(Error::Convert("invalid INTERVAL DAY TO SECOND".into()));
        }
        let g = |i: usize| u32::from_be_bytes(b[i..i + 4].try_into().unwrap()).wrapping_sub(0x8000_0000) as i32;
        let h = |i: usize| (b[i] as i16 - 60) as i8;
        Ok(Self { days: g(0), hours: h(4), minutes: h(5), seconds: h(6), nanos: g(7) })
    }
}
impl fmt::Display for IntervalDS {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let neg = self.total_nanos() < 0;
        write!(f, "{}{:02} {:02}:{:02}:{:02}.{:09}", if neg { '-' } else { '+' }, self.days.abs(), self.hours.abs(), self.minutes.abs(), self.seconds.abs(), self.nanos.abs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_encoding() {
        let d = Timestamp::new(1998, 12, 25, 15, 13, 23, 0).unwrap();
        assert_eq!(d.to_date_wire(), [119, 198, 12, 25, 16, 14, 24]);
        assert_eq!(Timestamp::from_wire(&d.to_date_wire()).unwrap(), d);
        let bc = Timestamp::date(-4712, 1, 1).unwrap();
        assert_eq!(bc.to_date_wire(), [53, 88, 1, 1, 1, 1, 1]);
        assert_eq!(Timestamp::from_wire(&bc.to_date_wire()).unwrap(), bc);
    }

    #[test]
    fn invalid_dates() {
        assert!(Timestamp::date(2023, 2, 29).is_err());
        assert!(Timestamp::date(2024, 2, 29).is_ok());
        assert!(Timestamp::date(1900, 2, 29).is_err());
        assert!(Timestamp::from_wire(&[0; 7]).is_err());
        assert!(Timestamp::from_wire(&[1, 2]).is_err());
    }

    #[test]
    fn zones() {
        let t = Timestamp::new(2024, 1, 1, 1, 30, 0, 5).unwrap().with_zone(Zone::Offset(-330));
        let w = t.to_timestamp_tz_wire().unwrap();
        assert_eq!(&w[..7], [120, 124, 1, 1, 8, 1, 1]);
        assert_eq!(&w[11..], [15, 30]);
        assert_eq!(Timestamp::from_wire(&w).unwrap(), t);
        assert_eq!(t.to_string(), "2024-01-01 01:30:00.000000005 -05:30");
        let r = t.with_zone(Zone::Region(1234));
        assert_eq!(Timestamp::from_wire(&r.to_timestamp_tz_wire().unwrap()).unwrap(), r);
    }

    #[test]
    fn unix_time() {
        assert_eq!(Timestamp::date(1970, 1, 1).unwrap().unix_seconds(), 0);
        assert_eq!(Timestamp::new(2001, 9, 9, 1, 46, 40, 0).unwrap().unix_seconds(), 1_000_000_000);
        for s in [-62_000_000_000, -1, 0, 951_827_696, 4_102_444_800] {
            assert_eq!(Timestamp::from_unix(s, 0, Zone::None).unwrap().unix_seconds(), s);
        }
    }

    #[test]
    fn intervals() {
        for i in [IntervalYM::new(5, 3), IntervalYM(-14), IntervalYM(0)] {
            assert_eq!(IntervalYM::from_wire(&i.to_wire()).unwrap(), i);
        }
        assert_eq!(IntervalYM(-14).to_string(), "-01-02");
        for n in [0, 1, -1, 93_784_000_000_005, -93_784_000_000_005] {
            let i = IntervalDS::from_nanos(n).unwrap();
            assert_eq!(IntervalDS::from_wire(&i.to_wire()).unwrap(), i);
            assert_eq!(i.total_nanos(), n);
        }
        assert_eq!(IntervalDS::from_nanos(-93_784_000_000_005).unwrap().to_string(), "-01 02:03:04.000000005");
    }

    #[test]
    fn zone_rules() {
        // Berlin in 2020: summer time from 29 March 01:00 to 25 October 01:00 UTC.
        let z = ZoneRules::parse("60 202003290100 120 202010250100 60").unwrap();
        let t = |m, d, h, min| Timestamp::new(2020, m, d, h, min, 0, 0).unwrap();
        for (local, offset) in [(t(1, 15, 12, 0), 60), (t(3, 29, 1, 59), 60), (t(3, 29, 3, 0), 120), (t(7, 1, 0, 0), 120), (t(10, 25, 1, 59), 120), (t(10, 25, 2, 30), 60), (t(12, 1, 0, 0), 60)] {
            assert_eq!(z.at_local(&local), offset, "{local}");
            assert_eq!(z.at(local.with_zone(Zone::Offset(offset)).unix_seconds()), offset, "{local}");
        }
        // West of Greenwich, and a zone that changed for good.
        let z = ZoneRules::parse("-300 202003080700 -240").unwrap();
        assert_eq!((z.at_local(&t(3, 8, 1, 59)), z.at_local(&t(3, 8, 3, 0))), (-300, -240));
        assert_eq!(ZoneRules::fixed(-90).at_local(&t(1, 1, 0, 0)), -90);
        assert_eq!(ZoneRules::fixed(-90).at(i64::MIN), -90);
        assert!(ZoneRules::parse("").is_none() && ZoneRules::parse("60 2020 0").is_none());
    }
}
