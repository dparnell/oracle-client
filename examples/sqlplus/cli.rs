//! The command line.
use crate::app::{SqlPlus, RELEASE};
use crate::exit::{Ending, ExitStatus};
use crate::input::find_script;
use crate::lexer::Words;
use crate::message::{sp2, Failure, Message, Outcome};
use crate::output::Output;
use crate::session::Logon;
use crate::settings::{compatibility_version, is_supported_version, Markup, MarkupUsage, Scope};
use crate::timing::local_time;
use std::path::Path;

const MARKUP_USAGE: MarkupUsage = MarkupUsage {
    html: "Usage: [-M[ARKUP] \"HTML [ON|OFF] [HEAD text] [BODY text]\n  \
     [TABLE text] [ENTMAP {ON|OFF}] [SPOOL {ON|OFF}] [PRE[FORMAT] {ON|OFF}]\"",
    csv: "Usage: [-M[ARKUP] \"[HTML html_options|CSV csv_options]\n  See SQL*Plus User's Guide for detailed HTML and CSV options.\n\"",
};

/// Each line is a message, together with the next line if it ends with a backslash. `~` is an empty message, which is
/// visible only in HTML.
const USAGE: &str = include_str!("usage.txt");

/// The command line was wrong. What was wrong has been printed, but not the usage note.
#[derive(Debug)]
pub struct Mistake;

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
    /// Starts with settings that are faster.
    pub fast: bool,
    /// Does not tell when the user logged on the last time.
    pub no_login_time: bool,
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
    /// `/NOLOG` with something after it that is no script.
    Wrong,
    As(String),
}

impl Arguments {
    /// Parses the arguments. `out` takes over the markup.
    pub fn parse(args: impl IntoIterator<Item = String>, out: &mut Output) -> Result<Arguments, Mistake> {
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
            } else if is(&a, "-f", "-fast") {
                parsed.fast = true;
            } else if is(&a, "-nologintime", "-nologintime") {
                parsed.no_login_time = true;
            } else if is(&a, "-prelim", "-prelim") {
                parsed.preliminary = true;
            } else if is(&a, "-r", "-restrict") {
                parsed.restriction = value().parse().ok().filter(|n| (1..=3).contains(n)).ok_or(Mistake)?;
            } else if is(&a, "-c", "-compatibility") {
                let text = args.next().ok_or(Mistake)?;
                let version = compatibility_version(&text).filter(|v| is_supported_version(*v));
                if version.is_none() {
                    out.mistake(&sp2!(752, "Usage: -C[OMPATIBILITY] version.release.[update]"));
                    return Err(Mistake);
                }
                parsed.compatibility = version;
            } else if is(&a, "-m", "-markup") {
                let text = args.next().ok_or(Mistake)?;
                let markup = parsed.markup.get_or_insert_with(Markup::default);
                read_markup(markup, &text, out)?;
                out.adopt_markup(markup);
            } else {
                return Err(Mistake);
            }
        }
        if args.peek().is_some_and(|a| a.eq_ignore_ascii_case("/nolog")) {
            args.next();
            parsed.logon = Connect::No;
            if args.peek().is_some_and(|a| !a.starts_with('@')) {
                parsed.logon = Connect::Wrong;
                return Ok(parsed);
            }
        } else if let Some(mut logon) = args.next_if(|a| !a.starts_with('@')) {
            while let Some(a) = args.next_if(|a| !a.starts_with('@')) {
                logon = logon + " " + &a;
            }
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

/// Reads the options of `-MARKUP`. An empty text only asks for a document.
fn read_markup(markup: &mut Markup, text: &str, out: &mut Output) -> Result<(), Mistake> {
    let mut words = Words::lenient(text);
    if words.is_empty() {
        return Ok(());
    }
    markup.parse(&mut words, &MARKUP_USAGE, out).map_err(|failure| {
        match failure {
            Failure::Command(m) => out.mistake(&Message { text: m.text.replace("unknown SET", "unknown -MARKUP"), ..m }),
            Failure::Usage(text) => text.lines().for_each(|line| out.message(line)),
            _ => {}
        }
        Mistake
    })
}

/// The first lines of the program.
pub fn banner(with_date: bool) -> String {
    let date = if with_date { crate::timing::today(" on %a %b %-d %H:%M:%S %Y") } else { String::new() };
    format!("\nSQL*Plus: Release {RELEASE} Production{date}\n")
}

pub fn copyright() -> &'static str {
    "Copyright (c) 1982, 2013, Oracle.  All rights reserved.\n"
}

/// Prints the version and how the program is called.
pub fn print_usage(out: &mut Output) {
    let mut message = format!("{}\n{}\n", banner(false), copyright());
    for line in USAGE.lines() {
        if let Some(line) = line.strip_suffix('\\') {
            message = message + line + "\n";
        } else if line == "~" {
            out.message_end();
        } else {
            out.message(&(std::mem::take(&mut message) + line));
        }
    }
}

impl SqlPlus {
    /// Runs the program as the command line says, and returns its exit status.
    pub fn main(&mut self, mut arguments: Arguments) -> i32 {
        self.interrupt.install();
        self.silent = arguments.silent;
        self.restriction = arguments.restriction;
        self.settings.preliminary = arguments.preliminary;
        if let Some(v) = arguments.compatibility {
            self.settings.sqlplus_compatibility = v;
        }
        let document = arguments.markup.as_ref().is_some_and(|m| !m.csv.on);
        if arguments.fast {
            self.settings.stay_fast();
        }
        if let Some(markup) = arguments.markup.take() {
            if markup.csv.on {
                self.change_speed(true, Scope::All);
            }
            self.settings.markup = markup;
            self.out.adopt(&self.settings);
        }
        if document {
            let start = self.html_start();
            self.out.markup(&format!("{start}\n"));
        }
        let status = self.greet_and_run(&arguments);
        if document {
            self.out.markup("</body>\n</html>");
        }
        self.out.flush();
        status
    }

    fn greet_and_run(&mut self, arguments: &Arguments) -> i32 {
        if arguments.logon == Connect::Wrong {
            print_usage(&mut self.out);
            return 0;
        }
        if !self.silent {
            let greeting = format!("{}\n{}", banner(true), copyright());
            if self.out.is_html() {
                self.out.markup(&format!("<pre>\n{greeting}"));
            } else {
                self.out.message(&greeting);
            }
        }
        let connected = self.connect_first(arguments);
        if !self.silent && self.out.is_html() {
            self.out.markup("</pre>");
        }
        if !connected {
            return 1;
        }
        if let Some((name, rest)) = arguments.script.split_first() {
            if let Err(f) = self.run_script(name, rest, false) {
                self.report(f);
            }
        }
        self.start_profiles();
        self.run();
        self.finish()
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
    fn connect_first(&mut self, arguments: &Arguments) -> bool {
        if matches!(&arguments.logon, Connect::As(logon) if Logon::parse(logon).is_err()) {
            print_usage(&mut self.out);
            return false;
        }
        self.log_on(arguments)
    }

    fn log_on(&mut self, arguments: &Arguments) -> bool {
        const ATTEMPTS: u32 = 3;
        let once = arguments.once;
        let mut given = match &arguments.logon {
            Connect::No | Connect::Wrong => return true,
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
                        if let Some(time) = s.connection.last_login().filter(|_| !arguments.no_login_time) {
                            self.out.put_text(&format!("Last Successful login time: {}", local_time(&time)));
                        }
                        self.out.put_text(&format!("\nConnected to:\n{banner}\n"));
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
            self.out.markup_with_blanks(&sp2!(751, "Unable to connect to Oracle.  Exiting SQL*Plus").to_string());
            self.out.message_end();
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

    fn parse(line: &str) -> Result<Arguments, Mistake> {
        Arguments::parse(line.split_whitespace().map(str::to_string), &mut Output::new(Box::new(std::io::sink())))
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
        let a = parse("-F -NoLoginTime /nolog").unwrap();
        assert!(a.fast && a.no_login_time);
        assert!(parse("-nologin /nolog").is_err());
        assert!(parse("-R 4").is_err() && parse("/nolog a").unwrap().logon == Connect::Wrong && parse("-C 99 /nolog").is_err());
    }
    #[test]
    fn markup_mistakes() {
        // The message still has the markup that was read before the mistake, the usage note has not.
        for (options, start) in [
            ("html off foo", "SP2-0158: unknown SET option \"foo\"\n"),
            ("html on foo", "SP2-0158: unknown SET option &quot;foo&quot;\n<br>\n"),
            ("html off table 'x", "string \"'x\" missing terminating quote (').\nSP2-0158: unknown SET option \"'x\"\n"),
            ("html on entmap foo", "Usage: [-M[ARKUP] \"HTML [ON|OFF] [HEAD text] [BODY text]\n  [TABLE text]"),
            ("html pre on on", "Usage: [-M[ARKUP]"),
            ("foo", "SP2-0158: unknown -MARKUP option \"foo\"\n"),
        ] {
            let text = SqlPlus::for_tests().captured(|app| {
                assert!(Arguments::parse(["-m".into(), options.into()], &mut app.out).is_err(), "{options}");
            });
            assert!(text.starts_with(start), "{options}: {text}");
        }
        assert!(parse("-m").is_err());
        assert!(Arguments::parse(["-m".into(), String::new()], &mut Output::new(Box::new(std::io::sink()))).is_ok());
    }
}
