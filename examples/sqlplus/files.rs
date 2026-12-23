//! Commands that deal with files and the operating system: `START`, `SPOOL`, `STORE` and `HOST`.
use crate::app::{SqlPlus, RELEASE};
use crate::input::{find_script, DEEPEST};
use crate::lexer::{lookup, Keyword, Words};
use crate::message::{sp2, Failure, Outcome};
use crate::output::{open_file, with_extension, FileMode};
use std::io::{self, Write};

const MODES: &[(Keyword, FileMode)] = &[
    (Keyword("create", 3), FileMode::Create),
    (Keyword("replace", 3), FileMode::Replace),
    (Keyword("append", 3), FileMode::Append),
];

/// The error for a missing file name.
fn no_file_name() -> Failure {
    Failure::System { message: sp2!(556, "Invalid file name."), error: io::Error::from(io::ErrorKind::NotFound) }
}

const NO_MODULES: &str = "Error accessing package DBMS_APPLICATION_INFO\nYou may need to install the Oracle Procedural option\nSET APPINFO requires Oracle Server Release 7.2 or later";

impl SqlPlus {
    /// `START file [argument ...]`, `@file` and `@@file`. The latter looks beside the running script first.
    pub fn start(&mut self, args: &str) -> Outcome {
        let (nested, args) = args.strip_prefix('@').map_or((false, args), |a| (true, a));
        let mut words = Words::new(args);
        let name = match words.next()? {
            Some(w) => w.text,
            None if nested => return Err(no_file_name()),
            None => return Err(sp2!(1506, "START, @ or @@ command has no arguments").into()),
        };
        let mut arguments = Vec::new();
        while let Some(w) = words.next()? {
            arguments.push(w.text);
        }
        self.run_script(&name, &arguments, nested)
    }

    /// Starts a script. Its commands are executed by the command loop.
    pub fn run_script(&mut self, name: &str, arguments: &[String], beside: bool) -> Outcome {
        let file = with_extension(name, &self.settings.suffix);
        if self.input.depth() >= DEEPEST {
            return Err(sp2!(309, "SQL*Plus command procedures may only be nested to a depth of {DEEPEST}.").into());
        }
        let cannot_open = |error| Failure::System { message: sp2!(310, "unable to open file \"{file}\""), error };
        let path = find_script(&file, self.input.directory().filter(|_| beside))
            .ok_or_else(|| cannot_open(io::ErrorKind::NotFound.into()))?;
        self.input.push_script(path, &file).map_err(cannot_open)?;
        for (i, a) in arguments.iter().enumerate() {
            self.defines.set_text(&(i + 1).to_string(), a);
        }
        if self.settings.appinfo.on && self.session.is_some() {
            let text = format!("{:02}@{file}", self.input.depth());
            self.register_module(&text)?;
        }
        Ok(())
    }

    /// Tells the server what is running, for `SET APPINFO`.
    pub fn register_module(&mut self, text: &str) -> Outcome {
        const LONGEST: usize = 48;
        let module: String = text.chars().take(LONGEST).collect();
        let done = self
            .session
            .as_ref()
            .is_some_and(|s| s.connection.execute("BEGIN DBMS_APPLICATION_INFO.SET_MODULE(:1,NULL); END;", &(module,)).is_ok());
        if done {
            Ok(())
        } else {
            Err(Failure::Usage(NO_MODULES.into()))
        }
    }

    /// `SPOOL [file [CREATE | REPLACE | APPEND] | OFF | OUT]`
    pub fn spool(&mut self, args: &str) -> Outcome {
        const USAGE: &str = "Usage: SPOOL { <file> | OFF | OUT }\nwhere <file> is file_name[.ext] [CRE[ATE]|REP[LACE]|APP[END]]";
        let mut words = Words::new(args);
        let Some(w) = words.next()? else {
            self.out.message(&match self.out.spool_name() {
                Some(name) => format!("currently spooling to {name}"),
                None => "not spooling currently".into(),
            });
            return Ok(());
        };
        let printed = w.is(Keyword("out", 0));
        if !w.quoted && (printed || w.is(Keyword("off", 0))) {
            let Some(name) = self.out.stop_spool() else {
                self.out.message("not spooling currently");
                return Ok(());
            };
            if printed {
                let program = if cfg!(windows) { "print" } else { "lpr" };
                self.run_shell(&format!("{program} \"{name}\""))?;
            }
            return Ok(());
        }
        let wrong = || Failure::with_usage(sp2!(768, "Illegal SPOOL command"), USAGE);
        let mode = match words.next()? {
            Some(m) => lookup(MODES, &m.text).ok_or_else(wrong)?,
            None => FileMode::Replace,
        };
        if !words.is_empty() {
            return Err(wrong());
        }
        let name = with_extension(&w.text, "LST");
        let markup = &self.settings.markup;
        let document = (markup.is_html() && markup.spool).then(|| self.html_start());
        self.out.start_spool(&name, mode, document.as_deref()).map_err(|error| match error.kind() {
            io::ErrorKind::AlreadyExists => {
                sp2!(771, "File \"{name}\" already exists.\nUse another name or \"SPOOL filename[.ext] REPLACE\"").into()
            }
            _ => Failure::System { message: sp2!(606, "Cannot create SPOOL file \"{name}\""), error },
        })
    }

    /// The beginning of an HTML document. Without HTML markup it has only the contents of the head.
    pub fn html_start(&self) -> String {
        let m = &self.settings.markup;
        // Used when `HEAD` is empty.
        const STYLE: &str = include_str!("style.html");
        let head = if m.head.is_empty() { STYLE.trim_end() } else { &m.head };
        if !m.is_html() {
            return head.to_string();
        }
        let body = if m.body.is_empty() { "<body>".to_string() } else { format!("<body {}>", m.body) };
        let version = RELEASE.splitn(4, '.').take(3).collect::<Vec<_>>().join(".");
        format!(
            "<html>\n<head>\n<meta http-equiv=\"Content-Type\" content=\"text/html; charset=US-ASCII\">\n<meta name=\"generator\" content=\"SQL*Plus {version}\">\n{head}\n</head>\n{body}"
        )
    }

    /// `STORE SET file [CREATE | REPLACE | APPEND]`
    pub fn store(&mut self, args: &str) -> Outcome {
        const USAGE: &str = "Usage: STORE {SET} filename[.ext] [CRE[ATE]|REP[LACE]|APP[END]]";
        let wrong = || Failure::with_usage(sp2!(603, "Illegal STORE command"), USAGE);
        let mut words = Words::new(args);
        if !words.accept(Keyword("set", 0)) {
            return Err(Failure::with_usage(sp2!(88, "missing SET keyword"), USAGE));
        }
        let name = words.next()?.ok_or_else(|| Failure::with_usage(sp2!(556, "Invalid file name."), USAGE))?.text;
        let name = with_extension(&name, &self.settings.suffix);
        let mode = match words.next()? {
            Some(w) => lookup(MODES, &w.text).ok_or_else(wrong)?,
            None => FileMode::Create,
        };
        if !words.is_empty() {
            return Err(wrong());
        }
        let existed = std::path::Path::new(&name).exists();
        let text = self.stored_settings();
        open_file(&name, mode).and_then(|mut f| f.write_all(text.as_bytes())).map_err(|error| match error.kind() {
            io::ErrorKind::AlreadyExists => {
                sp2!(605, "File \"{name}\" already exists.\nUse another name or \"STORE {{SET}} filename[.ext] REPLACE\"").into()
            }
            _ => Failure::System { message: sp2!(606, "Cannot create STORE file \"{name}\""), error },
        })?;
        self.out.message(&match (mode, existed) {
            (FileMode::Append, true) => format!("Appended file to {name}"),
            (FileMode::Replace, _) => format!("Wrote file {name}"),
            _ => format!("Created file {name}"),
        });
        Ok(())
    }

    /// `HOST [command]`. Without a command, a shell is started.
    pub fn host(&mut self, args: &str) -> Outcome {
        self.run_shell(args.trim())?;
        self.out.message("");
        Ok(())
    }

    /// Runs a command and keeps its exit status in `_RC`. Without a command, a shell is started.
    pub fn run_shell(&mut self, command: &str) -> Outcome {
        self.out.flush();
        let mut shell = if cfg!(windows) {
            std::process::Command::new(std::env::var_os("COMSPEC").unwrap_or_else(|| "cmd.exe".into()))
        } else {
            std::process::Command::new(std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into()))
        };
        if !command.is_empty() {
            add_command(&mut shell, command);
        }
        let status = shell.status().map_err(|error| Failure::System { message: sp2!(1531, "No command interpreter"), error })?;
        self.defines.set_text("_RC", status.code().unwrap_or(0).to_string());
        Ok(())
    }
}

/// Passes a command to the shell as it is.
#[cfg(windows)]
fn add_command(shell: &mut std::process::Command, command: &str) {
    use std::os::windows::process::CommandExt;
    // The quotes that would be added otherwise are not those that cmd.exe expects.
    shell.arg("/c").raw_arg(command);
}

#[cfg(not(windows))]
fn add_command(shell: &mut std::process::Command, command: &str) {
    shell.arg("-c").arg(command);
}
