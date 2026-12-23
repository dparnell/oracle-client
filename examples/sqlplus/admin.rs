//! Commands for database administrators: `STARTUP`, `SHUTDOWN`, `ARCHIVE LOG`, `RECOVER` and `ORADEBUG`.
use crate::app::SqlPlus;
use crate::lexer::{lookup, Keyword, Words};
use crate::message::{sp2, Failure, Outcome};
use crate::prompts::single_option;
use oraclient::admin::{Shutdown, Startup, StartupLevel};
use oraclient::{Connection, Error, Privilege};

/// What `STARTUP` is to do.
#[derive(Debug, Clone, PartialEq, Eq)]
struct StartupOptions {
    how: Startup,
    level: StartupLevel,
    /// `ALTER DATABASE OPEN` with its options.
    open: &'static str,
    database: String,
    quiet: bool,
}

#[derive(Clone, Copy)]
enum StartupWord {
    Force,
    Restrict,
    Quiet,
    ParameterFile,
    Level(StartupLevel),
    Open(&'static str),
    Read,
    Ignored,
}

const STARTUP_WORDS: &[(Keyword, StartupWord)] = &[
    (Keyword("force", 0), StartupWord::Force),
    (Keyword("restrict", 0), StartupWord::Restrict),
    (Keyword("quiet", 0), StartupWord::Quiet),
    (Keyword("pfile", 0), StartupWord::ParameterFile),
    (Keyword("nomount", 0), StartupWord::Level(StartupLevel::Instance)),
    (Keyword("mount", 0), StartupWord::Level(StartupLevel::Mount)),
    (Keyword("open", 0), StartupWord::Level(StartupLevel::Open)),
    (Keyword("migrate", 0), StartupWord::Open("ALTER DATABASE OPEN MIGRATE")),
    (Keyword("upgrade", 0), StartupWord::Open("ALTER DATABASE OPEN UPGRADE")),
    (Keyword("downgrade", 0), StartupWord::Open("ALTER DATABASE OPEN DOWNGRADE")),
    (Keyword("read", 0), StartupWord::Read),
    (Keyword("exclusive", 0), StartupWord::Ignored),
    (Keyword("parallel", 0), StartupWord::Ignored),
    (Keyword("shared", 0), StartupWord::Ignored),
    (Keyword("retry", 0), StartupWord::Ignored),
    (Keyword("recover", 0), StartupWord::Ignored),
];

fn wrong_startup() -> Failure {
    sp2!(714, "invalid combination of STARTUP options").into()
}

impl StartupOptions {
    fn parse(args: &str) -> Outcome<StartupOptions> {
        let mut options = StartupOptions {
            how: Startup::Normal,
            level: StartupLevel::Open,
            open: "ALTER DATABASE OPEN",
            database: String::new(),
            quiet: false,
        };
        let mut level_given = false;
        let text = args.replace('=', " = ");
        let mut words = Words::new(&text);
        while let Some(w) = words.next()? {
            match lookup(STARTUP_WORDS, &w.text) {
                Some(StartupWord::Force) => options.how = Startup::Force,
                Some(StartupWord::Restrict) => options.how = Startup::Restrict,
                Some(StartupWord::Quiet) => options.quiet = true,
                Some(StartupWord::ParameterFile) => {
                    return Err(sp2!(0, "PFILE is not supported: the server reads its own parameter file").into())
                }
                Some(StartupWord::Level(level)) if !level_given => {
                    options.level = level;
                    level_given = true;
                }
                Some(StartupWord::Open(sql)) => options.open = sql,
                Some(StartupWord::Read) => {
                    let word = words.next()?.ok_or_else(wrong_startup)?;
                    if word.is(Keyword("only", 0)) {
                        options.open = "ALTER DATABASE OPEN READ ONLY";
                    } else if !word.is(Keyword("write", 0)) {
                        return Err(wrong_startup());
                    }
                }
                Some(StartupWord::Ignored) => {}
                // The name of the database follows MOUNT or OPEN.
                None if level_given && options.level > StartupLevel::Instance && options.database.is_empty() => {
                    options.database = w.text
                }
                _ => return Err(wrong_startup()),
            }
        }
        Ok(options)
    }
}

/// The error of commands for administrators without a connection.
fn no_connection() -> Failure {
    sp2!(0, "ORA-12560: TNS:protocol adapter error").into()
}

/// Prints an error as these commands do, without a heading.
fn plain(e: Error) -> Failure {
    sp2!(0, "{e}").into()
}

impl SqlPlus {
    /// The connection, if it was made with an administrator's privilege.
    fn administrator(&self) -> Outcome<Connection> {
        let s = self.session.as_ref().ok_or_else(no_connection)?;
        if s.connection.config().privilege == Privilege::None {
            return Err(sp2!(0, "ORA-01031: insufficient privileges").into());
        }
        Ok(s.connection.clone())
    }

    /// `STARTUP [FORCE] [RESTRICT] [QUIET] [MOUNT | OPEN [open options] [database] | NOMOUNT]`
    pub fn startup(&mut self, args: &str) -> Outcome {
        if self.startup_pluggable(args)? {
            return Ok(());
        }
        let options = StartupOptions::parse(args)?;
        let c = self.administrator()?;
        c.startup_instance(options.how).map_err(plain)?;
        self.out.message("ORACLE instance started.\n");
        // The connection to the idle instance is of no further use.
        let (config, identifier) = (c.config().clone(), self.session.as_ref().map(|s| s.identifier.clone()).unwrap_or_default());
        let config = oraclient::Config { prelim: false, ..config };
        let c = config.connect().map_err(plain)?;
        self.adopt_connection(c.clone(), identifier);
        if !options.quiet {
            self.show_sga()?;
        }
        if options.level >= StartupLevel::Mount {
            c.execute(&format!("ALTER DATABASE {} MOUNT", options.database), &()).map_err(plain)?;
            self.out.message("Database mounted.");
        }
        if options.level == StartupLevel::Open {
            c.execute(options.open, &()).map_err(plain)?;
            self.out.message("Database opened.");
        }
        self.after_connecting();
        Ok(())
    }

    /// `SHUTDOWN [ABORT | IMMEDIATE | NORMAL | TRANSACTIONAL [LOCAL]]`
    pub fn shutdown(&mut self, args: &str) -> Outcome {
        const MODES: &[(Keyword, Shutdown)] = &[
            (Keyword("abort", 0), Shutdown::Abort),
            (Keyword("immediate", 0), Shutdown::Immediate),
            (Keyword("normal", 0), Shutdown::Normal),
            (Keyword("transactional", 0), Shutdown::Transactional),
        ];
        let mut words = Words::new(args);
        let mut how = match words.next()? {
            Some(w) => lookup(MODES, &w.text).ok_or_else(|| sp2!(717, "illegal SHUTDOWN option"))?,
            None => Shutdown::Normal,
        };
        if how == Shutdown::Transactional && words.accept(Keyword("local", 0)) {
            how = Shutdown::TransactionalLocal;
        }
        if !words.is_empty() {
            return Err(sp2!(717, "illegal SHUTDOWN option").into());
        }
        if self.shutdown_pluggable(how)? {
            return Ok(());
        }
        let c = self.administrator()?;
        c.shutdown_instance(how).map_err(plain)?;
        if how != Shutdown::Abort {
            const NOT_OPEN: &[u32] = &[1109, 1507];
            for (sql, done) in
                [("ALTER DATABASE CLOSE NORMAL", "Database closed."), ("ALTER DATABASE DISMOUNT", "Database dismounted.")]
            {
                match c.execute(sql, &()) {
                    Ok(_) => self.out.message(done),
                    // It was not that far up.
                    Err(e) if e.code().is_some_and(|code| NOT_OPEN.contains(&code)) => self.out.message(&format!("{e}\n\n")),
                    Err(e) => return Err(plain(e)),
                }
            }
            c.shutdown_instance(Shutdown::Final).map_err(plain)?;
        }
        self.out.message("ORACLE instance shut down.");
        Ok(())
    }

    /// `ARCHIVE LOG LIST`. The other options belong to releases before 11.
    pub fn archive_log(&mut self, args: &str) -> Outcome {
        const WORDS: &[(Keyword, bool)] = &[
            (Keyword("list", 0), true),
            (Keyword("start", 0), false),
            (Keyword("stop", 0), false),
            (Keyword("next", 0), false),
            (Keyword("all", 0), false),
        ];
        if args.trim().is_empty() {
            return Err(sp2!(716, "invalid combination of ARCHIVE LOG options").into());
        }
        let list = single_option(WORDS, args)?.ok_or_else(|| sp2!(718, "illegal ARCHIVE LOG option"))?;
        let Some(s) = &self.session else { return Err(sp2!(0, "ORA-03114: not connected to ORACLE").into()) };
        let c = s.connection.clone();
        if !list {
            let what = args.trim().to_uppercase();
            c.execute(&format!("ALTER SYSTEM ARCHIVE LOG {what}"), &()).map_err(plain)?;
            self.out.message("Statement processed.");
            return Ok(());
        }
        // The views could be read with fewer privileges, but the command needs those of an administrator.
        if c.config().privilege == Privilege::None {
            return Err(sp2!(0, "ORA-01031: insufficient privileges").into());
        }
        let query =
            |sql: &str| -> Outcome<Option<String>> { Ok(c.query_row(sql, &()).map_err(plain)?.and_then(|r| r.get(0).ok())) };
        let archiving = query("select log_mode from v$database")?.as_deref() == Some("ARCHIVELOG");
        let automatic = query("select archiver from v$instance")?.as_deref() == Some("STARTED");
        let destination =
            query("select destination from v$archive_dest where status = 'VALID' and rownum = 1")?.unwrap_or_default();
        let oldest = query("select to_char(min(sequence#)) from v$log")?.unwrap_or_default();
        let current = query("select to_char(max(sequence#)) from v$log where status = 'CURRENT'")?.unwrap_or_default();
        self.out.message(&format!("Database log mode              {}Archive Mode", if archiving { "" } else { "No " }));
        self.out.message(&format!("Automatic archival             {}", if automatic { "Enabled" } else { "Disabled" }));
        self.out.message(&format!("Archive destination            {destination}"));
        self.out.message(&format!("Oldest online log sequence     {oldest}"));
        if archiving {
            let next =
                query("select to_char(min(sequence#)) from v$log where archived = 'NO'")?.unwrap_or_else(|| current.clone());
            self.out.message(&format!("Next log sequence to archive   {next}"));
        }
        self.out.message(&format!("Current log sequence           {current}"));
        Ok(())
    }

    /// `RECOVER [options]`: media recovery with `ALTER DATABASE RECOVER`, asking for the logs it needs.
    pub fn recover(&mut self, args: &str) -> Outcome {
        const LOG_NEEDED: u32 = 279;
        const NEXT_SUGGESTED: u32 = 280;
        const NOT_READ: u32 = 278;
        let Some(s) = &self.session else {
            return Err(Failure::Usage(format!("{}\nMedia recovery complete.", crate::message::not_connected())));
        };
        let c = s.connection.clone();
        let mut sql = format!("ALTER DATABASE RECOVER {}", args.trim());
        let mut automatic = self.settings.autorecovery;
        loop {
            match c.execute(&sql, &()) {
                Ok(_) if sql.ends_with("CANCEL") => {
                    self.out.message("Media recovery cancelled.");
                    return Ok(());
                }
                Ok(_) => {
                    self.out.message("Media recovery complete.");
                    return Ok(());
                }
                Err(e) if matches!(e.code(), Some(LOG_NEEDED | NEXT_SUGGESTED | NOT_READ)) => {
                    self.out.message(&e.to_string());
                    if !automatic {
                        self.out.message("\n\nSpecify log: {<RET>=suggested | filename | AUTO | CANCEL}");
                    }
                    let answer = if automatic { String::new() } else { self.answer(false)?.unwrap_or_else(|| "cancel".into()) };
                    sql = match answer.trim() {
                        "" => "ALTER DATABASE RECOVER CONTINUE DEFAULT".into(),
                        a if a.eq_ignore_ascii_case("cancel") => "ALTER DATABASE RECOVER CANCEL".into(),
                        a if a.eq_ignore_ascii_case("auto") => {
                            automatic = true;
                            "ALTER DATABASE RECOVER CONTINUE DEFAULT".into()
                        }
                        file => format!("ALTER DATABASE RECOVER LOGFILE '{}'", file.replace('\'', "''")),
                    };
                    if !sql.ends_with("CANCEL") {
                        self.out.message("Log applied.");
                    }
                }
                Err(e) => return Err(plain(e)),
            }
        }
    }

    /// `ORADEBUG`: commands to the server's debugger, which this client cannot pass on.
    pub fn oradebug(&mut self, args: &str) -> Outcome {
        if args.trim().is_empty() {
            return Ok(());
        }
        if self.session.is_none() {
            return Err(Failure::Usage(format!(
                "ORA-01041: internal error. hostdef extension doesn't exist\n{}",
                crate::message::not_connected()
            )));
        }
        Err(sp2!(332, "The oradebug command is not available").into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_options() {
        let o = StartupOptions::parse("force open read only orcl quiet").unwrap();
        assert_eq!(
            (o.how, o.level, o.open, o.database.as_str(), o.quiet),
            (Startup::Force, StartupLevel::Open, "ALTER DATABASE OPEN READ ONLY", "orcl", true)
        );
        assert_eq!(StartupOptions::parse("nomount").unwrap().level, StartupLevel::Instance);
        for wrong in ["foo", "mount open x y", "open read", "nomount orcl"] {
            assert!(StartupOptions::parse(wrong).is_err(), "{wrong}");
        }
    }
}
