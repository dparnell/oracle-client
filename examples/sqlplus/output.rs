//! Everything that is written to the terminal and to the spool file.
use crate::message::Message;
use crate::settings::{Markup, Settings};
use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::Path;

const END_OF_LINE: &str = if cfg!(windows) { "\r\n" } else { "\n" };

/// How an existing spool file is treated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileMode {
    Create,
    Replace,
    Append,
}

/// Opens a file for writing. `Create` fails with [`io::ErrorKind::AlreadyExists`] if there is one.
pub fn open_file(path: impl AsRef<Path>, mode: FileMode) -> io::Result<File> {
    let mut options = OpenOptions::new();
    match mode {
        FileMode::Create => options.write(true).create_new(true),
        FileMode::Replace => options.write(true).create(true).truncate(true),
        FileMode::Append => options.append(true).create(true),
    };
    options.open(path)
}

struct Spool {
    name: String,
    file: BufWriter<File>,
    /// The file is an HTML document of its own, which needs an end.
    document: bool,
}

/// The settings that apply to output.
#[derive(Debug, Clone, Default)]
struct Format {
    html: bool,
    /// Columns are laid out with blanks although the output is HTML.
    preformat: bool,
    entity_map: bool,
    tab: bool,
    trim_output: bool,
    trim_spool: bool,
    line_size: usize,
}

pub struct Output {
    terminal: Box<dyn Write>,
    spool: Option<Spool>,
    format: Format,
    /// Cleared while a script runs with `SET TERMOUT OFF`.
    visible: bool,
    /// Where output goes instead, for tests.
    capture: Option<String>,
}

impl Output {
    pub fn new(terminal: Box<dyn Write>) -> Output {
        Output { terminal, spool: None, format: Format { tab: true, ..Format::default() }, visible: true, capture: None }
    }

    /// Takes over the markup alone, as the command line does.
    pub fn adopt_markup(&mut self, m: &Markup) {
        self.format.html = m.is_html();
        self.format.preformat = m.preformat;
        self.format.entity_map = m.entity_map;
        self.format.tab &= !m.csv.on;
    }

    /// Writes the message about a wrong command. Tab stops count from the end of its number.
    pub fn mistake(&mut self, message: &Message) {
        self.put(&message.number(), false);
        let mut text = message.text.trim_end_matches(' ');
        // The original writes this one in two parts.
        if let Some(at) = text.find("missing terminating quote").filter(|_| self.format.html) {
            self.markup(&format!("{}<br>", self.escape(&text[..at])));
            text = &text[at..];
        }
        self.message(text);
    }

    /// Takes over the settings that concern output.
    pub fn adopt(&mut self, s: &Settings) {
        self.format = Format {
            html: s.markup.is_html(),
            preformat: s.markup.preformat,
            entity_map: s.markup.entity_map,
            tab: s.tab && !s.markup.csv.on,
            trim_output: s.trim_output,
            trim_spool: s.trim_spool,
            line_size: s.line_size as usize,
        };
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }

    pub fn is_html(&self) -> bool {
        self.format.html
    }

    /// Whether columns are cells of HTML tables.
    pub fn has_tables(&self) -> bool {
        self.format.html && !self.format.preformat
    }

    /// Writes a message of one or more lines.
    pub fn message(&mut self, text: &str) {
        let text = self.escape(text);
        for line in text.split('\n') {
            self.put(line, true);
        }
        self.message_end();
    }

    pub fn line_size(&self) -> usize {
        self.format.line_size
    }

    /// Ends a message. Only HTML shows it.
    pub fn message_end(&mut self) {
        if self.format.html {
            self.put("<br>", true);
        }
    }

    /// Writes lines that need no line break in HTML, because they stand in a block of their own.
    pub fn put_text(&mut self, text: &str) {
        let text = self.escape(text);
        self.markup(&text);
    }

    /// Like [`Output::markup`], but never replaces blanks by tabs.
    pub fn markup_with_blanks(&mut self, text: &str) {
        let tab = std::mem::replace(&mut self.format.tab, false);
        self.markup(text);
        self.format.tab = tab;
    }

    /// Writes a line of a report. Unless trailing blanks are trimmed it is filled up to the line size.
    pub fn line(&mut self, text: &str) {
        let trimmed = text.trim_end_matches(' ');
        if self.has_tables() || self.format.trim_output && self.format.trim_spool {
            return self.put(&self.escape(trimmed), true);
        }
        self.trimmed(&self.escape(&format!("{trimmed:<0$}", self.format.line_size)));
    }

    /// Writes a line without the blanks at its end where the settings demand that.
    fn trimmed(&mut self, text: &str) {
        let trimmed = text.trim_end_matches(' ');
        self.put_both(
            if self.format.trim_output { trimmed } else { text },
            if self.format.trim_spool { trimmed } else { text },
            true,
        );
    }

    /// Writes a line of a database error.
    pub fn error_line(&mut self, text: &str) {
        self.trimmed(&self.escape(text));
        self.message_end();
    }

    pub fn blank_lines(&mut self, count: usize) {
        for _ in 0..count {
            self.put("", true);
        }
    }

    /// Writes HTML that is already marked up.
    pub fn markup(&mut self, text: &str) {
        for line in text.split('\n') {
            self.put(line, true);
        }
    }

    /// Writes text that input is expected to follow on the same line.
    pub fn prompt(&mut self, text: &str) {
        let text = self.escape(text);
        self.put(&text, false);
    }

    /// Records a line typed at a prompt. The terminal has echoed it already.
    pub fn typed(&mut self, text: &str) {
        let text = self.escape(text);
        self.put_spool(&text, true);
    }

    /// Ends the line of a command or a substitution value in HTML.
    pub fn end_command(&mut self) {
        self.message_end();
    }

    /// Escapes the characters that are special in HTML, if the output is HTML.
    pub fn escape(&self, text: &str) -> String {
        if self.format.html && self.format.entity_map {
            escape_html(text)
        } else {
            text.to_string()
        }
    }

    fn put(&mut self, text: &str, end: bool) {
        self.put_both(text, text, end);
    }

    fn put_both(&mut self, terminal: &str, spool: &str, end: bool) {
        if let Some(captured) = &mut self.capture {
            captured.push_str(spool);
            captured.push_str(if end { "\n" } else { "" });
            return;
        }
        if self.visible {
            // Nothing sensible can be done when the terminal is gone.
            let _ = if self.format.tab && end {
                self.terminal.write_all(compress(terminal).as_bytes())
            } else {
                self.terminal.write_all(terminal.as_bytes())
            };
            if end {
                let _ = self.terminal.write_all(END_OF_LINE.as_bytes());
            }
        }
        self.put_spool(spool, end);
    }

    fn put_spool(&mut self, text: &str, end: bool) {
        if let Some(s) = &mut self.spool {
            let _ = write!(s.file, "{text}{}", if end { END_OF_LINE } else { "" });
        }
    }

    pub fn flush(&mut self) {
        let _ = self.terminal.flush();
    }

    // ---- Spooling -----------------------------------------------------------------------------------------------

    pub fn is_spooling(&self) -> bool {
        self.spool.is_some()
    }

    pub fn spool_name(&self) -> Option<&str> {
        self.spool.as_ref().map(|s| s.name.as_str())
    }

    /// Starts writing to a file. With `document`, the start of an HTML document comes first.
    pub fn start_spool(&mut self, name: &str, mode: FileMode, document: Option<&str>) -> io::Result<()> {
        self.stop_spool();
        let mut file = BufWriter::new(open_file(name, mode)?);
        if let Some(head) = document {
            write!(file, "{}{END_OF_LINE}", head.replace('\n', END_OF_LINE))?;
        }
        self.spool = Some(Spool { name: name.to_string(), file, document: document.is_some() });
        Ok(())
    }

    /// Ends spooling, if there is any. Returns the name of the file.
    pub fn stop_spool(&mut self) -> Option<String> {
        let mut spool = self.spool.take()?;
        if spool.document {
            let _ = write!(spool.file, "</body>{END_OF_LINE}</html>{END_OF_LINE}");
        }
        let _ = spool.file.flush();
        Some(spool.name)
    }

    // ---- Capturing ----------------------------------------------------------------------------------------------

    /// Collects what is written from now on instead of showing it.
    #[cfg(test)]
    pub fn start_capture(&mut self) {
        self.capture = Some(String::new());
    }

    /// Ends capturing and returns what was collected.
    #[cfg(test)]
    pub fn end_capture(&mut self) -> String {
        self.capture.take().unwrap_or_default()
    }
}

/// Escapes the characters that are special in HTML.
pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// Replaces two or more blanks before a tab stop by a tab, but not those at the end.
fn compress(text: &str) -> String {
    const STOP: usize = 8;
    let mut out = String::with_capacity(text.len());
    let mut blanks = 0;
    let mut column = 0;
    let end = text.trim_end_matches(' ').len();
    for c in text[..end].chars() {
        column += 1;
        match c {
            ' ' if column % STOP == 0 && blanks > 0 => {
                out.push('\t');
                blanks = 0;
            }
            ' ' if column % STOP == 0 => out.push(' '),
            ' ' => blanks += 1,
            c => {
                out.extend(std::iter::repeat_n(' ', blanks));
                blanks = 0;
                out.push(c);
                if c == '\t' {
                    column = column.next_multiple_of(STOP);
                }
            }
        }
    }
    out + &text[end..]
}

/// Fits a file name's extension: `name` has one if there is a dot after the last separator.
pub fn with_extension(name: &str, extension: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    if base.contains('.') {
        name.to_string()
    } else {
        format!("{name}.{extension}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blanks_become_tabs_at_stops() {
        assert_eq!(compress("a       b"), "a\tb");
        assert_eq!(compress("1234567 8"), "1234567 8");
        assert_eq!(compress("1234567         7"), "1234567 \t7");
        assert_eq!(compress("123456  8"), "123456\t8");
        assert_eq!(compress("1234567  8"), "1234567  8");
        assert_eq!(compress("a b  c   d    e"), "a b  c\t d    e");
        assert_eq!(compress("x        y|"), "x\t y|");
        assert_eq!(compress("a       b           "), "a\tb           ");
    }

    #[test]
    fn extensions() {
        assert_eq!(with_extension("a/b.c/d", "sql"), "a/b.c/d.sql");
        assert_eq!(with_extension("d.txt", "sql"), "d.txt");
    }

    #[test]
    fn html_is_escaped() {
        assert_eq!(escape_html("a<\"b\">&'"), "a&lt;&quot;b&quot;&gt;&amp;'");
    }
}
