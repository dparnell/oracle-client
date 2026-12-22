//! Substitution variables: `DEFINE`, `UNDEFINE`, and replacing `&name` in commands.
use crate::app::SqlPlus;
use crate::lexer::Words;
use crate::message::{sp2, Outcome};

/// Value of a substitution variable.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    /// Already formatted.
    Number(String),
    BinaryFloat(String),
    BinaryDouble(String),
}

impl Value {
    pub fn text(&self) -> &str {
        match self {
            Value::Text(t) | Value::Number(t) | Value::BinaryFloat(t) | Value::BinaryDouble(t) => t,
        }
    }
}

/// The variables, in the order of their definition. Names are upper case.
#[derive(Debug, Default)]
pub struct Defines {
    list: Vec<(String, Value)>,
}

impl Defines {
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.list.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v)
    }

    pub fn text(&self, name: &str) -> &str {
        self.get(name).map_or("", Value::text)
    }

    pub fn set(&mut self, name: &str, value: Value) {
        match self.list.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
            Some((_, v)) => *v = value,
            None => self.list.push((name.to_uppercase(), value)),
        }
    }

    pub fn set_text(&mut self, name: &str, value: impl Into<String>) {
        self.set(name, Value::Text(value.into()));
    }

    /// Replaces the variables in `SET SQLPROMPT`. `_USER` and the like are known there without a prefix.
    pub fn replace_in_prompt(&self, prompt: &str, prefix: char) -> String {
        let mut out = String::new();
        let mut rest = prompt;
        while let Some(i) = rest.find([prefix, '_']) {
            out += &rest[..i];
            let word = rest[i..].trim_start_matches(prefix);
            let end = word.find(|c| !is_name_character(c)).unwrap_or(word.len());
            let marked = rest[i..].starts_with(prefix);
            match self.get(&word[..end]) {
                Some(v) if marked || word.starts_with('_') => out += v.text(),
                _ => out += &rest[i..rest.len() - word.len() + end],
            }
            rest = &word[end..];
            // A period may end the name, as elsewhere.
            rest = if marked { rest.strip_prefix('.').unwrap_or(rest) } else { rest };
        }
        out + rest
    }

    pub fn remove(&mut self, name: &str) {
        self.list.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
    }

    fn describe(name: &str, value: &Value) -> String {
        match value {
            Value::Text(t) => format!("DEFINE {name:<15} = \"{t}\" (CHAR)"),
            Value::Number(t) => format!("DEFINE {name:<15} = {t:>10} (NUMBER)"),
            Value::BinaryFloat(t) => format!("DEFINE {name:<15} = {t:>10} (BINARY_FLOAT)"),
            Value::BinaryDouble(t) => format!("DEFINE {name:<15} = {t:>10} (BINARY_DOUBLE)"),
        }
    }
}

const LONGEST_NAME: usize = 30;

pub fn is_name_character(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$' | '#')
}

/// Checks the name of a substitution variable.
pub fn check_name(name: &str) -> Outcome {
    if name.chars().count() > LONGEST_NAME {
        let start: String = name.chars().take(5).collect();
        return Err(sp2!(318, "symbol name beginning \"{start}...\" is too long (max {LONGEST_NAME})").into());
    }
    if name.is_empty() || !name.chars().all(is_name_character) {
        return Err(sp2!(553, "Illegal variable name \"{name}\".").into());
    }
    Ok(())
}

impl SqlPlus {
    /// `DEFINE [name [= text]]`
    pub fn define(&mut self, args: &str) -> Outcome {
        let args = args.trim();
        if args.is_empty() {
            for (name, value) in &self.defines.list {
                self.out.message(&Defines::describe(name, value));
            }
            return Ok(());
        }
        let end = args.find(|c| !is_name_character(c)).unwrap_or(args.len());
        let (name, rest) = (&args[..end], args[end..].trim_start());
        if name.chars().count() > LONGEST_NAME {
            // The original goes on with an empty name.
            self.report(check_name(name).expect_err("the name is too long"));
            return check_name("");
        }
        check_name(name)?;
        if rest.is_empty() {
            let value = self.defines.get(name).ok_or_else(|| sp2!(135, "symbol {name} is UNDEFINED"))?;
            self.out.message(&Defines::describe(&name.to_uppercase(), value));
            return Ok(());
        }
        let text = rest.strip_prefix('=').ok_or_else(|| sp2!(136, "DEFINE requires an equal sign (=)"))?;
        let word = Words::new(text).next()?.ok_or_else(|| sp2!(137, "DEFINE requires a value following equal sign"))?;
        self.defines.set_text(name, word.text);
        Ok(())
    }

    /// `UNDEFINE name ...`
    pub fn undefine(&mut self, args: &str) -> Outcome {
        for name in args.split_whitespace() {
            if name.chars().count() > LONGEST_NAME {
                check_name(name)?;
            }
            self.defines.remove(name);
        }
        Ok(())
    }

    /// Replaces the references to substitution variables, asking for the values of undefined ones.
    ///
    /// With `verify`, lines that change are shown before and after, as `SET VERIFY ON` demands.
    pub fn substitute(&mut self, text: &str, verify: bool) -> Outcome<String> {
        let Some(prefix) = self.settings.define.filter(|p| text.contains(*p)) else {
            return Ok(match self.settings.escape {
                Some(e) if self.settings.define.is_some() => remove_escapes(text, e),
                _ => text.to_string(),
            });
        };
        let mut lines = Vec::new();
        for (i, line) in text.split('\n').enumerate() {
            let replaced = self.substitute_line(line, prefix)?;
            if verify && self.settings.verify && line.contains(prefix) {
                self.out.message(&format!("old{:4}: {line}", i + 1));
                self.out.message(&format!("new{:4}: {replaced}", i + 1));
            }
            lines.push(replaced);
        }
        Ok(lines.join("\n"))
    }

    fn substitute_line(&mut self, line: &str, prefix: char) -> Outcome<String> {
        let mut out = String::new();
        let mut rest = line;
        while let Some(c) = rest.chars().next() {
            rest = &rest[c.len_utf8()..];
            if Some(c) == self.settings.escape {
                let next = rest.chars().next();
                if let Some(n) = next {
                    rest = &rest[n.len_utf8()..];
                    out.push(n);
                }
                continue;
            }
            if c != prefix {
                out.push(c);
                continue;
            }
            let start = rest.strip_prefix(prefix);
            let keep = start.is_some();
            let after = start.unwrap_or(rest).trim_start();
            let ends_name = |c| !is_name_character(c) || Some(c) == self.settings.concat;
            let end = after.find(ends_name).unwrap_or(after.len());
            let name = &after[..end];
            if name.is_empty() {
                self.report(sp2!(317, "expected symbol name is missing").into());
                out.push(c);
                continue;
            }
            if let Err(f) = check_name(name) {
                self.report(f);
                out.push(c);
                continue;
            }
            rest = &after[end..];
            if let Some(concat) = self.settings.concat {
                rest = rest.strip_prefix(concat).unwrap_or(rest);
            }
            out += &self.symbol(name, keep)?;
        }
        Ok(out)
    }

    /// Value of a variable. One that is not defined is asked for, and with `keep` stays defined.
    fn symbol(&mut self, name: &str, keep: bool) -> Outcome<String> {
        self.refresh_date();
        if let Some(v) = self.defines.get(name) {
            return Ok(v.text().to_string());
        }
        self.out.prompt(&format!("Enter value for {}: ", name.to_lowercase()));
        let value = self.answer(false)?.unwrap_or_default();
        self.out.end_command();
        if keep {
            self.defines.set_text(name, value.clone());
        }
        Ok(value)
    }

    /// Whether a word may be the name of a variable that `EXIT` refers to.
    pub fn define_as_number(&self, name: &str) -> Option<i64> {
        self.defines.get(name).and_then(|v| v.text().trim().parse().ok())
    }
}

fn remove_escapes(text: &str, escape: char) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == escape {
            out.extend(chars.next());
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> SqlPlus {
        let mut app = SqlPlus::for_tests();
        app.defines.set_text("x", "1");
        app
    }

    #[test]
    fn variables_are_replaced() {
        let mut app = app();
        assert_eq!(app.substitute("&x &X. & x.. &x.y", false).unwrap(), "1 1 1. 1y");
        app.settings.escape = Some('\\');
        assert_eq!(app.substitute("\\&x &x", false).unwrap(), "&x 1");
        app.settings.define = None;
        assert_eq!(app.substitute("&x", false).unwrap(), "&x");
    }

    #[test]
    fn verify_shows_old_and_new() {
        let mut app = app();
        let mut out = String::new();
        let mut result = Ok(String::new());
        let text = "select &x\nfrom dual";
        out += &app.captured(|a| result = a.substitute(text, true));
        assert_eq!(result.unwrap(), "select 1\nfrom dual");
        assert_eq!(out, "old   1: select &x\nnew   1: select 1\n");
    }

    #[test]
    fn names_are_checked() {
        assert!(check_name("a_1$#").is_ok());
        assert!(check_name("a-b").is_err() && check_name("").is_err() && check_name(&"x".repeat(31)).is_err());
    }
}
