//! Executing SQL statements and PL/SQL blocks.
use crate::app::SqlPlus;
use crate::columns::Wrap;
use crate::command::{statement, Language};
use crate::message::{sp2, Failure, Outcome};
use crate::report::Report;
use crate::settings::{AutoCommit, OutputFormat};
use oraclient::statement::Named;
use oraclient::{sql::Kind, Bind, Dir, Error, Params, Rows, SqlType, Value};
use std::time::Instant;

impl SqlPlus {
    /// `/`: executes the statement in the buffer.
    pub fn execute_buffer(&mut self) -> Outcome {
        if self.buffer.is_empty() {
            return Err(sp2!(103, "Nothing in SQL buffer to run.").into());
        }
        if self.session.is_none() {
            return Err(crate::message::not_connected().into());
        }
        let text = self.buffer.text();
        let sql = self.settings.sql_case.apply(self.substitute(&text, true)?);
        self.execute_statement(&sql)
    }

    /// `RUN`: lists the buffer and executes it.
    pub fn run_buffer(&mut self) -> Outcome {
        if self.buffer.is_empty() {
            return Err(sp2!(103, "Nothing in SQL buffer to run.").into());
        }
        self.list("")?;
        self.execute_buffer()
    }

    /// `EXECUTE statement`
    pub fn execute_call(&mut self, args: &str) -> Outcome {
        self.connected("EXECUTE")?;
        let call = args.trim_start();
        if call.is_empty() {
            return Err(Failure::Usage("Usage: EXEC[UTE] statement".into()));
        }
        self.check_profile("BEGIN")?;
        // The line break shows in error messages.
        self.execute_statement(&format!("BEGIN {}; END;\n", call.trim_end_matches(';')))
    }

    /// Executes a statement that does not come from the buffer.
    pub fn execute_sql(&mut self, sql: &str) -> Outcome {
        if self.session.is_none() {
            return Err(crate::message::not_connected().into());
        }
        self.execute_statement(sql)
    }

    /// Executes a statement of SQL*Plus itself without reporting it.
    pub fn run_quietly(&mut self, sql: &str) -> Outcome {
        match &self.session {
            Some(s) => Ok(s.connection.execute(sql, &()).map(|_| ())?),
            None => Ok(()),
        }
    }

    /// Executes a statement of SQL*Plus itself that only has an identifier to show.
    pub fn run_identified(&mut self, sql: &str, parameters: &impl Params) -> Outcome {
        let Some(s) = &self.session else { return Ok(()) };
        let mut statement = s.connection.prepare(sql);
        statement.execute(parameters)?;
        self.note_sql_id(statement.sql_id());
        self.show_sql_id();
        Ok(())
    }

    /// Whether the error message of a statement shows where it is wrong. `XQUERY` runs another statement, and
    /// `ALTER SESSION` has a place only if it was not even parsed.
    fn shows_place(&self, sql: &str) -> bool {
        if statement(sql.trim_start()) == Some(Language::XQuery) {
            return false;
        }
        let is_setting = crate::feedback::sentence(sql, 0).as_deref() == Some("Session altered.");
        !is_setting || self.session.as_ref().is_some_and(|s| s.connection.prepare(sql).parse().is_err())
    }

    fn execute_statement(&mut self, sql: &str) -> Outcome {
        self.check_statement(sql)?;
        let start = Instant::now();
        let _running = self.session.as_ref().map(|s| self.interrupt.cancels(&s.connection));
        let result = match statement(sql.trim_start()) {
            Some(Language::XQuery) => self.xquery(sql).map(|()| self.show_elapsed(start)),
            _ => self.execute_with_binds(sql, start),
        };
        match result {
            Err(Failure::Database { error, .. }) => {
                let place = self.shows_place(sql);
                // What a block wrote before it failed.
                if matches!(error, Error::Db(_)) {
                    self.show_server_output()?;
                }
                Err(Failure::Database { error, sql: sql.to_string(), place })
            }
            Err(f) => Err(f),
            Ok(()) => {
                self.sqlcode = 0;
                Ok(())
            }
        }
    }

    fn execute_with_binds(&mut self, sql: &str, start: Instant) -> Outcome {
        let trace = self.settings.autotrace;
        let session = self.session.as_ref().expect("the caller checked the connection");
        let mut prepared = session.connection.prepare(sql);
        // Like the original: usually one row with the execution, and then at least two at a time.
        prepared
            .prefetch(self.settings.row_prefetch)
            .fetch_size(self.settings.arraysize.max(2))
            .lob_prefetch(self.settings.lob_prefetch);
        let names = prepared.bind_names().to_vec();
        let kind = prepared.kind();
        let is_block = kind == Kind::PlSql;
        let out_from = oraclient::sql::parse(sql).returning_from;
        let parameters = self.binds.parameters(Some(&session.connection), &names, is_block, out_from)?;
        let mut snapshot = if trace.statistics && matches!(kind, Kind::Query | Kind::Dml) {
            self.start_statistics(kind == Kind::Dml)?
        } else {
            None
        };
        if kind == Kind::Query {
            let explain_only = trace.trace_only && trace.explain && !trace.statistics;
            if !explain_only {
                let rows = prepared.query(&parameters)?;
                let count = self.show_rows(rows, trace.trace_only)?;
                self.note_sql_id(prepared.sql_id());
                if let Some(s) = &mut snapshot {
                    self.end_statistics(s, count)?;
                }
                self.show_server_output()?;
                self.row_count(count);
            }
        } else {
            let executed = prepared.execute(&parameters)?;
            self.note_sql_id(prepared.sql_id());
            self.binds.assign(&names, &executed);
            if let Some(s) = &mut snapshot {
                self.end_statistics(s, executed.rows)?;
            }
            self.show_server_output()?;
            self.done(sql, executed.rows, executed.compiled_with_errors);
            self.commit_automatically(kind)?;
            for (i, cursor) in executed.results.iter().enumerate() {
                self.out.message(&format!("ResultSet #{}", i + 1));
                let count = self.show_rows(cursor.rows(), false)?;
                self.row_count(count);
            }
            if is_block && self.settings.autoprint {
                self.auto_print(&names)?;
            }
            // These may change how values are shown.
            if is_block || kind == Kind::Other || crate::feedback::sentence(sql, 0).as_deref() == Some("Session altered.") {
                self.refresh_nls();
            }
        }
        self.show_sql_id();
        self.show_elapsed(start);
        if trace.explain && matches!(kind, Kind::Query | Kind::Dml) {
            self.show_plan(sql)?;
        }
        if let Some(s) = snapshot {
            self.show_statistics(s)?;
        }
        Ok(())
    }

    /// Prints the rows of a result set, up to `SET ROWLIMIT`. Returns their number.
    pub fn show_rows(&mut self, rows: impl Into<Rows>, hidden: bool) -> Outcome<u64> {
        let mut rows: Rows = rows.into();
        let columns = rows.columns().to_vec();
        let mut report = Report::new(self, &columns, hidden || self.settings.feedback.only);
        let limit = self.settings.row_limit.map_or(u64::MAX, u64::from);
        let batch_size = self.settings.arraysize.max(1) as usize;
        loop {
            // A batch is shown when it is complete. An error takes its other rows along.
            let mut batch = Vec::with_capacity(batch_size.min(1000));
            let mut failure = None;
            while batch.len() < batch_size && report.rows() + (batch.len() as u64) < limit {
                match rows.next_row() {
                    Ok(Some(row)) => batch.push(row.into_values()),
                    Ok(None) => break,
                    Err(error) => {
                        failure = Some(error);
                        break;
                    }
                }
            }
            match failure {
                None => {}
                // Without a row the statement as a whole has failed.
                Some(error) if report.rows() == 0 && batch.is_empty() => return Err(error.into()),
                Some(error) => {
                    // The rows that came before the error stay.
                    self.show_error(&error, "");
                    report.finish(self)?;
                    let count = report.rows();
                    self.row_count(count);
                    return Err(Failure::Reported(error));
                }
            }
            let is_last = batch.len() < batch_size;
            for values in batch {
                let is_cursor = |(_, v): &(usize, &Value)| matches!(v, Value::Cursor(_)) && !self.settings.feedback.only;
                let cursors: Vec<(usize, Value)> =
                    values.iter().enumerate().filter(is_cursor).map(|(i, v)| (i + 1, v.clone())).collect();
                report.row(self, values)?;
                for (i, cursor) in cursors {
                    report.interrupt(self);
                    self.show_nested_cursor(i, &cursor)?;
                }
            }
            if is_last {
                break;
            }
        }
        report.finish(self)?;
        Ok(report.rows())
    }

    fn show_nested_cursor(&mut self, column: usize, cursor: &Value) -> Outcome {
        let Value::Cursor(cursor) = cursor else { return Ok(()) };
        let title = format!("CURSOR STATEMENT : {column}");
        if self.out.has_tables() {
            self.out.markup(&title);
        } else {
            self.out.message(&format!("\n{title}"));
        }
        // The rows after this one continue on the page where the nested report ends.
        self.page = Default::default();
        let count = self.show_rows(cursor.rows(), false)?;
        self.row_count(count);
        Ok(())
    }

    /// `SET AUTOCOMMIT`
    fn commit_automatically(&mut self, kind: Kind) -> Outcome {
        if !matches!(kind, Kind::Dml | Kind::PlSql) {
            return Ok(());
        }
        let every = match self.settings.autocommit {
            AutoCommit::Off => return Ok(()),
            AutoCommit::Immediate => 1,
            AutoCommit::Every(n) => n,
        };
        self.statements_since_commit += 1;
        if self.statements_since_commit >= every {
            self.statements_since_commit = 0;
            if let Some(s) = &self.session {
                s.connection.commit()?;
            }
            self.out.message("Commit complete.");
        }
        Ok(())
    }

    // ---- DBMS_OUTPUT --------------------------------------------------------------------------------------------

    /// Turns the collection of server output on or off, as `SET SERVEROUTPUT` says.
    pub fn enable_server_output(&mut self) -> Outcome {
        let output = self.settings.server_output;
        if !output.on {
            return self.run_identified("BEGIN DBMS_OUTPUT.DISABLE; END;", &());
        }
        let size = output.size.map_or_else(|| "NULL".into(), |n| n.to_string());
        self.run_identified(&format!("BEGIN DBMS_OUTPUT.ENABLE({size}); END;"), &())
    }

    /// Prints what blocks and triggers wrote with `DBMS_OUTPUT`.
    pub fn show_server_output(&mut self) -> Outcome {
        const LINES: u32 = 100;
        const LONGEST: u32 = 32767;
        let output = self.settings.server_output;
        if !output.on {
            return Ok(());
        }
        let wrap = match output.format {
            OutputFormat::Wrapped => Wrap::Character,
            OutputFormat::WordWrapped => Wrap::Word,
            OutputFormat::Truncated => Wrap::Truncate,
        };
        loop {
            let Some(s) = &self.session else { return Ok(()) };
            let parameters = Named(vec![
                ("LINES".into(), Bind::array::<String>(SqlType::Varchar, [], LINES).with_dir(Dir::Out).with_size(LONGEST)),
                ("NUMLINES".into(), Bind::in_out(i64::from(LINES), SqlType::Number)),
            ]);
            let got = s.connection.execute("BEGIN DBMS_OUTPUT.GET_LINES(:LINES, :NUMLINES); END;", &parameters)?;
            let count: i64 = got.out("NUMLINES")?;
            if count == 0 {
                return Ok(());
            }
            let lines: Vec<Option<String>> = got.out_all("LINES")?;
            for line in lines.into_iter().take(count as usize) {
                let line = line.unwrap_or_default();
                // Words are all that counts here, so blanks alone have nothing to show.
                if output.format != OutputFormat::WordWrapped || !line.trim_matches(' ').is_empty() {
                    self.text_lines(&line, wrap);
                }
            }
            if count < i64::from(LINES) {
                return Ok(());
            }
        }
    }

    // ---- Errors -------------------------------------------------------------------------------------------------

    /// Prints a database error. For a statement, the line with the error comes first.
    pub fn show_error(&mut self, error: &Error, sql: &str) {
        let text = match error {
            // The library also says where nobody listens.
            Error::Net { code: 12541, .. } => "ORA-12541: TNS:no listener".into(),
            Error::Net { code, message } if *code != 0 => format!("ORA-{code:05}: {message}"),
            _ => error.to_string(),
        };
        let position = match error {
            Error::Db(e) if !sql.is_empty() => usize::try_from(e.offset).unwrap_or(0),
            _ => {
                self.out.database_error(None, "ERROR:", &text);
                return;
            }
        };
        let position = (0..=position.min(sql.len())).rev().find(|i| sql.is_char_boundary(*i)).unwrap_or(0);
        let before = &sql[..position];
        let number = before.matches('\n').count();
        let line = sql.split('\n').nth(number).unwrap_or_default();
        // What is missing at the end is shown at the last character.
        let column = before.rsplit('\n').next().map_or(0, |l| l.chars().count()).min(line.chars().count().saturating_sub(1));
        // The line break at the end of EXECUTE's block shows.
        let is_call = sql.starts_with("BEGIN ") && sql.find('\n') == Some(sql.len() - 1);
        let gap = if is_call { "\n" } else { "" };
        let place = format!("{line}\n{gap}{}*", " ".repeat(column));
        self.out.database_error(Some(&place), &format!("ERROR at line {}:", number + 1), &text);
    }
}
