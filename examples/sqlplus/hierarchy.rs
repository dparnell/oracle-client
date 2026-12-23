//! `DESCRIBE` for hierarchies and analytic views, whose columns have roles.
use crate::app::SqlPlus;
use crate::describe::{type_name, NUMBER_WIDTH};
use crate::html::table_tag;
use crate::message::Outcome;
use crate::report::wrap_characters;
use oraclient::describe::ColumnInfo;
use oraclient::{Connection, Row};

const ROLE_WIDTH: usize = 4;

/// A column of a hierarchy or an analytic view.
struct HierarchyColumn {
    /// Names of the dimension and the hierarchy that a column of an analytic view comes from.
    source: Option<[String; 2]>,
    name: String,
    /// `KEY`, `HIER`, `BASE` and so on.
    role: String,
    data_type: String,
}

fn read_columns(connection: &Connection, owner: &str, name: &str, is_view: bool) -> Outcome<Vec<HierarchyColumn>> {
    const TYPE: &str = "column_name, role, data_type, data_length, data_precision, data_scale";
    let sql = if is_view {
        // Measures belong to a dimension of that name.
        format!(
            "select {TYPE}, decode(dimension_name, 'MEASURES', null, dimension_name), decode(hier_name, 'MEASURES', null, hier_name) \
             from all_analytic_view_columns \
             where owner = :1 and analytic_view_name = :2 order by order_num"
        )
    } else {
        format!("select {TYPE}, null, null from all_hier_columns where owner = :1 and hier_name = :2 order by order_num")
    };
    let column = |row: Row| -> Outcome<HierarchyColumn> {
        let name: String = row.get(0)?;
        let info = ColumnInfo {
            name: name.clone(),
            data_type: row.get(2)?,
            type_owner: None,
            length: row.get(3)?,
            char_semantics: false,
            precision: row.get(4)?,
            scale: row.get(5)?,
            nullable: true,
        };
        let text = |i| -> Outcome<String> { Ok(row.get::<Option<String>>(i)?.unwrap_or_default()) };
        let source = if is_view { Some([text(6)?, text(7)?]) } else { None };
        Ok(HierarchyColumn { source, name, role: text(1)?, data_type: type_name(&info) })
    };
    connection.query(&sql, &(owner, name))?.map(|row| column(row?)).collect()
}

/// Widths of the texts in a line.
#[derive(Debug, PartialEq, Eq)]
struct Widths {
    /// Dimension, hierarchy and name, or only the name.
    names: Vec<usize>,
    /// Underline of the type.
    ty: usize,
    /// Where the type is continued on the next line. The original does that before the end of the underline.
    ty_wrapped: usize,
}

fn widths(line_size: usize, is_view: bool) -> Widths {
    const LEAST: usize = 8;
    let free = line_size.saturating_sub(11);
    let names = if is_view {
        let each = (free * 4 / 15).max(LEAST - 1);
        vec![each + 1, each, each]
    } else {
        vec![(free * 3 / 5).max(LEAST)]
    };
    // A blank before each column.
    let used = names.iter().sum::<usize>() + ROLE_WIDTH + names.len() + 2;
    let share = if is_view { free / 5 } else { free * 2 / 5 };
    Widths { names, ty: line_size.saturating_sub(used).max(LEAST), ty_wrapped: share.saturating_sub(3).max(1) }
}

impl SqlPlus {
    pub fn describe_hierarchy(&mut self, connection: &Connection, owner: &str, name: &str, is_view: bool) -> Outcome {
        let columns = read_columns(connection, owner, name, is_view)?;
        if self.out.has_tables() {
            // Like the original, which does not show the roles here.
            let rows: Vec<Vec<String>> = columns.into_iter().map(|c| vec![c.name, String::new(), c.data_type]).collect();
            self.out.table(&table_tag(&self.settings), &["Name", "Null?", "Type"], &rows);
            return Ok(());
        }
        let Widths { names, ty, ty_wrapped } = widths(self.settings.line_size as usize, is_view);
        let all: Vec<usize> = names.iter().copied().chain([ROLE_WIDTH, ty]).collect();
        let headings: &[&str] =
            if is_view { &["Dim Name", "Hier Name", "Name", "Role", "Type"] } else { &["Name", "Role", "Type"] };
        self.show_cells(&headings.iter().map(|h| vec![(*h).to_string()]).collect::<Vec<_>>(), &all);
        self.show_cells(&all.iter().map(|width| vec!["-".repeat(*width)]).collect::<Vec<_>>(), &all);
        for (i, c) in columns.iter().enumerate() {
            let name_width = names[names.len() - 1];
            let mut cells: Vec<Vec<String>> = Vec::new();
            for (text, width) in c.source.iter().flatten().zip(&names) {
                cells.push(wrap_characters(text, *width));
            }
            cells.push(if self.settings.describe.line_numbers {
                // The number takes its room from the name.
                let lines = wrap_characters(&c.name, name_width.saturating_sub(NUMBER_WIDTH).max(1));
                let margin = |line| if line == 0 { format!("{:5}      ", i + 1) } else { " ".repeat(NUMBER_WIDTH + 1) };
                lines.iter().enumerate().map(|(line, text)| margin(line)[1..].to_string() + text).collect()
            } else {
                wrap_characters(&c.name, name_width)
            });
            cells.push(vec![c.role.clone()]);
            cells.push(wrap_characters(&c.data_type, ty_wrapped));
            self.show_cells(&cells, &all);
        }
        Ok(())
    }

    /// Prints cells side by side, each with its lines below each other.
    fn show_cells(&mut self, cells: &[Vec<String>], widths: &[usize]) {
        let height = cells.iter().map(Vec::len).max().unwrap_or(0);
        for i in 0..height {
            let line: String = cells
                .iter()
                .zip(widths)
                .map(|(lines, width)| format!(" {:<width$}", lines.get(i).map_or("", String::as_str)))
                .collect();
            self.out.put_text(line.trim_end());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_follow_the_line() {
        // Measured with the original.
        let expected = |names: &[usize], ty, ty_wrapped| Widths { names: names.to_vec(), ty, ty_wrapped };
        assert_eq!(widths(40, false), expected(&[17], 16, 8));
        assert_eq!(widths(80, false), expected(&[41], 32, 24));
        assert_eq!(widths(40, true), expected(&[8, 7, 7], 9, 2));
        assert_eq!(widths(50, true), expected(&[11, 10, 10], 10, 4));
        assert_eq!(widths(80, true), expected(&[19, 18, 18], 16, 10));
    }
}
