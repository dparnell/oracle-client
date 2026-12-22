//! `COPY`: copies the result of a query to a table, possibly in another database.
use crate::app::SqlPlus;
use crate::lexer::{lookup, Keyword, Words};
use crate::message::{sp2, Failure, Outcome};
use crate::session::Logon;
use oraclient::{Column, Connection, Error, SqlType, Value};

const USAGE: &str = "usage: COPY FROM <db> TO <db> <opt> <table> { (<cols>) } USING <sel>\n  <db>   : database string, e.g., hr/your_password@d:chicago-mktg\n  <opt>  : ONE of the keywords: APPEND, CREATE, INSERT or REPLACE\n  <table>: name of the destination table\n  <cols> : a comma-separated list of destination column aliases\n  <sel>  : any valid SQL SELECT statement\nA missing FROM or TO clause uses the current SQL*Plus connection.";

/// What happens to the destination table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Inserts, creating the table if necessary.
    Append,
    /// Fails if the table exists.
    Create,
    /// Fails if the table does not exist.
    Insert,
    /// Drops the table before.
    Replace,
}

const MODES: &[(Keyword, Mode)] = &[
    (Keyword("append", 2), Mode::Append),
    (Keyword("create", 2), Mode::Create),
    (Keyword("insert", 3), Mode::Insert),
    (Keyword("replace", 3), Mode::Replace),
];

#[derive(Debug, PartialEq)]
struct Request {
    from: Option<Logon>,
    to: Option<Logon>,
    mode: Mode,
    table: String,
    columns: Vec<String>,
    query: String,
}

impl Request {
    fn parse(args: &str) -> Outcome<Request> {
        let mut words = Words::new(args);
        let (mut from, mut to) = (None, None);
        loop {
            let (name, place) = if words.accept(Keyword("from", 0)) {
                ("FROM", &mut from)
            } else if words.accept(Keyword("to", 0)) {
                ("TO", &mut to)
            } else {
                break;
            };
            let text = words.next()?.map(|w| w.raw.to_string()).unwrap_or_default();
            let logon = Logon::parse(&text)?;
            match (&logon.identifier, name) {
                (None, "FROM") => return Err(sp2!(519, "FROM string missing Oracle Net @database specification").into()),
                (None, _) => return Err(sp2!(520, "TO string missing Oracle Net @database specification").into()),
                _ => {}
            }
            *place = Some(logon);
        }
        if from.is_none() && to.is_none() {
            return Err(sp2!(495, "FROM and TO clauses both missing; specify at least one.").into());
        }
        let wrong_mode = || sp2!(0, "\nCPY-0002: Illegal or missing APPEND, CREATE, INSERT or REPLACE option\n");
        let mode = words.next()?.and_then(|w| lookup(MODES, &w.text)).ok_or_else(wrong_mode)?;
        let rest = words.rest().trim_start();
        let end = rest.find(|c: char| c.is_whitespace() || c == '(').unwrap_or(rest.len());
        let (table, mut rest) = (&rest[..end], rest[end..].trim_start());
        let mut columns = Vec::new();
        if let Some(list) = rest.strip_prefix('(') {
            let (list, after) = list.split_once(')').ok_or_else(|| sp2!(517, "missing comma or right parenthesis"))?;
            columns = list.split(',').map(|c| c.trim().to_string()).collect();
            rest = after.trim_start();
        }
        let query = rest.get(.."using".len()).filter(|w| w.eq_ignore_ascii_case("using")).map(|w| rest[w.len()..].trim());
        let query = query.filter(|q| !q.is_empty()).ok_or_else(|| sp2!(518, "missing USING clause"))?;
        Ok(Request { from, to, mode, table: table.to_string(), columns, query: query.to_string() })
    }
}

/// Definition of a column like that of the query.
fn definition(name: &str, c: &Column, long: u32) -> Option<String> {
    let ty = match c.ty {
        // Numbers without a precision, and those with a binary one, get the largest.
        SqlType::Number => {
            let precision = if c.precision > 0 && c.scale != -127 { c.precision } else { 38 };
            format!("NUMBER({precision},{})", c.scale.max(0))
        }
        SqlType::Raw => format!("RAW({})", c.size.clamp(1, 2000)),
        SqlType::Rowid => "ROWID".into(),
        SqlType::Varchar | SqlType::NVarchar => format!("VARCHAR2({})", c.size.clamp(1, 4000)),
        SqlType::Char | SqlType::NChar => format!("CHAR({})", c.size.clamp(1, 2000)),
        SqlType::Date => "DATE".into(),
        SqlType::Long if long > 0 => "LONG".into(),
        _ => return None,
    };
    Some(format!("{name} {ty}{}", if c.nullable { "" } else { " NOT NULL" }))
}

/// Printed with an empty line before and after.
fn copy_error(code: u32, text: &str) -> Failure {
    sp2!(0, "\nCPY-{code:04}: {text}\n").into()
}

/// Shows the query from the position of the error on.
fn query_error(query: &str, error: &Error) -> Failure {
    let place = match error {
        Error::Db(e) => usize::try_from(e.offset).ok().and_then(|n| query.get(n..)),
        _ => None,
    };
    let place = place.map(|rest| format!("{}\n{}\n", sp2!(502, "{rest}"), sp2!(503, "*"))).unwrap_or_default();
    Failure::Usage(format!("\n{place}{}\n\n", sp2!(501, "Error in SELECT statement: {error}")))
}

impl SqlPlus {
    /// `COPY {FROM database | TO database} {APPEND | CREATE | INSERT | REPLACE} table [(column, ...)] USING query`
    pub fn copy(&mut self, args: &str) -> Outcome {
        if args.trim().is_empty() {
            return Err(Failure::Usage(USAGE.into()));
        }
        let request = Request::parse(args)?;
        self.announce_copy();
        let source = self.copy_connection(&request.from)?;
        let target = self.copy_connection(&request.to)?;
        let (batch_size, commit_every) = (self.settings.arraysize as usize, self.settings.copy_commit as usize);
        let in_query = |error: oraclient::Error| query_error(&request.query, &error);
        let mut statement = source.prepare(&request.query);
        statement.fetch_size(self.settings.arraysize);
        let rows = statement.query(&()).map_err(in_query)?;
        let columns = rows.columns().to_vec();
        let names: Vec<String> = match request.columns.as_slice() {
            [] => columns.iter().map(|c| c.name.clone()).collect(),
            list if list.len() > columns.len() => {
                return Err(copy_error(8, "More column list names than columns in destination table"))
            }
            list if list.len() < columns.len() => {
                return Err(copy_error(9, "Fewer column list names than columns in destination table"))
            }
            list => list.to_vec(),
        };
        self.prepare_target(&target, &request, &columns, &names)?;
        let places: Vec<String> = (1..=names.len()).map(|i| format!(":{i}")).collect();
        let mut insert =
            target.prepare(&format!("INSERT INTO {} ({}) VALUES ({})", request.table, names.join(","), places.join(",")));
        let mut write = |batch: &mut Vec<Vec<Value>>| -> Outcome {
            if !batch.is_empty() {
                insert.execute_batch(batch)?;
                batch.clear();
            }
            Ok(())
        };
        let (mut batch, mut count, mut batches) = (Vec::with_capacity(batch_size), 0u64, 0);
        for row in rows {
            batch.push(row.map_err(in_query)?.into_values());
            count += 1;
            if batch.len() == batch_size {
                write(&mut batch)?;
                batches += 1;
                if commit_every > 0 && batches % commit_every == 0 {
                    target.commit()?;
                }
            }
        }
        write(&mut batch)?;
        target.commit()?;
        let place = |l: &Option<Logon>, own: &str| {
            l.as_ref().map_or_else(|| own.to_string(), |l| format!("{}@{}", l.user, l.identifier.clone().unwrap_or_default()))
        };
        let (from, to) = (place(&request.from, "DEFAULT HOST connection"), place(&request.to, "DEFAULT HOST connection"));
        self.out.message(&format!("   {count} rows selected from {from}."));
        self.out.message(&format!("   {count} rows inserted into {}.", request.table.to_uppercase()));
        self.out.message(&format!("   {count} rows committed into {} at {to}.\n", request.table.to_uppercase()));
        Ok(())
    }

    fn announce_copy(&mut self) {
        let (size, every, long) = (self.settings.arraysize, self.settings.copy_commit, self.settings.long);
        self.out.message(&format!("\nArray fetch/bind size is {size}. (arraysize is {size})"));
        self.out.message(&match every {
            0 => "Will commit when done. (copycommit is 0)".into(),
            1 => "Will commit after every array bind. (copycommit is 1)".into(),
            n => format!("Will commit after every {n} array binds. (copycommit is {n})"),
        });
        self.out.message(&format!("Maximum long size is {long}. (long is {long})"));
    }

    /// Connects to a database of the command, or uses the current connection.
    fn copy_connection(&mut self, logon: &Option<Logon>) -> Outcome<Connection> {
        let Some(logon) = logon else { return Ok(self.connected("COPY")?.connection.clone()) };
        let mut logon = logon.clone();
        if logon.password.is_none() {
            self.out.prompt("Enter password: ");
            logon.password = self.answer(true)?;
        }
        Ok(self.config(&logon)?.connect()?)
    }

    /// Creates or replaces the destination table as demanded.
    fn prepare_target(&mut self, target: &Connection, request: &Request, columns: &[Column], names: &[String]) -> Outcome {
        let table = &request.table;
        let shown = table.to_uppercase();
        let exists = target.query_row(&format!("SELECT 1 FROM {table} WHERE 1 = 0"), &()).is_ok();
        match (request.mode, exists) {
            (Mode::Append | Mode::Insert, true) => {
                let present = target.prepare(&format!("SELECT * FROM {table}")).describe()?;
                let known = |name: &String| present.iter().any(|c| c.name.eq_ignore_ascii_case(name.trim_matches('"')));
                return match names.iter().all(known) {
                    true => Ok(()),
                    false => Err(copy_error(4, "Source and destination table column names don't match")),
                };
            }
            (Mode::Replace, true) => {
                target.execute(&format!("DROP TABLE {table}"), &())?;
                self.out.message(&format!("Table {shown} dropped.\n"));
            }
            (Mode::Insert, false) => return Err(sp2!(0, "\nERROR:\nORA-00942: table or view does not exist\n\n").into()),
            (Mode::Create, true) => {
                return Err(sp2!(0, "\nERROR:\nORA-00955: name is already used by an existing object\n\n").into())
            }
            (_, false) => {}
        }
        let long = self.settings.long;
        let definitions: Option<Vec<String>> = columns.iter().zip(names).map(|(c, name)| definition(name, c, long)).collect();
        let definitions = definitions.ok_or_else(|| copy_error(12, "Datatype cannot be copied"))?;
        target.execute(&format!("CREATE TABLE {table} ({})", definitions.join(",")), &())?;
        self.out.message(&format!("Table {shown} created.\n"));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests() {
        let r = Request::parse("from scott/tiger@a to x/y@b create t (c, d) using select a, 'x)' from t").unwrap();
        assert_eq!((r.mode, r.table.as_str(), r.query.as_str()), (Mode::Create, "t", "select a, 'x)' from t"));
        assert_eq!(r.columns, ["c", "d"]);
        assert_eq!(r.from.unwrap().identifier.as_deref(), Some("a"));
        for (args, code) in [("from a/b create t using x", 519), ("create t using x", 495), ("from a/b@c create t", 518)] {
            assert!(matches!(Request::parse(args), Err(Failure::Command(m)) if m.code == code), "{args}");
        }
    }
}
