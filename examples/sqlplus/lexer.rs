//! Splitting SQL*Plus commands into words, and matching abbreviated keywords.
use crate::message::{sp2, Message};

/// A keyword and the number of letters that must be given. Zero means that it cannot be shortened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keyword(pub &'static str, pub usize);

impl Keyword {
    pub fn matches(self, word: &str) -> bool {
        let Keyword(name, least) = self;
        let least = if least == 0 { name.len() } else { least };
        word.len() >= least && word.len() <= name.len() && name.as_bytes()[..word.len()].eq_ignore_ascii_case(word.as_bytes())
    }
}

/// Finds the value belonging to a word in a table of keywords. The first match wins.
pub fn lookup<T: Copy>(table: &[(Keyword, T)], word: &str) -> Option<T> {
    table.iter().find(|(k, _)| k.matches(word)).map(|(_, v)| *v)
}

/// A word of a command. Quotes are removed from `text` but not from `raw`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word<'a> {
    pub text: String,
    pub raw: &'a str,
    pub quoted: bool,
}

impl Word<'_> {
    pub fn is(&self, keyword: Keyword) -> bool {
        !self.quoted && keyword.matches(&self.text)
    }
}

/// The words of a command that have not been consumed yet.
#[derive(Debug, Clone)]
pub struct Words<'a> {
    rest: &'a str,
    /// Quotes that are not closed belong to an ordinary word instead of being a mistake.
    lenient: bool,
}

impl<'a> Words<'a> {
    pub fn new(text: &'a str) -> Words<'a> {
        Words { rest: text.trim(), lenient: false }
    }

    /// Words of `SET`, where only [`Words::next_text`] insists on closed quotes.
    pub fn lenient(text: &'a str) -> Words<'a> {
        Words { lenient: true, ..Words::new(text) }
    }

    /// Everything not consumed yet.
    pub fn rest(&self) -> &'a str {
        self.rest
    }

    pub fn is_empty(&self) -> bool {
        self.rest.is_empty()
    }

    /// The next word. A quoted string is one word; a doubled quote stands for itself.
    pub fn next(&mut self) -> Result<Option<Word<'a>>, Message> {
        let s = self.rest;
        let Some(first) = s.chars().next() else { return Ok(None) };
        let quoted = if first == '\'' || first == '"' { unquote(s, first) } else { None };
        let (text, length, quoted) = match quoted {
            Some((text, length)) => (text, length, true),
            None if (first == '\'' || first == '"') && !self.lenient => {
                let shown = excerpt(s);
                return Err(sp2!(0, "{shown} missing terminating quote ({first})."));
            }
            None => {
                let end = s.find(char::is_whitespace).unwrap_or(s.len());
                (s[..end].to_string(), end, false)
            }
        };
        self.rest = s[length..].trim_start();
        Ok(Some(Word { text, raw: &s[..length], quoted }))
    }

    /// The next word where names are expected. Like the original, this also finds a name in front of something that is
    /// not a letter, as in `LINESIZE70`: the rest is then a word of its own. Quotes have no meaning here.
    pub fn next_name(&mut self, is_name: impl Fn(&str) -> bool) -> Option<&'a str> {
        let s = self.rest;
        let end = s.find(char::is_whitespace).unwrap_or(s.len());
        let letters = s.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(s.len());
        let end = if !is_name(&s[..end]) && is_name(&s[..letters]) { letters } else { end };
        self.rest = s[end..].trim_start();
        Some(&s[..end]).filter(|name| !name.is_empty())
    }

    /// The next word where a text is expected.
    pub fn next_text(&mut self) -> Result<Option<Word<'a>>, Message> {
        let lenient = std::mem::take(&mut self.lenient);
        let word = self.next();
        self.lenient = lenient;
        word
    }

    /// The next word without consuming it. An unterminated string counts as no word.
    pub fn peek(&self) -> Option<Word<'a>> {
        self.clone().next().ok().flatten()
    }

    /// Consumes the next word if it is the given keyword.
    pub fn accept(&mut self, keyword: Keyword) -> bool {
        let found = self.peek().is_some_and(|w| w.is(keyword));
        if found {
            let _ = self.next();
        }
        found
    }

    /// Consumes the next word if the table has a value for it.
    pub fn accept_from<T: Copy>(&mut self, table: &[(Keyword, T)]) -> Option<T> {
        let w = self.peek().filter(|w| !w.quoted)?;
        let value = lookup(table, &w.text)?;
        let _ = self.next();
        Some(value)
    }
}

/// Reads a string that starts with `quote`: its content and its length in the source.
fn unquote(s: &str, quote: char) -> Option<(String, usize)> {
    let mut text = String::new();
    let mut chars = s.char_indices().skip(1).peekable();
    while let Some((i, c)) = chars.next() {
        if c != quote {
            text.push(c);
        } else if chars.peek().is_some_and(|&(_, next)| next == quote) {
            text.push(quote);
            chars.next();
        } else {
            return Some((text, i + 1));
        }
    }
    None
}

/// `string "abc"` or `string beginning "abcdefghij..."`, as messages show an offending string.
pub fn excerpt(s: &str) -> String {
    if s.chars().count() > 10 {
        let start: String = s.chars().take(10).collect();
        format!("string beginning \"{start}...\"")
    } else {
        format!("string \"{s}\"")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keywords_may_be_shortened() {
        let k = Keyword("linesize", 3);
        assert!(k.matches("lin") && k.matches("LINES") && k.matches("linesize"));
        assert!(!k.matches("li") && !k.matches("linesizes") && !k.matches("line_"));
        assert!(!Keyword("sum", 0).matches("su"));
    }

    #[test]
    fn words_and_strings() {
        let mut w = Words::new("  a 'it''s' \"b c\"d ");
        assert_eq!(w.next().unwrap().unwrap().text, "a");
        let s = w.next().unwrap().unwrap();
        assert_eq!((s.text.as_str(), s.raw, s.quoted), ("it's", "'it''s'", true));
        assert_eq!(w.next().unwrap().unwrap().text, "b c");
        assert_eq!(w.next().unwrap().unwrap().text, "d");
        assert_eq!(w.next().unwrap(), None);
        assert!(Words::new("'open").next().is_err());
    }

    #[test]
    fn names_end_before_other_characters() {
        let mut w = Words::new("con_id lines70 pages_x 'lines' x5");
        let names: Vec<_> = std::iter::from_fn(|| w.next_name(|n| ["con_id", "con", "lines", "pages"].contains(&n))).collect();
        assert_eq!(names, ["con_id", "lines", "70", "pages", "_x", "'lines'", "x5"]);
    }
}
