//! What is said after a statement was executed: `Table created.`, `3 rows updated.` and the like.
use crate::app::SqlPlus;
use crate::message::{sp2, Outcome};

/// Substitution variable with the identifier of the last statement.
pub const SQL_ID: &str = "_SQL_ID";

/// Words that may stand between the verb and the kind of object.
const MODIFIERS: &[&str] = &[
    "or",
    "replace",
    "and",
    "resolve",
    "compile",
    "force",
    "noforce",
    "no",
    "public",
    "global",
    "temporary",
    "private",
    "shared",
    "unique",
    "bitmap",
    "multivalue",
    "editionable",
    "noneditionable",
    "editioning",
    "bigfile",
    "smallfile",
    "undo",
    "duplicated",
    "sharded",
    "immutable",
    "blockchain",
    "if",
    "not",
    "exists",
    "hybrid",
];

/// Kinds of objects whose names consist of several words, or are shown differently.
const OBJECTS: &[(&str, &str)] = &[
    ("materialized view log", "Materialized view log"),
    ("snapshot log", "Materialized view log"),
    ("materialized view", "Materialized view"),
    ("snapshot", "Materialized view"),
    ("package body", "Package body"),
    ("type body", "Type body"),
    ("database link", "Database link"),
    ("rollback segment", "Rollback segment"),
    ("resource cost", "Resource cost"),
    ("restore point", "Restore point"),
    ("flashback archive", "Flashback archive"),
    ("controlfile", "Control file"),
    ("pfile", "File"),
    ("spfile", "File"),
    ("recyclebin", "Recyclebin"),
    ("dba_recyclebin", "DBA Recyclebin"),
    // Since release 12.
    ("analytic view", "Analytic view"),
    ("attribute dimension", "Attribute dimension"),
    ("audit policy", "Audit policy"),
    ("inmemory join group", "Join group"),
    ("materialized zonemap", "Materialized zonemap"),
    ("pluggable database", "Pluggable database"),
];

/// Kind of the object that a DDL statement concerns.
fn object(words: &[String]) -> String {
    let start = words.iter().position(|w| !MODIFIERS.contains(&w.as_str())).unwrap_or(words.len());
    let text = words[start..].join(" ");
    let starts = |phrase: &str| text.strip_prefix(phrase).is_some_and(|rest| rest.is_empty() || rest.starts_with(' '));
    if let Some((_, shown)) = OBJECTS.iter().find(|(phrase, _)| starts(phrase)) {
        return (*shown).to_string();
    }
    let word = words.get(start).map_or("", String::as_str);
    word.chars().take(1).flat_map(char::to_uppercase).chain(word.chars().skip(1)).collect()
}

/// The first words of a statement in lower case, without comments.
fn first_words(sql: &str) -> Vec<String> {
    const ENOUGH: usize = 12;
    let mut text = String::new();
    let mut rest = sql;
    // Comments beyond the first words do not matter.
    while let Some(i) = rest.find("/*").into_iter().chain(rest.find("--")).min() {
        text += &rest[..i];
        text.push(' ');
        let end = if rest[i..].starts_with("/*") {
            rest[i..].find("*/").map(|e| i + e + 2)
        } else {
            rest[i..].find('\n').map(|e| i + e)
        };
        rest = end.map_or("", |e| &rest[e..]);
    }
    text += rest;
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .take(ENOUGH)
        .map(str::to_lowercase)
        .collect()
}

/// The sentence for a statement that was executed. `None` for queries, which report their rows.
pub fn sentence(sql: &str, rows: u64) -> Option<String> {
    let words = first_words(sql);
    let (verb, rest) = words.split_first()?;
    let counted = |done: &str| if rows == 1 { format!("1 row {done}.") } else { format!("{rows} rows {done}.") };
    Some(match verb.as_str() {
        "insert" => counted("created"),
        "update" => counted("updated"),
        "delete" => counted("deleted"),
        "merge" => counted("merged"),
        "create" => format!("{} created.", object(rest)),
        "alter" => format!("{} altered.", object(rest)),
        "drop" => format!("{} dropped.", object(rest)),
        "truncate" => format!("{} truncated.", object(rest)),
        "analyze" => format!("{} analyzed.", object(rest)),
        "purge" => format!("{} purged.", object(rest)),
        "grant" => "Grant succeeded.".into(),
        "revoke" => "Revoke succeeded.".into(),
        "commit" => "Commit complete.".into(),
        "rollback" => "Rollback complete.".into(),
        "savepoint" => "Savepoint created.".into(),
        "lock" => "Table(s) Locked.".into(),
        "explain" => "Explained.".into(),
        "comment" => "Comment created.".into(),
        "rename" => "Table renamed.".into(),
        "audit" => "Audit succeeded.".into(),
        "noaudit" => "Noaudit succeeded.".into(),
        "associate" => "Statistics associated.".into(),
        "disassociate" => "Statistics disassociated.".into(),
        "flashback" => "Flashback complete.".into(),
        "call" => "Call completed.".into(),
        "set" => match rest.first().map(String::as_str) {
            Some("role") => "Role set.",
            Some("constraint" | "constraints") => "Constraint set.",
            _ => "Transaction set.",
        }
        .into(),
        "begin" | "declare" => "PL/SQL procedure successfully completed.".into(),
        _ => return None,
    })
}

/// Kind and name of the unit that a `CREATE` or `ALTER` statement compiles.
fn compiled_unit(sql: &str) -> Option<(String, String)> {
    let words = first_words(sql);
    let kind = object(words.get(1..)?).to_uppercase();
    let end = kind.split(' ').next_back()?.to_lowercase();
    // The name follows the last word of the kind in the original spelling.
    let position = sql.to_lowercase().find(&format!("{end} ")).or_else(|| sql.to_lowercase().find(&end))? + end.len();
    let name: String = sql.get(position..)?.trim_start().chars().take_while(|c| !c.is_whitespace() && *c != '(').collect();
    Some((kind, name))
}

impl SqlPlus {
    /// Reports the number of rows that a query returned.
    pub fn row_count(&mut self, rows: u64) {
        let least = self.settings.least_reported();
        let plural = if rows == 1 { "" } else { "s" };
        // There may have been more rows.
        if self.settings.row_limit.map(u64::from) == Some(rows) {
            self.page.count(3);
            return self.out.notice(&format!("{rows} row{plural} selected. (rowlimit reached)"));
        }
        if least == 0 {
            return;
        }
        self.page.count(if rows > 0 && rows < least { 1 } else { 3 });
        if rows == 0 {
            self.out.message("\nno rows selected\n");
        } else if rows < least {
            self.out.blank_lines(1);
        } else {
            self.out.notice(&format!("{rows} row{plural} selected."));
        }
    }

    /// Turns the display of statement identifiers on or off, as `SET FEEDBACK ... SQL_ID` says.
    pub fn track_sql_id(&mut self, on: bool) {
        if !on {
            self.defines.remove(SQL_ID);
            self.last_sql_id = None;
        } else if self.defines.get(SQL_ID).is_none() {
            self.defines.set_text(SQL_ID, String::new());
        }
    }

    /// Remembers how the server identifies a statement that was executed. Servers before 12.2 do not tell.
    pub fn note_sql_id(&mut self, id: Option<String>) {
        if let Some(id) = id.filter(|_| self.settings.feedback.sql_id) {
            self.defines.set_text(SQL_ID, id.clone());
            self.last_sql_id = Some(id);
        }
    }

    /// Shows how the server identifies the statement executed last. That may not be the one the user sees, but one that
    /// SQL*Plus executed for a report.
    pub fn show_sql_id(&mut self) {
        if let Some(id) = &self.last_sql_id {
            self.out.markup(&format!("SQL_ID: {id}"));
        }
    }

    /// Reports that a statement was executed.
    pub fn done(&mut self, sql: &str, rows: u64, compiled_with_errors: bool) {
        if compiled_with_errors {
            let (kind, name) = compiled_unit(sql).unwrap_or_default();
            let verb = if first_words(sql).first().is_some_and(|w| w == "alter") { "altered" } else { "created" };
            let capitalize =
                |w: &str| w.chars().take(1).chain(w.chars().skip(1).flat_map(char::to_lowercase)).collect::<String>();
            let shown = match kind.as_str() {
                "ANALYTIC VIEW" | "ATTRIBUTE DIMENSION" => capitalize(&kind),
                // Of two words, both are capitalized here.
                _ => kind.split(' ').map(capitalize).collect::<Vec<_>>().join(" "),
            };
            self.last_compiled = Some(format!("{kind} {name}"));
            self.out.warning(&format!("Warning: {shown} {verb} with compilation errors."));
            return;
        }
        if self.settings.feedback.least > 0 {
            if let Some(text) = sentence(sql, rows) {
                self.page.count(3);
                self.out.notice(&text);
            }
        }
    }

    /// `SHOW ERRORS [type [schema.]name]`
    pub fn show_errors(&mut self, args: &str) -> Outcome {
        const USAGE: &str = "Usage: SHOW ERRORS [{ FUNCTION | PROCEDURE | PACKAGE |\n   PACKAGE BODY | TRIGGER | VIEW\n   | TYPE | TYPE BODY | DIMENSION\n   | JAVA SOURCE | JAVA CLASS } [schema.]name]";
        const KINDS: &[&str] = &[
            "FUNCTION",
            "PROCEDURE",
            "PACKAGE BODY",
            "PACKAGE",
            "TRIGGER",
            "VIEW",
            "TYPE BODY",
            "TYPE",
            "DIMENSION",
            "ATTRIBUTE DIMENSION",
            "HIERARCHY",
            "ANALYTIC VIEW",
            "JAVA SOURCE",
            "JAVA CLASS",
        ];
        self.connected("SHOW ERRORS")?;
        let given = args.split_whitespace().collect::<Vec<_>>().join(" ");
        let unit = if given.is_empty() { self.last_compiled.clone() } else { Some(given) };
        let Some(unit) = unit else {
            self.out.message("No errors.");
            self.out.end_command();
            return Ok(());
        };
        let usage = || crate::message::Failure::Usage(USAGE.into());
        let kind = KINDS
            .iter()
            .find(|k| unit.get(..k.len()).is_some_and(|u| u.eq_ignore_ascii_case(k)) && unit[k.len()..].starts_with(' '))
            .ok_or_else(usage)?;
        let full_name = unit[kind.len()..].trim();
        let (owner, name) = full_name.split_once('.').map_or((None, full_name), |(o, n)| (Some(o), n));
        let fold = |n: &str| if n.starts_with('"') { n.trim_matches('"').to_string() } else { n.to_uppercase() };
        let name_test = if kind.starts_with("JAVA") { "DBMS_JAVA.SHORTNAME(:1)" } else { ":1" };
        let modern = self.session.as_ref().is_some_and(|s| s.connection.server_version()[0] >= 10);
        let order = if modern { "ORDER BY LINE, POSITION, ATTRIBUTE, MESSAGE_NUMBER" } else { "ORDER BY LINE, POSITION" };
        let sql = format!(
            "SELECT TO_CHAR(LINE)||'/'||TO_CHAR(POSITION) \"LINE/COL\", TEXT \"ERROR\" FROM ALL_ERRORS A WHERE A.NAME = {name_test} AND A.TYPE = '{kind}' \
             AND A.OWNER = NVL(:2, SYS_CONTEXT('USERENV', 'CURRENT_SCHEMA')) {order}"
        );
        let owner = owner.map(fold);
        let parameters = (fold(name), owner);
        let connection = self.connected("SHOW ERRORS")?.connection.clone();
        let mut statement = connection.prepare(&sql);
        let exist = statement.query(&parameters)?.next_row()?.is_some();
        self.note_sql_id(statement.sql_id());
        if exist {
            self.out.put_text(&format!("Errors for {kind} {}:", full_name.to_uppercase()));
            self.show_all_rows(statement.query(&parameters)?)?;
            self.show_sql_id();
        } else {
            self.show_sql_id();
            self.out.message("No errors.");
        }
        self.out.end_command();
        Ok(())
    }

    /// Fails if a statement's first word is disabled for the user.
    pub fn check_statement(&self, sql: &str) -> Outcome {
        let word = first_words(sql).into_iter().next().unwrap_or_default().to_uppercase();
        if self.disabled.contains(&word) {
            return Err(sp2!(544, "Command \"{}\" disabled in Product User Profile", word.to_lowercase()).into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences() {
        for (sql, text) in [
            ("create table t(a number)", "Table created."),
            ("create global temporary table t(a number)", "Table created."),
            ("create or replace public synonym s for t", "Synonym created."),
            ("CREATE OR REPLACE PACKAGE BODY p as", "Package body created."),
            ("create /* x */ unique index i on t(a)", "Index created."),
            ("drop materialized view log on t", "Materialized view log dropped."),
            ("create or replace force analytic view v using t", "Analytic view created."),
            ("alter pluggable database p open", "Pluggable database altered."),
            ("alter session set x = 1", "Session altered."),
            ("insert into t values(1)", "2 rows created."),
            ("merge into t", "2 rows merged."),
            ("set constraints all deferred", "Constraint set."),
            ("purge dba_recyclebin", "DBA Recyclebin purged."),
            ("declare x number; begin null; end;", "PL/SQL procedure successfully completed."),
        ] {
            assert_eq!(sentence(sql, 2).as_deref(), Some(text), "{sql}");
        }
        assert_eq!(sentence("delete t", 1).unwrap(), "1 row deleted.");
        assert_eq!(sentence("select 1 from dual", 1), None);
    }

    #[test]
    fn compiled_units_are_named() {
        let unit = |sql: &str| compiled_unit(sql).unwrap();
        assert_eq!(unit("create or replace procedure Me.P(a number) as"), ("PROCEDURE".into(), "Me.P".into()));
        assert_eq!(unit("create package body \"x\" as"), ("PACKAGE BODY".into(), "\"x\"".into()));
    }
}
