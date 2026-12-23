//! The program's state, and the loop that reads commands and executes them.
use crate::binds::Binds;
use crate::breaks::{Break, Compute};
use crate::buffer::Buffer;
use crate::columns::Columns;
use crate::command::{recognize, statement, Command, Language, Recognized};
use crate::errorlog::ErrorLog;
use crate::exit::{ExitStatus, Reaction};
use crate::history::History;
use crate::input::Input;
use crate::interrupt::Interrupt;
use crate::message::{sp2, Failure, Outcome};
use crate::output::Output;
use crate::report::Page;
use crate::session::Session;
use crate::settings::Settings;
use crate::substitution::Defines;
use crate::timing::Timers;
use crate::titles::{Place, Titles};
use std::collections::{HashSet, VecDeque};

/// Version of the program this one imitates.
pub const RELEASE: &str = "11.2.0.4.0";
pub const RELEASE_NUMBER: &str = "1102000400";

pub struct SqlPlus {
    pub settings: Settings,
    pub defines: Defines,
    pub buffer: Buffer,
    pub titles: Titles,
    pub page: Page,
    pub columns: Columns,
    pub attributes: Columns,
    pub breaks: Vec<Break>,
    pub computes: Vec<Compute>,
    pub binds: Binds,
    pub timers: Timers,
    pub input: Input,
    pub interrupt: Interrupt,
    pub out: Output,
    pub session: Option<Session>,
    /// Code of the last database error, or zero.
    pub sqlcode: u32,
    /// Level of `-RESTRICT`.
    pub restriction: u8,
    pub statements_since_commit: u32,
    pub on_sql_error: Reaction,
    pub on_os_error: Reaction,
    pub error_log: Option<ErrorLog>,
    /// Session that observes the statistics of the current one, whose number follows.
    pub tracer: Option<(oraclient::Connection, i64)>,
    /// Commands that the product user profile disables.
    pub disabled: HashSet<String>,
    /// Neither the banner nor prompts are shown.
    pub silent: bool,
    /// Set when the program is to end.
    pub exit: Option<ExitStatus>,
    /// Text of the current command, for the error log.
    pub command: String,
    /// The last object created with compilation errors, as `TYPE NAME`.
    pub last_compiled: Option<String>,
    /// Identifier of the statement executed last, while `SET FEEDBACK ... SQL_ID` is on.
    pub last_sql_id: Option<String>,
    /// Commands separated by `SET CMDSEP` that are still to be executed.
    pending: VecDeque<String>,
    pub history: History,
    /// Lines of an entry of the history that is executed again.
    pub replay: Option<VecDeque<String>>,
    /// Unknown commands in a row.
    unknown: u32,
}

impl SqlPlus {
    pub fn new(input: Input, out: Output) -> SqlPlus {
        let mut app = SqlPlus {
            settings: Settings::default(),
            defines: Defines::default(),
            buffer: Buffer::default(),
            titles: Titles::default(),
            page: Page::default(),
            command: String::new(),
            columns: Columns::built_in(),
            attributes: Columns::default(),
            breaks: Vec::new(),
            computes: Vec::new(),
            binds: Binds::default(),
            timers: Timers::default(),
            input,
            interrupt: Interrupt::default(),
            out,
            session: None,
            sqlcode: 0,
            restriction: 0,
            statements_since_commit: 0,
            on_sql_error: Reaction::default(),
            on_os_error: Reaction::default(),
            error_log: None,
            tracer: None,
            disabled: HashSet::new(),
            silent: false,
            exit: None,
            last_compiled: None,
            last_sql_id: None,
            pending: VecDeque::new(),
            history: History::default(),
            replay: None,
            unknown: 0,
        };
        app.out.adopt(&app.settings);
        app.refresh_date();
        app.describe_session();
        app.defines.set_text("_SQLPLUS_RELEASE", RELEASE_NUMBER);
        app.defines.set_text("_EDITOR", if cfg!(windows) { "Notepad" } else { "ed" });
        app
    }

    /// An application whose output goes nowhere unless it is captured.
    #[cfg(test)]
    pub fn for_tests() -> SqlPlus {
        let mut app = SqlPlus::new(Input::new(Box::new(std::io::empty())), Output::new(Box::new(std::io::sink())));
        app.silent = true;
        app
    }

    /// Collects what the closure prints.
    #[cfg(test)]
    pub fn captured(&mut self, run: impl FnOnce(&mut SqlPlus)) -> String {
        self.out.start_capture();
        run(self);
        self.out.end_capture()
    }

    // ---- Reading ------------------------------------------------------------------------------------------------

    /// Executes commands until the input ends or the program is to exit.
    pub fn run(&mut self) {
        while self.exit.is_none() {
            let prompt = self.command_prompt();
            self.history.expect_command();
            match self.next_line(&prompt) {
                Ok(Some(line)) => self.execute_line(line),
                Ok(None) => break,
                Err(failure) => {
                    self.report(failure);
                    break;
                }
            }
        }
    }

    fn time_prefix(&self) -> String {
        if self.settings.time {
            crate::timing::today("%H:%M:%S ")
        } else {
            String::new()
        }
    }

    /// The prompt for a command. Substitution variables in it are replaced.
    fn command_prompt(&mut self) -> String {
        self.refresh_date();
        let mut prompt = self.settings.prompt.clone();
        let prefix = self.settings.define.unwrap_or('&');
        if prompt.contains(prefix) || prompt.contains('_') {
            prompt = self.defines.replace_in_prompt(&prompt, prefix);
        }
        self.time_prefix() + &prompt
    }

    /// The prompt for a further line of a statement.
    pub fn line_prompt(&mut self, number: usize) -> String {
        if self.settings.line_numbers {
            format!("{}{number:3}  ", self.time_prefix())
        } else {
            self.command_prompt()
        }
    }

    /// Reads a line from the running script or the terminal, showing the prompt as the settings demand.
    pub fn read_line(&mut self, prompt: &str) -> Outcome<Option<String>> {
        if let Some(lines) = &mut self.replay {
            let line = lines.pop_front();
            if line.is_none() {
                self.replay = None;
            }
            return Ok(line);
        }
        let echo = self.settings.echo;
        if self.input.is_script() {
            self.out.set_visible(self.settings.terminal_output);
            // Lines of an ended script are not asked for again at the terminal within one statement.
            let line = self.input.script_line();
            if let (Some(line), true) = (&line, echo) {
                self.out.message(&format!("{prompt}{line}"));
            }
            return Ok(line);
        }
        self.out.set_visible(true);
        if self.settings.fits_window {
            self.fit_window();
        }
        if !self.silent {
            self.out.prompt(prompt);
        }
        self.out.flush();
        let line = self
            .input
            .terminal_line()
            .map_err(|error| Failure::System { message: sp2!(546, "User requested Interrupt or EOF detected."), error })?;
        if let (Some(line), false) = (&line, self.silent) {
            self.out.typed(line);
            self.out.end_command();
        }
        if let Some(line) = &line {
            self.history.record(line);
        }
        Ok(line)
    }

    /// Reads the next command line. The end of a script or a replay leads back to where it was started.
    fn next_line(&mut self, prompt: &str) -> Outcome<Option<String>> {
        if let Some(line) = self.pending.pop_front() {
            return Ok(Some(line));
        }
        loop {
            let is_nested = self.input.is_script() || self.replay.is_some();
            let line = self.read_line(prompt)?;
            if line.is_some() || !is_nested {
                return Ok(line);
            }
        }
    }

    /// Reads the answer to a prompt from the script or terminal.
    pub fn answer(&mut self, hidden: bool) -> Outcome<Option<String>> {
        self.out.flush();
        let line = if hidden { self.input.hidden_line() } else { self.input.terminal_line() };
        let line =
            line.map_err(|error| Failure::System { message: sp2!(546, "User requested Interrupt or EOF detected."), error })?;
        if let (Some(line), false) = (&line, hidden) {
            self.out.typed(line);
        }
        Ok(line)
    }

    // ---- Executing ----------------------------------------------------------------------------------------------

    /// Executes a command that begins with the given line, reading further lines as needed.
    pub fn execute_line(&mut self, line: String) {
        let outcome = self.try_line(line);
        if let Err(failure) = outcome {
            self.report(failure);
        }
        self.out.adopt(&self.settings);
        self.out.set_visible(self.settings.terminal_output || !self.input.is_script());
    }

    fn try_line(&mut self, line: String) -> Outcome {
        let Some(line) = self.skip_comments(line)? else { return Ok(()) };
        let mut text = line.trim_start();
        if let Some(rest) = self.settings.sql_prefix.and_then(|p| text.strip_prefix(p)) {
            text = rest.trim_start();
        }
        if text.is_empty() {
            return Ok(());
        }
        // One that is cut off cannot continue on the next line.
        let (line, complete) = match self.settings.command_separator {
            Some(separator) => self.split_commands(text, separator),
            None if text.len() == line.trim_start().len() => (line.clone(), false),
            None => (text.to_string(), false),
        };
        if let Recognized::Statement(language) = recognize(line.trim_start()) {
            self.unknown = 0;
            return self.enter_statement(line, language);
        }
        let is_alone = |c: Option<char>| c.is_some_and(|c| line.trim().strip_prefix(c) == Some(""));
        if is_alone(self.settings.sql_terminator) {
            return self.list("");
        }
        if is_alone(self.settings.block_terminator) {
            return Ok(());
        }
        let text = if complete { line } else { self.join_command(line)? };
        let text = text.trim();
        let text = self.settings.sql_terminator.and_then(|c| text.strip_suffix(c)).unwrap_or(text).to_string();
        self.command.clone_from(&text);
        self.execute_command(&text)
    }

    /// Removes comments before a command. `None` means that nothing else is left.
    fn skip_comments(&mut self, line: String) -> Outcome<Option<String>> {
        let mut line = line;
        while let Some(start) = line.trim_start().strip_prefix("/*") {
            let mut rest = start.to_string();
            line = loop {
                if let Some((_, after)) = rest.split_once("*/") {
                    break after.to_string();
                }
                match self.read_line("DOC>")? {
                    Some(next) => rest = next,
                    None => return Ok(None),
                }
            };
        }
        let text = line.trim_start();
        Ok((!text.is_empty() && !text.starts_with("--")).then_some(line))
    }

    /// Cuts the line at a separator outside of quotes, and tells whether it did. The rest is executed later.
    fn split_commands(&mut self, text: &str, separator: char) -> (String, bool) {
        let mut quote = None;
        for (i, c) in text.char_indices() {
            match quote {
                Some(q) if q == c => quote = None,
                None if c == '\'' || c == '"' => quote = Some(c),
                None if c == separator => {
                    let (first, rest) = (&text[..i], &text[i + c.len_utf8()..]);
                    if !rest.trim().is_empty() {
                        self.pending.push_front(rest.to_string());
                    }
                    let ends_statement =
                        Some(separator) == self.settings.sql_terminator && statement(first.trim_start()).is_some();
                    return (if ends_statement { format!("{first}{separator}") } else { first.to_string() }, true);
                }
                _ => {}
            }
        }
        (text.to_string(), false)
    }

    /// Joins lines that end with a hyphen.
    fn join_command(&mut self, line: String) -> Outcome<String> {
        let mut text = line;
        while let Some(start) = continued(&text) {
            let prompt = self.settings.continue_prompt.clone();
            match self.read_line(&prompt)? {
                Some(next) => text = start + &next,
                None => {
                    text = start;
                    break;
                }
            }
        }
        Ok(text)
    }

    /// Reads the rest of a statement into the buffer and executes it.
    fn enter_statement(&mut self, first: String, language: Language) -> Outcome {
        let mut language = language;
        let mut lines: Vec<String> = Vec::new();
        let mut next = Some(first);
        let mut execute = false;
        while let Some(line) = next {
            match self.settings.sql_prefix.and_then(|p| line.trim_start().strip_prefix(p)).filter(|_| !lines.is_empty()) {
                Some(command) => self.execute_line(command.to_string()),
                None => match self.add_line(&mut lines, line, &mut language)? {
                    Entry::Continue => {}
                    Entry::Execute => {
                        execute = true;
                        break;
                    }
                    Entry::Keep => break,
                },
            }
            if self.exit.is_some() {
                return Ok(());
            }
            let prompt = self.line_prompt(lines.len() + 1);
            next = self.read_line(&prompt)?;
        }
        self.buffer.set(&lines.join("\n"));
        if execute {
            self.execute_buffer()
        } else {
            Ok(())
        }
    }

    /// Adds a line to a statement and finds out whether the statement ends there.
    fn add_line(&mut self, lines: &mut Vec<String>, line: String, language: &mut Language) -> Outcome<Entry> {
        let trimmed = line.trim();
        if !lines.is_empty() {
            if trimmed == "/" {
                return Ok(Entry::Execute);
            }
            if self.settings.block_terminator.is_some_and(|c| trimmed.strip_prefix(c) == Some("")) {
                return Ok(Entry::Keep);
            }
        }
        if *language != Language::Sql {
            lines.push(line.trim_end().to_string());
            return Ok(Entry::Continue);
        }
        if trimmed.is_empty() && !self.settings.blank_lines {
            return Ok(Entry::Keep);
        }
        let mut line = line;
        while let Some(start) = continued(&line) {
            let prompt = self.line_prompt(lines.len() + 1);
            line = start + &self.read_line(&prompt)?.unwrap_or_default();
        }
        let end = line.trim_end();
        if let Some(text) = self.settings.sql_terminator.and_then(|c| end.strip_suffix(c)) {
            lines.push(text.to_string());
            // CREATE TYPE and the like may only show at the end what they are.
            if statement(lines.join("\n").trim_start()) == Some(Language::PlSql) {
                *language = Language::PlSql;
                lines.pop();
                lines.push(end.to_string());
                return Ok(Entry::Continue);
            }
            return Ok(Entry::Execute);
        }
        lines.push(end.to_string());
        if let Some(l) = statement(lines.join("\n").trim_start()) {
            *language = l;
        }
        Ok(Entry::Continue)
    }

    /// Executes a complete SQL*Plus command.
    fn execute_command(&mut self, text: &str) -> Outcome {
        match recognize(text) {
            Recognized::Unknown => {}
            Recognized::Command(command, args) => {
                self.unknown = 0;
                self.check_allowed(command)?;
                let args = match command {
                    // Their text is not looked at.
                    Command::Remark | Command::Document => args.to_string(),
                    // Statements are changed when they are executed.
                    _ => self.substitute(args, false)?,
                };
                return self.dispatch(command, &args);
            }
            Recognized::Line(number, rest) => {
                self.unknown = 0;
                return self.edit_line(number, rest);
            }
            Recognized::Statement(_) => unreachable!("statements were handled before"),
        }
        let start: String = text.chars().take(10).collect();
        let message = if start.len() < text.len() {
            sp2!(734, "unknown command beginning \"{start}...\" - rest of line ignored.")
        } else {
            sp2!(42, "unknown command \"{text}\" - rest of line ignored.")
        };
        // Whoever makes several mistakes in a row gets a hint.
        const HINT_AFTER: u32 = 4;
        self.unknown += 1;
        if self.unknown == HINT_AFTER {
            self.unknown = 0;
            self.report(message.into());
            return Err(sp2!(44, "For a list of known commands enter HELP\nand to leave enter EXIT.").into());
        }
        Err(message.into())
    }

    fn dispatch(&mut self, command: Command, args: &str) -> Outcome {
        match command {
            Command::Accept => self.accept(args),
            Command::Append => self.append(args),
            Command::ArchiveLog => self.archive_log(args),
            Command::Attribute => self.attribute(args),
            Command::Break => self.break_on(args),
            Command::BottomTitle => self.title(Place::Bottom, args),
            Command::Change => self.change(args),
            Command::Clear => self.clear(args),
            Command::Column => self.column(args),
            Command::Compute => self.compute(args),
            Command::Connect => self.connect(args),
            Command::Copy => self.copy(args),
            Command::Define => self.define(args),
            Command::Delete => self.delete_lines(args),
            Command::Describe => self.describe(args),
            Command::Disconnect => self.disconnect(),
            Command::Document => self.document(),
            Command::Edit => self.edit(args),
            Command::Execute => self.execute_call(args),
            Command::Exit => self.exit_command(args),
            Command::Footer => self.title(Place::Footer, args),
            Command::Get => self.get(args),
            Command::Header => self.title(Place::Header, args),
            Command::Help => self.help(args),
            Command::History => self.history(args),
            Command::Host => self.host(args),
            Command::Input => self.insert_lines(args),
            Command::List => self.list(args),
            Command::NewPage => {
                self.out.prompt("\u{c}");
                Ok(())
            }
            Command::Remark | Command::RunForm => Ok(()),
            Command::OraDebug => self.oradebug(args),
            Command::Password => self.password(args),
            Command::Pause => self.pause(args),
            Command::Print => self.print(args),
            Command::Prompt => self.prompt(args),
            Command::Recover => self.recover(args),
            Command::Rollback => self.roll_back(),
            Command::Run => self.run_buffer(),
            Command::Save => self.save(args),
            Command::Set => self.set(args),
            Command::Show => self.show(args),
            Command::Shutdown => self.shutdown(args),
            Command::Slash => self.execute_buffer(),
            Command::Spool => self.spool(args),
            Command::Start => self.start(args),
            Command::Startup => self.startup(args),
            Command::Store => self.store(args),
            Command::Timing => self.timing(args),
            Command::TopTitle => self.title(Place::Top, args),
            Command::Undefine => self.undefine(args),
            Command::Variable => self.variable(args),
            Command::WheneverOsError => self.whenever_os_error(args),
            Command::WheneverSqlError => self.whenever_sql_error(args),
        }
    }

    /// Rejects commands that `-RESTRICT` or the product user profile disables.
    pub fn check_allowed(&self, command: Command) -> Outcome {
        let (name, level) = match command {
            Command::Edit => ("EDIT", 1),
            Command::Host => ("HOST", 1),
            Command::Save => ("SAVE", 2),
            Command::Spool => ("SPOOL", 2),
            Command::Store => ("STORE", 2),
            Command::Get => ("GET", 3),
            Command::Start => ("START", 3),
            _ => ("", u8::MAX),
        };
        if self.restriction >= level {
            return Err(sp2!(738, "Restricted command \"{}\" not available", name.to_lowercase()).into());
        }
        let name = if name.is_empty() { format!("{command:?}").to_uppercase() } else { name.to_string() };
        self.check_profile(&name)
    }

    /// Rejects commands and statements that the product user profile disables.
    pub fn check_profile(&self, name: &str) -> Outcome {
        if self.disabled.contains(name) {
            return Err(sp2!(544, "Command \"{}\" disabled in Product User Profile", name.to_lowercase()).into());
        }
        Ok(())
    }

    // ---- Failures -----------------------------------------------------------------------------------------------

    /// Prints a failure and does what `WHENEVER` demands.
    pub fn report(&mut self, failure: Failure) {
        self.log_failure(&failure);
        match failure {
            Failure::Command(m) => self.out.mistake(&m),
            Failure::Usage(text) => {
                for line in text.lines() {
                    self.out.message(line);
                }
            }
            Failure::Database { error, sql, place } => {
                self.show_error(&error, if place { &sql } else { "" });
                self.after_sql_error(error.code().unwrap_or(0));
            }
            Failure::Reported(error) => self.after_sql_error(error.code().unwrap_or(0)),
            Failure::System { message, error } => {
                // The system's own message takes the place of the one about a script.
                if message.code != 310 || self.on_os_error == Reaction::default() {
                    self.out.message(&message.to_string());
                }
                self.after_os_error(&error);
            }
        }
    }

    /// The release of the server, or zero.
    pub fn release(&self) -> String {
        self.session.as_ref().map_or_else(|| "0".into(), Session::release)
    }

    pub fn user(&self) -> String {
        self.session.as_ref().map_or_else(String::new, |s| s.user.clone())
    }

    /// The connection, for a command that needs one.
    pub fn connected(&mut self, command: &str) -> Outcome<&mut Session> {
        self.session.as_mut().ok_or_else(|| Failure::needs_connection(command))
    }
}

/// What the last line did to a statement.
enum Entry {
    Continue,
    Execute,
    /// The statement stays in the buffer.
    Keep,
}

/// The text of a line that ends with a hyphen, with a blank instead of it.
fn continued(line: &str) -> Option<String> {
    let start = line.trim_end().strip_suffix('-')?;
    Some(format!("{start} "))
}
