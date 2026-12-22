//! Where commands and answers to prompts come from: the terminal, and the scripts that are running.
use std::collections::VecDeque;
use std::io::{self, BufRead, IsTerminal};
use std::path::{Path, PathBuf};

/// Scripts may call each other this deep.
pub const DEEPEST: usize = 20;

/// A running script. It is read completely when it starts.
struct Script {
    lines: VecDeque<String>,
    path: PathBuf,
    name: String,
}

pub struct Input {
    terminal: Box<dyn BufRead>,
    scripts: Vec<Script>,
}

/// Splits a text into lines. Text after the last line break is a line too.
fn split(text: &str) -> VecDeque<String> {
    text.lines().map(|l| l.trim_end_matches('\r').to_string()).collect()
}

/// Decodes a file: UTF-8, or Latin-1 if it is not valid.
fn decode(bytes: Vec<u8>) -> String {
    let text = String::from_utf8(bytes).unwrap_or_else(|e| e.as_bytes().iter().map(|&b| b as char).collect());
    text.trim_start_matches('\u{feff}').to_string()
}

pub fn read_file(path: impl AsRef<Path>) -> io::Result<String> {
    std::fs::read(path).map(decode)
}

impl Input {
    pub fn new(terminal: Box<dyn BufRead>) -> Input {
        Input { terminal, scripts: Vec::new() }
    }

    /// Runs the lines of a script before anything else.
    pub fn push_script(&mut self, path: PathBuf, name: &str) -> io::Result<()> {
        let lines = split(&read_file(&path)?);
        self.scripts.push(Script { lines, path, name: name.to_string() });
        Ok(())
    }

    pub fn depth(&self) -> usize {
        self.scripts.len()
    }

    pub fn is_script(&self) -> bool {
        !self.scripts.is_empty()
    }

    /// Name of the running script as it was given.
    pub fn script_name(&self) -> Option<&str> {
        self.scripts.last().map(|s| s.name.as_str())
    }

    /// Directory of the running script, where `@@` looks first.
    pub fn directory(&self) -> Option<&Path> {
        self.scripts.last().and_then(|s| s.path.parent())
    }

    /// The next line of the running script. The script ends when `None` is returned.
    pub fn script_line(&mut self) -> Option<String> {
        let line = self.scripts.last_mut()?.lines.pop_front();
        if line.is_none() {
            self.scripts.pop();
        }
        line
    }

    /// A line from the terminal, or from what standard input was redirected to.
    pub fn terminal_line(&mut self) -> io::Result<Option<String>> {
        let mut bytes = Vec::new();
        if self.terminal.read_until(b'\n', &mut bytes)? == 0 {
            return Ok(None);
        }
        let line = decode(bytes);
        Ok(Some(line.trim_end_matches(['\n', '\r']).to_string()))
    }

    /// A line that is not shown while it is typed.
    pub fn hidden_line(&mut self) -> io::Result<Option<String>> {
        if io::stdin().is_terminal() {
            rpassword::read_password().map(Some)
        } else {
            self.terminal_line()
        }
    }

    pub fn is_interactive(&self) -> bool {
        io::stdin().is_terminal()
    }
}

/// Finds a script: in the given directory, the working directory and those of `SQLPATH`.
pub fn find_script(name: &str, beside: Option<&Path>) -> Option<PathBuf> {
    let search = std::env::var_os("SQLPATH").or_else(|| std::env::var_os("ORACLE_PATH"));
    let beside = beside.map(Path::to_path_buf).into_iter();
    let directories = beside.chain([PathBuf::new()]).chain(search.iter().flat_map(std::env::split_paths));
    directories.map(|d| d.join(name)).find(|p| p.is_file())
}
