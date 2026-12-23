//! Laying out the rows of a query: columns, headings, pages, breaks and computed lines.
use crate::app::SqlPlus;
use crate::breaks::{computed_text, Accumulator, Break, BreakOn, Compute, Function};
use crate::columns::{ColumnSpec, Justify, Wrap};
use crate::format::{format_number, Format};
use crate::html::table_tag;
use crate::message::Outcome;
use crate::nls::XML;
use crate::output::escape_html;
use crate::settings::{Csv, RecordSeparator, Settings};
use crate::substitution;
use crate::titles::{PagedTitle, Place, TitleLine, TitleValue, TitleValues};
use oraclient::{Column, Number, SqlType, TypeKind, Value};

/// Position in the current page.
#[derive(Debug, Clone, Default)]
pub struct Page {
    pub number: u32,
    /// Lines that still fit.
    left: i64,
    /// The next line belongs on a new page although more would fit.
    ended: bool,
    /// The bottom title was printed.
    closed: bool,
}

impl Page {
    /// Counts lines that were printed after a report.
    pub fn count(&mut self, lines: i64) {
        self.left -= lines;
    }

    /// Position after a report without pages.
    pub fn restart(&mut self, page_size: u32, rows: u64) {
        self.left = i64::from(page_size) - rows as i64 - 1;
    }

    /// The current line, for `SHOW LNO` and `SQL.LNO`.
    pub fn line_number(&self, s: &Settings) -> i64 {
        i64::from(s.page_size) - self.left
    }
}

/// How one column of the query is shown.
#[derive(Debug, Clone)]
pub struct Layout {
    column: Column,
    heading: Vec<String>,
    width: usize,
    /// Numbers without a model get at most this many characters.
    number_width: usize,
    /// Numbers are aligned to the right.
    numeric: bool,
    /// Model for numbers.
    model: Option<Format>,
    wrap: Wrap,
    justify: Justify,
    null: String,
    print: bool,
    new_value: Option<String>,
    old_value: Option<String>,
    starts_line: bool,
    ends_line: bool,
    entity_map: Option<bool>,
    /// `COLUMN` gives a format.
    formatted: bool,
}

/// Width of a column without `FORMAT`, or `None` for numbers.
fn default_width(c: &Column, s: &Settings, date_width: usize) -> Option<usize> {
    let long = s.long.min(s.long_chunk_size) as usize;
    // Columns of nothing but nulls have no width of their own.
    let least = if s.full_column_names { c.name.chars().count() } else { 1 };
    let or_least = |width: usize| if width == 0 { least } else { width };
    Some(match &c.ty {
        SqlType::Number | SqlType::BinaryFloat | SqlType::BinaryDouble => return None,
        SqlType::Varchar | SqlType::NVarchar | SqlType::Char | SqlType::NChar => {
            // Lengths in bytes are taken as they are, although the characters may be fewer.
            let is_national = matches!(c.ty, SqlType::NVarchar | SqlType::NChar);
            or_least(if c.char_semantics || is_national { c.char_size } else { c.size } as usize)
        }
        SqlType::URowid => c.size.max(18) as usize,
        SqlType::Raw => or_least(c.size as usize * 2),
        SqlType::Date => date_width,
        SqlType::Timestamp | SqlType::TimestampTz | SqlType::TimestampLtz | SqlType::IntervalYM | SqlType::IntervalDS => 75,
        SqlType::Rowid => 18,
        SqlType::Long | SqlType::LongRaw | SqlType::Clob | SqlType::NClob | SqlType::Blob | SqlType::Json => long,
        SqlType::Bfile => 80,
        SqlType::Cursor => 20,
        SqlType::Boolean => 5,
        SqlType::Object(_) | SqlType::Ref(_) | SqlType::Other(_) => s.line_size as usize,
    })
}

impl Layout {
    fn new(app: &SqlPlus, c: &Column, date_width: usize) -> Layout {
        let (s, spec) = (&app.settings, app.columns.active(&c.name));
        let heading = spec.and_then(|c| c.heading.clone()).unwrap_or_else(|| attribute_heading(app, c));
        let heading: Vec<String> = match s.heading_separator {
            Some(separator) => heading.split(separator).map(str::to_string).collect(),
            None => vec![heading],
        };
        let format = spec.and_then(ColumnSpec::format_model);
        let formatted = format.is_some();
        let line = s.line_size as usize;
        let numeric = default_width(c, s, date_width).is_none();
        let (width, model) = match (default_width(c, s, date_width), format) {
            (Some(_), Some(Format::Text(n))) => (n, None),
            (Some(n), _) => (n, None),
            // Texts are no format for numbers.
            (None, Some(Format::Text(n))) => (10, Some(Format::Text(n))),
            (None, format) => {
                let model = format.or_else(|| Format::parse(&s.number_format));
                let least = model.as_ref().map_or(s.number_width as usize, Format::width);
                // Cells of HTML tables adapt to their headings by themselves.
                let headings = if app.out.has_tables() { &[][..] } else { &heading[..] };
                (headings.iter().map(|h| h.chars().count()).fold(least, usize::max), model)
            }
        };
        Layout {
            column: c.clone(),
            heading,
            width: width.min(line),
            number_width: s.number_width as usize,
            numeric,
            model,
            wrap: spec.and_then(|c| c.wrap).unwrap_or(if s.wrap { Wrap::Character } else { Wrap::Truncate }),
            justify: spec.and_then(|c| c.justify).unwrap_or(if numeric { Justify::Right } else { Justify::Left }),
            null: spec.and_then(|c| c.null.clone()).unwrap_or_else(|| s.null.clone()),
            print: spec.and_then(|c| c.print).unwrap_or(true),
            new_value: spec.and_then(|c| c.new_value.clone()),
            old_value: spec.and_then(|c| c.old_value.clone()),
            starts_line: spec.is_some_and(|c| c.fold_before || c.new_line),
            ends_line: spec.is_some_and(|c| c.fold_after),
            entity_map: spec.and_then(|c| c.entity_map),
            formatted,
        }
    }

    fn align(&self, text: &str) -> String {
        if self.numeric {
            format!("{text:>0$}", self.width)
        } else {
            format!("{text:<0$}", self.width)
        }
    }

    /// Lines of a heading, each as wide as the column.
    fn heading_lines(&self) -> Vec<String> {
        let width = self.width;
        self.heading
            .iter()
            .map(|line| {
                let line: String = line.chars().take(width).collect();
                match self.justify {
                    Justify::Left => format!("{line:<width$}"),
                    Justify::Center => format!("{line:^width$}"),
                    Justify::Right => format!("{line:>width$}"),
                }
            })
            .collect()
    }

    /// Lines of a value. The text for nulls stands on the left even in a column of numbers.
    fn value_cell(&self, f: &Field) -> Vec<String> {
        match f.value {
            Value::Null if self.numeric => vec![format!("{:<1$}", f.text, self.width)],
            _ => self.cell(&f.text),
        }
    }

    /// A value as `NEW_VALUE` stores it: numbers keep their type and do not get the format of the column.
    /// The contents of a BLOB are left out.
    fn variable(&self, app: &SqlPlus, f: &Field) -> substitution::Value {
        let kind = match f.value {
            _ if self.column.ty == SqlType::Blob => return substitution::Value::Text(String::new()),
            Value::Null => return substitution::Value::Text(String::new()),
            Value::Number(_) => substitution::Value::Number,
            Value::Float(_) => substitution::Value::BinaryFloat,
            Value::Double(_) => substitution::Value::BinaryDouble,
            _ => return substitution::Value::Text(f.text.clone()),
        };
        kind(format!("{:>1$}", app.number_text(&f.value, self.number_width), self.number_width))
    }

    /// The heading as a value of CSV: its first line, cut to a width that was asked for. That of a column with `NOPRINT`
    /// is empty.
    fn csv_heading(&self, csv: &Csv) -> String {
        if !self.print {
            return csv.quoted("");
        }
        let line = self.heading.first().map_or("", String::as_str);
        let width = if self.formatted && !self.numeric { self.width } else { usize::MAX };
        csv.quoted(&line.chars().take(width).collect::<String>())
    }

    /// A value of CSV. Plain numbers and empty values are not quoted. Floating-point numbers keep the width of their
    /// column.
    fn csv_value(&self, csv: &Csv, f: &Field) -> String {
        let text = match f.value {
            Value::Float(_) | Value::Double(_) if self.numeric => {
                let width = self.model.as_ref().map_or(self.number_width, Format::width);
                format!("{:>width$}", f.text.trim_start())
            }
            _ if self.numeric => f.text.trim_start().to_string(),
            _ => f.text.clone(),
        };
        if text.is_empty() || self.numeric && self.model.is_none() {
            text
        } else {
            csv.text(&text)
        }
    }

    /// Distributes a text over lines.
    fn cell(&self, text: &str) -> Vec<String> {
        let lines = match self.wrap {
            _ if self.numeric => vec![text.to_string()],
            Wrap::Character => wrap_characters(text, self.width),
            Wrap::Word => {
                let mut lines = wrap_words(text, self.width);
                // Only the last line can be empty.
                let last = lines.pop();
                lines.retain(|line| !line.is_empty());
                lines.extend(last);
                lines
            }
            Wrap::Truncate => vec![text.lines().next().unwrap_or_default().chars().take(self.width).collect()],
        };
        lines.iter().map(|l| self.align(l)).collect()
    }
}

/// An object column's heading names the attributes too.
fn attribute_heading(app: &SqlPlus, c: &Column) -> String {
    let ty = app
        .session
        .as_ref()
        .filter(|_| !c.type_name.is_empty() && c.type_name != XML)
        .and_then(|s| s.connection.object_type(&format!("{}.{}", c.type_schema, c.type_name)).ok());
    ty.map_or_else(|| c.name.clone(), |ty| with_attributes(&c.name, &ty.kind))
}

/// `NAME(ATTRIBUTE, ...)`, for nested objects too.
fn with_attributes(name: &str, kind: &TypeKind) -> String {
    let TypeKind::Object(attributes) = kind else { return name.to_string() };
    let parts: Vec<String> = attributes
        .iter()
        .map(|a| match &a.ty {
            SqlType::Object(ty) if ty.name != XML => with_attributes(&a.name, &ty.kind),
            _ => a.name.clone(),
        })
        .collect();
    format!("{name}({})", parts.join(", "))
}

/// Cuts a text into pieces of a width. A line break after a piece of the full width makes a line of its own.
pub fn wrap_characters(text: &str, width: usize) -> Vec<String> {
    let text: Vec<char> = text.chars().collect();
    let mut rest = text.as_slice();
    let mut out = Vec::new();
    loop {
        let window = &rest[..rest.len().min(width.max(1))];
        let (line, used) = match window.iter().position(|&c| c == '\n') {
            Some(end) => (&window[..end], end + 1),
            None => (window, window.len()),
        };
        out.push(line.iter().collect::<String>().trim_end_matches('\r').to_string());
        rest = &rest[used..];
        if rest.is_empty() {
            return out;
        }
    }
}

/// Like [`wrap_characters`], but cuts at blanks where possible.
pub fn wrap_words(text: &str, width: usize) -> Vec<String> {
    wrap_at_blanks(text, width, width).iter().map(|line| line.trim_end().to_string()).collect()
}

/// Wraps the text of a database error. A blank ends each line, except for one that a long word fills.
pub fn wrap_error(text: &str, width: usize) -> Vec<String> {
    let mut lines = wrap_at_blanks(text, width, width.saturating_sub(1));
    lines.retain(|line| !line.trim_end().is_empty());
    for line in &mut lines {
        if line.chars().count() < width {
            line.push(' ');
        }
    }
    lines
}

/// Cuts at the last blank that leaves at most `longest` characters, and words without one after `width`.
fn wrap_at_blanks(text: &str, width: usize, longest: usize) -> Vec<String> {
    let is_blank = |c: &char| c.is_whitespace() && *c != '\n';
    let text: Vec<char> = text.chars().collect();
    let mut rest = text.as_slice();
    let mut out = Vec::new();
    loop {
        rest = &rest[rest.iter().take_while(|c| is_blank(c)).count()..];
        let end = rest.iter().position(|&c| c == '\n').unwrap_or(rest.len());
        let blank = rest[..end].iter().take(longest + 1).rposition(is_blank);
        let cut = match blank {
            _ if end <= longest => end,
            Some(blank) => blank,
            None => end.min(width),
        };
        out.push(rest[..cut].iter().collect());
        // The line break after a line of the full width makes a line of its own.
        let used = if cut == end && end < width { cut + 1 } else { cut };
        rest = rest.get(used..).unwrap_or_default();
        if rest.is_empty() {
            return out;
        }
    }
}

/// Cuts a text after every `width` characters, whatever they are.
pub fn chunks(text: &str, width: usize) -> Vec<String> {
    let text: Vec<char> = text.chars().collect();
    match text.is_empty() {
        true => vec![String::new()],
        false => text.chunks(width.max(1)).map(|c| c.iter().collect()).collect(),
    }
}

/// Like [`chunks`], but cuts at blanks where possible.
pub fn chunks_of_words(text: &str, width: usize) -> Vec<String> {
    let mut rest: Vec<char> = text.trim_matches(' ').chars().collect();
    let mut out = Vec::new();
    while rest.len() > width {
        let blank = rest[..=width].iter().rposition(|&c| c == ' ').filter(|&at| at > 0);
        let tail = rest.split_off(blank.unwrap_or(width));
        out.push(rest.iter().collect::<String>().trim_end_matches(' ').to_string());
        rest = tail.into_iter().skip_while(|&c| c == ' ').collect();
    }
    out.push(rest.into_iter().collect());
    out
}

/// A value and its text in the column.
struct Field {
    value: Value,
    text: String,
}

/// The state of one break or of the computations on it.
struct Group {
    spec: Break,
    /// Position of its column in the query.
    column: Option<usize>,
    /// Each computation with its column and the values since the last break.
    computes: Vec<(Compute, usize, Accumulator)>,
}

/// Prints one result set.
pub struct Report {
    layouts: Vec<Layout>,
    /// Indexes of the shown columns, by output line.
    lines: Vec<Vec<usize>>,
    groups: Vec<Group>,
    previous: Vec<Field>,
    rows: u64,
    /// Values repeated from the previous row are shown nevertheless, as at the start of a page.
    show_all: bool,
    /// Rows are only counted, for `SET AUTOTRACE TRACEONLY`.
    hidden: bool,
    html_table: bool,
    /// The page has a new HTML table without any row.
    empty_table: bool,
}

impl Report {
    pub fn new(app: &mut SqlPlus, columns: &[Column], hidden: bool) -> Report {
        let date_width = app.date_width();
        let mut layouts: Vec<Layout> = columns.iter().map(|c| Layout::new(app, c, date_width)).collect();
        let lines = if app.settings.wrap || app.settings.markup.csv.on {
            arrange(&layouts, &app.settings)
        } else {
            let (lines, messages) = truncate(&mut layouts, &app.settings);
            for message in messages {
                app.out.message(&format!("{message}\n"));
            }
            lines
        };
        if !app.settings.embedded || app.page.number == 0 {
            app.page = Page::default();
        }
        let groups = groups(app, &layouts);
        Report {
            layouts,
            lines,
            groups,
            previous: Vec::new(),
            rows: 0,
            show_all: true,
            hidden,
            html_table: false,
            empty_table: false,
        }
    }

    pub fn rows(&self) -> u64 {
        self.rows
    }

    /// Prints a row.
    pub fn row(&mut self, app: &mut SqlPlus, values: Vec<Value>) -> Outcome {
        self.rows += 1;
        let mut fields = Vec::with_capacity(values.len());
        for (i, (value, layout)) in values.into_iter().zip(&self.layouts).enumerate() {
            fields.push(Field { text: self::text(app, &value, i, layout)?, value });
        }
        if self.hidden || app.settings.markup.csv.on {
            self.set_variables(app, &fields);
            if !self.hidden {
                self.csv_row(app, &fields);
            }
            self.previous = fields;
            return Ok(());
        }
        let changed = if self.rows == 1 { None } else { self.first_change(&fields) };
        if let Some(changed) = changed {
            self.end_groups(app, changed, false)?;
        }
        self.set_variables(app, &fields);
        for g in &mut self.groups {
            for (_, column, values) in &mut g.computes {
                values.add(&fields[*column].value);
            }
        }
        if self.rows == 1 && app.settings.embedded && app.page.number > 0 && !self.is_page_full(app) {
            self.embed(app)?;
        }
        if app.out.has_tables() && !self.html_table && self.rows > 1 {
            app.page.left = 0;
        }
        self.ensure_page(app)?;
        let repeated = |i: usize| {
            let level = self.groups.iter().position(|g| g.column == Some(i) && !g.spec.duplicates);
            !self.show_all && self.rows > 1 && level.is_some_and(|l| changed.is_none_or(|c| l < c))
        };
        let repeats: Vec<bool> = (0..fields.len()).map(repeated).collect();
        let cells: Vec<Vec<String>> = self
            .layouts
            .iter()
            .zip(&fields)
            .enumerate()
            .map(|(i, (layout, f))| if repeats[i] { layout.cell("") } else { layout.value_cell(f) })
            .collect();
        self.show_all = false;
        self.previous = fields;
        if app.out.has_tables() {
            self.html_row(app, &cells, "td");
            app.page.left -= 1;
            return Ok(());
        }
        let lines = self.assemble_row(&cells, &app.settings, &repeats);
        let wrapped = lines.len() > 1;
        for line in lines {
            self.print_line(app, &line)?;
        }
        let separated = match app.settings.record_separator {
            RecordSeparator::Off => false,
            RecordSeparator::Wrapped => wrapped,
            RecordSeparator::Each => true,
        };
        if separated {
            let c = app.settings.record_separator_char.unwrap_or(' ');
            self.print_line(app, &c.to_string().repeat(app.settings.line_size as usize))?;
        }
        Ok(())
    }

    /// Prints a row as CSV, the first one after the headings. There are no pages, titles or breaks.
    fn csv_row(&self, app: &mut SqlPlus, fields: &[Field]) {
        let csv = app.settings.markup.csv;
        if self.rows == 1 && app.settings.heading {
            let headings: Vec<String> = self.layouts.iter().map(|layout| layout.csv_heading(&csv)).collect();
            app.out.blank_lines(1);
            app.out.markup(&csv.row(&headings));
        }
        let values: Vec<String> = self.layouts.iter().zip(fields).map(|(layout, f)| layout.csv_value(&csv, f)).collect();
        app.out.markup(&csv.row(&values));
    }

    /// Makes room for something else between rows.
    pub fn interrupt(&mut self, app: &mut SqlPlus) {
        self.end_html_table(app);
    }

    /// Ends the report after the last row.
    pub fn finish(&mut self, app: &mut SqlPlus) -> Outcome {
        if self.rows == 0 || self.hidden || app.settings.markup.csv.on {
            self.set_old_variables(app);
            return Ok(());
        }
        self.end_groups(app, 0, true)?;
        if app.titles.footer.on {
            if app.titles.footer.page {
                self.open_page(app)?;
            } else {
                self.ensure_page(app)?;
            }
            if app.out.has_tables() {
                self.title_in_table(app, Place::Footer);
            } else {
                self.print_title(app, Place::Footer);
            }
        }
        self.bottom_title(app);
        self.end_html_table(app);
        if app.out.is_html() && !app.out.has_tables() {
            app.out.markup("</pre>");
        }
        self.set_old_variables(app);
        Ok(())
    }

    // ---- Breaks -------------------------------------------------------------------------------------------------

    /// The outermost break whose value differs from the previous row.
    fn first_change(&self, fields: &[Field]) -> Option<usize> {
        self.groups.iter().position(|g| match (&g.spec.on, g.column) {
            (BreakOn::Row, _) => true,
            (BreakOn::Column(_), Some(i)) => self.previous.get(i).is_some_and(|p| p.text != fields[i].text),
            _ => false,
        })
    }

    /// Ends the groups from the innermost to the given one.
    fn end_groups(&mut self, app: &mut SqlPlus, outermost: usize, last: bool) -> Outcome {
        for i in (outermost..self.groups.len()).rev() {
            self.computed_lines(app, i)?;
            // At the end nothing starts a page unless computed lines follow.
            let continues = !last || self.groups[..i].iter().any(|g| !g.computes.is_empty());
            if self.groups[i].spec.page {
                app.page.ended = continues;
            } else if !app.out.has_tables() {
                let skip = self.groups[i].spec.skip;
                if continues {
                    for _ in 0..skip {
                        // No page starts with skipped lines, unless they come after headings.
                        if app.settings.heading || !self.is_page_full(app) {
                            self.print_line(app, "")?;
                        }
                    }
                } else if !self.is_page_full(app) {
                    self.skip_at_end(app, skip)?;
                }
            }
        }
        Ok(())
    }

    /// Skips lines after the last row. They may go beyond the page, but without headings another one starts for them.
    fn skip_at_end(&mut self, app: &mut SqlPlus, lines: u32) -> Outcome {
        for _ in 0..lines {
            if !app.settings.heading && self.is_page_full(app) {
                return self.start_page(app);
            }
            app.out.blank_lines(1);
            app.page.count(1);
        }
        Ok(())
    }

    /// Prints the results of the computations on a break, one line for each function.
    fn computed_lines(&mut self, app: &mut SqlPlus, group: usize) -> Outcome {
        let g = &mut self.groups[group];
        if g.computes.is_empty() {
            return Ok(());
        }
        let computes: Vec<(Compute, usize, Accumulator)> =
            g.computes.iter_mut().map(|(c, i, values)| (c.clone(), *i, std::mem::take(values))).collect();
        let computed = |i: usize| computes.iter().any(|(_, c, _)| *c == i);
        // On a report or a row the label goes to the first column. A result in the same place replaces it.
        let own_column = g.column;
        let first = self.lines.first().and_then(|l| l.first()).copied();
        let label_column = own_column.or(first);
        // The rule also shows the columns of the inner breaks, up to one that has computations itself.
        let inner = self.groups[group + 1..].iter().take_while(|g| g.computes.is_empty());
        let broken: Vec<usize> = own_column.into_iter().chain(inner.filter_map(|g| g.column)).collect();
        let rule: Vec<Vec<String>> = self
            .layouts
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let c = if computed(i) {
                    "-"
                } else if broken.contains(&i) {
                    "*"
                } else {
                    " "
                };
                vec![c.repeat(l.width)]
            })
            .collect();
        self.print_computed(app, &rule)?;
        let mut functions: Vec<Function> = computes.iter().flat_map(|(c, ..)| c.functions.iter().map(|f| f.0)).collect();
        functions.sort();
        functions.dedup();
        for function in functions {
            let mut cells: Vec<Vec<String>> = self.layouts.iter().map(|l| vec![" ".repeat(l.width)]).collect();
            let selected: Vec<_> = computes
                .iter()
                .filter_map(|(c, column, values)| {
                    let (.., label) = c.functions.iter().find(|f| f.0 == function)?;
                    Some((label, *column, values))
                })
                .collect();
            let shown = selected.iter().rfind(|(.., values)| values.result(function).is_some());
            if let (Some(i), Some((label, ..))) = (label_column, shown) {
                let width = self.layouts[i].width;
                cells[i] = vec![format!("{:<width$}", label.chars().take(width).collect::<String>())];
            }
            for (_, column, values) in selected {
                let layout = &self.layouts[column];
                if let Some(value) = values.result(function) {
                    let is_number = matches!(value, Value::Number(_) | Value::Float(_) | Value::Double(_));
                    let text = match (&value, &layout.model) {
                        (Value::Number(n), Some(Format::Number(model))) if !function.counts() => format_number(n, model),
                        _ if is_number => format!("{:>1$}", computed_text(&value, layout.number_width), layout.width),
                        _ => self::text(app, &value, column, layout)?,
                    };
                    cells[column] = vec![layout.align(&text)];
                }
            }
            self.print_computed(app, &cells)?;
        }
        Ok(())
    }

    /// Prints a row of computed values, or the rule above them.
    fn print_computed(&mut self, app: &mut SqlPlus, cells: &[Vec<String>]) -> Outcome {
        if app.out.has_tables() {
            self.html_row(app, cells, "td");
            return Ok(());
        }
        for line in self.assemble(cells, &app.settings) {
            if !line.trim().is_empty() {
                self.print_line(app, &line)?;
            }
        }
        Ok(())
    }

    // ---- Pages --------------------------------------------------------------------------------------------------

    /// Lines at the end of a page that belong to the bottom title.
    fn reserved(&self, app: &SqlPlus) -> i64 {
        if app.titles.bottom.on {
            title_lines(app, Place::Bottom).len() as i64
        } else {
            0
        }
    }

    /// Starts a page if nothing more fits.
    fn ensure_page(&mut self, app: &mut SqlPlus) -> Outcome {
        if self.is_page_full(app) {
            self.start_page(app)?;
        }
        Ok(())
    }

    fn is_page_full(&self, app: &SqlPlus) -> bool {
        app.settings.page_size > 0 && (app.page.ended || app.page.left <= self.reserved(app))
    }

    fn print_line(&mut self, app: &mut SqlPlus, line: &str) -> Outcome {
        self.ensure_page(app)?;
        app.out.line(line);
        app.page.left -= 1;
        Ok(())
    }

    fn bottom_title(&mut self, app: &mut SqlPlus) {
        if app.settings.page_size == 0 || !app.titles.bottom.on || app.page.number == 0 || app.page.closed {
            return;
        }
        app.page.closed = true;
        if app.out.has_tables() {
            self.bottom_title_table(app);
        } else {
            let lines = title_lines(app, Place::Bottom);
            let blank = app.page.left - lines.len() as i64;
            app.out.blank_lines(blank.max(0) as usize);
            print_title_lines(app, lines);
        }
        app.page.left = 0;
    }

    fn start_page(&mut self, app: &mut SqlPlus) -> Outcome {
        self.open_page(app)?;
        self.headings(app, false)?;
        // Even a page that is too small for its titles and headings has one more line.
        app.page.left = app.page.left.max(self.reserved(app) + 1);
        Ok(())
    }

    /// Ends the page and starts another one, up to the headings.
    fn open_page(&mut self, app: &mut SqlPlus) -> Outcome {
        self.bottom_title(app);
        app.pause_page()?;
        app.page.number += 1;
        app.page.left = i64::from(app.settings.page_size);
        (app.page.ended, app.page.closed) = (false, false);
        self.show_all = true;
        let with_header = app.titles.header.on && app.page.number == 1;
        if app.out.has_tables() {
            self.open_html_page(app, with_header);
        } else {
            if app.out.is_html() && self.rows == 1 {
                app.out.markup("<pre>");
            }
            match app.settings.new_page {
                Some(0) => app.out.prompt("\u{c}"),
                Some(n) => {
                    app.out.blank_lines(n as usize);
                    app.page.left -= i64::from(n);
                }
                None => {}
            }
            if app.titles.top.on {
                self.print_title(app, Place::Top);
            }
            if with_header {
                self.print_title(app, Place::Header);
            }
        }
        if with_header && app.titles.header.page {
            return self.open_page(app);
        }
        Ok(())
    }

    /// A page of an HTML table repeats the headings. Titles stand between tables.
    fn open_html_page(&mut self, app: &mut SqlPlus, with_header: bool) {
        let first = app.page.number == 1;
        if app.titles.top.on {
            let title = render_title(app, Place::Top);
            if first && !self.html_table {
                self.open_table(app);
            }
            let after_table = self.html_table;
            self.end_html_table(app);
            if matches!(title, PagedTitle::Plain { .. }) {
                app.page.left -= 1;
            }
            if !after_table || matches!(title, PagedTitle::Plain { .. }) {
                app.out.markup("<p>");
            }
            app.out.title_table(&title);
        } else if first {
            app.out.markup("<p>");
        }
        if !self.html_table {
            self.open_table(app);
            self.empty_table = true;
        }
        if with_header {
            self.title_in_table(app, Place::Header);
        }
    }

    fn open_table(&mut self, app: &mut SqlPlus) {
        app.out.markup(&table_tag(&app.settings));
        self.html_table = true;
    }

    /// Interrupts a table for the title of a report. A new table has already begun its first row.
    fn title_in_table(&mut self, app: &mut SqlPlus, place: Place) {
        if std::mem::take(&mut self.empty_table) {
            app.out.markup("<tr>");
        }
        self.end_html_table(app);
        let title = render_title(app, place);
        app.out.title_table(&title);
        self.open_table(app);
    }

    fn print_title(&mut self, app: &mut SqlPlus, place: Place) {
        let lines = title_lines(app, place);
        app.page.left -= lines.len() as i64;
        print_title_lines(app, lines);
    }

    fn bottom_title_table(&mut self, app: &mut SqlPlus) {
        let title = render_title(app, Place::Bottom);
        if matches!(title, PagedTitle::Plain { .. }) {
            if std::mem::take(&mut self.html_table) {
                app.out.markup("</table>");
            }
            return app.out.title_table(&title);
        }
        self.end_html_table(app);
        app.out.title_table(&title);
        app.out.markup(&table_tag(&app.settings));
        self.html_table = true;
    }

    /// Continues on the page of the report before, for `SET EMBEDDED ON`.
    fn embed(&mut self, app: &mut SqlPlus) -> Outcome {
        self.show_all = true;
        if app.out.has_tables() {
            self.open_table(app);
        }
        self.headings(app, true)
    }

    fn headings(&mut self, app: &mut SqlPlus, may_break: bool) -> Outcome {
        if !app.settings.heading {
            return Ok(());
        }
        if self.html_table {
            let cells: Vec<Vec<String>> = self.layouts.iter().map(|l| l.heading.clone()).collect();
            self.html_row(app, &cells, "th");
            return Ok(());
        }
        let rows: Vec<String> = self.lines.iter().flat_map(|line| self.heading_rows(line, &app.settings)).collect();
        for row in rows {
            // Pages that start here get no headings of their own.
            if may_break && self.is_page_full(app) {
                self.open_page(app)?;
            }
            app.out.line(&row);
            app.page.left -= 1;
        }
        Ok(())
    }

    /// The headings over one line of columns, and the line under them.
    fn heading_rows(&self, line: &[usize], s: &Settings) -> Vec<String> {
        let headings: Vec<Vec<String>> = line.iter().map(|&i| self.layouts[i].heading_lines()).collect();
        let height = headings.iter().map(Vec::len).max().unwrap_or(0);
        // Headings with fewer lines stand at the bottom.
        let cell = |row: usize, i: usize, heading: &[String]| match (row + heading.len()).checked_sub(height) {
            Some(r) => heading[r].clone(),
            None => " ".repeat(self.layouts[i].width),
        };
        let rows = (0..height).map(|row| line.iter().zip(&headings).map(|(&i, h)| cell(row, i, h)).collect());
        let underline = s.underline.map(|c| line.iter().map(|&i| c.to_string().repeat(self.layouts[i].width)).collect());
        rows.chain(underline).map(|cells: Vec<String>| cells.join(&s.column_separator)).collect()
    }

    // ---- Lines --------------------------------------------------------------------------------------------------

    /// Places cells beside each other.
    fn assemble(&self, cells: &[Vec<String>], s: &Settings) -> Vec<String> {
        self.assemble_row(cells, s, &[])
    }

    /// Like [`Report::assemble`], without the separators between columns whose values are repeated.
    fn assemble_row(&self, cells: &[Vec<String>], s: &Settings, repeats: &[bool]) -> Vec<String> {
        let blank = " ".repeat(s.column_separator.chars().count());
        let is_repeated = |i: usize| repeats.get(i).copied().unwrap_or(false);
        let mut out = Vec::new();
        for line in &self.lines {
            let height = line.iter().map(|&i| cells[i].len()).max().unwrap_or(0);
            for row in 0..height {
                let mut text = String::new();
                for (position, &i) in line.iter().enumerate() {
                    if let Some(before) = position.checked_sub(1).map(|p| line[p]) {
                        text += if is_repeated(before) && is_repeated(i) { &blank } else { &s.column_separator };
                    }
                    match cells[i].get(row) {
                        Some(cell) => text += cell,
                        None => text.extend(std::iter::repeat_n(' ', self.layouts[i].width)),
                    }
                }
                out.push(text);
            }
        }
        out
    }

    fn html_row(&mut self, app: &mut SqlPlus, cells: &[Vec<String>], tag: &str) {
        self.empty_table = false;
        app.out.markup("<tr>");
        for &i in self.lines.iter().flatten() {
            let layout = &self.layouts[i];
            app.out.markup(&match tag {
                "th" => "<th scope=\"col\">".to_string(),
                _ if layout.numeric => "<td align=\"right\">".to_string(),
                _ => format!("<{tag}>"),
            });
            let separator = if tag == "th" { "\n<br>\n" } else { "\n" };
            let text = cells[i].iter().map(|l| l.trim_end()).collect::<Vec<_>>().join(separator);
            let map = layout.entity_map.unwrap_or(app.settings.markup.entity_map);
            let text = if text.trim().is_empty() {
                "&nbsp;".into()
            } else if map && tag != "th" {
                escape_html(&text)
            } else {
                text
            };
            app.out.markup(&text);
            app.out.markup(&format!("</{tag}>"));
        }
        app.out.markup("</tr>");
    }

    fn end_html_table(&mut self, app: &mut SqlPlus) {
        if std::mem::take(&mut self.html_table) {
            app.out.markup("</table>");
            app.out.markup("<p>");
        }
    }

    /// Stores a row in the variables named with `NEW_VALUE`, and the one before in those named with `OLD_VALUE`.
    /// BFILE columns leave the variables as they are.
    fn set_variables(&self, app: &mut SqlPlus, fields: &[Field]) {
        for (i, layout) in self.layouts.iter().enumerate() {
            if let Some(name) = layout.new_value.as_ref().filter(|_| layout.column.ty != SqlType::Bfile) {
                let value = layout.variable(app, &fields[i]);
                app.defines.set(name, value);
            }
        }
        self.set_old_variables(app);
    }

    fn set_old_variables(&self, app: &mut SqlPlus) {
        for (layout, f) in self.layouts.iter().zip(&self.previous) {
            if let Some(name) = layout.old_value.as_ref().filter(|_| layout.column.ty != SqlType::Bfile) {
                let value = layout.variable(app, f);
                app.defines.set(name, value);
            }
        }
    }
}

/// Distributes the columns over output lines.
fn arrange(layouts: &[Layout], s: &Settings) -> Vec<Vec<usize>> {
    let gap = s.column_separator.chars().count();
    let mut lines: Vec<Vec<usize>> = Vec::new();
    let mut used = 0;
    let mut new_line = true;
    for (i, layout) in layouts.iter().enumerate().filter(|(_, l)| l.print) {
        let fits = used + gap + layout.width <= s.line_size as usize;
        if new_line || layout.starts_line || !fits {
            lines.push(Vec::new());
            used = 0;
        } else {
            used += gap;
        }
        lines.last_mut().expect("a line was just added").push(i);
        used += layout.width;
        new_line = layout.ends_line;
    }
    lines
}

/// Like [`arrange`] for `SET WRAP OFF`: what does not fit is left out, and texts get the rest of the line.
fn truncate(layouts: &mut [Layout], s: &Settings) -> (Vec<Vec<usize>>, Vec<String>) {
    let gap = s.column_separator.chars().count();
    let line_size = s.line_size as usize;
    let mut lines: Vec<Vec<usize>> = vec![Vec::new()];
    let mut messages = Vec::new();
    let mut used = 0;
    for (i, layout) in layouts.iter_mut().enumerate().filter(|(_, l)| l.print) {
        let start = if used == 0 { 0 } else { used + gap };
        if start >= line_size {
            messages.push("rows will be truncated".to_string());
            continue;
        }
        let start = if layout.starts_line && used > 0 {
            lines.push(Vec::new());
            0
        } else {
            start
        };
        if start + layout.width > line_size {
            if layout.numeric {
                messages.push(format!("truncating (as requested) before column {}", layout.column.name));
                continue;
            }
            layout.width = line_size - start;
        }
        lines.last_mut().expect("there is always a line").push(i);
        used = start + layout.width;
        if layout.ends_line {
            lines.push(Vec::new());
            used = 0;
        }
    }
    lines.retain(|l| !l.is_empty());
    (lines, messages)
}

/// The breaks that concern the query, with the computations on them.
fn groups(app: &SqlPlus, layouts: &[Layout]) -> Vec<Group> {
    let find = |name: &str| {
        layouts.iter().position(|l| {
            let alias = app.columns.active(&l.column.name).and_then(|c| c.alias.as_deref());
            l.column.name.eq_ignore_ascii_case(name) || alias.is_some_and(|a| a.eq_ignore_ascii_case(name))
        })
    };
    let mut groups = Vec::new();
    for spec in &app.breaks {
        let column = match &spec.on {
            BreakOn::Column(name) => match find(name) {
                Some(i) => Some(i),
                None => continue,
            },
            _ => None,
        };
        let same =
            |on: &BreakOn| on == &spec.on || matches!((on, column), (BreakOn::Column(name), Some(i)) if find(name) == Some(i));
        let computes = app
            .computes
            .iter()
            .filter(|c| same(&c.on))
            .filter_map(|c| Some((c.clone(), find(&c.of)?, Accumulator::default())))
            .collect();
        groups.push(Group { spec: spec.clone(), column, computes });
    }
    groups
}

/// Whether a value is the locator of a BFILE that names no file.
fn names_no_file(value: &Value) -> bool {
    matches!(value, Value::Lob(lob) if lob.is_file() && lob.file_name().is_ok_and(|(_, name)| name.is_empty()))
}

/// Text of a value in its column, not yet wrapped.
fn text(app: &mut SqlPlus, value: &Value, position: usize, layout: &Layout) -> Outcome<String> {
    match (value, &layout.model) {
        _ if value.is_null() || names_no_file(value) => Ok(match layout.column.ty {
            SqlType::Bfile if layout.null.is_empty() => "bfilename(NULL)".into(),
            _ => layout.null.clone(),
        }),
        (Value::Cursor(_), _) => {
            let number = position + 1;
            Ok(format!("CURSOR STATEMENT : {number}"))
        }
        (Value::Number(n), Some(Format::Number(model))) => Ok(app.localize(format_number(n, model))),
        (Value::Number(_) | Value::Float(_) | Value::Double(_), Some(Format::Text(_))) => Ok("#".repeat(layout.width)),
        (Value::Number(n), Some(Format::Date)) => Ok(julian_date(n)),
        (Value::Float(_) | Value::Double(_), Some(Format::Number(model))) => {
            let n = Number::from_f64(value.get::<f64>()?)?;
            Ok(app.localize(format_number(&n, model)))
        }
        _ => app.value_text(value, &layout.column, layout.number_width),
    }
}

/// `MM/DD/YY` of a Julian day number.
fn julian_date(n: &Number) -> String {
    let date = n.to_i128().ok().and_then(|n| oraclient::Timestamp::from_text(&n.to_string(), "J").ok());
    date.and_then(|d| d.to_text("MM/DD/YY").ok()).unwrap_or_else(|| "#".repeat(8))
}

/// Lines of a title on the current page.
fn title_lines(app: &SqlPlus, place: Place) -> Vec<TitleLine> {
    render_title(app, place).lines(app.settings.line_size as usize)
}

/// Prints lines of a title. Those with bold parts are followed by these parts, twice, and an empty line, which do not
/// count as lines of the page.
fn print_title_lines(app: &mut SqlPlus, lines: Vec<TitleLine>) {
    for TitleLine { text, bold } in lines {
        app.out.line(&text);
        if let Some(bold) = bold {
            app.out.line(&bold);
            app.out.line(&bold);
            app.out.line("");
        }
    }
}

fn render_title(app: &SqlPlus, place: Place) -> PagedTitle {
    let title = match place {
        Place::Top => &app.titles.top,
        Place::Bottom => &app.titles.bottom,
        Place::Header => &app.titles.header,
        Place::Footer => &app.titles.footer,
    };
    let variable = |name: &str| {
        let (first, second) = name.split_once('.').unwrap_or((name, ""));
        if !first.eq_ignore_ascii_case("sql") {
            return TitleValue::Text(app.defines.get(name).map_or_else(|| name.to_string(), |v| v.text().to_string()));
        }
        match second.to_ascii_lowercase().as_str() {
            "pno" => TitleValue::Number(Number::from(app.page.number as i64)),
            "lno" => TitleValue::Number(Number::from(app.page.line_number(&app.settings))),
            "release" => TitleValue::Text(app.release()),
            "sqlcode" => TitleValue::Number(Number::from(app.sqlcode as i64)),
            "user" => TitleValue::Text(app.user()),
            _ => TitleValue::Text(name.to_string()),
        }
    };
    let date = (place == Place::Top).then(|| crate::timing::today("%a %b %d"));
    let values = TitleValues {
        page: app.page.number,
        line_size: app.settings.line_size as usize,
        as_table: app.out.has_tables(),
        variable: &variable,
    };
    title.on_page(&values, date, &app.buffer.text(), app.settings.heading_separator)
}

#[cfg(test)]
mod tests;
