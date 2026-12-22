//! System variables whose values are more than a switch, number, character or text.
use super::{in_range, number, on_off, string, string_expected, switch, unknown, Settings, OFF, ON};
use crate::app::SqlPlus;
use crate::lexer::{lookup, Keyword, Words};
use crate::message::{sp2, Failure, Outcome};
use crate::output::Output;
use std::fmt;

/// Fails with "missing set option" and the syntax, if there is one.
fn missing(name: &str, usage: &str) -> Failure {
    let message = sp2!(281, "{name} missing set option");
    if usage.is_empty() {
        message.into()
    } else {
        Failure::with_usage(message, usage)
    }
}

/// Reads one of a table's keywords.
fn choice<T: Copy>(name: &str, words: &mut Words, table: &[(Keyword, T)], usage: &str) -> Outcome<T> {
    let w = words.next()?.ok_or_else(|| missing(name, usage))?;
    lookup(table, &w.text).ok_or_else(|| {
        let message = sp2!(158, "unknown SET {name} option \"{}\"", w.text);
        if usage.is_empty() {
            message.into()
        } else {
            Failure::with_usage(message, usage)
        }
    })
}

// ---- APPINFO ----------------------------------------------------------------------------------------------------

/// Registration of scripts through `DBMS_APPLICATION_INFO`.
#[derive(Debug, Clone)]
pub struct AppInfo {
    pub on: bool,
    pub text: String,
}

pub(super) fn set_appinfo(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    const USAGE: &str = "Usage: SET APPI[NFO] { ON | OFF | text }";
    if words.is_empty() {
        return Err(Failure::with_usage(sp2!(311, "string expected but not found"), USAGE));
    }
    if words.accept(ON) {
        app.settings.appinfo.on = true;
    } else if words.accept(OFF) {
        app.settings.appinfo.on = false;
        return Ok(());
    } else {
        app.settings.appinfo.text = string(words, 80)?;
        if !app.settings.appinfo.on {
            return Ok(());
        }
    }
    let text = app.settings.appinfo.text.clone();
    app.register_module(&text)
}

pub(super) fn show_appinfo(app: &mut SqlPlus) -> Outcome<String> {
    let a = &app.settings.appinfo;
    Ok(format!("appinfo is {} and set to \"{}\"", on_off(a.on), a.text))
}

pub(super) fn store_appinfo(s: &Settings) -> String {
    format!("set appinfo {}\nset appinfo \"{}\"", on_off(s.appinfo.on), s.appinfo.text)
}

// ---- AUTOCOMMIT -------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoCommit {
    Off,
    Immediate,
    /// After this many statements.
    Every(u32),
}

pub(super) fn set_autocommit(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    const USAGE: &str = "Usage: SET AUTO[COMMIT] { OFF | ON | IMM[EDIATE] | n }";
    let w = words.next()?.ok_or_else(|| missing("autocommit", USAGE))?;
    app.settings.autocommit = if w.is(OFF) {
        AutoCommit::Off
    } else if w.is(ON) || w.is(Keyword("immediate", 3)) {
        AutoCommit::Immediate
    } else if let Ok(n) = w.text.parse::<i64>() {
        match in_range("autocommit", n, &(0..=2_000_000_000))? {
            0 => AutoCommit::Off,
            n => AutoCommit::Every(n),
        }
    } else {
        return Err(Failure::with_usage(sp2!(158, "unknown SET autocommit option \"{}\"", w.text), USAGE));
    };
    app.statements_since_commit = 0;
    Ok(())
}

pub(super) fn show_autocommit(app: &mut SqlPlus) -> Outcome<String> {
    Ok(match app.settings.autocommit {
        AutoCommit::Off => "autocommit OFF".into(),
        AutoCommit::Immediate => "autocommit IMMEDIATE".into(),
        AutoCommit::Every(n) => format!("AUTOCOMMIT ON for every {n} DML statements"),
    })
}

pub(super) fn store_autocommit(s: &Settings) -> String {
    match s.autocommit {
        AutoCommit::Off => "set autocommit OFF".into(),
        AutoCommit::Immediate => "set autocommit IMMEDIATE".into(),
        AutoCommit::Every(n) => format!("set autocommit {n}"),
    }
}

// ---- AUTOTRACE --------------------------------------------------------------------------------------------------

/// Reports made after each statement.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AutoTrace {
    /// Rows are fetched but not shown.
    pub trace_only: bool,
    pub explain: bool,
    pub statistics: bool,
}

impl AutoTrace {
    pub fn is_on(self) -> bool {
        self.explain || self.statistics
    }
}

impl fmt::Display for AutoTrace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.is_on() {
            return f.write_str("OFF");
        }
        f.write_str(if self.trace_only { "TRACEONLY" } else { "ON" })?;
        f.write_str(if self.explain { " EXPLAIN" } else { "" })?;
        f.write_str(if self.statistics { " STATISTICS" } else { "" })
    }
}

pub(super) fn set_autotrace(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    const USAGE: &str = "Usage: SET AUTOT[RACE] {OFF | ON | TRACE[ONLY]} [EXP[LAIN]] [STAT[ISTICS]]";
    let mut trace = AutoTrace::default();
    match words.next()? {
        Some(w) if w.is(OFF) => {
            app.set_autotrace(trace)?;
            return Ok(());
        }
        Some(w) if w.is(ON) => {}
        Some(w) if w.is(Keyword("traceonly", 5)) => trace.trace_only = true,
        _ => return Err(Failure::Usage(USAGE.into())),
    }
    loop {
        if words.accept(Keyword("explain", 3)) {
            trace.explain = true;
        } else if words.accept(Keyword("statistics", 4)) {
            trace.statistics = true;
        } else {
            break;
        }
    }
    if !trace.is_on() {
        trace.explain = true;
        trace.statistics = true;
    }
    app.set_autotrace(trace)
}

pub(super) fn show_autotrace(app: &mut SqlPlus) -> Outcome<String> {
    Ok(format!("autotrace {}", app.settings.autotrace))
}

pub(super) fn store_autotrace(s: &Settings) -> String {
    format!("set autotrace {}", s.autotrace)
}

// ---- Small ones -------------------------------------------------------------------------------------------------

pub(super) fn set_buffer(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    app.settings.buffer = string(words, 30)?.to_uppercase();
    Ok(())
}

pub(super) fn show_buffer(app: &mut SqlPlus) -> Outcome<String> {
    Ok(format!("buffer {}", app.settings.buffer))
}

pub(super) fn set_colsep(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    if words.is_empty() {
        return Err(Failure::Usage("Usage: SET COLSEP { \" \" | text}".into()));
    }
    let result = string(words, 80).map(|text| app.settings.column_separator = text);
    retry_as_option(app, words, result)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compatibility {
    V7,
    V8,
    Native,
}

pub(super) fn set_compatibility(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    use Compatibility::*;
    const TABLE: &[(Keyword, Compatibility)] = &[
        (Keyword("native", 6), Native),
        (Keyword("v8", 2), V8),
        (Keyword("v7", 2), V7),
        (Keyword("8", 1), V8),
        (Keyword("7", 1), V7),
    ];
    app.settings.compatibility = choice("compatibility", words, TABLE, "")?;
    Ok(())
}

pub(super) fn show_compatibility(app: &mut SqlPlus) -> Outcome<String> {
    Ok(format!(
        "compatibility version {}",
        match app.settings.compatibility {
            Compatibility::V7 => "7",
            Compatibility::V8 => "8",
            Compatibility::Native => "NATIVE",
        }
    ))
}

pub(super) fn store_compatibility(s: &Settings) -> String {
    format!(
        "set compatibility {}",
        match s.compatibility {
            Compatibility::V7 => "V7",
            Compatibility::V8 => "V8",
            Compatibility::Native => "NATIVE",
        }
    )
}

pub(super) fn set_copytypecheck(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    app.settings.copy_type_check = switch("copytypecheck", words)?;
    Ok(())
}

pub(super) fn set_editfile(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    if words.is_empty() {
        return Err(Failure::Usage("Usage: SET EDITF[ILE] filename[.ext]".into()));
    }
    app.settings.edit_file = string(words, 512)?;
    Ok(())
}

pub(super) fn set_logsource(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    app.settings.log_source = if words.is_empty() { String::new() } else { string(words, 512)? };
    Ok(())
}

pub(super) fn set_escchar(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    let w = words.next()?.ok_or_else(string_expected)?;
    app.settings.escape_filename = match w.text.as_str() {
        _ if w.is(OFF) => None,
        "@" | "?" | "%" => w.text.chars().next(),
        _ => return Err(Failure::with_usage(sp2!(306, "Invalid option."), "Usage: SET ESCCHAR [OFF|@|?|%]")),
    };
    Ok(())
}

pub(super) fn show_escchar(app: &mut SqlPlus) -> Outcome<String> {
    Ok(app.settings.escape_filename.map_or("escchar OFF".into(), |c| format!("escchar \"{c}\" (hex {:x})", c as u32)))
}

pub(super) fn store_escchar(s: &Settings) -> String {
    s.escape_filename.map_or("set escchar OFF".into(), |c| format!("set escchar \"{c}\""))
}

pub(super) fn set_feedback(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    app.settings.feedback = if words.accept(ON) {
        1
    } else if words.accept(OFF) {
        0
    } else {
        number("feedback", words, &(0..=50000))?
    };
    Ok(())
}

pub(super) fn show_feedback(app: &mut SqlPlus) -> Outcome<String> {
    Ok(match app.settings.feedback {
        0 => "feedback OFF".into(),
        n => format!("FEEDBACK ON for {n} or more rows"),
    })
}

pub(super) fn store_feedback(s: &Settings) -> String {
    match s.feedback {
        0 => "set feedback OFF".into(),
        n => format!("set feedback {n}"),
    }
}

/// Level of the SQL standard that statements are checked against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flagger {
    Off,
    Entry,
    Intermediate,
    Full,
}

impl fmt::Display for Flagger {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Flagger::Off => "OFF",
            Flagger::Entry => "ENTRY",
            Flagger::Intermediate => "INTERMEDIATE",
            Flagger::Full => "FULL",
        })
    }
}

pub(super) fn set_flagger(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    const TABLE: &[(Keyword, Flagger)] = &[
        (OFF, Flagger::Off),
        (Keyword("entry", 0), Flagger::Entry),
        (Keyword("intermediate", 8), Flagger::Intermediate),
        (Keyword("full", 0), Flagger::Full),
    ];
    let usage = || Failure::Usage("Usage: SET FLAGGER { OFF | ENTRY | INTERMEDIATE | FULL }".into());
    let level = words.next()?.and_then(|w| lookup(TABLE, &w.text)).ok_or_else(usage)?;
    app.set_flagger(level)
}

pub(super) fn set_instance(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    if app.session.is_some() {
        return Err(sp2!(729, "cannot SET INSTANCE while connected to a database").into());
    }
    let name = words.next()?.map(|w| w.text).filter(|t| !t.eq_ignore_ascii_case("local"));
    app.settings.instance = name;
    Ok(())
}

pub(super) fn show_instance(app: &mut SqlPlus) -> Outcome<String> {
    Ok(format!("instance \"{}\"", app.settings.instance.as_deref().unwrap_or("local")))
}

pub(super) fn set_newpage(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    if words.accept(Keyword("none", 0)) {
        app.settings.new_page = None;
        return Ok(());
    }
    if let Some(w) = words.peek().filter(|w| w.text.parse::<i64>().is_err()) {
        return Err(Failure::with_usage(
            sp2!(158, "unknown SET newpage option \"{}\"", w.text),
            "Usage: SET NEWP[AGE] { 1 | n | NONE }",
        ));
    }
    app.settings.new_page = Some(number("newpage", words, &(0..=999))?);
    Ok(())
}

fn newpage(s: &Settings) -> String {
    s.new_page.map_or("NONE".into(), |n| n.to_string())
}

pub(super) fn show_newpage(app: &mut SqlPlus) -> Outcome<String> {
    Ok(format!("newpage {}", newpage(&app.settings)))
}

pub(super) fn store_newpage(s: &Settings) -> String {
    format!("set newpage {}", newpage(s))
}

/// `SET PAUSE`: whether to wait before each page, and the text shown while waiting.
#[derive(Debug, Clone, Default)]
pub struct Pause {
    pub on: bool,
    pub text: String,
}

pub(super) fn set_pause(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    let pause = &mut app.settings.pause;
    if words.accept(ON) {
        pause.on = true;
    } else if words.accept(OFF) {
        pause.on = false;
    } else {
        pause.text = string(words, 80)?;
    }
    Ok(())
}

pub(super) fn show_pause(app: &mut SqlPlus) -> Outcome<String> {
    let p = &app.settings.pause;
    Ok(if p.on { format!("PAUSE is ON and set to \"{}\"", p.text) } else { "PAUSE is OFF".into() })
}

pub(super) fn store_pause(s: &Settings) -> String {
    let mut text = String::new();
    if !s.pause.text.is_empty() {
        text = format!("set pause \"{}\"\n", s.pause.text);
    }
    text + "set pause " + on_off(s.pause.on)
}

/// When a line of [`Settings::record_separator_char`] follows a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordSeparator {
    Off,
    Wrapped,
    Each,
}

impl fmt::Display for RecordSeparator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            RecordSeparator::Off => "OFF",
            RecordSeparator::Wrapped => "WRAP",
            RecordSeparator::Each => "EACH",
        })
    }
}

pub(super) fn set_recsep(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    use RecordSeparator::*;
    const TABLE: &[(Keyword, RecordSeparator)] =
        &[(Keyword("off", 3), Off), (Keyword("wrapped", 2), Wrapped), (Keyword("each", 2), Each)];
    app.settings.record_separator = choice("recsep", words, TABLE, "")?;
    Ok(())
}

pub(super) fn set_scan(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    app.settings.define = switch("scan", words)?.then_some('&');
    Ok(())
}

pub(super) fn set_shiftinout(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    const USAGE: &str = "Usage: SET SHIFT[INOUT] {VIS[IBLE|INV[ISIBLE]}";
    app.settings.shift_in_out =
        choice("shiftinout", words, &[(Keyword("invisible", 3), false), (Keyword("visible", 3), true)], USAGE)?;
    if app.settings.shift_in_out {
        app.out.message(&sp2!(666, "WARNING: SHIFTINOUT only affects shift sensitive character sets").to_string());
    }
    Ok(())
}

pub(super) fn show_shiftinout(app: &mut SqlPlus) -> Outcome<String> {
    Ok(format!("shiftinout {}", if app.settings.shift_in_out { "VISIBLE" } else { "INVISIBLE" }))
}

pub(super) fn store_shiftinout(s: &Settings) -> String {
    format!("set shiftinout {}", if s.shift_in_out { "visible" } else { "invisible" })
}

/// Whether `SET` shows the old and the new value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShowMode {
    Off,
    Before,
    After,
    Both,
}

impl ShowMode {
    pub fn before(self) -> bool {
        matches!(self, ShowMode::Before | ShowMode::Both)
    }

    pub fn after(self) -> bool {
        matches!(self, ShowMode::After | ShowMode::Both)
    }
}

impl fmt::Display for ShowMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ShowMode::Off => "OFF",
            ShowMode::Before => "BEFORE",
            ShowMode::After => "AFTER",
            ShowMode::Both => "BOTH",
        })
    }
}

pub(super) fn set_showmode(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    use ShowMode::*;
    const TABLE: &[(Keyword, ShowMode)] =
        &[(OFF, Off), (Keyword("before", 2), Before), (Keyword("after", 1), After), (Keyword("both", 2), Both), (ON, Both)];
    app.settings.show_mode = choice("showmode", words, TABLE, "")?;
    Ok(())
}

pub(super) fn set_space(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    let n = number("space", words, &(0..=10))?;
    app.settings.space = n;
    app.settings.column_separator = " ".repeat(n as usize);
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SqlCase {
    Mixed,
    Upper,
    Lower,
}

impl SqlCase {
    /// Converts a statement or command.
    pub fn apply(self, text: String) -> String {
        match self {
            SqlCase::Mixed => text,
            SqlCase::Upper => text.to_uppercase(),
            SqlCase::Lower => text.to_lowercase(),
        }
    }
}

impl fmt::Display for SqlCase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SqlCase::Mixed => "MIXED",
            SqlCase::Upper => "UPPER",
            SqlCase::Lower => "LOWER",
        })
    }
}

pub(super) fn set_sqlcase(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    use SqlCase::*;
    app.settings.sql_case = choice(
        "sqlcase",
        words,
        &[(Keyword("mixed", 3), Mixed), (Keyword("upper", 2), Upper), (Keyword("lower", 2), Lower)],
        "",
    )?;
    Ok(())
}

pub(super) fn set_wrap(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    app.settings.wrap = switch("wrap", words)?;
    Ok(())
}

/// `SET TRUNCATE`: the opposite of `SET WRAP`, from long ago.
pub(super) fn set_truncate(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    app.settings.wrap = !switch("truncate", words)?;
    Ok(())
}

/// `SET XMLFORMAT` does nothing.
pub(super) fn set_xmlformat(_: &mut SqlPlus, words: &mut Words) -> Outcome {
    switch("xmlformat", words).map(|_| ())
}

/// `SET ECHO` has no effect with `-SILENT`.
pub(super) fn set_echo(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    app.settings.echo = switch("echo", words)? && !app.silent;
    Ok(())
}

pub(super) fn show_wrap(app: &mut SqlPlus) -> Outcome<String> {
    Ok(format!("wrap : lines will be {}", if app.settings.wrap { "wrapped" } else { "truncated" }))
}

pub(super) fn set_xml_check(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    let on = switch("xmloptimizationcheck", words)?;
    app.connected("SET XMLOPTIMIZATIONCHECK")?;
    app.run_quietly(&format!(
        "alter session set events='19027 trace name context {}'",
        if on { "forever, level 1" } else { "off" }
    ))?;
    app.settings.xml_optimization_check = on;
    Ok(())
}

// ---- SQLPLUSCOMPATIBILITY ---------------------------------------------------------------------------------------

const OLDEST: [u32; 3] = [7, 3, 4];
const NEWEST: [u32; 3] = [11, 2, 0];

/// Parses `version.release[.update]`.
pub fn compatibility_version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.split('.').map(|p| p.parse::<u32>().ok());
    Some([parts.next()??, parts.next()??, parts.next().unwrap_or(Some(0))?])
}

/// Whether a version is one the original supports.
pub fn is_supported_version(v: [u32; 3]) -> bool {
    (OLDEST..=NEWEST).contains(&v)
}

pub(super) fn set_sqlplus_compatibility(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    let w = words.next()?.ok_or_else(string_expected)?;
    let version = compatibility_version(&w.text)
        .ok_or_else(|| Failure::Usage("Usage: SET SQLPLUSCOMPAT[IBILITY] version.release.[update]".into()))?;
    if !is_supported_version(version) {
        return Err(sp2!(746, "SQLPLUSCOMPATIBILITY option out of range (7.3.4 through 11.2.0)").into());
    }
    app.settings.sqlplus_compatibility = version;
    Ok(())
}

pub(super) fn show_sqlplus_compatibility(app: &mut SqlPlus) -> Outcome<String> {
    let [version, release, update] = app.settings.sqlplus_compatibility;
    Ok(format!("sqlpluscompatibility {version}.{release}.{update}"))
}

pub(super) fn store_sqlplus_compatibility(s: &Settings) -> String {
    let [version, release, update] = s.sqlplus_compatibility;
    format!("set sqlpluscompatibility {version}.{release}.{update}")
}

// ---- DESCRIBE ---------------------------------------------------------------------------------------------------

/// How `DESCRIBE` shows object types.
#[derive(Debug, Clone, Copy)]
pub struct DescribeOptions {
    pub depth: u32,
    pub line_numbers: bool,
    pub indent: bool,
}

impl fmt::Display for DescribeOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DEPTH {} LINENUM {} INDENT {}", self.depth, on_off(self.line_numbers), on_off(self.indent))
    }
}

pub(super) fn set_describe(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    const USAGE: &str = "Usage: SET DESCRIBE [DEPTH {1|n|ALL}] [LINENUM {ON|OFF}] [INDENT {ON|OFF}]";
    const DEEPEST: u32 = 50;
    if words.is_empty() {
        return Err(missing("describe", USAGE));
    }
    let mut found = false;
    loop {
        let options = &mut app.settings.describe;
        if words.accept(Keyword("depth", 0)) {
            let w = words.next()?.ok_or_else(|| Failure::Usage(USAGE.into()))?;
            options.depth = if w.is(Keyword("all", 0)) {
                DEEPEST
            } else {
                match w.text.parse::<i64>() {
                    Ok(n) if (1..=DEEPEST as i64).contains(&n) => n as u32,
                    Ok(n) => return Err(sp2!(547, "depth option {n} out of range (1 through {DEEPEST})").into()),
                    Err(_) => return Err(Failure::Usage(USAGE.into())),
                }
            };
        } else if words.accept(Keyword("linenum", 3)) {
            options.line_numbers = switch("linenum", words)?;
        } else if words.accept(Keyword("indent", 3)) {
            options.indent = switch("indent", words)?;
        } else if found {
            return Ok(());
        } else {
            return Err(Failure::Usage(USAGE.into()));
        }
        found = true;
    }
}

pub(super) fn show_describe(app: &mut SqlPlus) -> Outcome<String> {
    Ok(format!("describe {}", app.settings.describe))
}

pub(super) fn store_describe(s: &Settings) -> String {
    format!("set describe {}", s.describe)
}

// ---- MARKUP -----------------------------------------------------------------------------------------------------

/// Output as HTML.
#[derive(Debug, Clone)]
pub struct Markup {
    pub html: bool,
    pub head: String,
    pub body: String,
    pub table: String,
    pub spool: bool,
    pub entity_map: bool,
    pub preformat: bool,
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
        }
    }
}

impl Markup {
    /// Reads the options of `SET MARKUP` and of the command line's `-MARKUP`.
    ///
    /// Mistakes among the options are printed at once; the failure returned then has no text.
    pub fn parse(&mut self, words: &mut Words, usage: &str, out: &mut Output) -> Outcome {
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
        *self = Markup::cleared();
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
        }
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
    const USAGE: &str = "Usage: SET MARKUP HTML [ON|OFF] [HEAD text] [BODY text]\n [TABLE text] [ENTMAP {ON|OFF}] [SPOOL {ON|OFF}] [PRE[FORMAT] {ON|OFF}]";
    app.settings.markup.parse(words, USAGE, &mut app.out)
}

/// Some options report a string without its closing quote and leave it to be taken for the next option.
fn retry_as_option(app: &mut SqlPlus, words: &Words, result: Outcome) -> Outcome {
    match result {
        Err(failure) if words.clone().next_text().is_err() => {
            app.report(failure);
            Ok(())
        }
        _ => result,
    }
}

pub(super) fn show_markup(app: &mut SqlPlus) -> Outcome<String> {
    Ok(app.settings.markup.show("PREFORMAT"))
}

pub(super) fn store_markup(s: &Settings) -> String {
    format!("set {}", s.markup.show("PRE"))
}

// ---- SECUREDCOL -------------------------------------------------------------------------------------------------

/// What is shown instead of columns protected by Real Application Security.
#[derive(Debug, Clone)]
pub struct SecuredColumns {
    pub unauthorized: String,
    pub unknown: String,
}

impl Default for SecuredColumns {
    fn default() -> SecuredColumns {
        SecuredColumns { unauthorized: "*".repeat(30), unknown: "?".repeat(30) }
    }
}

pub(super) fn set_securedcol(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    if !switch("securedcol", words)? {
        app.settings.secured_columns = None;
        return Ok(());
    }
    let mut texts = SecuredColumns::default();
    loop {
        if words.accept(Keyword("unauthorized", 6)) {
            texts.unauthorized = string(words, 30)?;
        } else if words.accept(Keyword("unknown", 3)) {
            texts.unknown = string(words, 30)?;
        } else {
            break;
        }
    }
    app.settings.secured_columns = Some(texts);
    Ok(())
}

fn securedcol(s: &Settings) -> String {
    match &s.secured_columns {
        Some(t) => format!("ON UNAUTHORIZED {} UNKNOWN {}", t.unauthorized, t.unknown),
        None => "OFF".into(),
    }
}

pub(super) fn show_securedcol(app: &mut SqlPlus) -> Outcome<String> {
    Ok(format!("securedcol is {}", securedcol(&app.settings)))
}

pub(super) fn store_securedcol(s: &Settings) -> String {
    format!("set securedcol {}", securedcol(s))
}

// ---- SERVEROUTPUT -----------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Wrapped,
    WordWrapped,
    Truncated,
}

/// Whether and how the lines of `DBMS_OUTPUT` are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerOutput {
    pub on: bool,
    /// Size of the buffer in bytes; `None` for no limit.
    pub size: Option<u32>,
    pub format: OutputFormat,
}

impl Default for ServerOutput {
    fn default() -> ServerOutput {
        ServerOutput { on: false, size: None, format: OutputFormat::WordWrapped }
    }
}

impl fmt::Display for ServerOutput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.on {
            return f.write_str("OFF");
        }
        let size = self.size.map_or("UNLIMITED".into(), |n| n.to_string());
        let format = match self.format {
            OutputFormat::Wrapped => "WRAPPED",
            OutputFormat::WordWrapped => "WORD_WRAPPED",
            OutputFormat::Truncated => "TRUNCATED",
        };
        write!(f, "ON SIZE {size} FORMAT {format}")
    }
}

pub(super) fn set_serveroutput(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    use OutputFormat::*;
    const FORMATS: &[(Keyword, OutputFormat)] =
        &[(Keyword("word_wrapped", 3), WordWrapped), (Keyword("wrapped", 3), Wrapped), (Keyword("truncated", 3), Truncated)];
    const USAGE: &str = "Usage: SET SERVEROUTPUT { ON | OFF } [SIZE {n | UNL[IMITED]}]\n             [ FOR[MAT] { WRA[PPED] | WOR[D_WRAPPED] | TRU[NCATED] } ]";
    let usage = || Failure::Usage(USAGE.into());
    // What is not mentioned stays as it was.
    let mut output = ServerOutput { on: switch("serveroutput", words)?, ..app.settings.server_output };
    while output.on {
        if words.accept(Keyword("size", 0)) {
            let w = words.next()?.ok_or_else(usage)?;
            output.size = match w.text.parse::<u64>() {
                _ if w.is(Keyword("unlimited", 3)) => None,
                Ok(n) if (2000..=1_000_000).contains(&n) => Some(n as u32),
                Ok(n) => return Err(sp2!(547, "size option {n} out of range (2000 through 1000000)").into()),
                Err(_) => return Err(usage()),
            };
        } else if words.accept(Keyword("format", 3)) {
            output.format = match words.next()? {
                None => Wrapped,
                Some(w) => lookup(FORMATS, &w.text)
                    .ok_or_else(|| Failure::Usage(format!("{USAGE}\n{}", sp2!(158, "unknown SET option \"{}\"", w.text))))?,
            };
        } else {
            break;
        }
    }
    app.settings.server_output = output;
    app.enable_server_output()
}

// ---- XQUERY -----------------------------------------------------------------------------------------------------

/// Static context of the `XQUERY` command.
#[derive(Debug, Clone)]
pub struct XQueryOptions {
    pub base_uri: String,
    pub context: String,
    pub node: &'static str,
    pub ordering: &'static str,
}

impl Default for XQueryOptions {
    fn default() -> XQueryOptions {
        XQueryOptions { base_uri: String::new(), context: String::new(), node: "DEFAULT", ordering: "DEFAULT" }
    }
}

impl fmt::Display for XQueryOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BASEURI \"{}\" CONTEXT \"{}\" NODE {} ORDERING {}", self.base_uri, self.context, self.node, self.ordering)
    }
}

pub(super) fn set_xquery(app: &mut SqlPlus, words: &mut Words) -> Outcome {
    const USAGE: &str = "Usage: SET XQUERY {BASEURI text | CONTEXT text |\n NODE {BYVALUE | BYREFERENCE | DEFAULT} |\n ORDERING {UNORDERED | ORDERED | DEFAULT}}";
    const NODES: &[(Keyword, &str)] =
        &[(Keyword("byvalue", 0), "BYVALUE"), (Keyword("byreference", 0), "BYREFERENCE"), (Keyword("default", 0), "DEFAULT")];
    const ORDERINGS: &[(Keyword, &str)] =
        &[(Keyword("unordered", 0), "UNORDERED"), (Keyword("ordered", 0), "ORDERED"), (Keyword("default", 0), "DEFAULT")];
    let usage = || Failure::Usage(USAGE.into());
    if words.is_empty() {
        return Err(missing("xquery", USAGE));
    }
    let options = &mut app.settings.xquery;
    let text = |words: &mut Words, option: &mut String| -> Outcome {
        option.clear();
        *option = words.next_text()?.ok_or_else(usage)?.text;
        Ok(())
    };
    if words.accept(Keyword("baseuri", 0)) {
        let result = text(words, &mut options.base_uri);
        return retry_as_option(app, words, result);
    } else if words.accept(Keyword("context", 0)) {
        let result = text(words, &mut options.context);
        return retry_as_option(app, words, result);
    } else if words.accept(Keyword("node", 0)) {
        options.node = words.accept_from(NODES).ok_or_else(usage)?;
    } else if words.accept(Keyword("ordering", 0)) {
        options.ordering = words.accept_from(ORDERINGS).ok_or_else(usage)?;
    } else {
        return Err(unknown(&words.next()?.map(|w| w.text).unwrap_or_default()));
    }
    Ok(())
}
