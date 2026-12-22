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
    /// Starts new lines, at least one.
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
        /// The clauses as they were given.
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
    /// The part in bold type, over blanks. It is printed twice more.
    pub bold: Option<String>,
}

/// A line of a title as cells of an HTML table: what is on the left, in the center and on the right. It is `None` if
/// the line has none of these clauses.
pub type TitleRow = Option<[Option<String>; 3]>;

/// The contents of a title on a certain page.
pub enum PagedTitle {
    Plain { date: Option<String>, centered: Vec<String>, page: u32 },
    Lines(Vec<TitleLine>),
    Rows(Vec<TitleRow>),
}

impl PagedTitle {
    /// The title as text. An old-form top title begins with the date and the page number, and an empty line follows.
    pub fn lines(self, width: usize) -> Vec<TitleLine> {
        let (date, centered, page) = match self {
            PagedTitle::Lines(lines) => return lines,
            PagedTitle::Rows(rows) => return vec![TitleLine::default(); rows.len()],
            PagedTitle::Plain { date, centered, page } => (date, centered, page),
        };
        let centered = centered.iter().map(|part| " ".repeat((width - part.chars().count()) / 2) + part);
        let texts: Vec<String> = match date {
            None => centered.collect(),
            Some(date) => {
                let page = format!("page {page:4}");
                let first = format!("{date}{page:>0$}", width.saturating_sub(date.len()));
                std::iter::once(first).chain(centered).chain([String::new()]).collect()
            }
        };
        texts.into_iter().map(|text| TitleLine { text, bold: None }).collect()
    }
}

/// What titles can refer to.
pub struct TitleValues<'a> {
    pub page: u32,
    pub line_size: usize,
    /// Whether the title becomes a table.
    pub as_table: bool,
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
        for (switch, on) in [(ON, true), (OFF, false)] {
            let mut alone = words.clone();
            if alone.accept(switch) && alone.is_empty() {
                self.on = on;
                return Ok(());
            }
        }
        if self.of_report {
            self.page = words.accept(PAGE);
            if words.is_empty() {
                self.on = true;
                return Ok(());
            }
        }
        let source = words.rest().to_string();
        let mut single = Words::new(&source);
        let first = single.next()?;
        self.on = true;
        self.spec = match first {
            // A single word is never a clause.
            Some(w) if !self.of_report && single.is_empty() => Spec::Plain(w.text),
            _ => {
                let items = parse(&mut words)?;
                if is_unfinished(&items) {
                    return Ok(());
                }
                Spec::Items { items, source }
            }
        };
        Ok(())
    }

    /// The title for a page. The date is only for an old-form top title.
    pub fn on_page(&self, values: &TitleValues, date: Option<String>, buffer: &str, separator: Option<char>) -> PagedTitle {
        let width = values.line_size;
        let text = match &self.spec {
            Spec::Items { items, .. } if values.as_table => return PagedTitle::Rows(table_rows(items, values)),
            Spec::Items { items, .. } => return PagedTitle::Lines(render_items(items, values)),
            Spec::Missing if self.of_report && values.as_table => return PagedTitle::Rows(vec![None]),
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

/// Whether the last clause waits for a text. Such titles are ignored.
fn is_unfinished(items: &[Item]) -> bool {
    items.iter().fold(true, |waits, item| match item {
        Item::Text(_) | Item::Variable(_) => false,
        Item::Skip(n) => *n == 0,
        Item::Left | Item::Center | Item::Right | Item::Column(_) | Item::Tab(_) => true,
        Item::Bold | Item::Format(_) => waits,
    })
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

/// Texts of the parts of a title. Formats apply to the numbers that follow.
struct Texts<'a> {
    values: &'a TitleValues<'a>,
    format: Option<&'a str>,
}

impl<'a> Texts<'a> {
    fn new(values: &'a TitleValues<'a>) -> Self {
        Texts { values, format: None }
    }

    /// The text of an item, or `None` for clauses.
    fn text(&mut self, item: &'a Item) -> Option<String> {
        match item {
            Item::Text(t) => Some(t.clone()),
            Item::Variable(name) => Some(match (self.values.variable)(name) {
                TitleValue::Text(t) => t,
                TitleValue::Number(n) => match self.format {
                    Some(model) => format_number(&n, model),
                    None => format!("{:>10}", general_number(&n, 10)),
                },
            }),
            Item::Format(model) => {
                self.format = Some(model);
                None
            }
            _ => None,
        }
    }
}

/// Lines with a cursor. Parts are placed over blanks. Each character knows whether it is bold.
#[derive(Default)]
struct Canvas {
    lines: Vec<TitleLine>,
    line: Vec<(char, bool)>,
    position: usize,
}

impl Canvas {
    fn write(&mut self, text: Vec<(char, bool)>) {
        for c in text {
            if self.line.len() <= self.position {
                self.line.resize(self.position + 1, (' ', false));
            }
            self.line[self.position] = c;
            self.position += 1;
        }
    }

    fn end_line(&mut self, bold: bool) {
        let only_bold = |&(c, bold): &(char, bool)| if bold { c } else { ' ' };
        let bold = bold.then(|| self.line.iter().map(only_bold).collect());
        self.lines.push(TitleLine { text: self.line.drain(..).map(|(c, _)| c).collect(), bold });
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
    let (mut canvas, mut texts) = (Canvas::default(), Texts::new(values));
    // Text after CENTER or RIGHT is collected until the next clause that moves the position.
    let (mut align, mut pending) = (Align::None, Vec::new());
    // BOLD lasts until the end of the title.
    let mut bold = false;
    let place = |canvas: &mut Canvas, align: Align, pending: &mut Vec<(char, bool)>| {
        let free = values.line_size.saturating_sub(pending.len());
        match align {
            Align::None => {}
            Align::Center => canvas.position = free.div_ceil(2),
            Align::Right => canvas.position = free,
        }
        canvas.write(std::mem::take(pending));
    };
    for item in items {
        if let Some(text) = texts.text(item) {
            pending.extend(text.chars().map(|c| (c, bold)));
            continue;
        }
        match item {
            Item::Bold => {
                bold = true;
                continue;
            }
            Item::Format(_) => continue,
            // This belongs to the text that is aligned.
            Item::Tab(n) if align != Align::None && *n > 0 => {
                pending.extend((0..*n).map(|_| (' ', false)));
                continue;
            }
            _ => place(&mut canvas, std::mem::replace(&mut align, Align::None), &mut pending),
        }
        match item {
            Item::Left => canvas.position = 0,
            Item::Center => align = Align::Center,
            Item::Right => align = Align::Right,
            Item::Column(n) => canvas.position = n.saturating_sub(1),
            Item::Tab(n) => canvas.position = canvas.position.saturating_add_signed(*n as isize),
            Item::Skip(n) => (0..(*n).max(1)).for_each(|_| canvas.end_line(bold)),
            _ => {}
        }
    }
    place(&mut canvas, align, &mut pending);
    // SKIP at the end ends the last line; it does not start another one.
    if !matches!(items.last(), Some(Item::Skip(_))) {
        canvas.end_line(bold);
    }
    canvas.lines
}

/// The lines of a title for HTML. Text that does not follow LEFT, CENTER or RIGHT, or a position on the left that is
/// still free, is lost, and so is one of the lines of SKIP if there are several.
fn table_rows(items: &[Item], values: &TitleValues) -> Vec<TitleRow> {
    let mut texts = Texts::new(values);
    let (mut rows, mut row, mut target): (Vec<TitleRow>, TitleRow, Option<usize>) = (Vec::new(), None, None);
    // Text before the first clause of a line. Only a position after it brings it back.
    let mut loose = String::new();
    for item in items {
        if let Some(text) = texts.text(item) {
            match (target, &mut row) {
                (Some(i), Some(cells)) => *cells[i].get_or_insert_with(String::new) += &text,
                (_, None) => loose += &text,
                _ => {}
            }
            continue;
        }
        let left_is_free = row.as_ref().and_then(|r| r[0].as_deref()).unwrap_or_default().is_empty();
        let start = match item {
            Item::Left => Some((0, 0)),
            Item::Center => Some((1, 0)),
            Item::Right => Some((2, 0)),
            Item::Column(_) | Item::Tab(_) if row.is_none() && !loose.is_empty() => {
                row = Some([Some(std::mem::take(&mut loose)), None, None]);
                None
            }
            Item::Column(n) if left_is_free => Some((0, n.saturating_sub(1))),
            Item::Tab(n) if left_is_free && target.is_none() => Some((0, usize::try_from(*n).unwrap_or(0))),
            Item::Column(_) | Item::Tab(_) => None,
            Item::Skip(n) => {
                loose.clear();
                rows.push(row.take());
                rows.extend((2..*n).map(|_| Some(Default::default())));
                None
            }
            _ => continue,
        };
        target = start.map(|(i, blanks)| {
            row.get_or_insert_with(Default::default)[i] = Some(" ".repeat(blanks));
            i
        });
    }
    if !matches!(items.last(), Some(Item::Skip(_))) {
        rows.push(row);
    }
    rows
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

    fn on_page(spec: &str, as_table: bool) -> PagedTitle {
        let mut t = Title::default();
        t.define(spec).unwrap();
        let variable = |name: &str| match name {
            "sql.pno" => TitleValue::Number(Number::from(7)),
            _ => TitleValue::Text(name.to_uppercase()),
        };
        let values = TitleValues { page: 7, line_size: 20, as_table, variable: &variable };
        t.on_page(&values, Some("Tue Dec 22".into()), "", Some('|'))
    }

    fn render(spec: &str) -> Vec<String> {
        on_page(spec, false).lines(20).into_iter().map(|l| l.text).collect()
    }

    #[test]
    fn old_form() {
        assert_eq!(render("'a|bc'"), ["Tue Dec 22 page    7", "         a", "         bc", ""]);
        assert_eq!(render("left")[1], "        left");
    }

    #[test]
    fn clauses() {
        assert_eq!(render("left 'a' center 'mid' right 'z'"), ["a        mid       z"]);
        assert_eq!(render("skip 1 col 3 'x' tab 2 y skip 2 format 99 sql.pno"), ["", "  x  Y", "", "  7"]);
        assert_eq!(render("right 'n:' format 99 sql.pno"), ["               n:  7"]);
        assert_eq!(render("left 'a' skip 0 'b'"), ["a", "b"]);
        assert_eq!(render("center 'x' tab 3 'a'"), ["        x   a"]);
        assert_eq!(render("'a' 'b'"), ["ab"]);
    }

    #[test]
    fn bold_parts_are_repeated() {
        let lines = on_page("left 'a' bold 'b' skip 1 'c'", false).lines(20);
        let line = |text: &str, bold: &str| TitleLine { text: text.into(), bold: Some(bold.into()) };
        assert_eq!(lines, [line("ab", " b"), line("c", "c")]);
    }

    #[test]
    fn titles_that_end_with_an_open_clause_are_ignored() {
        let mut t = Title::default();
        t.define("left 'a'").unwrap();
        for ignored in ["left right", "left 'b' skip 0", "tab 5", "format 99 col 3"] {
            t.define(ignored).unwrap();
            assert!(matches!(&t.spec, Spec::Items { source, .. } if source == "left 'a'"), "{ignored}");
        }
    }

    #[test]
    fn cells_of_html_titles() {
        let row = |left: Option<&str>, center: Option<&str>| Some([left.map(String::from), center.map(String::from), None]);
        for (spec, expected) in [
            ("left 'a' col 5 'b' center 'c'", vec![row(Some("a"), Some("c"))]),
            ("center 'c' col 3 'b'", vec![row(Some("  b"), Some("c"))]),
            ("skip 1 'lost'", vec![None, None]),
            ("'a' col 9 'lost' center 'c'", vec![row(Some("a"), Some("c"))]),
            ("left 'a' skip 3 left 'b'", vec![row(Some("a"), None), row(None, None), row(Some("b"), None)]),
        ] {
            let PagedTitle::Rows(rows) = on_page(spec, true) else { panic!("{spec}") };
            assert_eq!(rows, expected, "{spec}");
        }
    }

    #[test]
    fn mistakes_are_reported() {
        assert!(Title::default().define("col x").is_err() && Title::default().define("'abc").is_err());
    }
}
