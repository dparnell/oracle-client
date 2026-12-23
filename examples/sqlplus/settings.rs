//! The system variables behind `SET`, `SHOW` and `STORE`.
//!
//! [`SETTINGS`] has one row for each variable. Most are plain switches, numbers, characters or texts and need
//! nothing else; the rest name functions of [`custom`] and [`markup`].
mod custom;
mod fast;
mod markup;

use crate::app::SqlPlus;
use crate::json::JsonPrint;
use crate::lexer::{excerpt, lookup, Keyword, Words};
use crate::message::{sp2, Failure, Outcome};
use std::ops::RangeInclusive;

pub use custom::*;
pub use fast::{Scope, SpedUp};
pub use markup::*;

/// Current values of the system variables.
#[derive(Debug, Clone)]
pub struct Settings {
    pub appinfo: AppInfo,
    pub arraysize: u32,
    pub autocommit: AutoCommit,
    pub autoprint: bool,
    pub autorecovery: bool,
    pub autotrace: AutoTrace,
    pub block_terminator: Option<char>,
    pub buffer: String,
    pub close_cursor: bool,
    pub command_separator: Option<char>,
    pub column_separator: String,
    /// `DESCRIBE` lists invisible columns too.
    pub show_invisible: bool,
    /// `DESCRIBE` marks columns with JSON.
    pub show_json: bool,
    pub compatibility: Compatibility,
    pub concat: Option<char>,
    pub copy_commit: u32,
    pub copy_type_check: bool,
    pub define: Option<char>,
    pub describe: DescribeOptions,
    pub document: bool,
    pub echo: bool,
    pub edit_file: String,
    pub embedded: bool,
    pub escape: Option<char>,
    pub escape_filename: Option<char>,
    pub exit_commit: bool,
    pub feedback: Feedback,
    pub flagger: Flagger,
    pub flush: bool,
    /// The headings of columns without a width are shown in full.
    pub full_column_names: bool,
    pub heading: bool,
    pub heading_separator: Option<char>,
    /// Connect identifier used when none is given.
    pub instance: Option<String>,
    pub json_print: JsonPrint,
    pub line_size: u32,
    /// Lines and pages follow the size of the window.
    pub fits_window: bool,
    pub lob_offset: u32,
    /// Characters of large objects that come with their row.
    pub lob_prefetch: u32,
    pub log_source: String,
    pub long: u32,
    pub long_chunk_size: u32,
    pub markup: Markup,
    pub max_data: u32,
    /// Blank lines between pages. Zero is a form feed and `None` nothing.
    pub new_page: Option<u32>,
    pub null: String,
    pub number_format: String,
    pub number_width: u32,
    pub page_size: u32,
    pub pause: Pause,
    pub record_separator: RecordSeparator,
    pub record_separator_char: Option<char>,
    /// Most rows that a query shows.
    pub row_limit: Option<u32>,
    /// Rows that come with the execution of a query.
    pub row_prefetch: u32,
    pub secured_columns: Option<SecuredColumns>,
    pub server_output: ServerOutput,
    pub shift_in_out: bool,
    pub show_mode: ShowMode,
    pub space: u32,
    pub sped_up: SpedUp,
    pub blank_lines: bool,
    pub sql_case: SqlCase,
    pub continue_prompt: String,
    pub line_numbers: bool,
    pub sqlplus_compatibility: [u32; 3],
    pub sql_prefix: Option<char>,
    pub prompt: String,
    pub sql_terminator: Option<char>,
    /// Statements whose cursors are kept for the next execution.
    pub statement_cache: u32,
    pub suffix: String,
    pub tab: bool,
    pub terminal_output: bool,
    pub time: bool,
    pub timing: bool,
    pub trim_output: bool,
    pub trim_spool: bool,
    pub underline: Option<char>,
    pub verify: bool,
    pub wrap: bool,
    pub xml_optimization_check: bool,
    pub xquery: XQueryOptions,
    pub preliminary: bool,
}

impl Settings {
    /// Least number of rows that are reported, or zero. With a limit, rows are always counted.
    pub fn least_reported(&self) -> u64 {
        match self.row_limit {
            Some(_) => 1,
            None => self.feedback.least.into(),
        }
    }
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            appinfo: AppInfo { on: false, text: "SQL*Plus".into() },
            arraysize: 15,
            autocommit: AutoCommit::Off,
            autoprint: false,
            autorecovery: false,
            autotrace: AutoTrace::default(),
            block_terminator: Some('.'),
            buffer: "SQL".into(),
            close_cursor: false,
            command_separator: None,
            column_separator: " ".into(),
            show_invisible: false,
            show_json: false,
            compatibility: Compatibility::Native,
            concat: Some('.'),
            copy_commit: 0,
            copy_type_check: true,
            define: Some('&'),
            describe: DescribeOptions { depth: 1, line_numbers: false, indent: true },
            document: true,
            echo: false,
            edit_file: "afiedt.buf".into(),
            embedded: false,
            escape: None,
            escape_filename: None,
            exit_commit: true,
            feedback: Feedback { least: 6, only: false, sql_id: false },
            flagger: Flagger::Off,
            flush: true,
            full_column_names: false,
            heading: true,
            heading_separator: Some('|'),
            instance: None,
            json_print: JsonPrint::Normal,
            line_size: 80,
            fits_window: false,
            lob_offset: 1,
            lob_prefetch: 0,
            log_source: String::new(),
            long: 80,
            long_chunk_size: 80,
            markup: Markup::default(),
            max_data: 0,
            new_page: Some(1),
            null: String::new(),
            number_format: String::new(),
            number_width: 10,
            page_size: 14,
            pause: Pause::default(),
            record_separator: RecordSeparator::Wrapped,
            record_separator_char: Some(' '),
            row_limit: None,
            row_prefetch: 1,
            secured_columns: None,
            server_output: ServerOutput::default(),
            shift_in_out: false,
            show_mode: ShowMode::Off,
            space: 1,
            sped_up: SpedUp::default(),
            blank_lines: false,
            sql_case: SqlCase::Mixed,
            continue_prompt: "> ".into(),
            line_numbers: true,
            sqlplus_compatibility: [11, 2, 0],
            sql_prefix: Some('#'),
            prompt: "SQL> ".into(),
            sql_terminator: Some(';'),
            statement_cache: 0,
            suffix: "sql".into(),
            tab: true,
            terminal_output: true,
            time: false,
            timing: false,
            trim_output: true,
            trim_spool: false,
            underline: Some('-'),
            verify: true,
            wrap: true,
            xml_optimization_check: false,
            xquery: XQueryOptions::default(),
            preliminary: false,
        }
    }
}

/// Which characters a [`Kind::Symbol`] accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Symbols {
    /// Neither letters and digits nor white space.
    Punctuation,
    Any,
}

/// How a variable is read, shown and stored.
enum Kind {
    Switch(fn(&mut Settings) -> &mut bool),
    Number(fn(&mut Settings) -> &mut u32, RangeInclusive<u32>),
    /// One character or `OFF`; `ON` restores the given one.
    Symbol(fn(&mut Settings) -> &mut Option<char>, char, Symbols),
    /// Text of limited length.
    Text(fn(&mut Settings) -> &mut String, usize),
    Custom(Custom),
    /// Can be set but not shown.
    WriteOnly(fn(&mut SqlPlus, &mut Words) -> Outcome),
}

/// Functions of a variable with a syntax of its own. Without `set` it can only be shown.
struct Custom {
    set: Option<fn(&mut SqlPlus, &mut Words) -> Outcome>,
    show: fn(&mut SqlPlus) -> Outcome<String>,
    /// The `SET` commands that restore the value.
    store: Option<fn(&Settings) -> String>,
}

struct Setting {
    name: Keyword,
    kind: Kind,
    /// Listed by `SHOW ALL`.
    listed: bool,
    /// Written by `STORE SET`.
    stored: bool,
}

const fn row(name: &'static str, least: usize, kind: Kind) -> Setting {
    Setting { name: Keyword(name, least), kind, listed: true, stored: true }
}

/// A variable that `SHOW ALL` lists but `STORE SET` leaves out.
const fn shown(name: &'static str, least: usize, show: fn(&mut SqlPlus) -> Outcome<String>) -> Setting {
    Setting {
        name: Keyword(name, least),
        kind: Kind::Custom(Custom { set: None, show, store: None }),
        listed: true,
        stored: false,
    }
}

const fn custom(
    set: fn(&mut SqlPlus, &mut Words) -> Outcome,
    show: fn(&mut SqlPlus) -> Outcome<String>,
    store: fn(&Settings) -> String,
) -> Kind {
    Kind::Custom(Custom { set: Some(set), show, store: Some(store) })
}

/// A variable that `SHOW` does not know.
const fn write_only(name: &'static str, set: fn(&mut SqlPlus, &mut Words) -> Outcome) -> Setting {
    Setting { name: Keyword(name, 0), kind: Kind::WriteOnly(set), listed: false, stored: false }
}

/// A variable that neither `SHOW ALL` nor `STORE SET` mentions.
const fn hidden(mut s: Setting) -> Setting {
    s.listed = false;
    s.stored = false;
    s
}

const fn not_listed(mut s: Setting) -> Setting {
    s.listed = false;
    s
}

const fn not_stored(mut s: Setting) -> Setting {
    s.stored = false;
    s
}

/// Every system variable, in the order of `SHOW ALL`. Abbreviations are resolved from the top.
static SETTINGS: &[Setting] = {
    use Kind::{Number, Switch, Symbol, Text};
    use Symbols::{Any, Punctuation};
    &[
        row("appinfo", 4, custom(set_appinfo, show_appinfo, store_appinfo)),
        row("arraysize", 5, Number(|s| &mut s.arraysize, 1..=100_000)),
        row("autocommit", 4, custom(set_autocommit, show_autocommit, store_autocommit)),
        row("autoprint", 5, Switch(|s| &mut s.autoprint)),
        row("autorecovery", 12, Switch(|s| &mut s.autorecovery)),
        row("autotrace", 5, custom(set_autotrace, show_autotrace, store_autotrace)),
        row("blockterminator", 3, Symbol(|s| &mut s.block_terminator, '.', Punctuation)),
        shown("btitle", 3, |app| Ok(app.titles.bottom.show("btitle"))),
        hidden(row("buffer", 3, custom(set_buffer, show_buffer, |_| String::new()))),
        hidden(row("closecursor", 8, Switch(|s| &mut s.close_cursor))),
        row("cmdsep", 4, Symbol(|s| &mut s.command_separator, ';', Punctuation)),
        row("colinvisible", 6, Switch(|s| &mut s.show_invisible)),
        row("coljson", 0, Switch(|s| &mut s.show_json)),
        row(
            "colsep",
            6,
            custom(
                set_colsep,
                |app| Ok(format!("colsep \"{}\"", app.settings.column_separator)),
                |s| format!("set colsep \"{}\"", s.column_separator),
            ),
        ),
        row("compatibility", 3, custom(set_compatibility, show_compatibility, store_compatibility)),
        row("concat", 3, Symbol(|s| &mut s.concat, '.', Punctuation)),
        row("copycommit", 5, Number(|s| &mut s.copy_commit, 0..=5000)),
        row(
            "copytypecheck",
            0,
            custom(
                set_copytypecheck,
                |app| Ok(format!("COPYTYPECHECK is {}", on_off(app.settings.copy_type_check))),
                |s| format!("set copytypecheck {}", on_off(s.copy_type_check)),
            ),
        ),
        row("define", 3, Symbol(|s| &mut s.define, '&', Punctuation)),
        row("describe", 4, custom(set_describe, show_describe, store_describe)),
        hidden(row("document", 3, Switch(|s| &mut s.document))),
        row(
            "echo",
            0,
            custom(set_echo, |app| Ok(format!("echo {}", on_off(app.settings.echo))), |s| format!("set echo {}", on_off(s.echo))),
        ),
        row(
            "editfile",
            5,
            custom(
                set_editfile,
                |app| Ok(format!("editfile \"{}\"", app.settings.edit_file)),
                |s| format!("set editfile \"{}\"", s.edit_file),
            ),
        ),
        row("embedded", 3, Switch(|s| &mut s.embedded)),
        row("escape", 3, Symbol(|s| &mut s.escape, '\\', Punctuation)),
        row("escchar", 5, custom(set_escchar, show_escchar, store_escchar)),
        row("exitcommit", 5, Switch(|s| &mut s.exit_commit)),
        row("feedback", 4, custom(set_feedback, show_feedback, store_feedback)),
        row(
            "flagger",
            0,
            custom(set_flagger, |app| Ok(format!("flagger {}", app.settings.flagger)), |s| format!("set flagger {}", s.flagger)),
        ),
        row("flush", 3, Switch(|s| &mut s.flush)),
        row("fullcolname", 7, Switch(|s| &mut s.full_column_names)),
        row("heading", 3, Switch(|s| &mut s.heading)),
        row("headsep", 5, Symbol(|s| &mut s.heading_separator, '|', Punctuation)),
        not_stored(row("history", 4, custom(set_history, show_history, |_| String::new()))),
        not_stored(row("instance", 8, custom(set_instance, show_instance, |_| String::new()))),
        row(
            "jsonprint",
            0,
            custom(
                set_jsonprint,
                |app| Ok(format!("jsonprint {}", app.settings.json_print)),
                |s| format!("set jsonprint {}", s.json_print),
            ),
        ),
        row("linesize", 3, custom(set_linesize, show_linesize, |s| format!("set linesize {}", s.line_size))),
        shown("lno", 0, |app| Ok(format!("lno {}", app.page.line_number(&app.settings)))),
        not_stored(row("loboffset", 5, Number(|s| &mut s.lob_offset, 1..=2_000_000_000))),
        row("lobprefetch", 7, Number(|s| &mut s.lob_prefetch, 0..=32767)),
        row(
            "logsource",
            9,
            custom(
                set_logsource,
                |app| Ok(format!("logsource \"{}\"", app.settings.log_source)),
                |s| format!("set logsource \"{}\"", s.log_source),
            ),
        ),
        row("long", 0, Number(|s| &mut s.long, 1..=2_000_000_000)),
        row("longchunksize", 5, Number(|s| &mut s.long_chunk_size, 1..=2_000_000_000)),
        row("markup", 4, custom(set_markup, show_markup, store_markup)),
        hidden(row("maxdata", 4, Number(|s| &mut s.max_data, 500..=60000))),
        row("newpage", 4, custom(set_newpage, show_newpage, store_newpage)),
        row("null", 0, Text(|s| &mut s.null, 50)),
        row("numformat", 4, Text(|s| &mut s.number_format, 40)),
        row("numwidth", 3, Number(|s| &mut s.number_width, 2..=50)),
        row("pagesize", 5, Number(|s| &mut s.page_size, 0..=50000)),
        row("pause", 3, custom(set_pause, show_pause, store_pause)),
        shown("pno", 0, |app| Ok(format!("pno {}", app.page.number))),
        row(
            "recsep",
            0,
            custom(
                set_recsep,
                |app| Ok(format!("recsep {}", app.settings.record_separator)),
                |s| format!("set recsep {}", s.record_separator),
            ),
        ),
        row("recsepchar", 0, Symbol(|s| &mut s.record_separator_char, ' ', Any)),
        shown("release", 3, |app| Ok(format!("release {}", app.release()))),
        shown("repfooter", 4, |app| Ok(app.titles.footer.show("repfooter"))),
        shown("repheader", 4, |app| Ok(app.titles.header.show("repheader"))),
        hidden(row(
            "scan",
            0,
            custom(set_scan, |app| Ok(format!("scan {}", on_off(app.settings.define.is_some()))), |_| String::new()),
        )),
        row("rowlimit", 5, custom(set_rowlimit, show_rowlimit, store_rowlimit)),
        row("rowprefetch", 7, Number(|s| &mut s.row_prefetch, 1..=32767)),
        row("securedcol", 10, custom(set_securedcol, show_securedcol, store_securedcol)),
        row(
            "serveroutput",
            9,
            custom(
                set_serveroutput,
                |app| Ok(format!("serveroutput {}", app.settings.server_output)),
                |s| format!("set serveroutput {}", s.server_output),
            ),
        ),
        row("shiftinout", 5, custom(set_shiftinout, show_shiftinout, store_shiftinout)),
        row(
            "showmode",
            4,
            custom(
                set_showmode,
                |app| Ok(format!("showmode {}", app.settings.show_mode)),
                |s| format!("set showmode {}", s.show_mode),
            ),
        ),
        hidden(row("space", 3, custom(set_space, |app| Ok(format!("space {}", app.settings.space)), |_| String::new()))),
        shown("spool", 4, |app| Ok(format!("spool {}", on_off(app.out.is_spooling())))),
        row("sqlblanklines", 5, Switch(|s| &mut s.blank_lines)),
        row(
            "sqlcase",
            4,
            custom(
                set_sqlcase,
                |app| Ok(format!("sqlcase {}", app.settings.sql_case)),
                |s| format!("set sqlcase {}", s.sql_case),
            ),
        ),
        shown("sqlcode", 0, |app| Ok(format!("sqlcode {}", app.sqlcode))),
        row("sqlcontinue", 4, Text(|s| &mut s.continue_prompt, 20)),
        row("sqlnumber", 4, Switch(|s| &mut s.line_numbers)),
        row(
            "sqlpluscompatibility",
            13,
            custom(set_sqlplus_compatibility, show_sqlplus_compatibility, store_sqlplus_compatibility),
        ),
        row("sqlprefix", 6, Symbol(|s| &mut s.sql_prefix, '#', Punctuation)),
        row("sqlprompt", 4, Text(|s| &mut s.prompt, 50)),
        row("sqlterminator", 4, Symbol(|s| &mut s.sql_terminator, ';', Punctuation)),
        row(
            "statementcache",
            10,
            custom(
                set_statementcache,
                |app| {
                    app.connected("SHOW STATEMENTCACHE")?;
                    Ok(format!("statementcache is {}", app.settings.statement_cache))
                },
                |s| format!("set statementcache {}", s.statement_cache),
            ),
        ),
        row("suffix", 3, Text(|s| &mut s.suffix, 80)),
        row("tab", 0, Switch(|s| &mut s.tab)),
        row("termout", 4, Switch(|s| &mut s.terminal_output)),
        not_listed(row("time", 2, Switch(|s| &mut s.time))),
        row("timing", 4, Switch(|s| &mut s.timing)),
        row("trimout", 4, Switch(|s| &mut s.trim_output)),
        row("trimspool", 5, Switch(|s| &mut s.trim_spool)),
        hidden(write_only("truncate", set_truncate)),
        shown("ttitle", 3, |app| Ok(app.titles.top.show("ttitle"))),
        row("underline", 3, Symbol(|s| &mut s.underline, '-', Punctuation)),
        shown("user", 0, |app| Ok(format!("USER is \"{}\"", app.user()))),
        row("verify", 3, Switch(|s| &mut s.verify)),
        row("wrap", 3, custom(set_wrap, show_wrap, |s| format!("set wrap {}", on_off(s.wrap)))),
        row(
            "xmloptimizationcheck",
            6,
            custom(
                set_xml_check,
                |app| Ok(format!("xmloptimizationcheck {}", on_off(app.settings.xml_optimization_check))),
                |s| format!("set xmloptimizationcheck {}", on_off(s.xml_optimization_check)),
            ),
        ),
        hidden(write_only("xmlformat", set_xmlformat)),
        hidden(row("xquery", 0, custom(set_xquery, |app| Ok(format!("xquery {}", app.settings.xquery)), |_| String::new()))),
        not_stored(row(
            "errorlogging",
            5,
            custom(SqlPlus::set_error_logging, |app| Ok(app.show_error_logging()), |_| String::new()),
        )),
        // Reports on the database. They print their result themselves.
        hidden(shown("cloud_identity", 8, SqlPlus::show_cloud_identity)),
        hidden(shown("con_id", 0, SqlPlus::show_container_id)),
        hidden(shown("con_name", 0, SqlPlus::show_container_name)),
        hidden(shown("pdbdetails", 6, SqlPlus::show_pluggable_database_details)),
        hidden(shown("pdbs", 0, SqlPlus::show_pluggable_databases)),
        hidden(shown("sga", 3, SqlPlus::show_sga)),
        hidden(row("_prelim", 0, Switch(|s| &mut s.preliminary))),
        hidden(shown("_restrict", 0, |app| Ok(format!("_restrict {}", app.restriction)))),
    ]
};

fn find(word: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|s| s.name.matches(word))
}

fn can_be_set(word: &str) -> bool {
    find(word).is_some_and(|s| !matches!(&s.kind, Kind::Custom(c) if c.set.is_none()))
}

/// What `SHOW` prints apart from settings. Most of these have arguments.
#[derive(Debug, Clone, Copy)]
enum Report {
    All,
    Edition,
    Errors,
    Parameters,
    RecycleBin,
    ServerParameters,
}

fn find_report(word: &str) -> Option<Report> {
    const REPORTS: &[(Keyword, Report)] = &[
        (Keyword("all", 0), Report::All),
        (Keyword("edition", 7), Report::Edition),
        (Keyword("errors", 3), Report::Errors),
        (Keyword("parameters", 9), Report::Parameters),
        (Keyword("recyclebin", 5), Report::RecycleBin),
        (Keyword("spparameters", 11), Report::ServerParameters),
    ];
    lookup(REPORTS, word)
}

pub fn on_off(on: bool) -> &'static str {
    if on {
        "ON"
    } else {
        "OFF"
    }
}

pub const ON: Keyword = Keyword("on", 0);
pub const OFF: Keyword = Keyword("off", 0);

/// Reads `ON` or `OFF`.
pub fn switch(name: &str, words: &mut Words) -> Outcome<bool> {
    match words.next()? {
        Some(w) if w.is(ON) => Ok(true),
        Some(w) if w.is(OFF) => Ok(false),
        _ => Err(sp2!(265, "{name} must be set ON or OFF").into()),
    }
}

/// Reads a number. A missing one counts as zero.
fn number(name: &str, words: &mut Words, range: &RangeInclusive<u32>) -> Outcome<u32> {
    let Some(w) = words.next()? else { return in_range(name, 0, range) };
    // Larger numbers than these do not fit the original's variables.
    let n = w
        .text
        .parse::<i64>()
        .ok()
        .filter(|_| !w.quoted)
        .filter(|n| i32::try_from(*n).is_ok() || (0..=u32::MAX as i64).contains(n));
    in_range(name, n.ok_or_else(|| sp2!(268, "{name} option not a valid number"))?, range)
}

fn in_range(name: &str, n: i64, range: &RangeInclusive<u32>) -> Outcome<u32> {
    match u32::try_from(n) {
        Ok(n) if range.contains(&n) => Ok(n),
        _ => Err(sp2!(267, "{name} option {n} out of range ({} through {})", range.start(), range.end()).into()),
    }
}

fn string_expected() -> Failure {
    sp2!(311, "string expected but not found").into()
}

/// Reads a string of at most `most` characters.
fn string(words: &mut Words, most: usize) -> Outcome<String> {
    let rest = words.rest();
    let w = words.next_text()?.ok_or_else(string_expected)?;
    if w.text.chars().count() > most {
        let plural = if most == 1 { "" } else { "s" };
        return Err(Failure::Usage(format!("{} is too long. maximum size is {most} character{plural}.", excerpt(rest))));
    }
    Ok(w.text)
}

/// Reads a character, `ON` or `OFF`.
fn symbol(name: &str, words: &mut Words, default: char, allowed: Symbols) -> Outcome<Option<char>> {
    if words.accept(ON) {
        return Ok(Some(default));
    }
    if words.accept(OFF) {
        return Ok(None);
    }
    match string(words, 1)?.chars().next() {
        Some(c) if allowed == Symbols::Any || !(c.is_alphanumeric() || c.is_whitespace()) => Ok(Some(c)),
        Some(_) => Err(sp2!(272, "{name} character cannot be alphanumeric or whitespace").into()),
        None => Err(string_expected()),
    }
}

impl Setting {
    fn set(&self, app: &mut SqlPlus, words: &mut Words) -> Outcome {
        let name = self.name.0;
        match &self.kind {
            Kind::Switch(field) => *field(&mut app.settings) = switch(name, words)?,
            Kind::Number(field, range) => *field(&mut app.settings) = number(name, words, range)?,
            Kind::Symbol(field, default, allowed) => *field(&mut app.settings) = symbol(name, words, *default, *allowed)?,
            Kind::Text(field, most) => *field(&mut app.settings) = string(words, *most)?,
            Kind::WriteOnly(set) => set(app, words)?,
            Kind::Custom(c) => match c.set {
                Some(set) => set(app, words)?,
                None => return Err(unknown(name)),
            },
        }
        Ok(())
    }

    fn show(&self, app: &mut SqlPlus) -> Outcome<String> {
        let name = self.name.0;
        let s = &mut app.settings;
        Ok(match &self.kind {
            Kind::Switch(field) => format!("{name} {}", on_off(*field(s))),
            Kind::Number(field, _) => format!("{name} {}", field(s)),
            Kind::Symbol(field, ..) => match *field(s) {
                Some(c) => format!("{name} \"{c}\" (hex {:x})", c as u32),
                None => format!("{name} OFF"),
            },
            Kind::Text(field, _) => format!("{name} \"{}\"", field(s)),
            Kind::WriteOnly(_) => return Err(sp2!(158, "unknown SHOW option \"{name}\"").into()),
            Kind::Custom(c) => return (c.show)(app),
        })
    }

    fn store(&self, s: &mut Settings) -> String {
        let name = self.name.0;
        match &self.kind {
            Kind::Switch(field) => format!("set {name} {}", on_off(*field(s))),
            Kind::Number(field, _) => format!("set {name} {}", field(s)),
            Kind::Symbol(field, ..) => match *field(s) {
                Some(c) => format!("set {name} \"{c}\""),
                None => format!("set {name} OFF"),
            },
            Kind::Text(field, _) => format!("set {name} \"{}\"", field(s)),
            Kind::WriteOnly(_) => String::new(),
            Kind::Custom(c) => c.store.map_or_else(String::new, |store| store(s)),
        }
    }
}

fn unknown(option: &str) -> Failure {
    sp2!(158, "unknown SET option \"{option}\"").into()
}

impl SqlPlus {
    /// `SET variable value [variable value ...]`
    pub fn set(&mut self, args: &str) -> Outcome {
        let mut words = Words::lenient(args);
        if words.is_empty() {
            return Err(sp2!(545, "SET command requires an argument.").into());
        }
        while let Some(name) = words.next_name(can_be_set) {
            let setting = find(name).filter(|_| can_be_set(name)).ok_or_else(|| unknown(name))?;
            let announced = self.announces(setting);
            let before = if announced && self.settings.show_mode.before() { setting.show(self).ok() } else { None };
            setting.set(self, &mut words)?;
            if let Some(before) = before {
                self.out.message(&format!("old: {before}"));
            }
            if announced && self.settings.show_mode.after() {
                let now = setting.show(self)?;
                self.out.message(&format!("new: {now}"));
            }
        }
        Ok(())
    }

    /// Whether `SET SHOWMODE` applies to a variable. The original leaves these out.
    fn announces(&self, s: &Setting) -> bool {
        let name = s.name.0;
        !(matches!(s.kind, Kind::WriteOnly(_))
            || ["markup", "sqlpluscompatibility", "xquery"].contains(&name)
            || name == "echo" && self.silent)
    }

    /// `SHOW variable [variable ...]`
    pub fn show(&mut self, args: &str) -> Outcome {
        let mut words = Words::new(args);
        while let Some(name) = words.next_name(|n| find_report(n).is_some() || find(n).is_some()) {
            let shown = match find_report(name) {
                Some(report) => self.show_report(report, &mut words),
                None => match find(name) {
                    Some(setting) => self.show_setting(setting),
                    None => Err(sp2!(158, "unknown SHOW option \"{name}\"").into()),
                },
            };
            // The other options are shown nevertheless.
            if let Err(failure) = shown {
                self.report(failure);
            }
        }
        Ok(())
    }

    fn show_setting(&mut self, setting: &Setting) -> Outcome {
        let text = setting.show(self)?;
        // An empty text is that of a report which was printed.
        if !text.is_empty() {
            self.out.message(&text);
        }
        Ok(())
    }

    fn show_report(&mut self, report: Report, words: &mut Words) -> Outcome {
        let mut rest = || std::mem::replace(words, Words::new(""));
        match report {
            Report::All => {
                for setting in SETTINGS.iter().filter(|s| s.listed) {
                    if let Err(failure) = self.show_setting(setting) {
                        self.report(failure);
                    }
                }
                Ok(())
            }
            Report::Errors => self.show_errors(rest().rest()),
            // Only the first word counts.
            Report::Parameters => self.show_parameters(rest().next()?.map(|w| w.text)),
            Report::ServerParameters => self.show_server_parameters(rest().next()?.map(|w| w.text)),
            Report::Edition => {
                rest();
                self.show_edition()
            }
            Report::RecycleBin => self.show_recycle_bin(words.next()?.map(|w| w.text)),
        }
    }

    /// The commands that restore the current settings, for `STORE SET`.
    pub fn stored_settings(&mut self) -> String {
        SETTINGS.iter().filter(|s| s.stored).map(|s| s.store(&mut self.settings) + "\n").collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abbreviations_find_the_intended_variable() {
        for (word, name) in [
            ("lin", "linesize"),
            ("pages", "pagesize"),
            ("feed", "feedback"),
            ("timi", "timing"),
            ("ti", "time"),
            ("serverout", "serveroutput"),
            ("sqlp", "sqlprompt"),
            ("wra", "wrap"),
            ("LONGC", "longchunksize"),
        ] {
            assert_eq!(find(word).map(|s| s.name.0), Some(name), "{word}");
        }
        assert!(find("server").is_none() && find("ech").is_none());
    }

    #[test]
    fn numbers_are_checked() {
        let read = |s: &str| number("x", &mut Words::new(s), &(1..=10));
        assert_eq!(read("10").unwrap(), 10);
        assert!(matches!(read("11"), Err(Failure::Command(m)) if m.code == 267));
        assert!(matches!(read(""), Err(Failure::Command(m)) if m.code == 267));
        assert!(matches!(read("x"), Err(Failure::Command(m)) if m.code == 268));
    }
}
