//! `HISTORY`: the commands typed so far, as `SET HISTORY` keeps them.
use crate::app::SqlPlus;
use crate::command::{recognize, Command, Recognized};
use crate::input::read_file;
use crate::lexer::{lookup, Keyword, Words};
use crate::message::{sp2, Failure, Outcome};
use std::collections::VecDeque;

/// File in which an entry is edited.
const EDIT_FILE: &str = "history.buf";

/// What happens to the next line that is read from the terminal.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Next {
    /// It begins a command.
    #[default]
    Begins,
    /// It belongs to the last entry.
    Continues,
    /// It belongs to a command that is not kept.
    Ignored,
}

#[derive(Debug, Default)]
pub struct History {
    /// Commands of one or more lines, the oldest first.
    entries: VecDeque<String>,
    /// Number of commands that are kept; zero for none.
    size: usize,
    /// Position of the entry that was typed, chosen or asked for last. It may not exist.
    current: Option<usize>,
    next: Next,
}

/// Whether a command is kept. A logon may contain a password.
fn is_kept(line: &str) -> bool {
    let line = line.trim();
    let ignored = matches!(recognize(line), Recognized::Command(Command::Connect | Command::History | Command::Remark, _));
    !(line.is_empty() || line.starts_with("--") || ignored)
}

impl History {
    pub fn size(&self) -> usize {
        self.size
    }

    /// Changes the number of commands that are kept, and forgets those there are.
    pub fn resize(&mut self, size: usize) {
        self.size = size;
        self.entries.clear();
        self.next = Next::Ignored;
    }

    /// The next line begins a command.
    pub fn expect_command(&mut self) {
        self.next = Next::Begins;
    }

    /// Takes over a line from the terminal.
    pub fn record(&mut self, line: &str) {
        match self.next {
            _ if self.size == 0 => {}
            Next::Begins if is_kept(line) => {
                self.push(line.to_string());
                self.next = Next::Continues;
            }
            Next::Begins => self.next = Next::Ignored,
            Next::Continues => {
                if let Some(entry) = self.entries.back_mut() {
                    entry.push('\n');
                    entry.push_str(line);
                }
            }
            Next::Ignored => {}
        }
    }

    fn push(&mut self, entry: String) {
        while self.entries.len() >= self.size {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
        self.select_last();
    }

    fn delete(&mut self, position: usize) {
        self.entries.remove(position);
        self.select_last();
    }

    fn select_last(&mut self) {
        self.current = self.entries.len().checked_sub(1);
    }

    /// The numbered entries. An asterisk marks the current one.
    fn list(&self) -> String {
        let mut out = String::new();
        for (i, entry) in self.entries.iter().enumerate() {
            let number = i + 1;
            out += &if Some(i) == self.current { format!("*{number:2}") } else { format!("{number:3}") };
            out += "  ";
            out += &entry.trim_end().replace('\n', "\n     ");
            out.push('\n');
        }
        out
    }
}

#[derive(Debug, Clone, Copy)]
enum Action {
    Run,
    Edit,
    Delete,
}

impl SqlPlus {
    /// `HISTORY [[n] {RUN | EDIT | DELETE}]`, `HISTORY LIST` and `HISTORY CLEAR`
    pub fn history(&mut self, args: &str) -> Outcome {
        const ACTIONS: &[(Keyword, Action)] =
            &[(Keyword("run", 1), Action::Run), (Keyword("edit", 1), Action::Edit), (Keyword("delete", 1), Action::Delete)];
        if self.history.size == 0 {
            return Err(sp2!(1650, "History is off, use \"SET HIST[ORY] ON\" to enable History.").into());
        }
        if self.history.entries.is_empty() {
            return Err(sp2!(1651, "History list is empty.").into());
        }
        let wrong = || sp2!(1655, "History command syntax error.");
        let mut words = Words::new(args);
        let Some(first) = words.next()? else {
            self.out.message(&self.history.list());
            return Ok(());
        };
        let number = first.text.parse::<usize>().ok();
        let word = if number.is_some() { words.next()?.ok_or_else(|| sp2!(306, "Invalid option."))? } else { first };
        if !words.is_empty() {
            return Err(wrong().into());
        }
        if number.is_none() && word.is(Keyword("clear", 0)) {
            self.history.entries.clear();
            return Ok(());
        }
        if number.is_none() && word.is(Keyword("list", 0)) {
            self.out.message(&self.history.list());
            return Ok(());
        }
        let action = lookup(ACTIONS, &word.text);
        if let Some(n) = number {
            action.ok_or_else(wrong)?;
            self.history.current = n.checked_sub(1);
        }
        if number == Some(0) {
            return Err(sp2!(887, "History size specified is non numeric or outside the range").into());
        }
        let missing = || sp2!(1645, "Entry is not found in the History list.");
        let position = self.history.current.ok_or_else(missing)?;
        let entry = self.history.entries.get(position).ok_or_else(missing)?;
        let action = action.ok_or_else(wrong)?;
        match action {
            Action::Run => {
                self.replay = Some(entry.lines().map(str::to_string).collect());
            }
            Action::Edit => {
                let entry = entry.clone();
                self.edit_entry(&entry)?;
            }
            Action::Delete => self.history.delete(position),
        }
        Ok(())
    }

    /// Lets the user change an entry. The result is a new one.
    fn edit_entry(&mut self, entry: &str) -> Outcome {
        self.check_allowed(Command::Edit)?;
        std::fs::write(EDIT_FILE, format!("{}\n", entry.trim_end()))
            .map_err(|error| Failure::System { message: sp2!(110, "Cannot create save file \"{EDIT_FILE}\""), error })?;
        self.open_editor(EDIT_FILE)?;
        let edited = read_file(EDIT_FILE)
            .map_err(|error| Failure::System { message: sp2!(310, "unable to open file \"{EDIT_FILE}\""), error })?;
        let edited = edited.replace('\r', "").trim_end().to_string();
        if !edited.is_empty() {
            self.history.push(edited);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Input;
    use crate::output::Output;

    /// Runs commands as if they were typed.
    fn typed(commands: &'static str) -> String {
        let mut app = SqlPlus::new(Input::new(Box::new(commands.as_bytes())), Output::new(Box::new(std::io::sink())));
        app.silent = true;
        app.captured(SqlPlus::run)
    }

    #[test]
    fn commands_are_kept() {
        let text =
            typed("set history on\nshow history\n-- y\nconnect /\n\nremark x\nprompt a -\nb\nhistory\nlist\nhistory list\n");
        assert!(text.contains("  1  show history\n* 2  prompt a -\n     b\n\n"), "{text}");
        assert!(text.ends_with("  2  prompt a -\n     b\n* 3  list\n\n"), "{text}");
    }

    #[test]
    fn the_oldest_are_forgotten() {
        assert_eq!(typed("set history 2\nprompt 1\nprompt 2\nprompt 3\nhistory"), "1\n2\n3\n  1  prompt 2\n* 2  prompt 3\n\n");
    }

    #[test]
    fn entries_are_executed_again() {
        let text = typed("set history on\nprompt 1\nprompt 2 -\n3\nhistory 1 run\nhistory\nhistory 2 r\nprompt end");
        assert_eq!(text, "1\n2  3\n1\n* 1  prompt 1\n  2  prompt 2 -\n     3\n\n2  3\nend\n");
    }

    #[test]
    fn a_statement_ends_with_its_entry() {
        let text = typed("set history on\nselect 1\n\nhistory run\nlist\n");
        assert_eq!(text, "  1* select 1\n");
    }

    #[test]
    fn entries_are_deleted() {
        let start = "set history on\nprompt\nlist\nshow lno\n";
        for (command, left) in [("history 1 del", "  1  list\n* 2  show lno\n"), ("history delete", "  1  prompt\n* 2  list\n")] {
            let commands: &'static str = Box::leak(format!("{start}{command}\nhistory").into_boxed_str());
            assert!(typed(commands).contains(left), "{command}");
        }
        assert!(typed("set history on\nprompt\nhistory clear\nhistory").contains("SP2-1651"));
    }

    #[test]
    fn a_missing_entry_is_remembered() {
        let text = typed("set history on\nprompt a\nhistory 9 run\nhistory run\nhistory x\nhistory\nprompt b\nhistory run");
        let missing = "SP2-1645: Entry is not found in the History list.\n";
        assert_eq!(text, format!("a\n{missing}{missing}{missing}  1  prompt a\n\nb\nb\n"));
    }

    #[test]
    fn mistakes_are_reported() {
        for (command, code) in [
            ("1", "0306"),
            ("x", "1655"),
            ("1 x", "1655"),
            ("run 1", "1655"),
            ("cl", "1655"),
            ("l", "1655"),
            ("9 run", "1645"),
            ("0 run", "0887"),
        ] {
            let commands: &'static str = Box::leak(format!("set history on\nprompt\nhistory {command}").into_boxed_str());
            assert!(typed(commands).contains(&format!("SP2-{code}")), "{command}");
        }
        assert!(typed("history").contains("SP2-1650"));
    }
}
