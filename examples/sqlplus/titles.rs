//! `TTITLE`, `BTITLE`, `REPHEADER` and `REPFOOTER`: texts around pages and reports.
use crate::app::SqlPlus;
use crate::format::{format_number, general_number};
use crate::lexer::{Keyword, Words};
use crate::message::{sp2, Outcome};
use crate::settings::{on_off, OFF, ON};
use oraclient::Number;

/// Part of a title.
#[derive(Debug, Clone, PartialEq)]
enum Item {
    Left,
    Center,
    Right,
    /// Moves to a position.
    Column(usize),
    /// Moves forward, or back if negative.
    Tab(i64),
    /// Starts new lines. Zero returns to the start of the line.
    Skip(usize),
    Bold,
    /// Format of the following numbers.
    Format(String),
    Text(String),
    Variable(String),
}

#[derive(Debug, Clone, Default, PartialEq)]
enum Spec {
    /// Nothing was given yet.
    #[default]
    Missing,
    /// Text without any clause: it is centered under a line with the date and the page number.
    Plain(String),
    Items {
        source: String,
        items: Vec<Item>,
    },
}

#[derive(Debug, Clone, Default)]
pub struct Title {
    pub on: bool,
    /// Whether the text has a page of its own. Only for `REPHEADER` and `REPFOOTER`.
    pub page: bool,
    /// Set for `REPHEADER` and `REPFOOTER`, which have no old form.
    of_report: bool,
    spec: Spec,
}

/// A line of a title.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TitleLine {
    pub text: String,
    /// What is on the left, in the center and on the right.
    pub parts: [String; 3],
}

/// The contents of a title on a certain page.
pub enum PagedTitle {
    Plain { date: Option<String>, centered: Vec<String>, page: u32 },
    Lines(Vec<TitleLine>),
}

impl PagedTitle {
    /// The title as text. An old-form top title begins with the date and the page number, and an empty line follows.
    pub fn text(self, width: usize) -> Vec<String> {
        let (date, centered, page) = match self {
            PagedTitle::Lines(lines) => return lines.into_iter().map(|l| l.text).collect(),
            PagedTitle::Plain { date, centered, page } => (date, centered, page),
        };
        let centered = centered.iter().map(|part| " ".repeat((width - part.chars().count()) / 2) + part);
        match date {
            None => centered.collect(),
            Some(date) => {
                let page = format!("page {page:4}");
                let first = format!("{date}{page:>0$}", width.saturating_sub(date.len()));
                std::iter::once(first).chain(centered).chain([String::new()]).collect()
            }
        }
    }
}

/// What titles can refer to.
pub struct TitleValues<'a> {
    pub page: u32,
    pub line_size: usize,
    /// Text of a variable such as `SQL.USER`, or of a substitution variable.
    pub variable: &'a dyn Fn(&str) -> TitleValue,
}

pub enum TitleValue {
    Text(String),
    Number(Number),
}

impl Title {
    /// Text of `SHOW`.
    pub fn show(&self, name: &str) -> String {
        let page = if self.page { "page " } else { "" };
        let state = on_off(self.on);
        let text = match &self.spec {
            Spec::Missing if self.of_report => return format!("{name} {state} {page}and is NULL"),
            Spec::Missing => return format!("{name} {state} and is the first few characters of the next SELECT statement"),
            Spec::Plain(t) => t,
            Spec::Items { source, .. } => source,
        };
        match text.chars().count() {
            1 => format!("{name} {state} {page}and is the following 1 character:\n{text}"),
            n => format!("{name} {state} {page}and is the following {n} characters:\n{text}"),
        }
    }

    /// Handles the arguments of the command.
    fn define(&mut self, args: &str) -> Outcome {
        const PAGE: Keyword = Keyword("page", 1);
        let mut words = Words::new(args);
        if words.accept(ON) {
            self.on = true;
            return Ok(());
        }
        if words.accept(OFF) {
            self.on = false;
            return Ok(());
        }
        if self.of_report {
            self.page = words.accept(PAGE);
            if words.is_empty() {
                self.on = true;
                return Ok(());
            }
        }
        let source = words.rest().to_string();
        self.spec = match words.peek() {
            Some(w) if !self.of_report && (w.quoted || !is_clause(&w.text)) => {
                let _ = words.next()?;
                Spec::Plain(if w.quoted && words.is_empty() { w.text } else { source })
            }
            _ => Spec::Items { items: parse(&mut words)?, source },
        };
        self.on = true;
        Ok(())
    }

    /// The title for a page. The date is only for an old-form top title.
    pub fn on_page(&self, values: &TitleValues, date: Option<String>, buffer: &str, separator: Option<char>) -> PagedTitle {
        let width = values.line_size;
        let text = match &self.spec {
            Spec::Items { items, .. } => return PagedTitle::Lines(render_items(items, values)),
            Spec::Plain(t) => t.clone(),
            Spec::Missing if self.of_report => return PagedTitle::Lines(vec![TitleLine::default()]),
            Spec::Missing => buffer.lines().next().unwrap_or_default().chars().take(width).collect(),
        };
        let centered = split(&text, separator).iter().map(|part| part.chars().take(width).collect()).collect();
        PagedTitle::Plain { date, centered, page: values.page }
    }
}

fn split(text: &str, separator: Option<char>) -> Vec<&str> {
    separator.map_or_else(|| vec![text], |s| text.split(s).collect())
}

const CLAUSES: &[(&str, usize)] = &[
    ("page", 1),
    ("skip", 1),
    ("line", 0),
    ("col", 3),
    ("tab", 0),
    ("left", 2),
    ("right", 1),
    ("center", 2),
    ("bold", 0),
    ("underline", 2),
    ("format", 0),
    ("wrap", 1),
];

fn clause(word: &str) -> Option<&'static str> {
    CLAUSES.iter().find(|(name, least)| Keyword(name, *least).matches(word)).map(|(name, _)| *name)
}

fn is_clause(word: &str) -> bool {
    clause(word).is_some()
}

fn parse(words: &mut Words) -> Outcome<Vec<Item>> {
    let mut items = Vec::new();
    while let Some(w) = words.next()? {
        if w.quoted {
            items.push(Item::Text(w.text));
            continue;
        }
        let mut number = || {
            let n = words.peek().and_then(|w| w.text.parse::<i64>().ok());
            if n.is_some() {
                let _ = words.next();
            }
            n
        };
        items.push(match clause(&w.text) {
            Some("left") => Item::Left,
            Some("right") => Item::Right,
            Some("center") => Item::Center,
            Some("bold") => Item::Bold,
            Some("col") => {
                Item::Column(number().and_then(|n| usize::try_from(n).ok()).ok_or_else(|| sp2!(277, "column value not valid"))?)
            }
            Some("tab") => Item::Tab(number().ok_or_else(|| sp2!(277, "tab value not valid"))?),
            Some("skip") => Item::Skip(number().map_or(1, |n| n.max(0) as usize)),
            Some("format") => Item::Format(words.next()?.ok_or_else(|| sp2!(311, "string expected but not found"))?.text),
            Some(_) => continue,
            None => Item::Variable(w.text),
        });
    }
    Ok(items)
}

/// Lines with a cursor. Parts are placed over blanks.
#[derive(Default)]
struct Canvas {
    lines: Vec<TitleLine>,
    line: Vec<char>,
    parts: [String; 3],
    position: usize,
}

impl Canvas {
    fn write(&mut self, text: &str) {
        for c in text.chars() {
            if self.line.len() <= self.position {
                self.line.resize(self.position + 1, ' ');
            }
            self.line[self.position] = c;
            self.position += 1;
        }
    }

    fn end_line(&mut self) {
        self.lines.push(TitleLine { text: self.line.drain(..).collect(), parts: std::mem::take(&mut self.parts) });
        self.position = 0;
    }
}

fn render_items(items: &[Item], values: &TitleValues) -> Vec<TitleLine> {
    #[derive(Clone, Copy, PartialEq)]
    enum Align {
        None,
        Center,
        Right,
    }
    let mut canvas = Canvas::default();
    let mut format: Option<String> = None;
    // Text after CENTER or RIGHT is collected until the next clause that moves the position.
    let (mut align, mut pending) = (Align::None, String::new());
    let place = |canvas: &mut Canvas, align: Align, pending: &mut String| {
        let free = values.line_size.saturating_sub(pending.chars().count());
        let part = match align {
            Align::None => 0,
            Align::Center => {
                canvas.position = free.div_ceil(2);
                1
            }
            Align::Right => {
                canvas.position = free;
                2
            }
        };
        canvas.parts[part] += pending;
        canvas.write(&std::mem::take(pending));
    };
    for item in items {
        let text = match item {
            Item::Text(t) => Some(t.clone()),
            Item::Variable(name) => Some(match (values.variable)(name) {
                TitleValue::Text(t) => t,
                TitleValue::Number(n) => match &format {
                    Some(model) => format_number(&n, model),
                    None => format!("{:>10}", general_number(&n, 10)),
                },
            }),
            _ => None,
        };
        if let Some(text) = text {
            pending += &text;
            continue;
        }
        if !matches!(item, Item::Format(_) | Item::Bold) {
            place(&mut canvas, align, &mut pending);
            align = Align::None;
        }
        match item {
            Item::Left => canvas.position = 0,
            Item::Center => align = Align::Center,
            Item::Right => align = Align::Right,
            Item::Column(n) => canvas.position = n.saturating_sub(1),
            Item::Tab(n) => canvas.position = canvas.position.saturating_add_signed(*n as isize),
            Item::Skip(0) => canvas.position = 0,
            Item::Skip(n) => (0..*n).for_each(|_| canvas.end_line()),
            Item::Format(model) => format = Some(model.clone()),
            Item::Bold | Item::Text(_) | Item::Variable(_) => {}
        }
    }
    place(&mut canvas, align, &mut pending);
    // SKIP at the end ends the last line; it does not start another one.
    if !matches!(items.last(), Some(Item::Skip(n)) if *n > 0) {
        canvas.end_line();
    }
    canvas.lines
}

#[derive(Debug, Clone)]
pub struct Titles {
    pub top: Title,
    pub bottom: Title,
    pub header: Title,
    pub footer: Title,
}

impl Default for Titles {
    fn default() -> Titles {
        let of_report = Title { of_report: true, ..Title::default() };
        Titles { top: Title::default(), bottom: Title::default(), header: of_report.clone(), footer: of_report }
    }
}

/// Selects one of the titles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Top,
    Bottom,
    Header,
    Footer,
}

impl SqlPlus {
    /// `TTITLE`, `BTITLE`, `REPHEADER` or `REPFOOTER [PAGE] [printspec ... | ON | OFF]`
    pub fn title(&mut self, place: Place, args: &str) -> Outcome {
        let (name, title) = match place {
            Place::Top => ("ttitle", &mut self.titles.top),
            Place::Bottom => ("btitle", &mut self.titles.bottom),
            Place::Header => ("repheader", &mut self.titles.header),
            Place::Footer => ("repfooter", &mut self.titles.footer),
        };
        if args.trim().is_empty() {
            let text = title.show(name);
            self.out.message(&text);
            return Ok(());
        }
        title.define(args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(spec: &str) -> Vec<String> {
        let mut t = Title::default();
        t.define(spec).unwrap();
        let variable = |name: &str| {
            if name == "sql.pno" {
                TitleValue::Number(Number::from(7))
            } else {
                TitleValue::Text(name.to_uppercase())
            }
        };
        t.on_page(&TitleValues { page: 7, line_size: 20, variable: &variable }, Some("Tue Dec 22".into()), "", Some('|')).text(20)
    }

    #[test]
    fn old_form() {
        assert_eq!(render("'a|bc'"), ["Tue Dec 22 page    7", "         a", "         bc", ""]);
    }

    #[test]
    fn clauses() {
        assert_eq!(render("left 'a' center 'mid' right 'z'"), ["a        mid       z"]);
        assert_eq!(render("skip 1 col 3 'x' tab 2 y skip 2 format 99 sql.pno"), ["", "  x  Y", "", "  7"]);
        assert_eq!(render("right 'n:' format 99 sql.pno"), ["               n:  7"]);
    }

    #[test]
    fn mistakes_are_reported() {
        assert!(Title::default().define("col x").is_err() && Title::default().define("'abc").is_err());
    }
}
