//! `EXIT` and `WHENEVER`: how the program ends, and what errors lead to.
use crate::app::SqlPlus;
use crate::lexer::{lookup, Keyword, Words};
use crate::message::{not_connected, sp2, Failure, Outcome};

/// Whether open changes are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    Commit,
    Rollback,
}

const ENDINGS: &[(Keyword, Ending)] = &[(Keyword("commit", 0), Ending::Commit), (Keyword("rollback", 0), Ending::Rollback)];

/// The program is to end with this status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitStatus {
    pub code: i32,
    pub ending: Ending,
}

/// A status as it was given. Variables are evaluated when the program ends.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Status {
    Number(i64),
    Variable(String),
    Bind(String),
    SqlCode,
    OsCode,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reaction {
    Continue(Option<Ending>),
    Exit { status: ExitSpec },
}

impl Reaction {
    /// The reaction to an error that has happened. `CONTINUE COMMIT` and `CONTINUE ROLLBACK` serve only once.
    fn take(&mut self) -> Reaction {
        match self {
            Reaction::Continue(_) => std::mem::take(self),
            Reaction::Exit { .. } => self.clone(),
        }
    }
}

impl Default for Reaction {
    fn default() -> Reaction {
        Reaction::Continue(None)
    }
}

/// Arguments of `EXIT`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExitSpec {
    status: Status,
    ending: Option<Ending>,
}

const FAILURE: i64 = 1;
const WARNING: i64 = 2;

const EXIT_USAGE: &str =
    "Usage: { EXIT | QUIT }  [ SUCCESS | FAILURE | WARNING | n |\n       <variable> | :<bindvariable> ]  [ COMMIT | ROLLBACK ]";
const SQL_USAGE: &str = "Usage: WHENEVER SQLERROR\n     { CONTINUE  [ COMMIT | ROLLBACK | NONE ]\n     | EXIT  [ SUCCESS | FAILURE | WARNING | n | <variable> | :<bindvariable> ] \n             [ COMMIT | ROLLBACK ] }";
const OS_USAGE: &str = "Usage: WHENEVER OSERROR\n     { CONTINUE  [ COMMIT | ROLLBACK | NONE ]  |  EXIT [ SUCCESS | FAILURE |\n         WARNING | n | <variable> | :<bindvariable> | OSCODE ]\n             [ COMMIT | ROLLBACK ] }";

impl ExitSpec {
    fn parse(words: &mut Words, usage: &str) -> Outcome<ExitSpec> {
        const NAMED: &[(Keyword, i64)] =
            &[(Keyword("success", 0), 0), (Keyword("failure", 0), FAILURE), (Keyword("warning", 0), WARNING)];
        let mut status = Status::Number(0);
        let mut ending = words.accept_from(ENDINGS);
        if ending.is_none() {
            if let Some(w) = words.next()? {
                status = match (lookup(NAMED, &w.text), w.text.parse()) {
                    (Some(n), _) | (None, Ok(n)) => Status::Number(n),
                    _ if w.is(Keyword("sql.sqlcode", 0)) => Status::SqlCode,
                    _ if w.is(Keyword("oscode", 0)) => Status::OsCode,
                    _ => match w.text.strip_prefix(':') {
                        Some(name) => Status::Bind(name.to_string()),
                        None => Status::Variable(w.text),
                    },
                };
                ending = words.accept_from(ENDINGS);
            }
        }
        if !words.is_empty() {
            return Err(Failure::Usage(usage.into()));
        }
        Ok(ExitSpec { status, ending })
    }
}

impl Reaction {
    fn parse(args: &str, usage: &str) -> Outcome<Reaction> {
        let mut words = Words::new(args);
        let wrong = || Failure::Usage(usage.into());
        if words.accept(Keyword("exit", 0)) {
            return Ok(Reaction::Exit { status: ExitSpec::parse(&mut words, usage)? });
        }
        if !words.accept(Keyword("continue", 0)) {
            return Err(wrong());
        }
        let ending = words.accept_from(ENDINGS);
        if ending.is_none() {
            words.accept(Keyword("none", 0));
        }
        if words.is_empty() {
            Ok(Reaction::Continue(ending))
        } else {
            Err(wrong())
        }
    }
}

impl SqlPlus {
    /// `EXIT [SUCCESS | FAILURE | WARNING | n | variable | :bind] [COMMIT | ROLLBACK]`
    pub fn exit_command(&mut self, args: &str) -> Outcome {
        let spec = ExitSpec::parse(&mut Words::new(args), EXIT_USAGE)?;
        self.leave(&spec, 0);
        Ok(())
    }

    /// `WHENEVER SQLERROR {EXIT ... | CONTINUE [COMMIT | ROLLBACK | NONE]}`
    pub fn whenever_sql_error(&mut self, args: &str) -> Outcome {
        self.on_sql_error = Reaction::parse(args, SQL_USAGE)?;
        Ok(())
    }

    /// `WHENEVER OSERROR {EXIT ... | CONTINUE [COMMIT | ROLLBACK | NONE]}`
    pub fn whenever_os_error(&mut self, args: &str) -> Outcome {
        self.on_os_error = Reaction::parse(args, OS_USAGE)?;
        Ok(())
    }

    /// Decides the exit status. The program ends when control is back at the command loop.
    fn leave(&mut self, spec: &ExitSpec, os_code: i32) {
        let code = match &spec.status {
            Status::Number(n) => Ok(*n),
            Status::SqlCode => Ok(i64::from(self.sqlcode)),
            Status::OsCode if os_code != 0 => Ok(i64::from(os_code)),
            Status::OsCode => Err("oscode"),
            Status::Variable(name) => self.define_as_number(name).ok_or(name.as_str()),
            Status::Bind(name) => self.binds.as_number(name).ok_or(name.as_str()),
        };
        let code = code.unwrap_or_else(|name| {
            self.report(Failure::with_usage(sp2!(584, "EXIT variable \"{name}\" was non-numeric"), EXIT_USAGE));
            FAILURE
        });
        let default = if self.settings.exit_commit { Ending::Commit } else { Ending::Rollback };
        // Statuses are as wide as the operating system makes them.
        self.exit = Some(ExitStatus { code: code as i32, ending: spec.ending.unwrap_or(default) });
    }

    /// `ROLLBAC`, which the original accepts as a command of its own.
    pub fn roll_back(&mut self) -> Outcome {
        if self.session.is_none() {
            return Err(sp2!(0, "ERROR:\nORA-24324: service handle not initialized\n\n").into());
        }
        self.execute_sql("rollback")
    }

    pub fn after_sql_error(&mut self, code: u32) {
        self.sqlcode = code;
        let reaction = self.on_sql_error.take();
        self.react(reaction, 0);
    }

    pub fn after_os_error(&mut self, error: &std::io::Error) {
        let reaction = self.on_os_error.take();
        // The original keeps the system's message to itself during a session.
        if reaction != Reaction::default() && self.session.is_none() {
            let text = error.to_string();
            let text = if error.kind() == std::io::ErrorKind::NotFound {
                "No such file or directory"
            } else {
                text.split(" (os error").next().unwrap_or_default()
            };
            self.out.flush();
            eprintln!("O/S Message: {text}");
        }
        self.react(reaction, error.raw_os_error().unwrap_or(0));
    }

    fn react(&mut self, reaction: Reaction, os_code: i32) {
        match reaction {
            Reaction::Continue(None) => {}
            Reaction::Continue(Some(ending)) => {
                let Some(session) = &self.session else { return self.out.mistake(&not_connected()) };
                let (result, text) = match ending {
                    Ending::Commit => (session.connection.commit(), "Commit complete."),
                    Ending::Rollback => (session.connection.rollback(), "Rollback complete."),
                };
                match result {
                    Err(e) => self.show_error(&e, ""),
                    Ok(()) if self.settings.feedback.least > 0 => self.out.notice(text),
                    Ok(()) => {}
                }
            }
            Reaction::Exit { status } => self.leave(&status, os_code),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_statuses() {
        let mut app = SqlPlus::for_tests();
        app.defines.set_text("n", "7");
        app.sqlcode = 942;
        for (args, code, ending) in [
            ("", 0, Ending::Commit),
            (" failure", 1, Ending::Commit),
            (" 12 rollback", 12, Ending::Rollback),
            (" rollback", 0, Ending::Rollback),
            (" n", 7, Ending::Commit),
            (" sql.sqlcode", 942, Ending::Commit),
        ] {
            app.exit = None;
            app.exit_command(args).unwrap();
            assert_eq!(app.exit, Some(ExitStatus { code, ending }), "{args}");
        }
        assert!(app.exit_command("1 foo").is_err());
    }
}
