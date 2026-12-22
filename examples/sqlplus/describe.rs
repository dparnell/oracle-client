//! `DESCRIBE`: the columns of tables, the arguments of subprograms, and the parts of types.
use crate::app::SqlPlus;
use crate::message::{sp2, Failure, Outcome};
use oraclient::describe::{Argument, ColumnInfo, Detail, Subprogram};
use oraclient::Connection;

/// Data type in the form in which `DESCRIBE` shows it.
fn type_name(c: &ColumnInfo) -> String {
    let base = c.data_type.as_str();
    match base {
        "NUMBER" => match (c.precision, c.scale) {
            (Some(p), None | Some(0)) => format!("NUMBER({p})"),
            (Some(p), Some(s)) => format!("NUMBER({p},{s})"),
            (None, Some(0)) => "NUMBER(38)".into(),
            _ => "NUMBER".into(),
        },
        "FLOAT" => format!("FLOAT({})", c.precision.unwrap_or(126)),
        "VARCHAR2" | "CHAR" | "NVARCHAR2" | "NCHAR" | "RAW" | "UROWID" if c.length > 0 => format!("{base}({})", c.length),
        "XMLTYPE" => match &c.type_owner {
            Some(o) => format!("{o}.XMLTYPE"),
            None => base.into(),
        },
        // The digits of times and intervals are part of the name in the dictionary.
        _ => base.to_string(),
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

/// Line of an object type's attribute or a table's column.
struct Entry {
    level: usize,
    name: String,
    nullable: bool,
    data_type: String,
}

impl SqlPlus {
    /// `DESCRIBE [schema.]object[.subobject][@link]`
    pub fn describe(&mut self, args: &str) -> Outcome {
        const USAGE: &str = "Usage: DESCRIBE [schema.]object[.subobject|@db_link] [column]";
        let c = self.connected("DESCRIBE")?.connection.clone();
        let mut words = args.split_whitespace();
        let first = words.next().ok_or_else(|| Failure::Usage(USAGE.into()))?;
        // The kind of the object may be given.
        let name = match first.to_ascii_lowercase().as_str() {
            "table" | "view" | "package" | "procedure" | "function" | "type" => words.next().unwrap_or(first),
            _ => first,
        };
        if words.next().is_some() {
            return Err(Failure::Usage(USAGE.into()));
        }
        if let Some((object, link)) = name.split_once('@') {
            return self.describe_query(&format!("{object}@{link}"));
        }
        let missing = || sp2!(0, "ERROR:\nORA-04043: object {name} does not exist\n\n");
        let found = c.describe(name).map_err(|e| if e.code().is_none() { Failure::from(missing()) } else { e.into() })?;
        match found.detail {
            Detail::Table { columns, .. } => {
                self.column_table(&c, &columns)?;
                self.out.message("");
            }
            Detail::Subprogram(s) => self.show_subprogram(&s, "", false),
            Detail::Package(list) => {
                for s in &list {
                    self.show_subprogram(s, "", false);
                }
                self.out.message("");
            }
            Detail::Type { attributes, collection, methods } => {
                if let Some(text) = collection {
                    self.out.message(&format!(" {name} {}", collection_text(&text)));
                }
                if !attributes.is_empty() {
                    self.column_table(&c, &attributes)?;
                }
                self.show_methods(&methods);
                self.out.message("");
            }
            Detail::Synonym { owner, name, link: Some(link) } => {
                let object = if owner.is_empty() { name } else { format!("{owner}.{name}") };
                return self.describe_query(&format!("{object}@{link}"));
            }
            _ => return Err(missing().into()),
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
                    precision: (precision > 0).then_some(precision),
                    scale: (c.scale != -127).then_some(i64::from(c.scale)),
                    nullable: c.nullable,
                }
            })
            .collect();
        self.column_table(&c, &columns)?;
        self.out.message("");
        Ok(())
    }

    /// The three columns name, nullable and type, with the attributes of object types down to `SET DESCRIBE DEPTH`.
    fn column_table(&mut self, c: &Connection, columns: &[ColumnInfo]) -> Outcome {
        let options = self.settings.describe;
        let mut entries = Vec::new();
        expand(c, columns, 1, options.depth as usize, &mut entries);
        let number_width = if options.line_numbers { 11 } else { 0 };
        let (name_width, type_width) = widths(self.settings.line_size as usize - number_width);
        let margin = " ".repeat(number_width);
        self.out.message(&format!("{margin} {:<name_width$} {:<8} Type", "Name", "Null?"));
        self.out.message(&format!("{margin} {} -------- {}", "-".repeat(name_width), "-".repeat(type_width)));
        for (i, e) in entries.iter().enumerate() {
            let indent = if options.indent { "  ".repeat(e.level - 1) } else { String::new() };
            let number = match (options.line_numbers, e.level) {
                (false, _) => String::new(),
                (true, 1) => format!("{:4}       ", i + 1),
                (true, _) => format!("{:4}{:4}   ", i + 1, e.level - 1),
            };
            let nullable = if e.nullable { "" } else { "NOT NULL" };
            // Long types continue below.
            let types = crate::report::wrap_characters(&e.data_type, type_width);
            self.out.message(&format!("{number} {:<name_width$} {nullable:<8} {}", format!("{indent}{}", e.name), types[0]));
            for more in &types[1..] {
                self.out.message(&format!("{margin} {:<name_width$} {:<8} {more}", "", ""));
            }
        }
        Ok(())
    }

    fn show_subprogram(&mut self, s: &Subprogram, prefix: &str, member: bool) {
        let result = s.arguments.first().filter(|a| a.name.is_empty());
        let member = if member { "MEMBER " } else { "" };
        self.out.message(&match result {
            Some(r) => format!("{prefix}{member}FUNCTION {} RETURNS {}", s.name, r.data_type),
            None => format!("{prefix}{member}PROCEDURE {}", s.name),
        });
        let arguments: Vec<&Argument> = s.arguments.iter().filter(|a| !a.name.is_empty()).collect();
        if arguments.is_empty() {
            return;
        }
        self.out.message(" Argument Name                  Type                    In/Out Default?");
        self.out.message(" ------------------------------ ----------------------- ------ --------");
        for a in arguments {
            let default = if a.has_default { "DEFAULT" } else { "" };
            self.out.message(&format!(" {:<30} {:<23} {:<6} {default}", a.name, a.data_type, a.mode));
        }
    }

    fn show_methods(&mut self, methods: &[Subprogram]) {
        if methods.is_empty() {
            return;
        }
        self.out.message("\nMETHOD\n------");
        for m in methods {
            self.out.message("");
            self.show_subprogram(m, " ", true);
        }
    }
}

/// `TABLE OF NUMBER` or `VARRAY(3) OF NUMBER`
fn collection_text(text: &str) -> String {
    text.replacen("VARYING ARRAY", "VARRAY", 1)
}

/// Adds columns, and below those of object types their attributes.
fn expand(c: &Connection, columns: &[ColumnInfo], level: usize, depth: usize, entries: &mut Vec<Entry>) {
    for column in columns {
        let own_type = column.type_owner.as_ref().filter(|_| column.data_type != "XMLTYPE");
        let mut attributes = Vec::new();
        let mut data_type = type_name(column);
        if let (Some(owner), true) = (own_type, level < depth) {
            if let Ok(found) = c.describe(&format!("\"{owner}\".\"{}\"", column.data_type)) {
                if let Detail::Type { attributes: a, collection, .. } = found.detail {
                    attributes = a;
                    data_type = collection.map_or(data_type, |t| collection_text(&t));
                }
            }
        }
        entries.push(Entry { level, name: column.name.clone(), nullable: column.nullable, data_type });
        expand(c, &attributes, level + 1, depth, entries);
    }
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
