//! `SET MARKUP`: output as HTML or CSV.
use super::custom::missing;
use super::fast::Scope;
use super::{on_off, string, switch, unknown, Settings, OFF, ON};
use crate::app::SqlPlus;
use crate::lexer::{Keyword, Words};
use crate::message::{sp2, Failure, Outcome};
use crate::output::Output;

/// Output as HTML or CSV.
#[derive(Debug, Clone)]
pub struct Markup {
    /// Asks for HTML. CSV takes precedence, see [`Markup::is_html`].
    html: bool,
    pub head: String,
    pub body: String,
    pub table: String,
    pub spool: bool,
    pub entity_map: bool,
    pub preformat: bool,
    pub csv: Csv,
}

/// Syntax of the options, which differs between `SET MARKUP` and the command line.
pub struct MarkupUsage {
    pub html: &'static str,
    pub csv: &'static str,
}

/// The style sheet of the original. The hyphen and line break within a rule are part of it.
const HEAD: &str = concat!(
    "<style type='text/css'> body {font:10pt Arial,Helvetica,sans-serif; color:black; background:White;} ",
    "p {font:10pt Arial,Helvetica,sans-serif; color:black; background:White;} ",
    "table,tr,td {font:10pt Arial,Helvetica,sans-serif; color:Black; background:#f7f7e7; padding:0px 0px 0px 0px; margin:0px 0px 0px 0px;} ",
    "th {font:bold 10pt Arial,Helvetica,sans-serif; color:#336699; background:#cccc99; padding:0px 0px 0px 0px;} ",
    "h1 {font:16pt Arial,Helvetica,Geneva,sans-serif; color:#336699; background-color:White; border-bottom:1px solid #cccc99; ",
    "margin-top:0pt; margin-bottom:0pt; padding:0px 0px 0px 0px;-\n} ",
    "h2 {font:bold 10pt Arial,Helvetica,Geneva,sans-serif; color:#336699; background-color:White; margin-top:4pt; margin-bottom:0pt;} ",
    "a {font:9pt Arial,Helvetica,sans-serif; color:#663300; background:#ffffff; margin-top:0pt; margin-bottom:0pt; vertical-align:top;}",
    "</style><title>SQL*Plus Report</title>"
);

impl Default for Markup {
    fn default() -> Markup {
        Markup {
            html: false,
            head: HEAD.into(),
            body: String::new(),
            table: "border='1' width='90%' align='center' summary='Script output'".into(),
            spool: false,
            entity_map: true,
            preformat: false,
            csv: Csv::default(),
        }
    }
}

impl Markup {
    /// Reads the options of `SET MARKUP` and of the command line's `-MARKUP`.
    ///
    /// Mistakes among the options are printed at once; the failure returned then has no text.
    pub fn parse(&mut self, words: &mut Words, usage: &MarkupUsage, out: &mut Output) -> Outcome {
        if words.accept(Keyword("csv", 0)) {
            return self.csv.parse(words, usage.csv, out);
        }
        let usage = usage.html;
        if words.is_empty() {
            return Err(missing("markup", usage));
        }
        if !words.accept(Keyword("html", 0)) {
            let w = words.next()?.map(|w| w.text).unwrap_or_default();
            return Err(if w.eq_ignore_ascii_case("xml") { Failure::Usage(usage.into()) } else { unknown(&w) });
        }
        if words.is_empty() {
            return Err(missing("html", usage));
        }
        let Err(failure) = self.parse_html(words, usage) else { return Ok(()) };
        // Messages, but not the usage note, still look as the options before the mistake say.
        out.adopt_markup(self);
        *self = Markup { csv: self.csv, ..Markup::cleared() };
        let result = match failure {
            Failure::Command(message) => {
                out.mistake(&message);
                // A string without its closing quote is then taken for an option.
                if words.clone().next_text().is_err() {
                    let word = words.next()?.map(|w| w.text).unwrap_or_default();
                    out.mistake(&sp2!(158, "unknown SET option \"{word}\""));
                }
                Err(Failure::Usage(String::new()))
            }
            usage => Err(usage),
        };
        out.adopt_markup(self);
        result
    }

    /// What is left after a mistake.
    fn cleared() -> Markup {
        Markup {
            html: false,
            head: String::new(),
            body: String::new(),
            table: String::new(),
            spool: false,
            entity_map: false,
            preformat: false,
            csv: Csv::default(),
        }
    }

    pub fn is_html(&self) -> bool {
        self.html && !self.csv.on
    }

    fn parse_html(&mut self, words: &mut Words, usage: &str) -> Outcome {
        let text = |words: &mut Words| if words.is_empty() { Err(Failure::Usage(usage.into())) } else { string(words, 2000) };
        let switch = |words: &mut Words| switch("", words).map_err(|_| Failure::Usage(usage.into()));
        if words.accept(ON) {
            self.html = true;
        } else if words.accept(OFF) {
            self.html = false;
        }
        while !words.is_empty() {
            if words.accept(Keyword("head", 4)) {
                self.head = text(words)?;
            } else if words.accept(Keyword("body", 4)) {
                self.body = text(words)?;
            } else if words.accept(Keyword("table", 3)) {
                self.table = text(words)?;
            } else if words.accept(Keyword("entmap", 4)) {
                self.entity_map = switch(words)?;
            } else if words.accept(Keyword("spool", 3)) {
                self.spool = switch(words)?;
            } else if words.accept(Keyword("preformat", 3)) {
                self.preformat = switch(words)?;
            } else if [ON, OFF, Keyword("html", 0)].into_iter().any(|k| words.accept(k)) {
                // These have their place at the beginning.
                return Err(Failure::Usage(usage.into()));
            } else {
                return Err(unknown(&words.next()?.map(|w| w.text).unwrap_or_default()));
            }
        }
        Ok(())
    }

    fn show(&self, preformat: &str) -> String {
        format!(
            "markup HTML {} HEAD \"{}\" BODY \"{}\" TABLE \"{}\" SPOOL {} ENTMAP {} {preformat} {}",
            on_off(self.html),
            self.head,
            self.body,
            self.table,
            on_off(self.spool),
            on_off(self.entity_map),
            on_off(self.preformat)
        )
    }
}

pub(super) fn set_markup(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    const HTML: &str = "Usage: SET MARKUP HTML [ON|OFF] [HEAD text] [BODY text]\n [TABLE text] [ENTMAP {ON|OFF}] [SPOOL {ON|OFF}] [PRE[FORMAT] {ON|OFF}]";
    const CSV: &str =
        "Usage: SET MARKUP [HTML htlm_options|CSV csv_options]\nSee SQL*Plus User's Guide for detailed HTML and CSV options.";
    let is_csv = words.peek().is_some_and(|w| w.is(Keyword("csv", 0)));
    app.settings.markup.parse(words, &MarkupUsage { html: HTML, csv: CSV }, &mut app.out)?;
    if is_csv {
        app.change_speed(app.settings.markup.csv.on, Scope::All);
    }
    Ok(())
}

pub(super) fn show_markup(app: &mut SqlPlus) -> Outcome<String> {
    let markup = &app.settings.markup;
    Ok(format!("{}\nmarkup {}", markup.show("PREFORMAT"), markup.csv))
}

pub(super) fn store_markup(s: &Settings) -> String {
    format!("set {}\nset markup {}", s.markup.show("PRE"), s.markup.csv)
}

/// Rows as comma-separated values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Csv {
    pub on: bool,
    pub delimiter: char,
    pub quote: bool,
}

impl Default for Csv {
    fn default() -> Csv {
        Csv { on: false, delimiter: ',', quote: true }
    }
}

impl std::fmt::Display for Csv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CSV {} DELIMITER {} QUOTE {}", on_off(self.on), self.delimiter, on_off(self.quote))
    }
}

impl Csv {
    /// Reads `ON | OFF [DELIMITER character] [QUOTE ON | OFF]`. `OFF` also restores the other options. Those in front of
    /// a mistake are in effect.
    fn parse(&mut self, words: &mut Words, usage: &str, out: &mut Output) -> Outcome {
        const DELIMITER: Keyword = Keyword("delimiter", 5);
        const QUOTE: Keyword = Keyword("quote", 0);
        let invalid = || sp2!(306, "Invalid option.");
        let on = match words.next()? {
            None => return Err(missing("csv", usage)),
            Some(w) if w.is(ON) => true,
            Some(w) if w.is(OFF) => false,
            Some(w) if w.is(DELIMITER) || w.is(QUOTE) => {
                return Err(sp2!(1659, "CSV option is not specified or missing.").into());
            }
            Some(_) => return Err(invalid().into()),
        };
        let mut csv = if on { *self } else { Csv::default() };
        while let Some(w) = words.next()? {
            if w.is(DELIMITER) {
                let text = match words.next_text() {
                    Ok(w) => w.ok_or_else(invalid)?.text,
                    // A string without its closing quote is a mistake of its own.
                    Err(message) => {
                        out.mistake(&message);
                        String::new()
                    }
                };
                let mut characters = text.chars();
                csv.delimiter = match (characters.next(), characters.next()) {
                    (Some(c), None) => c,
                    _ => return Err(sp2!(1660, "Invalid option. Only a single character be specified.").into()),
                };
                self.delimiter = csv.delimiter;
            } else if w.is(QUOTE) {
                csv.quote = switch("", words).map_err(|_| invalid())?;
                self.quote = csv.quote;
            } else {
                return Err(invalid().into());
            }
        }
        if !on {
            csv.delimiter = Csv::default().delimiter;
        }
        *self = Csv { on, ..csv };
        Ok(())
    }

    /// A text as one value. Quotes in it are doubled.
    pub fn text(&self, text: &str) -> String {
        if self.quote {
            self.quoted(&text.replace('"', "\"\""))
        } else {
            text.to_string()
        }
    }

    /// A text between quotes, if there are to be any. Headings do not get more, whatever they contain.
    pub fn quoted(&self, text: &str) -> String {
        if self.quote {
            format!("\"{text}\"")
        } else {
            text.to_string()
        }
    }

    /// Joins values that are already quoted where needed.
    pub fn row(&self, values: &[String]) -> String {
        values.join(self.delimiter.encode_utf8(&mut [0; 4]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_options() {
        let parse = |s: &str| {
            let mut csv = Csv { delimiter: '|', ..Csv::default() };
            csv.parse(&mut Words::lenient(s), "usage", &mut Output::new(Box::new(std::io::sink()))).map(|()| csv)
        };
        assert_eq!(parse("on").unwrap().to_string(), "CSV ON DELIMITER | QUOTE ON");
        assert_eq!(parse("off").unwrap(), Csv::default());
        assert_eq!(parse("on quote off delimiter ' '").unwrap(), Csv { on: true, delimiter: ' ', quote: false });
        for (wrong, code) in [
            ("foo", 306),
            ("on foo", 306),
            ("on delimiter", 306),
            ("on quote x", 306),
            ("quote on", 1659),
            ("on delimiter ab", 1660),
        ] {
            assert!(matches!(parse(wrong), Err(Failure::Command(m)) if m.code == code), "{wrong}");
        }
        assert!(matches!(parse(""), Err(Failure::Usage(_))));
    }

    #[test]
    fn csv_rows() {
        let csv = Csv::default();
        assert_eq!(csv.row(&[csv.text("a\"b"), "1".into(), String::new()]), "\"a\"\"b\",1,");
        assert_eq!(Csv { quote: false, ..csv }.text("a\"b"), "a\"b");
    }
}
