//! `SET MARKUP HTML`: tables and texts as the original marks them up.
//!
//! Reports write their own rows. Everything else that has columns, such as titles and descriptions, goes through here.
use crate::output::Output;
use crate::report::wrap_error;
use crate::settings::Settings;
use crate::titles::PagedTitle;

/// Attributes of the tables that `SET MARKUP HTML TABLE` does not change.
const FIXED_TABLE: &str = "<table width=\"90%\" summary=\"Script output\">";
const EMPTY: &str = "&nbsp;";

/// Marks arguments with a default. The original does not end the line after this word.
pub const DEFAULT: &str = "DEFAULT";

/// Tag of the tables whose attributes the user can set.
pub fn table_tag(s: &Settings) -> String {
    match s.markup.table.as_str() {
        "" => "<table>".into(),
        attributes => format!("<table {attributes}>"),
    }
}

impl Output {
    /// Writes a table with headings. Empty cells get a blank that shows.
    pub fn table(&mut self, tag: &str, headings: &[&str], rows: &[Vec<String>]) {
        self.markup(&format!("{tag}\n<tr>"));
        for heading in headings {
            self.markup(&format!("<th scope=\"col\">\n{heading}\n</th>"));
        }
        self.markup("</tr>");
        for row in rows {
            self.markup("<tr>");
            for cell in row {
                let text = if cell.is_empty() { EMPTY.into() } else { self.escape(cell) };
                let end = if cell == DEFAULT { "" } else { "\n" };
                self.markup(&format!("<td>\n{text}{end}</td>"));
            }
            self.markup("</tr>");
        }
        self.markup("</table>\n<p>");
    }

    /// Numbers with their names, without headings.
    pub fn statistics_table(&mut self, rows: &[(i64, &str)]) {
        self.markup(FIXED_TABLE);
        for (value, name) in rows {
            self.markup(&format!("<tr>\n<td>\n{value:11}\n</td>\n<td>\n{name}\n</td>\n</tr>"));
        }
        self.markup("</table>\n<p>");
    }

    /// Writes a title as a table with parts on the left, in the center and on the right.
    pub fn title_table(&mut self, title: &PagedTitle) {
        self.markup(FIXED_TABLE);
        match title {
            PagedTitle::Rows(rows) => {
                for row in rows {
                    let Some([left, center, right]) = row else {
                        self.markup("<tr>\n<td>\n</td>\n</tr>");
                        continue;
                    };
                    let part = |text: &Option<String>| text.as_ref().map(|t| self.escape(t.trim_end()));
                    let center = part(center).map(|t| format!("<center>\n{t}\n</center>"));
                    let cells = [part(left), center, part(right)];
                    let cells = cells.map(|c| format!("<td>\n{}</td>\n", c.map_or(EMPTY.into(), |t| t + "\n")));
                    self.markup(&format!("<tr>\n{}</tr>", cells.concat()));
                }
            }
            PagedTitle::Lines(_) => {}
            PagedTitle::Plain { date, centered, page } => {
                self.markup("<tr>");
                if let Some(date) = date {
                    self.markup(&format!("<td>\n{date}\n</td>"));
                }
                self.markup("<td>");
                for line in centered {
                    self.markup(&format!("<center>\n{}\n</center>", self.escape(line)));
                }
                self.markup("</td>");
                if date.is_some() {
                    self.markup(&format!("<td>\npage {page}\n</td>"));
                }
                self.markup("</tr>");
            }
        }
        self.markup("</table>");
    }

    /// Reports that something was done, set off by empty lines.
    pub fn notice(&mut self, text: &str) {
        if self.is_html() {
            let text = self.escape(text);
            self.markup(&format!("\n{text}<br>\n<br>\n\n"));
        } else {
            self.message(&format!("\n{text}\n"));
        }
    }

    /// Like [`Output::notice`], for warnings.
    pub fn warning(&mut self, text: &str) {
        let end = if self.is_html() { "<br>\n" } else { "" };
        self.markup(&format!("\n{text}{end}\n"));
    }

    /// Writes a database error, and before it the place in the statement. The text is wrapped at blanks to the line
    /// size, without its empty lines. The heading before it is not.
    pub fn database_error(&mut self, place: Option<&str>, heading: &str, text: &str) {
        let text = wrap_error(text, self.line_size());
        let lines: Vec<String> = std::iter::once(heading.to_string()).chain(text).collect();
        if !self.is_html() {
            if let Some((line, marker)) = place.and_then(|p| p.split_once('\n')) {
                self.markup(line);
                self.markup_with_blanks(marker);
            }
            return self.markup(&format!("{}\n\n", lines.join("\n")));
        }
        if let Some(place) = place {
            self.preformatted(place);
        }
        for line in &lines {
            self.message(line);
        }
        self.markup("\n");
    }

    /// Writes lines that keep their layout in HTML too. Blanks do not become tabs.
    pub fn preformatted(&mut self, text: &str) {
        self.framed(text, Output::markup_with_blanks);
    }

    /// Like [`Output::preformatted`], but blanks may become tabs.
    pub fn preformatted_with_tabs(&mut self, text: &str) {
        self.framed(text, Output::markup);
    }

    fn framed(&mut self, text: &str, write: fn(&mut Output, &str)) {
        let (html, text) = (self.is_html(), self.escape(text));
        if html {
            self.markup("<pre>");
        }
        write(self, &text);
        if html {
            self.markup("</pre>");
        }
    }

    /// A word before a name in bold type, as in descriptions of subprograms. `end` tells whether the tag ends a line.
    pub fn labelled(&mut self, label: &str, name: &str, end: &str) {
        let name = self.escape(name);
        self.markup(&format!("{label}<b>\n{name}{end}</b>"));
    }
}

#[cfg(test)]
mod tests {
    use crate::app::SqlPlus;

    fn html(write: impl FnOnce(&mut SqlPlus)) -> String {
        let mut app = SqlPlus::for_tests();
        app.execute_line("set markup html on".into());
        app.captured(write)
    }

    #[test]
    fn tables() {
        let text = html(|app| app.out.table("<table>", &["A"], &[vec!["<x>".into()], vec![String::new()]]));
        assert_eq!(
            text,
            "<table>\n<tr>\n<th scope=\"col\">\nA\n</th>\n</tr>\n<tr>\n<td>\n&lt;x&gt;\n</td>\n</tr>\n\
             <tr>\n<td>\n&nbsp;\n</td>\n</tr>\n</table>\n<p>\n"
        );
    }

    #[test]
    fn mistakes_are_escaped() {
        assert_eq!(
            html(|app| app.out.mistake(&crate::message::sp2!(42, "unknown \"<\" "))),
            "SP2-0042: unknown &quot;&lt;&quot;\n<br>\n"
        );
    }

    #[test]
    fn errors() {
        let text = html(|app| app.out.database_error(Some("select x\n       *"), "ERROR at line 1:", "ORA-1"));
        assert_eq!(text, "<pre>\nselect x\n       *\n</pre>\nERROR at line 1:\n<br>\nORA-1\n<br>\n\n\n");
        let text = html(|app| {
            app.execute_line("set linesize 10".into());
            app.out.database_error(None, "ERROR at line 1:", "ORA-1: no such\n\nthing");
        });
        assert_eq!(text, "ERROR at line 1:\n<br>\nORA-1: no\n<br>\nsuch\n<br>\nthing\n<br>\n\n\n");
        assert_eq!(html(|app| app.out.notice("Done.")), "\nDone.<br>\n<br>\n\n\n");
    }
}
