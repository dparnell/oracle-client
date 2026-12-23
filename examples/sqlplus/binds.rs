//! Bind variables: `VARIABLE` and `PRINT`.
use crate::app::SqlPlus;
use crate::lexer::Words;
use crate::message::{sp2, Failure, Outcome};
use oraclient::statement::Named;
use oraclient::{Bind, Connection, Dir, Executed, SqlType, Value};

/// Unit of a declared length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    Default,
    Characters,
}

/// Type as it was declared.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Declared {
    name: &'static str,
    /// Length of character types, if one was given.
    length: Option<(u32, Unit)>,
}

impl std::fmt::Display for Declared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name)?;
        match self.length {
            Some((n, Unit::Default)) => write!(f, "({n})"),
            Some((n, Unit::Characters)) => write!(f, "({n} CHAR)"),
            None => Ok(()),
        }
    }
}

/// The types with their longest lengths.
const TYPES: &[(&str, SqlType, Option<u32>)] = &[
    ("NUMBER", SqlType::Number, None),
    ("CHAR", SqlType::Char, Some(2000)),
    ("VARCHAR2", SqlType::Varchar, Some(32767)),
    ("NCHAR", SqlType::NChar, Some(2000)),
    ("NVARCHAR2", SqlType::NVarchar, Some(32767)),
    ("CLOB", SqlType::Clob, None),
    ("NCLOB", SqlType::NClob, None),
    ("BLOB", SqlType::Blob, None),
    ("BFILE", SqlType::Bfile, None),
    ("REFCURSOR", SqlType::Cursor, None),
    ("BINARY_FLOAT", SqlType::BinaryFloat, None),
    ("BINARY_DOUBLE", SqlType::BinaryDouble, None),
];

const USAGE: &str = "Usage: VAR[IABLE] [ <variable> [ NUMBER | CHAR | CHAR (n [CHAR|BYTE]) |\n                    VARCHAR2 (n [CHAR|BYTE]) | NCHAR | NCHAR (n) |\n                    NVARCHAR2 (n) | CLOB | NCLOB | BLOB | BFILE\n                    REFCURSOR | BINARY_FLOAT | BINARY_DOUBLE ] ]";

const ASSIGNMENT_USAGE: &str = "Usage: VAR[IABLE] <variable> [type][= value]";

struct Variable {
    name: String,
    declared: Declared,
    ty: SqlType,
    value: Value,
    /// The cursor was printed already, which can be done once.
    printed: bool,
    /// A block has set the value. Until then a BFILE names no file, which is not the same as NULL.
    assigned: bool,
}

impl Variable {
    fn show(&self) -> String {
        format!("variable   {}\ndatatype   {}", self.name, self.declared)
    }

    /// Reads a value that is assigned with `VARIABLE`.
    fn parse(&self, text: &str) -> Outcome<Value> {
        let invalid = || sp2!(425, "\"{text}\" is not a valid {}", self.declared.name);
        let float = || text.trim().parse::<f64>().map_err(|_| invalid());
        let is_text = matches!(self.ty, SqlType::Char | SqlType::Varchar | SqlType::NChar | SqlType::NVarchar);
        Ok(match self.ty {
            SqlType::Clob | SqlType::NClob | SqlType::Blob | SqlType::Bfile | SqlType::Cursor => {
                return Err(sp2!(1658, "For Object data, define input variable as VARCHAR2.").into());
            }
            _ if text.is_empty() => Value::Null,
            _ if is_text => {
                let longest = self.declared.length.map_or(1, |(n, _)| n as usize);
                if text.chars().count() > longest {
                    return Err(sp2!(631, "String beginning \"{:.10}\" is too long", text).into());
                }
                Value::Text(text.to_string())
            }
            SqlType::BinaryFloat => Value::Float(float()? as f32),
            SqlType::BinaryDouble => Value::Double(float()?),
            _ => Value::Number(text.parse().map_err(|_| invalid())?),
        })
    }

    /// Room for the values that PL/SQL may assign, in bytes.
    fn size(&self) -> Option<u32> {
        const BYTES_PER_CHARACTER: u32 = 4;
        /// Of a text in PL/SQL, in bytes.
        const LONGEST: u32 = 32767;
        let (n, _) = self.declared.length.unwrap_or((1, Unit::Default));
        matches!(self.ty, SqlType::Char | SqlType::Varchar | SqlType::NChar | SqlType::NVarchar)
            .then_some((n * BYTES_PER_CHARACTER).min(LONGEST))
    }
}

#[derive(Default)]
pub struct Binds(Vec<Variable>);

impl Binds {
    fn find(&self, name: &str) -> Option<&Variable> {
        self.0.iter().find(|v| v.name.eq_ignore_ascii_case(name.trim_matches('"')))
    }

    fn find_mut(&mut self, name: &str) -> Option<&mut Variable> {
        self.0.iter_mut().find(|v| v.name.eq_ignore_ascii_case(name.trim_matches('"')))
    }

    /// Adds a variable. It takes the place of one with the same name.
    fn put(&mut self, new: Variable) {
        match self.find_mut(&new.name) {
            Some(v) => *v = new,
            None => self.0.push(new),
        }
    }

    pub fn as_number(&self, name: &str) -> Option<i64> {
        self.find(name).and_then(|v| v.value.get().ok())
    }

    pub fn names(&self) -> Vec<String> {
        self.0.iter().map(|v| v.name.clone()).collect()
    }

    /// The variables a statement refers to. Those from position `out_from` on only receive values.
    pub fn parameters(
        &self,
        connection: Option<&Connection>,
        names: &[String],
        assigns: bool,
        out_from: Option<usize>,
    ) -> Outcome<Named> {
        let mut parameters: Vec<(String, Bind)> = Vec::new();
        for (i, name) in names.iter().enumerate() {
            if parameters.iter().any(|(n, _)| n == name) {
                continue;
            }
            let v = self.find(name).ok_or_else(|| sp2!(552, "Bind variable \"{name}\" not declared."))?;
            let direction = match out_from {
                Some(first) if i >= first => Dir::Out,
                _ if assigns && v.ty == SqlType::Cursor => Dir::Out,
                _ if assigns => Dir::InOut,
                _ => Dir::In,
            };
            let value = match connection {
                _ if direction == Dir::Out => Value::Null,
                Some(c) if v.ty == SqlType::Bfile && !v.assigned => Value::Lob(c.empty_bfile()),
                _ => v.value.clone(),
            };
            let mut bind = Bind::typed(value, v.ty.clone()).with_dir(direction);
            if let Some((n, Unit::Characters)) = v.declared.length {
                bind = bind.with_chars(n);
            }
            parameters.push((
                name.clone(),
                match v.size() {
                    Some(n) => bind.with_size(n),
                    _ => bind,
                },
            ));
        }
        Ok(Named(parameters))
    }

    /// Takes over the values that a statement returned.
    pub fn assign(&mut self, names: &[String], executed: &Executed) {
        for name in names {
            if let (Ok(value), Some(v)) =
                (executed.out::<Value>(name.as_str()), self.0.iter_mut().find(|v| v.name.eq_ignore_ascii_case(name)))
            {
                v.value = match value {
                    Value::Array(mut items) => items.pop().unwrap_or_default(),
                    value => value,
                };
                v.printed = false;
                v.assigned = true;
            }
        }
    }
}

/// Reads `(n [CHAR | BYTE])`.
fn length(text: &str) -> Option<(u32, Unit)> {
    let inner = text.trim().strip_prefix('(')?.strip_suffix(')')?;
    let mut words = inner.split_whitespace();
    let n = words.next()?.parse().ok().filter(|n| *n > 0)?;
    let unit = match words.next().map(str::to_ascii_lowercase).as_deref() {
        None | Some("byte") => Unit::Default,
        Some("char") => Unit::Characters,
        _ => return None,
    };
    words.next().is_none().then_some((n, unit))
}

/// Reads a type with its length. Texts that may vary need one if there is a value, and `VARCHAR` always does.
fn declaration(text: &str, has_value: bool) -> Outcome<(Declared, SqlType)> {
    let usage = || Failure::Usage(USAGE.into());
    let end = text.find(|c: char| c == '(' || c.is_whitespace()).unwrap_or(text.len());
    let (word, rest) = text.split_at(end);
    let is_old = word.eq_ignore_ascii_case("varchar");
    let word = if is_old { "VARCHAR2" } else { word };
    let (name, sql_type, longest) = TYPES.iter().find(|(n, ..)| n.eq_ignore_ascii_case(word)).ok_or_else(usage)?;
    let length = match (rest.trim().is_empty(), longest) {
        (true, _) if is_old || has_value && name.ends_with("VARCHAR2") => return Err(usage()),
        (true, _) => None,
        (false, None) => return Err(usage()),
        (false, Some(longest)) => {
            let given = length(rest).ok_or_else(usage)?;
            if given.0 > *longest {
                return Err(sp2!(676, "Bind variable length cannot exceed {longest}").into());
            }
            Some(given)
        }
    };
    Ok((Declared { name, length }, sql_type.clone()))
}

impl SqlPlus {
    /// `VARIABLE [name [type] [= value]]`
    pub fn variable(&mut self, args: &str) -> Outcome {
        let (declared, value) = match args.split_once('=') {
            Some((declared, value)) => (declared, Some(value)),
            None => (args, None),
        };
        let mut words = Words::new(declared);
        let Some(name) = words.next()?.map(|w| w.text) else {
            if self.binds.0.is_empty() {
                return Err(sp2!(568, "No bind variables declared.").into());
            }
            let all: Vec<String> = self.binds.0.iter().map(Variable::show).collect();
            self.out.message(&all.join("\n\n"));
            return Ok(());
        };
        let ty = words.rest().trim();
        let value = match value.map(|v| Words::new(v).next()).transpose()? {
            Some(None) => {
                let message = if ty.is_empty() {
                    sp2!(1657, "Variable assignment requires a value following equal sign.")
                } else {
                    sp2!(306, "Invalid option.")
                };
                return Err(Failure::with_usage(message, ASSIGNMENT_USAGE));
            }
            value => value.flatten(),
        };
        let is_name = name.starts_with(char::is_alphabetic) && name.chars().all(crate::substitution::is_name_character);
        if !is_name && (value.is_some() || !ty.is_empty()) {
            return Err(sp2!(553, "Illegal variable name \"{name}\".").into());
        }
        if !ty.is_empty() {
            let (declared, ty) = declaration(ty, value.is_some())?;
            self.binds.put(Variable { name: name.clone(), declared, ty, value: Value::Null, printed: false, assigned: false });
        }
        let v = self.binds.find_mut(&name).ok_or_else(|| sp2!(552, "Bind variable \"{}\" not declared.", name.to_lowercase()))?;
        match value {
            Some(w) => v.value = v.parse(&w.text)?,
            None if ty.is_empty() => {
                let text = v.show();
                self.out.message(&text);
            }
            None => {}
        }
        Ok(())
    }

    /// `PRINT [name ...]`
    pub fn print(&mut self, args: &str) -> Outcome {
        self.connected("PRINT")?;
        let names: Vec<String> = args
            .split([' ', '\t', ','])
            .map(|n| n.trim_start_matches(':'))
            .filter(|n| !n.is_empty())
            .map(str::to_string)
            .collect();
        let names = if names.is_empty() { self.binds.names() } else { names };
        if names.is_empty() {
            return Err(sp2!(568, "No bind variables declared.").into());
        }
        for name in names {
            // A cursor can be printed once. The next attempt also ends the command.
            let used = self.binds.find(&name).is_some_and(|v| v.printed);
            if let Err(f) = self.print_variable(&name) {
                self.report(f);
                if used {
                    break;
                }
            }
        }
        Ok(())
    }

    fn print_variable(&mut self, name: &str) -> Outcome {
        let connection = self.connected("PRINT")?.connection.clone();
        let v = self.binds.find(name).ok_or_else(|| sp2!(552, "Bind variable \"{}\" not declared.", name.to_uppercase()))?;
        if let Value::Cursor(cursor) = &v.value {
            let rows = cursor.rows();
            if let Some(v) = self.binds.0.iter_mut().find(|v| v.name.eq_ignore_ascii_case(name)) {
                v.value = Value::Null;
                v.printed = true;
            }
            let count = self.show_rows(rows, false)?;
            self.row_count(count);
            self.show_sql_id();
            return Ok(());
        }
        if v.ty == SqlType::Cursor {
            if !v.printed {
                self.out.database_error(None, "ERROR:", "ORA-24338: statement handle not executed");
            }
            return Err(sp2!(625, "Error printing variable \"{name}\"").into());
        }
        if matches!(v.ty, SqlType::Clob | SqlType::NClob | SqlType::Blob) && v.value.is_null() {
            return Err(sp2!(1504, "Cannot print uninitialized LOB variable \"{}\"\n", v.name.to_uppercase()).into());
        }
        // With the character that ends texts of the original, which counts for the statement's identifier.
        let sql = format!("SELECT :{} {} FROM SYS.DUAL\0", v.name, v.name);
        let parameters = self.binds.parameters(Some(&connection), &[v.name.to_uppercase()], false, None)?;
        let mut statement = connection.prepare(&sql);
        let rows = statement.query(&parameters)?;
        self.show_rows(rows, false)?;
        self.note_sql_id(statement.sql_id());
        self.show_sql_id();
        self.out.blank_lines(1);
        Ok(())
    }

    /// `SET AUTOPRINT`: prints the variables a block referred to, the last one first.
    pub fn auto_print(&mut self, names: &[String]) -> Outcome {
        for (i, name) in names.iter().enumerate().rev() {
            if !names[..i].contains(name) {
                self.print_variable(name)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declarations() {
        let mut app = SqlPlus::for_tests();
        for (args, shown) in [
            ("a number", "NUMBER"),
            ("b VARCHAR2 ( 10 )", "VARCHAR2(10)"),
            ("c char", "CHAR"),
            ("d varchar2(5 char)", "VARCHAR2(5 CHAR)"),
            ("e char(3 byte)", "CHAR(3)"),
        ] {
            app.variable(args).unwrap();
            assert_eq!(app.binds.0.last().unwrap().declared.to_string(), shown);
        }
        for wrong in
            ["a date", "a varchar2(0)", "a varchar2(32768)", "a number(3)", "1a number", "zz", "a varchar", "a nvarchar2 = x"]
        {
            assert!(app.variable(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn values_are_assigned() {
        let mut app = SqlPlus::for_tests();
        for (args, value) in [
            ("n number = 1.5e3", Value::Number(1500.into())),
            ("n = -7", Value::Number((-7).into())),
            ("n=''", Value::Null),
            ("d binary_double=2.5", Value::Double(2.5)),
            ("s varchar2(9) = 'it''s=x'", Value::Text("it's=x".into())),
            ("c char = x", Value::Text("x".into())),
        ] {
            app.variable(args).unwrap();
            let name = args.split([' ', '=']).next().unwrap();
            assert_eq!(app.binds.find(name).unwrap().value, value, "{args}");
        }
        for (wrong, code) in [
            ("n number = x", 425),
            ("s varchar2(2) = abc", 631),
            ("l clob = 'x'", 1658),
            ("r refcursor = 1", 1658),
            ("unknown = 1", 552),
        ] {
            assert!(matches!(app.variable(wrong), Err(Failure::Command(m)) if m.code == code), "{wrong}");
        }
        assert!(app.variable("n =").is_err() && app.variable("= 1").is_ok());
        assert!(app.variable("x number =").is_err() && app.binds.find("x").is_none());
    }

    #[test]
    fn parameters_are_looked_up_without_case() {
        let mut app = SqlPlus::for_tests();
        app.variable("abc number").unwrap();
        let named = app.binds.parameters(None, &["ABC".into(), "ABC".into()], true, None).unwrap();
        assert_eq!(named.0.len(), 1);
        assert_eq!(named.0[0].1.dir, Dir::InOut);
        assert!(app.binds.parameters(None, &["X".into()], true, None).is_err());
    }
}
