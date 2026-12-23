//! `CONNECT`, `DISCONNECT` and `PASSWORD`, and what is remembered about the session.
use crate::app::SqlPlus;
use crate::message::{sp2, Failure, Outcome};
use crate::nls::Nls;
use oraclient::{Config, Connection, Error, Privilege};

pub const CONNECT_USAGE: &str = "Usage: CONN[ECT] [{logon|/|proxy} [AS {SYSDBA|SYSOPER|SYSASM}] [edition=value]]\nwhere <logon> ::= <username>[/<password>][@<connect_identifier>]\n      <proxy> ::= <proxyuser>[<username>][/<password>][@<connect_identifier>]";

/// An open connection.
pub struct Session {
    pub connection: Connection,
    pub user: String,
    pub identifier: String,
    pub nls: Nls,
    /// What the server calls itself.
    pub banner: String,
}

impl Session {
    /// The release as in `SHOW RELEASE`: two digits for each part. It comes from the banner, which since 18c has fewer
    /// details than the version that the protocol reports.
    pub fn release(&self) -> String {
        let release = self.banner.split("Release ").nth(1).and_then(|r| r.split(' ').next()).unwrap_or_default();
        let parts: Option<Vec<u32>> = release.split('.').map(|part| part.parse().ok()).collect();
        let parts = parts.filter(|p| p.len() == 5).unwrap_or_else(|| self.connection.server_version().to_vec());
        parts.iter().map(|part| format!("{part:02}")).collect()
    }
}

/// What to connect to, as it was given.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Logon {
    pub user: String,
    pub password: Option<String>,
    pub identifier: Option<String>,
    pub privilege: Option<&'static str>,
    pub edition: Option<String>,
    /// `/`: the operating system or a wallet authenticates.
    pub external: bool,
}

const PRIVILEGES: &[(&str, Privilege)] = &[
    ("SYSDBA", Privilege::Sysdba),
    ("SYSOPER", Privilege::Sysoper),
    ("SYSASM", Privilege::Sysasm),
    ("SYSBACKUP", Privilege::Sysbackup),
    ("SYSDG", Privilege::Sysdg),
    ("SYSKM", Privilege::Syskm),
    ("SYSRAC", Privilege::Sysrac),
];

/// Position of the first of some characters outside of double quotes.
fn position(text: &str, characters: &[char]) -> Option<usize> {
    let mut quoted = false;
    text.char_indices()
        .find(|(_, c)| {
            quoted ^= *c == '"';
            !quoted && characters.contains(c)
        })
        .map(|(i, _)| i)
}

fn invalid() -> Failure {
    Failure::with_usage(sp2!(306, "Invalid option."), CONNECT_USAGE)
}

impl Logon {
    /// Parses `[user[/password]][@identifier] [AS privilege] [EDITION=name]`.
    pub fn parse(text: &str) -> Outcome<Logon> {
        let text = text.trim();
        let end = position(text, &[' ', '\t']).unwrap_or(text.len());
        let (logon, mut options) = (&text[..end], text[end..].split_whitespace());
        let mut parsed = Logon::default();
        let (account, identifier) = match position(logon, &['@']) {
            Some(i) => (&logon[..i], Some(logon[i + 1..].trim_matches('"').to_string())),
            None => (logon, None),
        };
        parsed.identifier = identifier.filter(|i| !i.is_empty());
        let (user, password) = match position(account, &['/']) {
            Some(i) => (&account[..i], Some(&account[i + 1..])),
            None => (account, None),
        };
        if password.is_some_and(|p| position(p, &['/']).is_some()) {
            return Err(invalid());
        }
        parsed.external = user.is_empty() && password == Some("");
        parsed.user = user.to_string();
        parsed.password = password.filter(|p| !p.is_empty()).map(|p| p.trim_matches('"').to_string());
        while let Some(word) = options.next() {
            if word.eq_ignore_ascii_case("as") {
                let name = options.next().ok_or_else(invalid)?;
                parsed.privilege = Some(PRIVILEGES.iter().find(|(p, _)| p.eq_ignore_ascii_case(name)).ok_or_else(invalid)?.0);
            } else if let Some(("edition", name)) =
                word.split_once('=').map(|(k, v)| (k.to_ascii_lowercase(), v)).as_ref().map(|(k, v)| (k.as_str(), *v))
            {
                parsed.edition = Some(name.to_string());
            } else {
                return Err(invalid());
            }
        }
        Ok(parsed)
    }
}

/// The error of a connection without an address: there is no server process to start here.
fn no_local_server() -> Error {
    Error::Net { code: 12560, message: "TNS:protocol adapter error".into() }
}

impl SqlPlus {
    /// `CONNECT [logon] [AS privilege] [EDITION=name]`
    pub fn connect(&mut self, args: &str) -> Outcome {
        let was_connected = self.session.is_some();
        let logon = self.complete_logon(args)?;
        self.end_session();
        match self.open_session(&logon) {
            Ok(()) => {
                if !self.silent {
                    self.out.message("Connected.");
                }
                self.after_connecting();
                self.start_profiles();
                Ok(())
            }
            Err(error) => {
                self.show_error(&error, "");
                if was_connected {
                    self.out.message("Warning: You are no longer connected to ORACLE.");
                }
                Err(Failure::Reported(error))
            }
        }
    }

    /// Asks for what is missing in a logon.
    pub fn complete_logon(&mut self, text: &str) -> Outcome<Logon> {
        let mut logon = Logon::parse(text)?;
        if logon.external {
            return Ok(logon);
        }
        if logon.user.is_empty() {
            let answer = self.ask("Enter user-name: ", false)?;
            self.out.end_command();
            let given = Logon::parse(&answer)?;
            let identifier = given.identifier.clone().or(logon.identifier.take());
            logon = Logon {
                identifier,
                privilege: given.privilege.or(logon.privilege),
                edition: given.edition.clone().or(logon.edition.take()),
                ..given
            };
        }
        if logon.password.is_none() && !logon.external {
            let answer = self.ask("Enter password: ", true)?;
            // The password may be followed by the connect identifier.
            let (password, identifier) = match position(&answer, &['@']) {
                Some(i) if logon.identifier.is_none() => (answer[..i].to_string(), Some(answer[i + 1..].to_string())),
                _ => (answer, None),
            };
            logon.password = Some(password.trim_matches('"').to_string());
            logon.identifier = logon.identifier.or(identifier);
        }
        Ok(logon)
    }

    fn ask(&mut self, prompt: &str, hidden: bool) -> Outcome<String> {
        if !self.silent {
            self.out.prompt(prompt);
        }
        Ok(self.answer(hidden)?.unwrap_or_default())
    }

    /// Settings for a connection. Without an identifier, `SET INSTANCE` and the environment name the database.
    pub fn config(&self, logon: &Logon) -> oraclient::Result<Config> {
        let from_environment = || std::env::var(if cfg!(windows) { "LOCAL" } else { "TWO_TASK" }).ok();
        let address = logon
            .identifier
            .clone()
            .or_else(|| self.settings.instance.clone())
            .or_else(from_environment)
            .ok_or_else(no_local_server)?;
        let mut config = Config::new(&logon.user, logon.password.as_deref().unwrap_or_default(), &address);
        config.privilege =
            PRIVILEGES.iter().find(|(name, _)| Some(*name) == logon.privilege).map_or(Privilege::None, |(_, p)| *p);
        config.edition = logon.edition.clone().or(config.edition);
        config.program = "SQL*Plus".into();
        config.fetch_size = self.settings.arraysize;
        config.statement_cache = self.settings.statement_cache as usize;
        config.prelim = self.settings.preliminary;
        Ok(config)
    }

    /// Opens the session of a logon. There must be none.
    pub fn open_session(&mut self, logon: &Logon) -> oraclient::Result<()> {
        let mut config = self.config(logon)?;
        let mut result = config.connect();
        const EXPIRED: u32 = 28001;
        if let Some(e) = result.as_ref().err().filter(|e| e.code() == Some(EXPIRED)) {
            self.out.message(&format!("ERROR:\n{e}\n\n"));
            self.out.message(&format!("Changing password for {}", logon.user));
            if let Some(new) = self.new_password().unwrap_or(None) {
                config.new_password = Some(new);
                result = config.connect();
            }
        }
        let connection = result?;
        for warning in connection.take_warnings() {
            self.out.message(&format!("ERROR:\n{}\n\n", warning.message.trim_end()));
        }
        self.adopt_connection(connection, logon.identifier.clone().unwrap_or_default());
        Ok(())
    }

    /// Makes a connection the current one.
    pub fn adopt_connection(&mut self, connection: Connection, identifier: String) {
        let user = connection.query_row("select user from dual", &()).ok().flatten().and_then(|r| r.get(0).ok());
        let nls = Nls::read(&connection);
        let user = user.unwrap_or_else(|| connection.config().user.to_uppercase());
        let banner = connection.server_banner().unwrap_or_default();
        self.session = Some(Session { user, nls, banner, connection, identifier });
        self.describe_session();
    }

    /// What every new session needs: server output, the product user profile, and the predefined variables.
    pub fn after_connecting(&mut self) {
        let steps = [SqlPlus::enable_server_output, SqlPlus::load_profile, SqlPlus::prepare_autotrace, |app: &mut SqlPlus| {
            if app.settings.appinfo.on {
                app.register_module(&app.settings.appinfo.text.clone())
            } else {
                Ok(())
            }
        }];
        for step in steps {
            if let Err(f) = step(self) {
                self.report(f);
            }
        }
    }

    /// Sets the variables that describe the session.
    pub fn describe_session(&mut self) {
        let (mut identifier, mut user, mut privilege, mut version) = Default::default();
        if let Some(s) = &self.session {
            identifier = s.identifier.clone();
            user = s.user.clone();
            privilege = PRIVILEGES
                .iter()
                .find(|(_, p)| *p == s.connection.config().privilege)
                .map_or(String::new(), |(name, _)| format!("AS {name}"));
            version = Some((s.banner.clone(), s.release()));
        }
        self.defines.set_text("_CONNECT_IDENTIFIER", identifier);
        self.defines.set_text("_USER", user);
        self.defines.set_text("_PRIVILEGE", privilege);
        match version {
            Some((banner, release)) => {
                self.defines.set_text("_O_VERSION", banner);
                self.defines.set_text("_O_RELEASE", release);
            }
            None => {
                self.defines.remove("_O_VERSION");
                self.defines.remove("_O_RELEASE");
            }
        }
    }

    /// `DISCONNECT`
    pub fn disconnect(&mut self) -> Outcome {
        self.close_session();
        Ok(())
    }

    /// Ends the session, committing its changes, and says so.
    pub fn close_session(&mut self) {
        let Some(text) = self.end_session().filter(|_| !self.silent) else { return };
        if self.out.is_html() {
            self.out.markup(&format!("<pre>\n{}\n</pre>", self.out.escape(&text)));
        } else {
            self.out.message(&text);
        }
    }

    /// Ends the session quietly. The result tells what happened if there was one.
    fn end_session(&mut self) -> Option<String> {
        let session = self.session.take()?;
        let result = session.connection.commit().and_then(|()| session.connection.close());
        let trouble = if result.is_err() { " (with complications)" } else { "" };
        self.disabled.clear();
        self.describe_session();
        Some(format!("Disconnected from {}{trouble}", session.banner))
    }

    /// `PASSWORD [user]`
    pub fn password(&mut self, args: &str) -> Outcome {
        let given = args.trim();
        if given.is_empty() {
            self.connected("PASSWORD")?;
        }
        let own = self.user();
        let user = if given.is_empty() { own.clone() } else { given.to_string() };
        self.out.message(&format!("Changing password for {user}"));
        let old = if user.eq_ignore_ascii_case(&own) {
            self.out.prompt("Old password: ");
            Some(self.answer(true)?.unwrap_or_default())
        } else {
            None
        };
        let Some(new) = self.new_password()? else {
            return Err(Failure::Usage(format!("{}\nPassword unchanged", sp2!(650, "New passwords do not match"))));
        };
        let session = self.connected("PASSWORD")?;
        let result = match old {
            Some(old) => session.connection.change_password(&old, &new),
            None => session.connection.execute(&format!("alter user {user} identified by \"{new}\""), &()).map(|_| ()),
        };
        if let Err(e) = result {
            self.show_error(&e, "");
            self.out.message("Password unchanged");
            return Err(Failure::Reported(e));
        }
        self.out.message("Password changed");
        Ok(())
    }

    /// Asks for a new password twice. `None` if the answers differ.
    fn new_password(&mut self) -> Outcome<Option<String>> {
        self.out.prompt("New password: ");
        let new = self.answer(true)?.unwrap_or_default();
        self.out.prompt("Retype new password: ");
        let again = self.answer(true)?.unwrap_or_default();
        Ok((new == again && !new.is_empty()).then_some(new))
    }

    /// Reads which commands and roles the product user profile takes from the user.
    fn load_profile(&mut self) -> Outcome {
        const QUERY: &str = "SELECT ATTRIBUTE, CHAR_VALUE FROM SYSTEM.PRODUCT_PRIVS WHERE (UPPER('SQL*Plus') LIKE UPPER(PRODUCT)) AND ((USER LIKE USERID) OR (USERID = 'PUBLIC'))";
        self.disabled.clear();
        let Some(s) = &self.session else { return Ok(()) };
        // SYS and privileged connections are not restricted.
        if s.user == "SYS" || s.connection.config().privilege != Privilege::None {
            return Ok(());
        }
        let rows = s.connection.query(QUERY, &()).and_then(|rows| {
            rows.map(|r| r.and_then(|r| Ok((r.get::<String>(0)?, r.get::<Option<String>>(1)?))))
                .collect::<oraclient::Result<Vec<_>>>()
        });
        let Ok(rows) = rows else {
            return Err(Failure::Usage("Error accessing PRODUCT_USER_PROFILE\nWarning:  Product user profile information not loaded!\nYou may need to run PUPBLD.SQL as SYSTEM".into()));
        };
        let mut roles = Vec::new();
        for (attribute, value) in rows {
            let (attribute, value) = (attribute.trim().to_uppercase(), value.unwrap_or_default());
            if attribute == "ROLES" {
                roles.push(value);
            } else if value.trim().eq_ignore_ascii_case("disabled") {
                self.disabled.insert(attribute);
            }
        }
        if !roles.is_empty() {
            self.run_quietly(&format!("SET ROLE ALL EXCEPT {}", roles.join(",")))
                .map_err(|_| Failure::from(sp2!(557, "Error in disabling roles in product user profile.")))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logons() {
        let l = Logon::parse("scott/tiger@//db:1521/x as sysdba edition=e").unwrap();
        assert_eq!(
            (l.user.as_str(), l.password.as_deref(), l.identifier.as_deref()),
            ("scott", Some("tiger"), Some("//db:1521/x"))
        );
        assert_eq!((l.privilege, l.edition.as_deref()), (Some("SYSDBA"), Some("e")));
        let l = Logon::parse("\"a b\"/\"p@/w\"@db").unwrap();
        assert_eq!((l.user.as_str(), l.password.as_deref(), l.identifier.as_deref()), ("\"a b\"", Some("p@/w"), Some("db")));
        assert!(Logon::parse("/").unwrap().external);
        assert_eq!(Logon::parse("me").unwrap().password, None);
        assert_eq!(Logon::parse("a/b as SysBackup").unwrap().privilege, Some("SYSBACKUP"));
        for wrong in ["a/b/c", "a/b as foo", "a/b foo", "a as"] {
            assert!(Logon::parse(wrong).is_err(), "{wrong}");
        }
    }
}
