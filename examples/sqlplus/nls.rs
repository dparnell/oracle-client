//! National language settings of the session, and the texts of values that depend on them.
use crate::app::SqlPlus;
use crate::columns::Wrap;
use crate::format::{format_number, general_float, general_number, Format};
use crate::message::Outcome;
use crate::report::{chunks, chunks_of_words};
use oraclient::{Column, Connection, IntervalDS, Object, SqlType, Timestamp, TypeKind, Value, Xml, Zone};
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct Nls {
    parameters: HashMap<String, String>,
}

/// Name of the type of XML values.
pub const XML: &str = "XMLTYPE";

const DEFAULT_DATE: &str = "DD-MON-RR";

impl Nls {
    /// Reads the settings. Those that cannot be read have the values of the American territory.
    pub fn read(c: &Connection) -> Nls {
        let rows = c.query("select parameter, value from nls_session_parameters", &());
        let parameters =
            rows.map(|rows| rows.filter_map(|r| r.ok().and_then(|r| Some((r.get(0).ok()?, r.get(1).ok()?)))).collect());
        Nls { parameters: parameters.unwrap_or_default() }
    }

    fn get<'a>(&'a self, name: &str, default: &'a str) -> &'a str {
        self.parameters.get(name).map_or(default, String::as_str)
    }

    pub fn date_format(&self) -> &str {
        self.get("NLS_DATE_FORMAT", DEFAULT_DATE)
    }

    pub fn date_text(&self, t: &Timestamp) -> String {
        self.time_text(t, &SqlType::Date, 0)
    }

    /// A date or time in the format for its type, with `scale` digits of a second.
    fn time_text(&self, t: &Timestamp, ty: &SqlType, scale: usize) -> String {
        let format = match ty {
            SqlType::TimestampTz => self.get("NLS_TIMESTAMP_TZ_FORMAT", "DD-MON-RR HH.MI.SSXFF AM TZR"),
            SqlType::Timestamp | SqlType::TimestampLtz => self.get("NLS_TIMESTAMP_FORMAT", "DD-MON-RR HH.MI.SSXFF AM"),
            _ => self.date_format(),
        };
        t.to_text(&complete_format(format, scale)).unwrap_or_else(|_| t.to_string())
    }

    /// The decimal character and the group separator.
    fn separators(&self) -> (char, char) {
        let mut c = self.get("NLS_NUMERIC_CHARACTERS", ".,").chars();
        (c.next().unwrap_or('.'), c.next().unwrap_or(','))
    }
}

/// Replaces what depends on the column or only the server knows: `FF` gets its number of digits, `TZR` becomes the offset.
fn complete_format(format: &str, scale: usize) -> String {
    let upper = format.to_ascii_uppercase();
    let mut out = String::new();
    let mut quoted = false;
    let mut i = 0;
    while let Some(c) = format[i..].chars().next() {
        quoted ^= c == '"';
        if !quoted && upper[i..].starts_with("FF") {
            let explicit = upper[i + 2..].starts_with(|c: char| c.is_ascii_digit());
            match (explicit, scale) {
                (true, _) => out.push_str("FF"),
                // Without digits there is no decimal character either.
                (false, 0) => out.truncate(out.trim_end_matches(['X', 'x', '.']).len()),
                (false, n) => out.push_str(&format!("FF{n}")),
            }
            i += 2;
        } else if !quoted && upper[i..].starts_with("TZR") {
            out.push_str("TZH:TZM");
            i += 3;
        } else {
            out.push(c);
            i += c.len_utf8();
        }
    }
    out
}

/// `+DD HH:MI:SS.FF` with as many digits as the column has.
fn interval_text(i: &IntervalDS, c: &Column) -> String {
    let text = i.to_string();
    let negative = text.starts_with('-');
    let (days, time) = text.trim_start_matches(['+', '-']).split_once(' ').unwrap_or(("0", "00:00:00"));
    let (whole, fraction) = time.split_once('.').unwrap_or((time, ""));
    let digits = |n: i32, default: usize| usize::try_from(n).ok().filter(|n| *n <= 9).unwrap_or(default);
    let (day_digits, scale) = (digits(c.precision, 2), digits(c.scale, 6));
    let fraction: String = fraction.chars().chain(std::iter::repeat('0')).take(scale).collect();
    let point = if scale > 0 { "." } else { "" };
    format!("{}{:0>day_digits$} {whole}{point}{fraction}", if negative { '-' } else { '+' }, days.trim_start_matches('0'))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

impl SqlPlus {
    /// Width of a date column.
    pub fn date_width(&self) -> usize {
        // Names of days and months have fixed lengths in most formats.
        let date = Timestamp::date(2000, 9, 27).ok();
        match (&self.session, date) {
            (Some(s), Some(date)) => s.nls.date_text(&date).chars().count(),
            _ => DEFAULT_DATE.len(),
        }
    }

    /// Replaces the separators of a formatted number by those of the session.
    pub fn localize(&self, text: String) -> String {
        match self.session.as_ref().map(|s| s.nls.separators()) {
            None | Some(('.', _)) => text,
            Some((decimal, _)) => text.replace('.', &decimal.to_string()),
        }
    }

    /// Text of a number without `FORMAT`, of at most `width` characters.
    pub fn number_text(&self, value: &Value, width: usize) -> String {
        self.localize(match value {
            Value::Number(n) => general_number(n, width),
            Value::Float(f) => general_float(f64::from(*f), true, width),
            Value::Double(f) => general_float(*f, false, width),
            _ => String::new(),
        })
    }

    /// Text of a value without `FORMAT`. Numbers get at most `width` characters.
    pub fn value_text(&mut self, value: &Value, c: &Column, width: usize) -> Outcome<String> {
        let (offset, long) = (u64::from(self.settings.lob_offset), u64::from(self.settings.long));
        Ok(match value {
            Value::Null => String::new(),
            Value::Text(t) => match c.ty {
                SqlType::Long => t.chars().take(long as usize).collect(),
                _ => t.clone(),
            },
            Value::Bytes(b) => match c.ty {
                SqlType::LongRaw => hex(&b[..b.len().min(long as usize)]),
                _ => hex(b),
            },
            Value::Number(_) | Value::Float(_) | Value::Double(_) => self.number_text(value, width),
            Value::Timestamp(t) => match &self.session {
                // Only the server knows the names of time zones and their offsets.
                Some(s) if matches!(t.zone, Zone::Region(_)) => {
                    let row = s.connection.query_row("select to_char(:1) from dual", &(*t,))?;
                    row.map(|r| r.get(0)).transpose()?.unwrap_or_default()
                }
                Some(s) => s.nls.time_text(t, &c.ty, usize::try_from(c.scale).map_or(6, |n| n.min(9))),
                None => t.to_string(),
            },
            Value::IntervalYM(i) => i.to_string(),
            Value::IntervalDS(i) => interval_text(i, c),
            Value::Rowid(r) => r.to_string(),
            Value::URowid(b) => oraclient::types::rowid::urowid_text(b),
            Value::Lob(lob) if lob.is_file() => {
                let (directory, file) = lob.file_name()?;
                format!("bfilename('{directory}', '{file}')")
            }
            Value::Lob(lob) if lob.is_text() => lob.read_text(offset.saturating_sub(1), long)?,
            Value::Lob(lob) => hex(&lob.read(offset.saturating_sub(1), long)?),
            Value::Object(o) => self.object_text(o, c)?,
            Value::Array(items) => {
                let items: Outcome<Vec<String>> = items.iter().map(|v| self.element_text(v, c, None)).collect();
                items?.join(", ")
            }
            Value::Ref(b) => hex(b),
            Value::Boolean(b) => if *b { "TRUE" } else { "FALSE" }.into(),
            Value::Xml(xml) => self.xml_text(xml)?.chars().take(long as usize).collect(),
            Value::Json(j) => self.settings.json_print.text(j).chars().take(long as usize).collect(),
            Value::Cursor(_) => String::new(),
        })
    }

    /// `TYPE(value, ...)`
    fn object_text(&mut self, o: &Object, c: &Column) -> Outcome<String> {
        let ty = o.object_type().clone();
        let mut parts = Vec::with_capacity(o.values().len());
        let attributes = if let TypeKind::Object(a) = &ty.kind { a.as_slice() } else { &[] };
        for (i, v) in o.values().iter().enumerate() {
            let attribute = attributes.get(i).map(|a| format!("{}.{}", ty.name, a.name));
            parts.push(self.element_text(v, c, attribute.as_deref())?);
        }
        Ok(format!("{}({})", ty.name, parts.join(", ")))
    }

    /// The text of XML, with nested elements on lines of their own unless SQL functions composed it. Servers before 11.1
    /// cannot do that.
    fn xml_text(&self, xml: &Xml) -> Outcome<String> {
        const SQL: &str = "select xmlserialize(document xmltype(:1) as clob indent size = 2) from dual";
        let text: String = xml.content.get()?;
        let session = self.session.as_ref().filter(|s| s.connection.server_version() >= [11, 0, 0, 0, 0]);
        let Some(session) = session.filter(|_| !xml.generated) else { return Ok(text) };
        let nested = text.matches('<').count() > 2 || text.contains("></");
        let indented = if nested { session.connection.query_row(SQL, &(text.as_str(),)).ok().flatten() } else { None };
        let text = indented.and_then(|row| row.get(0).ok()).unwrap_or(text);
        Ok(text.trim_end().to_string() + "\n")
    }

    /// An attribute or element, in the format of its `ATTRIBUTE` definition.
    fn element_text(&mut self, v: &Value, c: &Column, attribute: Option<&str>) -> Outcome<String> {
        let format = attribute.and_then(|a| self.attributes.active(a)).and_then(|a| a.format_model());
        Ok(match (v, format) {
            (Value::Null, _) => "NULL".into(),
            (Value::Object(o), _) => self.object_text(o, c)?,
            (Value::Number(n), Some(Format::Number(model))) => self.localize(format_number(n, &model)).trim_start().to_string(),
            (Value::Number(_) | Value::Float(_) | Value::Double(_), _) => {
                let width = self.settings.number_width as usize;
                self.value_text(v, c, width)?
            }
            (_, format) => {
                let text = self.value_text(v, c, 0)?;
                match format {
                    Some(Format::Text(n)) => format!("'{}'", text.chars().take(n).collect::<String>()),
                    _ => format!("'{text}'"),
                }
            }
        })
    }

    /// Prints a text of any length in lines of the line size. Its own line breaks count as characters.
    pub fn text_lines(&mut self, text: &str, wrap: Wrap) {
        let width = self.settings.line_size as usize;
        let lines = match wrap {
            Wrap::Character => chunks(text, width),
            Wrap::Word => chunks_of_words(text, width),
            Wrap::Truncate => vec![text.chars().take(width).collect()],
        };
        for line in lines {
            self.out.line(&line);
            self.out.end_command();
        }
    }

    /// Reads the settings again, after a statement that may have changed them.
    pub fn refresh_nls(&mut self) {
        if let Some(s) = &mut self.session {
            s.nls = Nls::read(&s.connection);
        }
    }
}
