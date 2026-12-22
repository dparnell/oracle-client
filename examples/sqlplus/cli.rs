//! The command line.
use crate::app::{SqlPlus, RELEASE};
use crate::exit::{Ending, ExitStatus};
use crate::input::find_script;
use crate::lexer::Words;
use crate::message::{sp2, Failure, Outcome};
use crate::session::Logon;
use crate::settings::{compatibility_version, is_supported_version, Markup};
use std::path::Path;

const MARKUP_USAGE: &str = "Usage: [-M[ARKUP] \"HTML [ON|OFF] [HEAD text] [BODY text]\n  \
     [TABLE text] [ENTMAP {ON|OFF}] [SPOOL {ON|OFF}] [PRE[FORMAT] {ON|OFF}]\"";

const USAGE: &str = include_str!("usage.txt");

/// What the arguments ask for.
#[derive(Debug, Default)]
pub struct Arguments {
    pub action: Action,
    pub silent: bool,
    /// Logs on only once instead of asking again.
    pub once: bool,
    pub restriction: u8,
    pub compatibility: Option<[u32; 3]>,
    pub markup: Option<Markup>,
    pub preliminary: bool,
    pub logon: Connect,
    /// The first script with its arguments.
    pub script: Vec<String>,
}

#[derive(Debug, Default, PartialEq)]
pub enum Action {
    #[default]
    Run,
    Usage,
    Version,
}

#[derive(Debug, Default, PartialEq)]
pub enum Connect {
    /// Asks for the user name.
    #[default]
    Ask,
    No,
    As(String),
}

impl Arguments {
    /// Parses the arguments. An error text comes before the usage note.
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Arguments, String> {
        let mut parsed = Arguments::default();
        let mut args = args.into_iter().peekable();
        let is = |a: &str, short: &str, long: &str| a.eq_ignore_ascii_case(short) || a.eq_ignore_ascii_case(long);
        while let Some(a) = args.next_if(|a| a.starts_with('-') && a.len() > 1) {
            let mut value = || args.next().unwrap_or_default();
            if is(&a, "-h", "-help") {
                parsed.action = Action::Usage;
                return Ok(parsed);
            } else if is(&a, "-v", "-version") {
                parsed.action = Action::Version;
                return Ok(parsed);
            } else if is(&a, "-s", "-silent") {
                parsed.silent = true;
            } else if is(&a, "-l", "-logon") {
                parsed.once = true;
            } else if is(&a, "-prelim", "-prelim") {
                parsed.preliminary = true;
            } else if is(&a, "-r", "-restrict") {
                parsed.restriction = value().parse().ok().filter(|n| (1..=3).contains(n)).ok_or("")?;
            } else if is(&a, "-c", "-compatibility") {
                let version = compatibility_version(&value()).filter(|v| is_supported_version(*v));
                parsed.compatibility =
                    Some(version.ok_or_else(|| sp2!(752, "Usage: -C[OMPATIBILITY] version.release.[update]").to_string())?);
            } else if is(&a, "-m", "-markup") {
                let text = value();
                let mut markup = Markup::default();
                markup.parse(&mut Words::lenient(&text), MARKUP_USAGE).map_err(|failure| match failure {
                    Failure::Command(m) => m.to_string(),
                    _ => MARKUP_USAGE.to_string(),
                })?;
                parsed.markup = Some(markup);
            } else {
                return Err(String::new());
            }
        }
        if args.peek().is_some_and(|a| a.eq_ignore_ascii_case("/nolog")) {
            args.next();
            parsed.logon = Connect::No;
            if args.peek().is_some_and(|a| !a.starts_with('@')) {
                return Err(String::new());
            }
        } else if let Some(mut logon) = args.next_if(|a| !a.starts_with('@')) {
            while let Some(a) = args.next_if(|a| !a.starts_with('@')) {
                logon = logon + " " + &a;
            }
            Logon::parse(&logon).map_err(|_| String::new())?;
            parsed.logon = Connect::As(logon);
        }
        if let Some(name) = args.next() {
            // The name may be separated from the sign.
            let name = name.strip_prefix('@').unwrap_or(&name).to_string();
            parsed.script = if name.is_empty() { Vec::new() } else { vec![name] };
            parsed.script.extend(args);
        }
        Ok(parsed)
    }
}

/// The first lines of the program.
pub fn banner(with_date: bool) -> String {
    let date = if with_date { crate::timing::today(" on %a %b %-d %H:%M:%S %Y") } else { String::new() };
    format!("\nSQL*Plus: Release {RELEASE} Production{date}\n")
}

pub fn copyright() -> &'static str {
    "Copyright (c) 1982, 2013, Oracle.  All rights reserved.\n"
}

pub fn usage() -> String {
    format!("{}\n{}\n{USAGE}", banner(false), copyright())
}

impl SqlPlus {
    /// Runs the program as the command line says, and returns its exit status.
    pub fn main(&mut self, arguments: Arguments) -> i32 {
        self.interrupt.install();
        self.silent = arguments.silent;
        self.restriction = arguments.restriction;
        self.settings.preliminary = arguments.preliminary;
        if let Some(v) = arguments.compatibility {
            self.settings.sqlplus_compatibility = v;
        }
        let document = arguments.markup.as_ref().is_some_and(|m| m.html);
        if let Some(markup) = arguments.markup {
            self.settings.markup = markup;
            self.out.adopt(&self.settings);
        }
        let greeting = if self.silent { String::new() } else { format!("{}\n{}", banner(true), copyright()) };
        if document {
            let start = self.html_start();
            self.out.markup(&format!("{start}\n"));
            if !greeting.is_empty() {
                self.out.markup(&format!("<pre>\n{greeting}\n</pre>"));
            }
        } else if !greeting.is_empty() {
            self.out.message(&greeting);
        }
        if !self.log_on(&arguments.logon, arguments.once) {
            return 1;
        }
        if let Some((name, rest)) = arguments.script.split_first() {
            if let Err(f) = self.run_script(name, rest, false) {
                self.report(f);
            }
        }
        self.start_profiles();
        self.run();
        let status = self.finish();
        if document {
            self.out.markup("</body>\n</html>");
            self.out.flush();
        }
        status
    }

    /// Starts the site's and the user's profile, which run before anything else.
    pub fn start_profiles(&mut self) {
        let site = std::env::var_os("ORACLE_HOME").map(|home| Path::new(&home).join("sqlplus").join("admin").join("glogin.sql"));
        let profiles = [("login.sql", find_script("login.sql", None)), ("glogin.sql", site.filter(|p| p.is_file()))];
        // The script started last runs first.
        for (name, path) in profiles {
            if let Some(error) = path.and_then(|p| self.input.push_script(p, name).err()) {
                self.report(Failure::System { message: sp2!(310, "unable to open file \"{name}\""), error });
            }
        }
    }

    /// Connects at the start. The result is false if the program is to give up.
    fn log_on(&mut self, logon: &Connect, once: bool) -> bool {
        const ATTEMPTS: u32 = 3;
        let mut given = match logon {
            Connect::No => return true,
            Connect::Ask => String::new(),
            Connect::As(text) => text.clone(),
        };
        for attempt in 1..=if once { 1 } else { ATTEMPTS } {
            let outcome: Outcome = self.complete_logon(&given).and_then(|l| {
                self.open_session(&l).map_err(|e| {
                    self.show_error(&e, "");
                    Failure::Reported(e)
                })
            });
            match outcome {
                Ok(()) => {
                    if let (false, Some(s)) = (self.silent, &self.session) {
                        let banner = s.banner.clone();
                        self.out.message(&format!("\nConnected to:\n{banner}\n"));
                    }
                    self.after_connecting();
                    return true;
                }
                Err(Failure::Reported(_)) => {}
                Err(f) => self.report(f),
            }
            if attempt == ATTEMPTS {
                self.out
                    .message(&sp2!(157, "unable to CONNECT to ORACLE after {ATTEMPTS} attempts, exiting SQL*Plus").to_string());
            }
            // The next attempt asks for everything.
            given.clear();
        }
        if once {
            self.out.message(&sp2!(751, "Unable to connect to Oracle.  Exiting SQL*Plus").to_string());
        }
        self.out.flush();
        false
    }

    /// Ends the session and the output.
    fn finish(&mut self) -> i32 {
        let default = if self.settings.exit_commit { Ending::Commit } else { Ending::Rollback };
        let status = self.exit.unwrap_or(ExitStatus { code: 0, ending: default });
        if let (Ending::Rollback, Some(s)) = (status.ending, &self.session) {
            // The session ends in any case.
            let _ = s.connection.rollback();
        }
        self.out.set_visible(true);
        self.close_session();
        self.out.stop_spool();
        self.out.flush();
        status.code
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Arguments, String> {
        Arguments::parse(line.split_whitespace().map(str::to_string))
    }

    #[test]
    fn command_lines() {
        let a = parse("-s -L -R 2 -C 10.2 scott/tiger@db as sysdba @run a b").unwrap();
        assert!(a.silent && a.once);
        assert_eq!((a.restriction, a.compatibility), (2, Some([10, 2, 0])));
        assert_eq!(a.logon, Connect::As("scott/tiger@db as sysdba".into()));
        assert_eq!(a.script, ["run", "a", "b"]);
        assert_eq!(parse("/nolog").unwrap().logon, Connect::No);
        assert_eq!(parse("-H").unwrap().action, Action::Usage);
        assert!(parse("-R 4").is_err() && parse("a/b/c").is_err() && parse("-C 99 /nolog").unwrap_err().contains("0752"));
    }
}
