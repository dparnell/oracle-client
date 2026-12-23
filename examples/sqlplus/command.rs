//! Recognizing commands: which are SQL, which are PL/SQL, and which SQL*Plus executes itself.
use crate::lexer::Keyword;

/// SQL*Plus commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Accept,
    Append,
    ArchiveLog,
    Attribute,
    Break,
    BottomTitle,
    Change,
    Clear,
    Column,
    Compute,
    Connect,
    Copy,
    Define,
    Delete,
    Describe,
    Disconnect,
    Document,
    Edit,
    Execute,
    Exit,
    Footer,
    Get,
    Header,
    Help,
    History,
    Host,
    Input,
    List,
    NewPage,
    OraDebug,
    Password,
    Pause,
    Print,
    Prompt,
    Recover,
    Remark,
    Rollback,
    Run,
    RunForm,
    Save,
    Set,
    Show,
    Shutdown,
    Slash,
    Spool,
    Start,
    Startup,
    Store,
    Timing,
    TopTitle,
    Undefine,
    Variable,
    WheneverOsError,
    WheneverSqlError,
}

use Command::*;

/// The commands in the order in which abbreviations are resolved.
static COMMANDS: &[(Keyword, Command)] = &[
    (Keyword("remark", 3), Remark),
    (Keyword("column", 3), Column),
    (Keyword("set", 3), Set),
    (Keyword("show", 3), Show),
    (Keyword("spool", 3), Spool),
    (Keyword("describe", 4), Describe),
    (Keyword("connect", 4), Connect),
    (Keyword("exit", 0), Exit),
    (Keyword("quit", 0), Exit),
    (Keyword("define", 3), Define),
    (Keyword("compute", 4), Compute),
    (Keyword("start", 3), Start),
    (Keyword("clear", 2), Clear),
    (Keyword("print", 0), Print),
    (Keyword("break", 3), Break),
    (Keyword("shutdown", 3), Shutdown),
    (Keyword("startup", 0), Startup),
    (Keyword("del", 0), Delete),
    (Keyword("list", 1), List),
    (Keyword("undefine", 5), Undefine),
    (Keyword("execute", 4), Execute),
    (Keyword("accept", 3), Accept),
    (Keyword("variable", 3), Variable),
    (Keyword("prompt", 3), Prompt),
    (Keyword("ttitle", 3), TopTitle),
    (Keyword("store", 5), Store),
    (Keyword("copy", 4), Copy),
    (Keyword("timing", 4), Timing),
    (Keyword("btitle", 3), BottomTitle),
    (Keyword("run", 1), Run),
    (Keyword("rollbac", 4), Rollback),
    (Keyword("repfooter", 4), Footer),
    (Keyword("repheader", 4), Header),
    (Keyword("attribute", 4), Attribute),
    (Keyword("change", 1), Change),
    (Keyword("disconnect", 4), Disconnect),
    (Keyword("document", 3), Document),
    (Keyword("edit", 2), Edit),
    (Keyword("host", 2), Host),
    (Keyword("get", 0), Get),
    (Keyword("input", 1), Input),
    (Keyword("append", 1), Append),
    (Keyword("password", 5), Password),
    (Keyword("oradebug", 0), OraDebug),
    (Keyword("pause", 3), Pause),
    (Keyword("recover", 0), Recover),
    (Keyword("save", 3), Save),
    (Keyword("help", 0), Help),
    (Keyword("newpage", 0), NewPage),
    (Keyword("runform", 0), RunForm),
    (Keyword("history", 4), History),
];

/// First words of SQL statements. They cannot be shortened.
const SQL: &[Keyword] = &[
    Keyword("insert", 0),
    Keyword("select", 0),
    Keyword("with", 0),
    Keyword("drop", 0),
    Keyword("create", 0),
    Keyword("delete", 0),
    Keyword("grant", 0),
    Keyword("update", 0),
    Keyword("merge", 0),
    Keyword("revoke", 0),
    Keyword("alter", 0),
    Keyword("commit", 0),
    Keyword("rollback", 0),
    Keyword("analyze", 0),
    Keyword("associate", 0),
    Keyword("audit", 0),
    Keyword("call", 0),
    Keyword("comment", 0),
    Keyword("disassociate", 0),
    Keyword("expand", 0),
    Keyword("explain", 0),
    Keyword("lock", 0),
    Keyword("noaudit", 0),
    Keyword("rename", 0),
    Keyword("savepoint", 0),
    Keyword("flashback", 0),
    Keyword("truncate", 0),
    Keyword("validate", 0),
    Keyword("purge", 0),
];

/// How a statement that is still being entered will end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    /// With a semicolon, a slash or an empty line.
    Sql,
    /// With a slash only.
    PlSql,
    /// Like PL/SQL. The text after `XQUERY` is a query of its own.
    XQuery,
}

/// What a line begins.
#[derive(Debug, PartialEq, Eq)]
pub enum Recognized<'a> {
    Statement(Language),
    Command(Command, &'a str),
    /// A line number of the buffer, with the text after it.
    Line(usize, &'a str),
    Unknown,
}

/// The first word that consists of letters, and the rest.
fn split_word(text: &str) -> (&str, &str) {
    text.split_at(text.find(|c: char| !c.is_alphabetic() && c != '_').unwrap_or(text.len()))
}

/// Decides whether a text is a statement, which may still be incomplete.
pub fn statement(text: &str) -> Option<Language> {
    if text.starts_with('(') {
        return Some(Language::Sql);
    }
    if text.starts_with("<<") {
        return Some(Language::PlSql);
    }
    let mut words = text.split_whitespace().map(|w| split_word(w).0);
    let first = words.next()?;
    let is = |w: &str, name: &str| w.eq_ignore_ascii_case(name);
    if is(first, "begin") || is(first, "declare") {
        return Some(Language::PlSql);
    }
    if is(first, "xquery") {
        return Some(Language::XQuery);
    }
    if is(first, "set") {
        let second = words.next()?;
        return ["constraint", "constraints", "role", "transaction"].iter().any(|w| is(second, w)).then_some(Language::Sql);
    }
    if !SQL.iter().any(|k| k.matches(first)) {
        return None;
    }
    if is(first, "create") {
        const OPTIONS: &[&str] = &["or", "replace", "and", "resolve", "compile", "noforce", "editionable", "noneditionable"];
        const UNITS: &[&str] = &["java", "function", "library", "assembly", "package", "procedure", "trigger", "type"];
        let kind = words.find(|w| !OPTIONS.iter().any(|o| is(w, o)));
        if kind.is_some_and(|k| UNITS.iter().any(|u| is(k, u))) {
            return Some(Language::PlSql);
        }
    }
    Some(Language::Sql)
}

/// Recognizes the first line of a command.
pub fn recognize(text: &str) -> Recognized<'_> {
    if let Some(language) = statement(text) {
        return Recognized::Statement(language);
    }
    for (prefix, command) in [("/", Slash), ("@", Start), ("$", Host), ("?", Help)] {
        if let Some(rest) = text.strip_prefix(prefix) {
            return Recognized::Command(command, rest);
        }
    }
    let digits = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    if let Ok(n) = text[..digits].parse() {
        let rest = &text[digits..];
        // A word that merely begins with a digit is no line number.
        return if rest.is_empty() || rest.starts_with(char::is_whitespace) {
            Recognized::Line(n, rest)
        } else {
            Recognized::Unknown
        };
    }
    let (word, rest) = split_word(text);
    let (second, after) = split_word(rest.trim_start());
    if word.eq_ignore_ascii_case("archive") && second.eq_ignore_ascii_case("log") {
        return Recognized::Command(ArchiveLog, after);
    }
    if word.eq_ignore_ascii_case("whenever") {
        for (name, command) in [("sqlerror", WheneverSqlError), ("oserror", WheneverOsError)] {
            if second.eq_ignore_ascii_case(name) {
                return Recognized::Command(command, after);
            }
        }
    }
    COMMANDS.iter().find(|(k, _)| k.matches(word)).map_or(Recognized::Unknown, |(_, c)| Recognized::Command(*c, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_are_told_apart() {
        for (text, language) in [
            ("select 1", Some(Language::Sql)),
            ("(select 1", Some(Language::Sql)),
            ("create table t", Some(Language::Sql)),
            ("create\n  or   replace procedure p", Some(Language::PlSql)),
            ("create or replace and resolve noforce java class", Some(Language::PlSql)),
            ("create or replace force view", Some(Language::Sql)),
            ("create type body x", Some(Language::PlSql)),
            ("create public synonym type for x", Some(Language::Sql)),
            ("set role none", Some(Language::Sql)),
            ("set echo on", None),
            ("BEGIN", Some(Language::PlSql)),
            ("<<label>>", Some(Language::PlSql)),
            ("sele 1", None),
            ("rollbac", None),
        ] {
            assert_eq!(statement(text), language, "{text}");
        }
    }

    #[test]
    fn commands_may_be_shortened() {
        assert_eq!(recognize("col a"), Recognized::Command(Column, " a"));
        assert_eq!(recognize("l2 3"), Recognized::Command(List, "2 3"));
        assert_eq!(recognize("c/a/b"), Recognized::Command(Change, "/a/b"));
        assert_eq!(recognize("@@x"), Recognized::Command(Start, "@x"));
        assert_eq!(recognize("12 text"), Recognized::Line(12, " text"));
        assert_eq!(recognize("whenever sqlerror exit"), Recognized::Command(WheneverSqlError, " exit"));
        for text in ["12foo", "pri x", "colu_m a", "whenever foo", "foo"] {
            assert_eq!(recognize(text), Recognized::Unknown, "{text}");
        }
    }
}
