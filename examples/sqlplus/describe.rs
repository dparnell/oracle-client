//! `DESCRIBE`: the columns of tables, the arguments of subprograms, and the parts of types.
use crate::app::SqlPlus;
use crate::html::{table_tag, DEFAULT};
use crate::message::{Failure, Outcome};
use oraclient::describe::{Argument, ColumnInfo, Detail, Method, MethodKind, Subprogram};
use oraclient::Connection;

const BFILE: &str = "BINARY FILE LOB";

/// Data type in the form in which `DESCRIBE` shows it.
pub fn type_name(c: &ColumnInfo) -> String {
    let base = c.data_type.as_str();
    match base {
        "NUMBER" => match (c.precision, c.scale) {
            (Some(p), None | Some(0)) => format!("NUMBER({p})"),
            (Some(p), Some(s)) => format!("NUMBER({p},{s})"),
            (None, Some(0)) => "NUMBER(38)".into(),
            _ => "NUMBER".into(),
        },
        "UROWID" => "ROWID".into(),
        "FLOAT" => format!("FLOAT({})", c.precision.unwrap_or(126)),
        "VARCHAR2" | "CHAR" if c.char_semantics => format!("{base}({} CHAR)", c.length),
        "BFILE" => BFILE.into(),
        "VARCHAR2" | "CHAR" | "NVARCHAR2" | "NCHAR" | "RAW" if c.length > 0 => format!("{base}({})", c.length),
        "XMLTYPE" => match &c.type_owner {
            Some(o) => format!("{o}.XMLTYPE STORAGE BINARY"),
            None => base.into(),
        },
        _ if base.starts_with("REF ") => base.replacen("REF ", "REF OF ", 1),
        // The digits of times and intervals are part of the name in the dictionary.
        _ => base.to_string(),
    }
}

/// Data type of an argument.
fn argument_type(a: &Argument) -> String {
    match a.base_type.as_str() {
        // The floating types of PL/SQL have binary digits.
        "NUMBER" | "FLOAT" => match (a.precision, a.scale) {
            (Some(p), None | Some(0 | -127)) => format!("NUMBER({p})"),
            (Some(p), Some(s)) => format!("NUMBER({p},{s})"),
            _ => "NUMBER".into(),
        },
        "VARCHAR2" | "CHAR" | "NVARCHAR2" | "NCHAR" | "RAW" => match a.length {
            Some(n) if n > 0 => format!("{}({n})", a.base_type),
            _ => a.base_type.clone(),
        },
        "BFILE" => BFILE.into(),
        "PL/SQL REF CURSOR" => "REF CURSOR".into(),
        "PL/SQL LONG RAW" | "PL/SQL BINARY INTEGER" => "UNDEFINED".into(),
        "PL/SQL RECORD" => "RECORD".into(),
        "PL/SQL BOOLEAN" => "BOOLEAN".into(),
        _ => a.data_type.clone(),
    }
}

/// Widths of the name and type columns in a line.
fn widths(line_size: usize) -> (usize, usize) {
    const NULLABLE: usize = 8;
    const LEAST: usize = 8;
    // One blank before each column, and most of the room for names.
    let free = line_size.saturating_sub(NULLABLE + 3).max(2 * LEAST);
    let name = free * 3 / 5;
    (name, free - name)
}

/// Columns before the name when lines are numbered.
pub const NUMBER_WIDTH: usize = 10;

/// Line of an object type's attribute or a table's column.
struct Entry {
    level: usize,
    /// Number of the line with the column that has this attribute.
    parent: usize,
    name: String,
    nullable: bool,
    data_type: String,
    /// Methods of the column's type, listed after the attribute.
    methods: Vec<Method>,
}

impl SqlPlus {
    /// `DESCRIBE [schema.]object[@link]`
    pub fn describe(&mut self, args: &str) -> Outcome {
        let usage = || Failure::Usage("Usage: DESCRIBE [schema.]object[@db_link]".into());
        let c = self.connected("DESCRIBE")?.connection.clone();
        let mut words = args.split_whitespace();
        let name = words.next().ok_or_else(usage)?;
        if words.next().is_some() || name.split('@').next().is_some_and(|n| n.matches('.').count() > 1) {
            return Err(usage());
        }
        if let Some((object, link)) = name.split_once('@') {
            return self.describe_query(&format!("{object}@{link}"));
        }
        let found = match c.describe(name) {
            Ok(found) => found,
            Err(e) if e.code().is_some() => return Err(e.into()),
            Err(_) => {
                self.report_missing(name);
                return Ok(());
            }
        };
        // Members of a package cannot be described on their own.
        if name.contains('.') && !name.contains('"') && matches!(found.detail, Detail::Package(_)) {
            let object = name.rsplit('.').next().unwrap_or(name);
            if !object.eq_ignore_ascii_case(&found.name) {
                self.report_missing(name);
                return Ok(());
            }
        }
        let framed = self.out.is_html() && !self.out.has_tables();
        if framed {
            self.out.markup("<pre>");
        }
        let mut known = true;
        match found.detail {
            Detail::Table { mut columns, .. } => {
                self.mark_columns(&c, &found.owner, &found.name, &mut columns)?;
                self.column_table(&c, &columns)?;
                self.out.blank_lines(1);
            }
            Detail::Subprogram(s) => {
                self.show_subprogram(&Subprogram { name: name.into(), ..s }, false);
                self.out.blank_lines(1);
            }
            Detail::Package(list) => {
                for s in &list {
                    self.show_subprogram(s, true);
                }
                self.out.blank_lines(1);
            }
            Detail::Type { mut attributes, collection, mut methods, supertype, is_final, instantiable } => {
                if let Some(text) = collection {
                    // The element type may have attributes.
                    let element = text.split_once(" OF ").map_or("", |(_, e)| e);
                    if let Some(Detail::Type { attributes: a, methods: m, .. }) = named_type(&c, element) {
                        (attributes, methods) = (a, m);
                    }
                    self.out.put_text(&format!(" {name} {}", collection_text(&text)));
                }
                if let Some((owner, parent)) = supertype {
                    self.out.put_text(&format!(" {name} extends {owner}.{parent}"));
                }
                if !is_final {
                    self.out.put_text(&format!(" {name} is NOT FINAL"));
                }
                if !instantiable {
                    self.out.put_text(&format!(" {name} IS NOT INSTANTIABLE"));
                }
                if !attributes.is_empty() {
                    self.column_table(&c, &attributes)?;
                }
                self.show_methods(&methods);
                self.out.blank_lines(1);
            }
            Detail::Synonym { owner, name, link: Some(link) } => {
                let object = if owner.is_empty() { name } else { format!("{owner}.{name}") };
                return self.describe_query(&format!("{object}@{link}"));
            }
            Detail::Other(kind) if kind == "HIERARCHY" || kind == "ANALYTIC VIEW" => {
                self.describe_hierarchy(&c, &found.owner, &found.name, kind == "ANALYTIC VIEW")?;
                self.out.blank_lines(1);
            }
            _ => {
                self.out.database_error(None, "ERROR:", &missing_object(name));
                known = false;
            }
        }
        if framed {
            self.out.markup("</pre>");
        }
        if !known {
            self.after_sql_error(4043);
        }
        Ok(())
    }

    /// Adds invisible columns, and says which columns are invisible or hold JSON, as `SET COLINVISIBLE` and `SET COLJSON`
    /// ask for.
    fn mark_columns(&self, c: &Connection, owner: &str, table: &str, columns: &mut Vec<ColumnInfo>) -> Outcome {
        const JSON: &str = "select column_name from all_json_columns where owner = :1 and table_name = :2";
        let visible = columns.len();
        if self.settings.show_invisible {
            columns.extend(c.invisible_columns(owner, table)?);
        }
        let mut json: Vec<String> = Vec::new();
        if self.settings.show_json && c.server_version()[0] >= 12 {
            for row in c.query(JSON, &(owner, table))? {
                json.push(row?.get(0)?);
            }
        }
        for (i, column) in columns.iter_mut().enumerate() {
            column.name += match (i >= visible, json.contains(&column.name)) {
                (true, true) => " (INVISIBLE, JSON)",
                (true, false) => " (INVISIBLE)",
                (false, true) => " (JSON)",
                (false, false) => "",
            };
        }
        Ok(())
    }

    /// Describes a remote table by the columns of a query.
    fn describe_query(&mut self, object: &str) -> Outcome {
        let c = self.connected("DESCRIBE")?.connection.clone();
        let columns = c.prepare(&format!("SELECT * FROM {object}")).describe()?;
        let columns: Vec<ColumnInfo> = columns
            .iter()
            .map(|c| {
                let precision = i64::from(c.precision);
                ColumnInfo {
                    name: c.name.clone(),
                    data_type: sql_name(&c.ty).into(),
                    type_owner: None,
                    length: i64::from(if c.char_size > 0 { c.char_size } else { c.size }),
                    char_semantics: false,
                    precision: (precision > 0).then_some(precision),
                    scale: (c.scale != -127).then_some(i64::from(c.scale)),
                    nullable: c.nullable,
                }
            })
            .collect();
        self.column_table(&c, &columns)?;
        self.out.blank_lines(1);
        Ok(())
    }

    fn report_missing(&mut self, name: &str) {
        let framed = self.out.is_html() && !self.out.has_tables();
        if framed {
            self.out.markup("<pre>");
        }
        self.out.database_error(None, "ERROR:", &missing_object(name));
        if framed {
            self.out.markup("</pre>");
        }
        self.after_sql_error(4043);
    }

    /// The three columns name, nullable and type, with the attributes of object types down to `SET DESCRIBE DEPTH`.
    fn column_table(&mut self, c: &Connection, columns: &[ColumnInfo]) -> Outcome {
        let options = self.settings.describe;
        let mut entries = Vec::new();
        let expanded = expand(c, columns, 1, 0, options.depth as usize, &mut entries);
        self.show_entries(&entries);
        if let Err(name) = expanded {
            self.out.database_error(None, "ERROR:", &missing_object(&name));
        }
        Ok(())
    }

    fn show_entries(&mut self, entries: &[Entry]) {
        if self.out.has_tables() {
            return self.html_columns(entries);
        }
        let options = self.settings.describe;
        let (mut name_width, type_width) = widths(self.settings.line_size as usize);
        let number_width = if options.line_numbers { NUMBER_WIDTH } else { 0 };
        name_width = name_width.saturating_sub(number_width);
        let margin = " ".repeat(number_width);
        self.out.put_text(&format!("{margin} {:<name_width$} {:<8} Type", "Name", "Null?"));
        self.out.put_text(&format!("{margin} {} -------- {}", "-".repeat(name_width), "-".repeat(type_width)));
        for (i, e) in entries.iter().enumerate() {
            let indent = if options.indent { "  ".repeat(e.level - 1) } else { String::new() };
            let number = match (options.line_numbers, e.parent) {
                (false, _) => String::new(),
                (true, 0) => format!("{:5}     ", i + 1),
                (true, parent) => format!("{:5}{parent:5}", i + 1),
            };
            let nullable = if e.nullable { "" } else { "NOT NULL" };
            // Long types continue below.
            let types = crate::report::wrap_characters(&e.data_type, type_width);
            self.out.put_text(&format!("{number} {:<name_width$} {nullable:<8} {}", format!("{indent}{}", e.name), types[0]));
            for more in &types[1..] {
                self.out.put_text(&format!("{margin} {:<name_width$} {:<8} {more}", "", ""));
            }
            self.show_methods(&e.methods);
        }
    }

    fn html_columns(&mut self, entries: &[Entry]) {
        let rows: Vec<Vec<String>> = entries
            .iter()
            .map(|e| vec![e.name.clone(), if e.nullable { "" } else { "NOT NULL" }.into(), e.data_type.clone()])
            .collect();
        self.out.table(&table_tag(&self.settings), &["Name", "Null?", "Type"], &rows);
        for e in entries {
            self.show_methods(&e.methods);
        }
    }

    /// The first line of a subprogram: its kind, its name and the type of its result.
    fn show_signature(&mut self, kind: &str, name: &str, result: Option<&str>) {
        if !self.out.has_tables() {
            let result = result.map(|r| format!(" RETURNS {r}")).unwrap_or_default();
            return self.out.put_text(&format!("{kind} {name}{result}"));
        }
        self.out.labelled(&format!("{kind} "), name, if result.is_some() { "" } else { "\n" });
        if let Some(result) = result {
            self.out.labelled(" RETURNS ", result, "");
        }
    }

    fn show_subprogram(&mut self, s: &Subprogram, packaged: bool) {
        let result = result_type(s);
        let kind = if result.is_some() { "FUNCTION" } else { "PROCEDURE" };
        self.show_signature(kind, &s.name, result.as_deref());
        if packaged && result.is_none() {
            self.out.end_command();
        }
        self.show_arguments(s);
    }

    fn show_arguments(&mut self, s: &Subprogram) {
        let arguments: Vec<&Argument> = s.arguments.iter().filter(|a| !a.name.is_empty()).collect();
        if arguments.is_empty() {
            return;
        }
        if self.out.has_tables() {
            let rows: Vec<Vec<String>> = arguments
                .iter()
                .map(|a| {
                    let default = if a.has_default { DEFAULT } else { "" };
                    vec![a.name.clone(), argument_type(a), a.mode.clone(), default.into()]
                })
                .collect();
            let headings = ["Argument Name", "Type", "In/Out", "Default?"];
            return self.out.table(&table_tag(&self.settings), &headings, &rows);
        }
        self.out.put_text(" Argument Name                  Type                    In/Out Default?");
        self.out.put_text(" ------------------------------ ----------------------- ------ --------");
        for a in arguments {
            let default = if a.has_default { DEFAULT } else { "" };
            let line = format!(" {:<30} {:<23} {:<6} {default}", a.name, argument_type(a), a.mode);
            self.out.put_text(line.trim_end());
        }
    }

    fn show_methods(&mut self, methods: &[Method]) {
        for m in methods {
            let s = &m.subprogram;
            // Only what has a result or arguments gets a heading.
            if !s.arguments.is_empty() {
                if self.out.has_tables() {
                    self.out.labelled("", "METHOD", "");
                    self.out.markup("<br>");
                } else {
                    self.out.put_text("\nMETHOD\n------");
                }
            }
            let prefix = if m.is_final { " FINAL" } else { "" };
            let kind = match m.kind {
                MethodKind::Constructor => "CONSTRUCTOR",
                MethodKind::Static => "STATIC",
                MethodKind::Member => "MEMBER",
                MethodKind::Map => "MAP MEMBER",
                MethodKind::Order => "ORDER MEMBER",
            };
            let result = match m.kind {
                MethodKind::Constructor => Some("SELF AS RESULT".into()),
                _ => result_type(s),
            };
            let unit = if result.is_some() { "FUNCTION" } else { "PROCEDURE" };
            self.show_signature(&format!("{prefix} {kind} {unit}"), &s.name, result.as_deref());
            self.show_arguments(s);
        }
    }
}

fn missing_object(name: &str) -> String {
    format!("ORA-04043: object {name} does not exist")
}

/// Type of a function's result.
fn result_type(s: &Subprogram) -> Option<String> {
    s.arguments.first().filter(|a| a.name.is_empty()).map(argument_type)
}

/// Describes a type by its name in the dictionary, `OWNER.NAME`.
fn named_type(c: &Connection, name: &str) -> Option<Detail> {
    let (owner, name) = name.split_once('.')?;
    c.describe(&format!("\"{owner}\".\"{name}\"")).ok().map(|d| d.detail)
}

/// `TABLE OF NUMBER` or `VARRAY(3) OF NUMBER`. The owner of the element type is not shown.
fn collection_text(text: &str) -> String {
    let text = text.replacen("VARYING ARRAY", "VARRAY", 1);
    match text.split_once(" OF ") {
        Some((kind, element)) => format!("{kind} OF {}", element.rsplit('.').next().unwrap_or(element)),
        None => text,
    }
}

/// Adds columns, and below those of object types and collections of them their attributes. Like the original, this ends
/// at a type that does not exist under the name in the dictionary, which is returned. That happens with `XMLTYPE`,
/// whose owner is `PUBLIC` there.
fn expand(
    c: &Connection,
    columns: &[ColumnInfo],
    level: usize,
    parent: usize,
    depth: usize,
    entries: &mut Vec<Entry>,
) -> Result<(), String> {
    for column in columns {
        let own_type = column.type_owner.as_ref().filter(|_| !column.data_type.starts_with("REF ") && level < depth);
        let (mut attributes, mut methods, mut missing) = (Vec::new(), Vec::new(), None);
        if let Some(owner) = own_type {
            let full_name = format!("{owner}.{}", column.data_type);
            let mut found = if owner == "PUBLIC" { None } else { named_type(c, &full_name) };
            missing = found.is_none().then_some(full_name);
            if let Some(Detail::Type { collection: Some(text), .. }) = &found {
                found = text.split_once(" OF ").and_then(|(_, element)| named_type(c, element));
            }
            if let Some(Detail::Type { attributes: a, methods: m, .. }) = found {
                (attributes, methods) = (a, m);
            }
        }
        let (name, nullable, data_type) = (column.name.clone(), column.nullable, type_name(column));
        entries.push(Entry { level, parent, name, nullable, data_type, methods: Vec::new() });
        if let Some(name) = missing {
            return Err(name);
        }
        let own_number = entries.len();
        expand(c, &attributes, level + 1, own_number, depth, entries)?;
        // The methods come after everything that belongs to the column.
        if let Some(last) = entries.last_mut() {
            last.methods.append(&mut methods);
        }
    }
    Ok(())
}

/// Name of a type as the dictionary has it.
fn sql_name(ty: &oraclient::SqlType) -> &'static str {
    use oraclient::SqlType::*;
    match ty {
        Varchar => "VARCHAR2",
        NVarchar => "NVARCHAR2",
        Char => "CHAR",
        NChar => "NCHAR",
        Long => "LONG",
        Raw => "RAW",
        LongRaw => "LONG RAW",
        Number => "NUMBER",
        BinaryFloat => "BINARY_FLOAT",
        BinaryDouble => "BINARY_DOUBLE",
        Date => "DATE",
        Timestamp => "TIMESTAMP(6)",
        TimestampTz => "TIMESTAMP(6) WITH TIME ZONE",
        TimestampLtz => "TIMESTAMP(6) WITH LOCAL TIME ZONE",
        IntervalYM => "INTERVAL YEAR(2) TO MONTH",
        IntervalDS => "INTERVAL DAY(2) TO SECOND(6)",
        Rowid => "ROWID",
        URowid => "UROWID",
        Clob => "CLOB",
        NClob => "NCLOB",
        Blob => "BLOB",
        Bfile => "BFILE",
        _ => "UNDEFINED",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_types() {
        let column = |ty: &str, length, precision, scale| ColumnInfo {
            name: "C".into(),
            data_type: ty.into(),
            type_owner: None,
            length,
            char_semantics: false,
            precision,
            scale,
            nullable: true,
        };
        for (c, text) in [
            (column("NUMBER", 22, Some(7), Some(2)), "NUMBER(7,2)"),
            (column("NUMBER", 22, Some(4), Some(0)), "NUMBER(4)"),
            (column("NUMBER", 22, None, Some(0)), "NUMBER(38)"),
            (column("NUMBER", 22, None, None), "NUMBER"),
            (column("VARCHAR2", 10, None, None), "VARCHAR2(10)"),
            (column("TIMESTAMP(6)", 11, None, Some(6)), "TIMESTAMP(6)"),
            (column("DATE", 7, None, None), "DATE"),
        ] {
            assert_eq!(type_name(&c), text);
        }
        assert_eq!(widths(80), (41, 28));
    }
}
