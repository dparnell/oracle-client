//! The SQL buffer and the commands that edit, save and load it.
use crate::app::SqlPlus;
use crate::input::read_file;
use crate::lexer::{lookup, Keyword, Words};
use crate::message::{sp2, Failure, Message, Outcome};
use crate::output::{open_file, with_extension, FileMode};
use std::io::{self, Write};
use std::ops::RangeInclusive;

/// The last SQL statement or PL/SQL block, without its terminator.
#[derive(Debug, Default, Clone)]
pub struct Buffer {
    lines: Vec<String>,
    /// Index of the current line.
    current: usize,
}

impl Buffer {
    pub fn set(&mut self, text: &str) {
        self.lines = text.split('\n').map(str::to_string).collect();
        self.current = self.lines.len() - 1;
    }

    pub fn clear(&mut self) {
        *self = Buffer::default();
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    fn shown(&self, i: usize) -> String {
        format!("{:3}{} {}", i + 1, if i == self.current { '*' } else { ' ' }, self.lines[i]).trim_end().to_string()
    }

    /// Makes the last line of the range current and returns the lines as `LIST` shows them.
    fn list(&mut self, range: RangeInclusive<usize>) -> Vec<String> {
        self.current = *range.end();
        range.map(|i| self.shown(i)).collect()
    }

    fn all(&self) -> RangeInclusive<usize> {
        0..=self.lines.len() - 1
    }

    fn delete(&mut self, range: RangeInclusive<usize>) {
        self.current = *range.start();
        self.lines.drain(range);
        self.current = self.current.min(self.lines.len().saturating_sub(1));
    }

    /// Adds a line after the current one, or before all with `first`.
    fn insert(&mut self, line: &str, first: bool) {
        let at = if first || self.lines.is_empty() { 0 } else { self.current + 1 };
        self.lines.insert(at, line.to_string());
        self.current = at;
    }

    /// Reads the lines a command names: nothing, `n`, `n m`, with `*` and `LAST`.
    fn range(&self, args: &str) -> Outcome<Option<RangeInclusive<usize>>> {
        let mut words = args.split_whitespace();
        let Some(from) = words.next() else { return Ok(None) };
        let from = self.position(from, || sp2!(224, "invalid starting line number"))?;
        let to = match words.next() {
            Some(w) => self.position(w, || sp2!(225, "invalid ending line number"))?,
            None => from,
        };
        if from > to {
            return Err(sp2!(622, "Starting line number must be less than ending line number").into());
        }
        Ok(Some(from..=to))
    }

    fn position(&self, word: &str, invalid: impl Fn() -> Message) -> Outcome<usize> {
        if word == "*" {
            return Ok(self.current);
        }
        if Keyword("last", 1).matches(word) {
            return Ok(self.lines.len() - 1);
        }
        let n: usize = word.parse().map_err(|_| invalid())?;
        if n == 0 || n > self.lines.len() {
            return Err(sp2!(226, "Invalid line number ").into());
        }
        Ok(n - 1)
    }

    /// Applies `CHANGE /old/new/` to the current line.
    fn change(&mut self, args: &str) -> Outcome {
        let line = self.lines.get_mut(self.current).ok_or_else(|| sp2!(24, "Nothing to change."))?;
        let separator = args.chars().next().filter(|c| !c.is_alphanumeric()).ok_or_else(|| sp2!(25, "Invalid change string."))?;
        let mut parts = args[separator.len_utf8()..].splitn(3, separator);
        let old = parts.next().unwrap_or_default();
        let new = parts.next().unwrap_or_default();
        if old.is_empty() {
            return Err(sp2!(25, "Invalid change string.").into());
        }
        let found = find_pattern(line, old).ok_or_else(|| sp2!(23, "String not found."))?;
        line.replace_range(found, new);
        Ok(())
    }
}

/// Position of a text regardless of case. `...` stands for any text.
fn find_pattern(line: &str, pattern: &str) -> Option<std::ops::Range<usize>> {
    // Folding only ASCII letters keeps the positions valid for the line itself.
    let (line, pattern) = (line.to_ascii_lowercase(), pattern.to_ascii_lowercase());
    let Some((before, after)) = pattern.split_once("...") else {
        let start = line.find(&pattern)?;
        return Some(start..start + pattern.len());
    };
    let start = line.find(before)?;
    let from = start + before.len();
    let end = if after.is_empty() { line.len() } else { from + line[from..].find(after)? + after.len() };
    Some(start..end)
}

impl SqlPlus {
    fn no_lines(&self) -> Failure {
        sp2!(223, "No lines in {} buffer.", self.settings.buffer).into()
    }

    /// `LIST [n | n m | * | LAST ...]`
    pub fn list(&mut self, args: &str) -> Outcome {
        if self.buffer.is_empty() {
            return Err(self.no_lines());
        }
        let range = self.buffer.range(args)?.unwrap_or_else(|| self.buffer.all());
        for line in self.buffer.list(range) {
            self.out.message(&line);
        }
        Ok(())
    }

    /// Shows the current line after it was changed.
    fn show_current_line(&mut self) {
        let line = self.buffer.shown(self.buffer.current);
        self.out.message(&line);
    }

    /// `DEL [n | n m | * | LAST ...]`
    pub fn delete_lines(&mut self, args: &str) -> Outcome {
        if self.buffer.is_empty() {
            return Err(sp2!(26, "No lines to delete.").into());
        }
        let current = self.buffer.current;
        let range = self.buffer.range(args)?.unwrap_or(current..=current);
        self.buffer.delete(range);
        Ok(())
    }

    /// `APPEND text`
    pub fn append(&mut self, args: &str) -> Outcome {
        if args.trim().is_empty() {
            return Err(sp2!(4, "Nothing to append.").into());
        }
        // One blank belongs to the command.
        let text = args.strip_prefix(' ').unwrap_or(args);
        if self.buffer.is_empty() {
            self.buffer.set(text);
            return Ok(());
        }
        let current = self.buffer.current;
        self.buffer.lines[current].push_str(text);
        self.show_current_line();
        Ok(())
    }

    /// `CHANGE sepchar old [sepchar [new [sepchar]]]`
    pub fn change(&mut self, args: &str) -> Outcome {
        self.buffer.change(args.trim_start())?;
        self.show_current_line();
        Ok(())
    }

    /// `INPUT [text]`. Without text, lines are read until an empty one.
    pub fn insert_lines(&mut self, args: &str) -> Outcome {
        let text = args.trim();
        if !text.is_empty() {
            self.buffer.insert(text, false);
            return Ok(());
        }
        loop {
            let number = if self.buffer.is_empty() { 1 } else { self.buffer.current + 2 };
            let prompt = self.line_prompt(number);
            match self.read_line(&prompt)? {
                Some(line) if !line.trim().is_empty() => self.buffer.insert(&line, false),
                _ => return Ok(()),
            }
        }
    }

    /// A line number makes that line current; text after it replaces the line.
    pub fn edit_line(&mut self, number: usize, text: &str) -> Outcome {
        let text = text.trim();
        if number == 0 && !text.is_empty() {
            self.buffer.insert(text, true);
            return Ok(());
        }
        if self.buffer.is_empty() && text.is_empty() {
            return Err(self.no_lines());
        }
        let count = self.buffer.lines.len();
        if text.is_empty() {
            if number == 0 || number > count {
                return Err(sp2!(226, "Invalid line number ").into());
            }
            self.buffer.current = number - 1;
            self.show_current_line();
        } else if number > count {
            self.buffer.lines.push(text.to_string());
            self.buffer.current = count;
        } else {
            self.buffer.lines[number - 1] = text.to_string();
            self.buffer.current = number - 1;
        }
        Ok(())
    }

    // ---- Files --------------------------------------------------------------------------------------------------

    /// `SAVE file [CREATE | REPLACE | APPEND]`
    pub fn save(&mut self, args: &str) -> Outcome {
        const MODES: &[(Keyword, FileMode)] = &[
            (Keyword("create", 2), FileMode::Create),
            (Keyword("replace", 3), FileMode::Replace),
            (Keyword("append", 2), FileMode::Append),
        ];
        let mut words = Words::new(args);
        let name = words.next()?.ok_or_else(|| sp2!(105, "Illegal, or missing, entity name"))?.text;
        let mode = match words.next()? {
            Some(w) => lookup(MODES, &w.text).ok_or_else(|| sp2!(116, "Illegal SAVE command"))?,
            None => FileMode::Create,
        };
        if self.buffer.is_empty() {
            return Err(sp2!(107, "Nothing to save.").into());
        }
        let name = with_extension(&name, &self.settings.suffix);
        let existed = std::path::Path::new(&name).exists();
        let text = self.buffer.text() + "\n/\n";
        open_file(&name, mode).and_then(|mut f| f.write_all(text.as_bytes())).map_err(|error| match error.kind() {
            io::ErrorKind::AlreadyExists => {
                sp2!(540, "File \"{name}\" already exists.\nUse \"SAVE filename[.ext] REPLACE\".").into()
            }
            _ => Failure::System { message: sp2!(110, "Cannot create save file \"{name}\""), error },
        })?;
        self.out.message(&match (mode, existed) {
            (FileMode::Append, true) => format!("Appended file to {name}"),
            (FileMode::Replace, _) => format!("Wrote file {name}"),
            _ => format!("Created file {name}"),
        });
        Ok(())
    }

    /// `GET file [LIST | NOLIST]`
    pub fn get(&mut self, args: &str) -> Outcome {
        let mut words = Words::new(args);
        let name = words.next()?.ok_or_else(|| sp2!(105, "Illegal, or missing, entity name"))?.text;
        let list = match words.next()? {
            None => true,
            Some(w) => lookup(&[(Keyword("list", 0), true), (Keyword("nolist", 0), false)], &w.text)
                .ok_or_else(|| sp2!(423, "Illegal GET command"))?,
        };
        let name = with_extension(&name, &self.settings.suffix);
        self.load_buffer(&name)?;
        if list {
            self.list("")
        } else {
            Ok(())
        }
    }

    /// Fills the buffer from a file, without the terminator at the end.
    fn load_buffer(&mut self, name: &str) -> Outcome {
        let text = read_file(name).map_err(|error| Failure::System { message: sp2!(160, "unable to open \"{name}\""), error })?;
        let text = text.replace("\r\n", "\n");
        let text = text.trim_end();
        let text = text.strip_suffix("\n/").unwrap_or(text).trim_end();
        if text.is_empty() {
            self.buffer.clear();
        } else {
            self.buffer.set(text);
        }
        Ok(())
    }

    /// `EDIT [file]`. Without a file the buffer is edited.
    pub fn edit(&mut self, args: &str) -> Outcome {
        let name = Words::new(args).next()?.map(|w| with_extension(&w.text, &self.settings.suffix));
        let of_buffer = name.is_none();
        let name = name.unwrap_or_else(|| self.settings.edit_file.clone());
        if of_buffer {
            if self.buffer.is_empty() {
                return Err(sp2!(107, "Nothing to save.").into());
            }
            std::fs::write(&name, self.buffer.text() + "\n/\n")
                .map_err(|error| Failure::System { message: sp2!(110, "Cannot create save file \"{name}\""), error })?;
            self.out.message(&format!("Wrote file {name}\n"));
        }
        self.open_editor(&name)?;
        if of_buffer {
            self.load_buffer(&name)?;
            return self.list("");
        }
        Ok(())
    }

    /// Runs the program that `_EDITOR` names and waits for its end.
    pub fn open_editor(&mut self, name: &str) -> Outcome {
        self.out.flush();
        let editor = self.defines.text("_EDITOR").to_string();
        let mut parts = editor.split_whitespace();
        let program = parts.next().unwrap_or(if cfg!(windows) { "notepad" } else { "vi" });
        std::process::Command::new(program)
            .args(parts)
            .arg(name)
            .status()
            .map_err(|error| Failure::System { message: sp2!(646, "Unable to complete EDIT command"), error })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(text: &str) -> Buffer {
        let mut b = Buffer::default();
        b.set(text);
        b
    }

    #[test]
    fn changes_ignore_case_and_know_wildcards() {
        for (line, change, result) in [
            ("select A, b", "/a/zz/", "select zz, b"),
            ("select zz, b", "/zz...", "select "),
            ("select zz, b", "/...zz/x", "x, b"),
            ("(foo bar)", ";o...a;X", "(fXr)"),
            ("a/b", ".A/B.c/d", "c/d"),
        ] {
            let mut b = buffer(line);
            b.change(change).unwrap();
            assert_eq!(b.text(), result, "{change}");
        }
        assert!(buffer("a").change("/b/c").is_err() && buffer("a").change("b").is_err());
    }

    #[test]
    fn ranges() {
        let b = buffer("a\nb\nc");
        assert_eq!(b.range("1 last").unwrap(), Some(0..=2));
        assert_eq!(b.range("*").unwrap(), Some(2..=2));
        assert_eq!(b.range("").unwrap(), None);
        for (args, code) in [("2 1", 622), ("4", 226), ("x", 224), ("1 x", 225)] {
            assert!(matches!(b.range(args), Err(Failure::Command(m)) if m.code == code), "{args}");
        }
    }

    #[test]
    fn deleting_keeps_a_valid_current_line() {
        let mut b = buffer("a\nb\nc");
        b.delete(2..=2);
        assert_eq!(b.list(0..=1), ["  1  a", "  2* b"]);
        b.delete(0..=1);
        assert!(b.is_empty());
    }
}
