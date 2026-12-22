//! Talking to the user: `ACCEPT`, `PAUSE`, `PROMPT`, `DOCUMENT`, `HELP` and `CLEAR`.
use crate::app::SqlPlus;
use crate::columns::Columns;
use crate::format::{format_number, general_float, general_number, Format};
use crate::lexer::{lookup, Keyword, Words};
use crate::message::{sp2, Failure, Outcome};
use crate::substitution::{check_name, Value};
use oraclient::{Number, Timestamp};

/// Types of `ACCEPT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AcceptType {
    Char,
    Number,
    Date,
    BinaryFloat,
    BinaryDouble,
}

const ACCEPT_TYPES: &[(Keyword, AcceptType)] = &[
    (Keyword("number", 3), AcceptType::Number),
    (Keyword("char", 0), AcceptType::Char),
    (Keyword("date", 0), AcceptType::Date),
    (Keyword("binary_float", 0), AcceptType::BinaryFloat),
    (Keyword("binary_double", 0), AcceptType::BinaryDouble),
];

struct AcceptOptions {
    ty: AcceptType,
    format: Option<String>,
    default: Option<String>,
    prompt: Option<String>,
    hide: bool,
}

impl AcceptOptions {
    fn parse(words: &mut Words) -> Outcome<AcceptOptions> {
        let mut options = AcceptOptions {
            ty: words.accept_from(ACCEPT_TYPES).unwrap_or(AcceptType::Char),
            format: None,
            default: None,
            prompt: None,
            hide: false,
        };
        while !words.is_empty() {
            let rest = words.rest().trim_start().to_string();
            let w = words.next()?.expect("words are left");
            let mut text = || words.next().map(|w| w.map(|w| w.text).unwrap_or_default());
            if w.is(Keyword("format", 3)) {
                options.format = Some(text()?);
            } else if w.is(Keyword("default", 3)) {
                options.default = Some(text()?);
            } else if w.is(Keyword("prompt", 4)) {
                options.prompt = Some(text()?);
            } else if w.is(Keyword("noprompt", 6)) {
                options.prompt = Some(String::new());
            } else if w.is(Keyword("hide", 0)) {
                options.hide = true;
            } else {
                return Err(sp2!(3, "Ill-formed ACCEPT command starting as {rest}").into());
            }
        }
        Ok(options)
    }
}

impl SqlPlus {
    /// `ACCEPT variable [type] [FORMAT model] [DEFAULT value] [PROMPT text | NOPROMPT] [HIDE]`
    pub fn accept(&mut self, args: &str) -> Outcome {
        let mut words = Words::new(args);
        let name = words.next()?.ok_or_else(|| sp2!(2, "ACCEPT statement must specify a variable name"))?.text;
        check_name(&name)?;
        let options = AcceptOptions::parse(&mut words)?;
        loop {
            if let Some(p) = &options.prompt {
                self.out.prompt(p);
            }
            let Some(answer) = self.answer(options.hide)? else { return Ok(()) };
            let given = if answer.is_empty() { options.default.clone().unwrap_or_default() } else { answer };
            match self.accepted(&given, &options) {
                Ok(value) => {
                    self.defines.set(&name, value);
                    return Ok(());
                }
                Err(f) => self.report(f),
            }
        }
    }

    /// Converts an answer to the type that was asked for.
    fn accepted(&self, text: &str, options: &AcceptOptions) -> Outcome<Value> {
        let mismatch = |f: &str| Failure::from(sp2!(598, "\"{text}\" does not match input format \"{f}\""));
        let width = self.settings.number_width as usize;
        let invalid = |ty: &str| Failure::from(sp2!(425, "\"{text}\" is not a valid {ty}"));
        let number = |ty: &str| {
            if text.trim().is_empty() {
                Ok(Number::zero())
            } else {
                text.trim().parse::<Number>().map_err(|_| invalid(ty))
            }
        };
        match options.ty {
            AcceptType::Char => {
                if let Some(f) = &options.format {
                    match Format::parse(f) {
                        Some(Format::Text(n)) if text.chars().count() > n => return Err(mismatch(f)),
                        Some(_) => {}
                        None => return Err(sp2!(597, "\"{f}\" is not a valid CHAR format").into()),
                    }
                }
                Ok(Value::Text(text.to_string()))
            }
            AcceptType::Number => {
                let n = number("NUMBER")?;
                let shown = match options.format.as_deref() {
                    None => format!("{:>width$}", general_number(&n, width)),
                    Some(f) if matches!(Format::parse(f), Some(Format::Number(_))) => {
                        if format_number(&n, f).contains('#') {
                            return Err(mismatch(f));
                        }
                        format!("{:>width$}", general_number(&n, width))
                    }
                    Some(f) => return Err(sp2!(597, "\"{f}\" is not a valid NUMBER format").into()),
                };
                Ok(Value::Number(shown))
            }
            AcceptType::Date => {
                let format = options
                    .format
                    .clone()
                    .unwrap_or_else(|| self.session.as_ref().map_or("DD-MON-RR".into(), |s| s.nls.date_format().to_string()));
                Timestamp::from_text(text, &format)
                    .map_err(|_| sp2!(685, "The date \"{text}\" is invalid or format mismatched \"{format}\""))?;
                Ok(Value::Text(text.to_string()))
            }
            AcceptType::BinaryFloat => {
                let v = number("BINARY_FLOAT")?.to_f64();
                Ok(Value::BinaryFloat(format!("{:>width$}", general_float(v, true, width))))
            }
            AcceptType::BinaryDouble => {
                let v = number("BINARY_DOUBLE")?.to_f64();
                Ok(Value::BinaryDouble(format!("{:>width$}", general_float(v, false, width))))
            }
        }
    }

    /// `PAUSE [text]`
    pub fn pause(&mut self, args: &str) -> Outcome {
        let text = args.trim();
        if !text.is_empty() {
            // Unlike messages it is not followed by a line break in HTML.
            let text = self.out.escape(text);
            self.out.markup(&text);
        }
        self.answer(false)?;
        Ok(())
    }

    /// Waits before a page, with `SET PAUSE ON`.
    pub fn pause_page(&mut self) -> Outcome {
        if self.settings.pause.on {
            let text = self.settings.pause.text.clone();
            if !text.is_empty() {
                self.out.message(&text);
            }
            self.answer(false)?;
        }
        Ok(())
    }

    /// `PROMPT [text]`
    pub fn prompt(&mut self, args: &str) -> Outcome {
        let text = args.strip_prefix([' ', '\t']).unwrap_or(args).trim().to_string();
        self.out.message(&text);
        Ok(())
    }

    /// `DOCUMENT`: everything up to a line with `#` is documentation.
    pub fn document(&mut self) -> Outcome {
        if !self.settings.document {
            return Ok(());
        }
        while let Some(line) = self.read_line("DOC>")? {
            if line.trim_start().starts_with('#') {
                break;
            }
        }
        Ok(())
    }

    /// `HELP [topic]`: texts that the database keeps.
    pub fn help(&mut self, args: &str) -> Outcome {
        let Some(session) = &self.session else { return Err(sp2!(171, "HELP system not available.").into()) };
        let topic = args.trim();
        let topic = if topic.is_empty() { "HELP" } else { topic };
        let pattern = format!("{}%", topic.to_uppercase());
        let rows =
            session.connection.query("SELECT INFO FROM SYSTEM.HELP WHERE UPPER(TOPIC) LIKE :1 ORDER BY TOPIC,SEQ", &(pattern,));
        let lines = rows.and_then(|rows| rows.map(|r| r?.get::<Option<String>>(0)).collect::<oraclient::Result<Vec<_>>>());
        let lines = lines.map_err(|_| sp2!(171, "HELP system not available."))?;
        if lines.is_empty() {
            return Err(sp2!(172, "No HELP matching this topic was found.").into());
        }
        let lines: Vec<String> = lines.into_iter().map(|l| l.unwrap_or_default().trim_end().to_string()).collect();
        self.out.preformatted(&(lines.join("\n") + "\n"));
        Ok(())
    }

    /// `CLEAR option ...`
    pub fn clear(&mut self, args: &str) -> Outcome {
        #[derive(Clone, Copy)]
        enum What {
            Breaks,
            Buffer,
            Columns,
            Computes,
            Screen,
            Timing,
        }
        const OPTIONS: &[(Keyword, What, &str)] = &[
            (Keyword("breaks", 3), What::Breaks, "breaks"),
            (Keyword("buffer", 4), What::Buffer, "buffer"),
            (Keyword("columns", 3), What::Columns, "columns"),
            (Keyword("computes", 4), What::Computes, "computes"),
            (Keyword("screen", 3), What::Screen, ""),
            (Keyword("sql", 0), What::Buffer, "sql"),
            (Keyword("timing", 4), What::Timing, ""),
        ];
        let mut words = Words::new(args);
        while let Some(w) = words.next()? {
            let (_, what, name) =
                OPTIONS.iter().find(|(k, ..)| w.is(*k)).ok_or_else(|| sp2!(158, "unknown CLEAR option \"{}\"", w.text))?;
            match what {
                What::Breaks => self.breaks.clear(),
                What::Buffer => self.buffer.clear(),
                What::Columns => self.columns = Columns::default(),
                What::Computes => self.computes.clear(),
                What::Timing => self.clear_timers(),
                What::Screen => {
                    if self.input.is_interactive() {
                        // Home, then erase to the end.
                        self.out.prompt("\u{1b}[H\u{1b}[2J");
                    } else {
                        self.out.message("\u{c}");
                    }
                }
            }
            if !self.silent && !name.is_empty() {
                self.out.message(&format!("{name} cleared"));
            }
        }
        Ok(())
    }
}

/// Reads one of a few words, for commands with a single option.
pub fn single_option<T: Copy>(table: &[(Keyword, T)], args: &str) -> Outcome<Option<T>> {
    let mut words = Words::new(args);
    let found = words.next()?.and_then(|w| lookup(table, &w.text));
    Ok(found.filter(|_| words.is_empty()))
}
