//! `SET ERRORLOGGING`: records errors in a table.
use crate::app::SqlPlus;
use crate::lexer::{Keyword, Words};
use crate::message::{not_connected, sp2, Failure, Outcome};
use crate::settings::{OFF, ON};
use oraclient::statement::Named;
use oraclient::{Bind, SqlType, Value};

const DEFAULT_TABLE: &str = "SPERRORLOG";

/// Where errors are recorded.
#[derive(Debug, Clone)]
pub struct ErrorLog {
    /// `OWNER.TABLE`
    table: String,
    /// The name as it was given.
    shown: String,
    identifier: String,
}

impl SqlPlus {
    /// `SET ERRORLOGGING {ON [TABLE [schema.]table] [TRUNCATE] [IDENTIFIER text] | OFF}`
    pub fn set_error_logging(&mut self, words: &mut Words) -> Outcome {
        let (on, off) = (words.accept(ON), words.accept(OFF));
        if !on && !off {
            return Err(sp2!(265, "errorlogging must be set ON or OFF").into());
        }
        let user = self.session.as_ref().ok_or_else(not_connected)?.user.clone();
        if off {
            if !words.is_empty() {
                return Err(sp2!(1508, "Invalid option for SET ERRORLOGGING OFF").into());
            }
            self.error_log = None;
            return Ok(());
        }
        let (mut table, mut identifier, mut truncate) = (DEFAULT_TABLE.to_string(), String::new(), false);
        while let Some(w) = words.next()? {
            if w.is(Keyword("table", 3)) {
                table = words.next()?.ok_or_else(|| sp2!(1511, "Missing table name for SET ERRORLOGGING ON TABLE"))?.text;
            } else if w.is(Keyword("identifier", 5)) {
                identifier =
                    words.next()?.ok_or_else(|| sp2!(1514, "Invalid identifier  for SET ERRORLOGGING ON IDENTIFIER"))?.text;
            } else if w.is(Keyword("truncate", 5)) {
                truncate = true;
            } else {
                return Err(sp2!(1510, "Invalid option {} for SET ERRORLOGGING ON", w.text).into());
            }
        }
        let own = table == DEFAULT_TABLE;
        let given = table.clone();
        let table = if table.contains('.') { table.to_uppercase() } else { format!("{user}.{}", table.to_uppercase()) };
        self.prepare_log(&table, table == format!("{user}.{DEFAULT_TABLE}"))?;
        if truncate {
            self.run_quietly(&format!("DELETE FROM {table}"))
                .and_then(|()| self.commit_log())
                .map_err(|_| sp2!(1517, "Unable to flush the error log table {table}"))?;
        }
        self.error_log = Some(ErrorLog { shown: if own { table.clone() } else { given }, table, identifier });
        Ok(())
    }

    /// Checks the table. The default one is created if it is missing.
    fn prepare_log(&mut self, table: &str, may_create: bool) -> Outcome {
        let session = self.connected("SET ERRORLOGGING")?;
        if session.connection.query_row(&format!("select 1 from {table} where 1 = 0"), &()).is_ok() {
            return Ok(());
        }
        let created = may_create.then(|| {
            session.connection.execute(
                "create table sperrorlog(username varchar(256), timestamp TIMESTAMP, script CLOB, identifier varchar(256), message CLOB, statement CLOB)",
                &(),
            )
        });
        match created {
            Some(Ok(_)) => Ok(()),
            _ => Err(sp2!(1507, "Errorlogging table, role or privilege is missing or not accessible").into()),
        }
    }

    fn commit_log(&mut self) -> Outcome {
        match &self.session {
            // Changes of the user are not to be committed along.
            Some(s) if !s.connection.in_transaction() => Ok(s.connection.commit()?),
            _ => Ok(()),
        }
    }

    /// Text of `SHOW ERRORLOGGING`.
    pub fn show_error_logging(&self) -> String {
        match &self.error_log {
            None => "errorlogging is OFF".into(),
            Some(l) if l.identifier.is_empty() => format!("errorlogging is ON TABLE {}", l.shown),
            Some(l) => format!("errorlogging is ON TABLE {} IDENTIFIER {}", l.shown, l.identifier),
        }
    }

    /// Records a failure, if errors are logged.
    pub fn log_failure(&mut self, failure: &Failure) {
        let (Some(log), Some(session)) = (&self.error_log, &self.session) else { return };
        let (message, statement) = match failure {
            Failure::Command(m) => (m.to_string(), &self.command),
            Failure::Usage(text) => (text.trim().to_string(), &self.command),
            Failure::Database { error, sql, .. } => (error.to_string(), sql),
            Failure::Reported(error) => (error.to_string(), &self.command),
            Failure::System { message, .. } => (message.to_string(), &self.command),
        };
        let sql = format!(
            "INSERT INTO {} VALUES(:AFIELG_USER, sysdate, :AFIELG_SCRT, :AFIELG_IDEN, :AFIELG_ERROR, :AFIELG_STMT)",
            log.table
        );
        let bind = |name: &str, text: String| {
            (name.to_string(), Bind::typed(if text.is_empty() { Value::Null } else { Value::Text(text) }, SqlType::Varchar))
        };
        let insert = |message: String, statement: &str| {
            let parameters = Named(vec![
                bind("AFIELG_USER", session.user.clone()),
                bind("AFIELG_SCRT", self.input.script_name().unwrap_or_default().to_string()),
                bind("AFIELG_IDEN", log.identifier.clone()),
                bind("AFIELG_ERROR", message),
                bind("AFIELG_STMT", statement.to_string()),
            ]);
            session.connection.execute(&sql, &parameters)
        };
        let failed = entries(&message).into_iter().enumerate().any(|(i, message)| {
            let statement = if i == 0 { statement.trim_end() } else { "as above" };
            insert(message, statement).is_err()
        });
        if failed {
            let text = sp2!(1519, "Unable to write to the error log table {}", log.table).to_string();
            self.out.message(&text);
        }
    }
}

/// The texts to record for a message. Each line has an entry, which also has the lines after it.
fn entries(message: &str) -> Vec<String> {
    let lines: Vec<&str> = message.trim_end().split('\n').collect();
    (0..lines.len()).map(|i| lines[i..].join("\n").replacen('\n', " ", 1)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_of_a_message_has_an_entry() {
        assert_eq!(entries("ORA-1"), ["ORA-1"]);
        assert_eq!(entries("a\nb\nc\n"), ["a b\nc", "b c", "c"]);
    }
}
