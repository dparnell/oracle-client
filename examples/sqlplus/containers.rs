//! Pluggable databases: `SHOW PDBS` and the like, and `STARTUP` and `SHUTDOWN` for a single one.
use crate::app::SqlPlus;
use crate::lexer::Keyword;
use crate::message::{sp2, Failure, Message, Outcome};
use crate::session::Session;
use oraclient::admin::Shutdown;
use oraclient::{Connection, Error, Privilege};

/// What a session is connected to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    /// A database without containers, or one that is not open.
    Database,
    /// The root of a container database or of an application.
    Root,
    Pluggable,
}

impl Container {
    pub fn of(connection: &Connection) -> Container {
        const SQL: &str = "SELECT SYS_CONTEXT('USERENV','CDB_NAME'), SYS_CONTEXT('USERENV','CON_NAME'), \
             SYS_CONTEXT('USERENV','IS_APPLICATION_ROOT') FROM SYS.DUAL";
        if !has_containers(connection) {
            return Container::Database;
        }
        let names = connection
            .query_row(SQL, &())
            .ok()
            .flatten()
            .and_then(|row| Some((row.get(0).ok()?, row.get(1).ok()?, row.get(2).ok()?)));
        match names {
            None | Some((None::<String>, ..)) => Container::Database,
            Some((_, name, application_root)) => {
                let is = |value: Option<String>, text| value.as_deref() == Some(text);
                if is(name, "CDB$ROOT") || is(application_root, "YES") {
                    Container::Root
                } else {
                    Container::Pluggable
                }
            }
        }
    }
}

/// Containers came with 12.1.
fn has_containers(connection: &Connection) -> bool {
    connection.server_version()[0] >= 12
}

/// How `STARTUP` opens a pluggable database.
#[derive(Debug, Default, PartialEq, Eq)]
struct Opening<'a> {
    /// Empty for the one that the session is connected to.
    name: &'a str,
    /// Closes it first.
    force: bool,
    restrict: bool,
    /// `UPGRADE`, `DOWNGRADE`, `READ ONLY` or `READ WRITE`
    mode: Option<&'static str>,
}

fn invalid() -> Failure {
    sp2!(1546, "Invalid option(s) for Pluggable database.").into()
}

impl<'a> Opening<'a> {
    /// Reads `[FORCE] [RESTRICT] [UPGRADE | DOWNGRADE | OPEN [READ ONLY | READ WRITE]]`.
    fn parse(name: &'a str, options: &[&str]) -> Outcome<Opening<'a>> {
        let mut opening = Opening { name, ..Opening::default() };
        let mut open = false;
        let mut words = options.iter().copied();
        while let Some(word) = words.next() {
            let is = |name| Keyword(name, 0).matches(word);
            let once = if is("force") {
                !std::mem::replace(&mut opening.force, true)
            } else if is("restrict") {
                !std::mem::replace(&mut opening.restrict, true)
            } else if is("upgrade") {
                !open && opening.mode.replace("UPGRADE").is_none()
            } else if is("downgrade") {
                !open && opening.mode.replace("DOWNGRADE").is_none()
            } else if is("open") {
                opening.mode.is_none() && !std::mem::replace(&mut open, true)
            } else if is("read") && open {
                let mode = match words.next() {
                    Some(w) if Keyword("only", 0).matches(w) => "READ ONLY",
                    Some(w) if Keyword("write", 0).matches(w) => "READ WRITE",
                    _ => return Err(invalid()),
                };
                opening.mode.replace(mode).is_none()
            } else {
                false
            };
            if !once {
                return Err(invalid());
            }
        }
        Ok(opening)
    }

    fn statement(&self, action: &str) -> String {
        let words = ["ALTER PLUGGABLE DATABASE", self.name, action];
        words.into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
    }

    fn open_statement(&self) -> String {
        let restricted = if self.restrict { " RESTRICTED" } else { "" };
        self.statement(&format!("OPEN{}{restricted}", self.mode.map(|m| format!(" {m}")).unwrap_or_default()))
    }

    fn execute(&self, connection: &Connection) -> Result<(), Error> {
        if self.force {
            // It may be closed already.
            let _ = connection.execute(&self.statement("CLOSE IMMEDIATE"), &());
        }
        connection.execute(&self.open_statement(), &()).map(drop)
    }
}

/// Prints an error as commands for administrators do, without a heading.
fn plain(e: Error) -> Failure {
    sp2!(0, "{e}").into()
}

impl SqlPlus {
    /// `STARTUP PLUGGABLE DATABASE name [options]`, or `STARTUP [options]` within a pluggable database. The result is
    /// false if the command concerns the whole instance.
    pub fn startup_pluggable(&mut self, args: &str) -> Outcome<bool> {
        let words: Vec<&str> = args.split_whitespace().collect();
        let names_one = words.first().is_some_and(|w| Keyword("pluggable", 0).matches(w));
        let Some(s) = &self.session else {
            return if names_one { Err(sp2!(640, "Not connected").into()) } else { Ok(false) };
        };
        let container = Container::of(&s.connection);
        let opening = match (words.as_slice(), container) {
            ([_, database, name, options @ ..], Container::Root) if names_one && Keyword("database", 0).matches(database) => {
                Opening::parse(name, options)?
            }
            (options, Container::Pluggable) if !names_one => Opening::parse("", options)?,
            _ if names_one => return Err(invalid()),
            _ => return Ok(false),
        };
        opening.execute(&s.connection).map_err(plain)?;
        self.out.message("Pluggable Database opened.");
        Ok(true)
    }

    /// `SHUTDOWN` within a pluggable database, which closes only that. The result is false elsewhere.
    pub fn shutdown_pluggable(&mut self, how: Shutdown) -> Outcome<bool> {
        let Some(s) = self.session.as_ref().filter(|s| Container::of(&s.connection) == Container::Pluggable) else {
            return Ok(false);
        };
        let action = match how {
            Shutdown::Abort => "CLOSE ABORT",
            Shutdown::Immediate => "CLOSE IMMEDIATE",
            _ => "CLOSE",
        };
        s.connection.execute(&Opening::default().statement(action), &()).map_err(plain)?;
        self.out.message("Pluggable Database closed.");
        Ok(true)
    }

    /// `SHOW CON_NAME`
    pub fn show_container_name(&mut self) -> Outcome<String> {
        self.check_containers("SHOW CONTAINER")?;
        self.show_query("select sys_context('USERENV', 'CON_NAME') NAME_COL_PLUS_PDB_CONTAINER from sys.dual", &())?;
        Ok(String::new())
    }

    /// `SHOW CON_ID`
    pub fn show_container_id(&mut self) -> Outcome<String> {
        self.check_containers("SHOW CONTAINER")?;
        self.show_query("select DECODE(sys_context('USERENV', 'CON_ID'),NULL,'Null', sys_context('USERENV', 'CON_ID')) NAME_COL_PLUS_PDB_CONTAINERID from sys.dual", &())?;
        Ok(String::new())
    }

    /// `SHOW PDBS`
    pub fn show_pluggable_databases(&mut self) -> Outcome<String> {
        self.show_databases(
            "SHOW PDBS",
            "SELECT CON_ID NAME_COL_PLUS_PDB_CON_ID, NAME NAME_COL_PLUS_PDB_NAME, OPEN_MODE NAME_COL_PLUS_PDB_OPEN_MODE, \
             RESTRICTED NAME_COL_PLUS_PDB_RESTRICTED from V$PDBS",
        )
    }

    /// `SHOW PDBDETAILS`
    pub fn show_pluggable_database_details(&mut self) -> Outcome<String> {
        self.show_databases(
            "SHOW PDBDETAILS",
            "SELECT CON_ID NAME_COL_PDBD_CON_ID, APPLICATION_ROOT_CON_ID NAME_COL_PDB_APP_ROOT_CON_ID, \
             NAME NAME_COL_PDBD_NAME, APPLICATION_ROOT NAME_COL_PDB_APP_ROOT, APPLICATION_PDB NAME_COL_PDB_APP_PDB, \
             APPLICATION_SEED NAME_COL_PDB_APP_SEED, APPLICATION_ROOT_CLONE NAME_COL_PDB_APP_ROOT_CLONE, \
             PROXY_PDB NAME_COL_PDB_PROXY_PDB, OPEN_MODE NAME_COL_PLUS_PDB_OPEN_MODE, \
             RESTRICTED NAME_COL_PDBD_RESTRICTED from V$PDBS",
        )
    }

    /// Lists the pluggable databases, which only administrators may do.
    fn show_databases(&mut self, command: &str, sql: &str) -> Outcome<String> {
        let session = self.check_containers(command)?;
        if session.connection.config().privilege == Privilege::None {
            return Err(sp2!(382, "The {command} command is not available").into());
        }
        self.show_query(sql, &())?;
        Ok(String::new())
    }

    /// `SHOW CLOUD_IDENTITY`: the names that a database in Oracle's cloud has there.
    pub fn show_cloud_identity(&mut self) -> Outcome<String> {
        const SQL: &str = "SELECT CLOUD_IDENTITY NAME_COL_PDB_CLOUD_IDENTITY FROM V$PDBS \
             WHERE NAME = SYS_CONTEXT('USERENV', 'CON_NAME') AND CLOUD_IDENTITY IS NOT NULL";
        let unavailable = || -> Message { sp2!(1562, "Oracle Cloud Identity information is not available.") };
        let connection = self.check_containers("SHOW CLOUD_IDENTITY")?.connection.clone();
        match connection.query_row(SQL, &()) {
            Ok(Some(_)) => {
                self.show_query(SQL, &())?;
                Ok(String::new())
            }
            Ok(None) => Err(unavailable().into()),
            Err(error) => {
                self.show_error(&error, "");
                self.show_sql_id();
                Err(unavailable().into())
            }
        }
    }

    fn check_containers(&mut self, command: &str) -> Outcome<&Session> {
        let session = &*self.connected(command)?;
        if !has_containers(&session.connection) {
            return Err(sp2!(614, "Server version too low for this feature").into());
        }
        Ok(session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opening(options: &str) -> Outcome<String> {
        Opening::parse("p", &options.split_whitespace().collect::<Vec<_>>()).map(|o| o.open_statement())
    }

    #[test]
    fn startup_options() {
        for (options, sql) in [
            ("", "ALTER PLUGGABLE DATABASE p OPEN"),
            ("force open", "ALTER PLUGGABLE DATABASE p OPEN"),
            ("OPEN READ ONLY RESTRICT", "ALTER PLUGGABLE DATABASE p OPEN READ ONLY RESTRICTED"),
            ("restrict open read write", "ALTER PLUGGABLE DATABASE p OPEN READ WRITE RESTRICTED"),
            ("open read write", "ALTER PLUGGABLE DATABASE p OPEN READ WRITE"),
            ("upgrade", "ALTER PLUGGABLE DATABASE p OPEN UPGRADE"),
        ] {
            assert_eq!(opening(options).unwrap(), sql, "{options}");
        }
        for wrong in
            ["mount", "force force", "read only", "open read", "open upgrade", "upgrade downgrade", "open read only read only"]
        {
            assert!(matches!(opening(wrong), Err(Failure::Command(m)) if m.code == 1546), "{wrong}");
        }
        assert_eq!(Opening::default().statement("CLOSE"), "ALTER PLUGGABLE DATABASE CLOSE");
    }

    #[test]
    fn commands_without_a_connection() {
        let mut app = SqlPlus::for_tests();
        assert!(matches!(app.startup_pluggable("pluggable database x"), Err(Failure::Command(m)) if m.code == 640));
        assert!(!app.startup_pluggable("mount").unwrap());
        assert!(!app.shutdown_pluggable(Shutdown::Immediate).unwrap());
    }
}
