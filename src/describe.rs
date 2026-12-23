//! Schema object descriptions, the counterpart of `OCIDescribeAny`.
use crate::connection::Connection;
use crate::error::{Error, Result};
use crate::statement::Row;

/// A schema object.
#[derive(Debug, Clone, PartialEq)]
pub struct Description {
    pub owner: String,
    pub name: String,
    pub object_id: u32,
    pub status: String,
    pub detail: Detail,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Detail {
    /// Table, view or materialized view.
    Table { columns: Vec<ColumnInfo>, temporary: bool, partitioned: bool },
    /// Stand-alone or packaged subprogram.
    Subprogram(Subprogram),
    Package(Vec<Subprogram>),
    Type {
        attributes: Vec<ColumnInfo>,
        /// `TABLE OF NUMBER(5,1)` or `VARYING ARRAY(3) OF VARCHAR2(7)`
        collection: Option<String>,
        methods: Vec<Method>,
        /// Owner and name of the type that this one extends.
        supertype: Option<(String, String)>,
        is_final: bool,
        instantiable: bool,
    },
    Sequence { min: String, max: String, increment: String, cache: i64, cycle: bool, order: bool },
    /// Target of a synonym that could not be followed further.
    Synonym { owner: String, name: String, link: Option<String> },
    Other(String),
}

/// A table column or type attribute.
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnInfo {
    pub name: String,
    /// For references `REF` and the name of the object type.
    pub data_type: String,
    pub type_owner: Option<String>,
    pub length: i64,
    /// `length` is a number of characters, not bytes.
    pub char_semantics: bool,
    pub precision: Option<i64>,
    pub scale: Option<i64>,
    pub nullable: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Subprogram {
    pub name: String,
    /// Distinguishes overloads.
    pub overload: Option<String>,
    /// The function result comes first, with an empty name.
    pub arguments: Vec<Argument>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MethodKind {
    Constructor,
    Static,
    Member,
    Map,
    Order,
}

/// A method of an object type.
#[derive(Debug, Clone, PartialEq)]
pub struct Method {
    pub kind: MethodKind,
    pub is_final: bool,
    pub instantiable: bool,
    /// Without the argument `SELF`.
    pub subprogram: Subprogram,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Argument {
    pub name: String,
    /// The name of a named type, otherwise the same as `base_type`.
    pub data_type: String,
    /// Kind of type as the dictionary has it, such as `NUMBER`, `OBJECT` or `PL/SQL RECORD`.
    pub base_type: String,
    /// Only known where the declaration limits it, as with `%TYPE`.
    pub length: Option<i64>,
    pub precision: Option<i64>,
    pub scale: Option<i64>,
    /// `IN`, `OUT` or `IN/OUT`.
    pub mode: String,
    /// Always false before 11.1, which does not tell.
    pub has_default: bool,
}

/// Splits a possibly quoted dotted name, folding unquoted parts to upper case.
fn split_name(s: &str) -> Result<Vec<String>> {
    let bad = || Error::Usage(format!("invalid object name {s:?}"));
    let mut parts = vec![];
    let mut rest = s.trim();
    loop {
        let part = if let Some(r) = rest.strip_prefix('"') {
            let (p, r) = r.split_once('"').ok_or_else(bad)?;
            rest = r;
            p.to_string()
        } else {
            let n = rest.find('.').unwrap_or(rest.len());
            let p = rest[..n].trim().to_uppercase();
            rest = &rest[n..];
            p
        };
        if part.is_empty() {
            return Err(bad());
        }
        parts.push(part);
        if rest.is_empty() {
            return Ok(parts);
        }
        rest = rest.strip_prefix('.').ok_or_else(bad)?;
    }
}

/// What [`column`] reads from the views of columns.
const COLUMN: &str = "column_name, decode(data_type_mod, 'REF', 'REF ') || data_type, data_type_owner, decode(char_used, 'C', char_length, data_length), data_precision, data_scale, nullable, char_used";

impl Connection {
    /// Describes a table, view, procedure, package, type, sequence or synonym.
    ///
    /// Names are `[schema.]object[.member]`; synonyms are followed.
    pub fn describe(&self, name: &str) -> Result<Description> {
        let mut parts = split_name(name)?;
        for _ in 0..8 {
            let (owner, object, member) = self.locate(&parts)?;
            let row = self
                .query_row(
                    "select object_type, object_id, status, temporary from all_objects where owner = :1 and object_name = :2 \
                     and object_type not like '% BODY' and object_type not like '%PARTITION' \
                     order by decode(object_type, 'TABLE', 0, 'VIEW', 1, 2)",
                    &(&owner[..], &object[..]),
                )?
                .ok_or_else(|| Error::Usage(format!("ORA-04043: object {name} does not exist")))?;
            let kind: String = row.get(0)?;
            let detail = match kind.as_str() {
                "TABLE" | "VIEW" | "MATERIALIZED VIEW" => Detail::Table {
                    columns: self.columns(&owner, &object)?,
                    temporary: row.get::<String>(3)? == "Y",
                    partitioned: self.query_row("select 1 from all_part_tables where owner = :1 and table_name = :2", &(&owner[..], &object[..]))?.is_some(),
                },
                "PROCEDURE" | "FUNCTION" => Detail::Subprogram(self.subprograms(&owner, None, Some(&object))?.pop().unwrap_or(Subprogram { name: object.clone(), overload: None, arguments: vec![] })),
                "PACKAGE" => Detail::Package(self.subprograms(&owner, Some(&object), member.as_deref())?),
                "TYPE" => self.describe_type(&owner, &object)?,
                "SEQUENCE" => {
                    let r = self
                        .query_row(
                            "select to_char(min_value), to_char(max_value), to_char(increment_by), cache_size, cycle_flag, order_flag \
                             from all_sequences where sequence_owner = :1 and sequence_name = :2",
                            &(&owner[..], &object[..]),
                        )?
                        .ok_or_else(|| Error::Usage(format!("no access to sequence {name}")))?;
                    Detail::Sequence { min: r.get(0)?, max: r.get(1)?, increment: r.get(2)?, cache: r.get(3)?, cycle: r.get::<String>(4)? == "Y", order: r.get::<String>(5)? == "Y" }
                }
                "SYNONYM" => {
                    let r = self
                        .query_row("select table_owner, table_name, db_link from all_synonyms where owner = :1 and synonym_name = :2", &(&owner[..], &object[..]))?
                        .ok_or_else(|| Error::Usage(format!("no access to synonym {name}")))?;
                    let (o, n, link): (Option<String>, String, Option<String>) = (r.get(0)?, r.get(1)?, r.get(2)?);
                    match (o, link) {
                        (Some(o), None) => {
                            parts = [Some(o), Some(n), member].into_iter().flatten().collect();
                            continue;
                        }
                        (o, link) => Detail::Synonym { owner: o.unwrap_or_default(), name: n, link },
                    }
                }
                k => Detail::Other(k.to_string()),
            };
            return Ok(Description { owner, name: object, object_id: row.get(1)?, status: row.get(2)?, detail });
        }
        Err(Error::Usage(format!("ORA-01775: looping chain of synonyms at {name}")))
    }

    /// Resolves name parts to owner, object and package member.
    fn locate(&self, parts: &[String]) -> Result<(String, String, Option<String>)> {
        let exists = |o: &str, n: &str| self.query_row("select 1 from all_objects where owner = :1 and object_name = :2 and rownum = 1", &(o, n)).map(|r| r.is_some());
        let current: String = self.query_row("select sys_context('userenv', 'current_schema') from dual", &())?.ok_or_else(|| Error::proto("DUAL is empty"))?.get(0)?;
        Ok(match parts {
            [n] if exists(&current, n)? => (current, n.clone(), None),
            [n] => ("PUBLIC".into(), n.clone(), None),
            [a, b] if exists(a, b)? => (a.clone(), b.clone(), None),
            [a, b] if exists(&current, a)? => (current, a.clone(), Some(b.clone())),
            [a, b] => ("PUBLIC".into(), a.clone(), Some(b.clone())),
            [a, b, c] => (a.clone(), b.clone(), Some(c.clone())),
            _ => return Err(Error::Usage("object names have at most three parts".into())),
        })
    }

    fn columns(&self, owner: &str, table: &str) -> Result<Vec<ColumnInfo>> {
        let from = |view: &str| -> Result<Vec<ColumnInfo>> {
            self.query(
                &format!(
                    "select {COLUMN} from {view} where owner = :1 and table_name = :2 and column_id is not null order by column_id"
                ),
                &(owner, table),
            )?
            .map(|r| column(&r?))
            .collect()
        };
        let columns = from("all_tab_columns")?;
        if columns.is_empty() && self.server_version()[0] >= 10 {
            // The storage of a nested table.
            return from("(select * from all_nested_table_cols where hidden_column = 'NO')");
        }
        Ok(columns)
    }

    /// The columns of a table that are declared `INVISIBLE`, which [`Connection::describe`] leaves out. Owner and name are
    /// those of the [`Description`].
    pub fn invisible_columns(&self, owner: &str, table: &str) -> Result<Vec<ColumnInfo>> {
        if self.server_version()[0] < 12 {
            return Ok(vec![]);
        }
        self.query(
            &format!("select {COLUMN} from all_tab_cols where owner = :1 and table_name = :2 and column_id is null and user_generated = 'YES' order by internal_column_id"),
            &(owner, table),
        )?
        .map(|r| column(&r?))
        .collect()
    }

    fn describe_type(&self, owner: &str, name: &str) -> Result<Detail> {
        let attributes = self
            .query(
                "select attr_name, decode(attr_type_mod, 'REF', 'REF ') || attr_type_name, attr_type_owner, nvl(length, 0), precision, scale, 'Y', null from all_type_attrs \
                 where owner = :1 and type_name = :2 order by attr_no",
                &(owner, name),
            )?
            .map(|r| column(&r?))
            .collect::<Result<_>>()?;
        let collection = match self.query_row(
            "select coll_type || nvl2(upper_bound, '(' || upper_bound || ')', '') || ' OF ' || nvl2(elem_type_owner, elem_type_owner || '.', '') || elem_type_name \
             || case when elem_type_owner is not null then null when length > 0 then '(' || length || ')' \
             when elem_type_name = 'NUMBER' and precision > 0 then '(' || precision || nullif(',' || scale, ',0') || ')' end \
             from all_coll_types where owner = :1 and type_name = :2",
            &(owner, name),
        )? {
            Some(r) => Some(r.get(0)?),
            None => None,
        };
        let properties = self.query_row(
            "select supertype_owner, supertype_name, final, instantiable from all_types where owner = :1 and type_name = :2",
            &(owner, name),
        )?;
        let (mut supertype, mut is_final, mut instantiable) = (None, true, true);
        if let Some(r) = properties {
            supertype = r.get::<Option<String>>(0)?.zip(r.get(1)?);
            is_final = r.get::<Option<String>>(2)?.as_deref() != Some("NO");
            instantiable = r.get::<Option<String>>(3)?.as_deref() != Some("NO");
        }
        Ok(Detail::Type { attributes, collection, methods: self.methods(owner, name)?, supertype, is_final, instantiable })
    }

    /// The methods of an object type. Of overridden ones only the last.
    fn methods(&self, owner: &str, name: &str) -> Result<Vec<Method>> {
        let mut methods: Vec<Method> = vec![];
        let mut inherited = vec![];
        let rows = self.query(
            "select method_name, to_char(method_no), method_type, final, instantiable, overriding, inherited \
             from all_type_methods where owner = :1 and type_name = :2 order by method_no",
            &(owner, name),
        )?;
        for r in rows {
            let r = r?;
            let yes = |i: usize| r.get::<Option<String>>(i).map(|t| t.as_deref() == Some("YES"));
            let method_name: String = r.get(0)?;
            let kind = match r.get::<String>(2)?.as_str() {
                "MAP" => MethodKind::Map,
                "ORDER" => MethodKind::Order,
                _ if method_name == name => MethodKind::Constructor,
                // Those with an argument SELF turn into members below.
                _ => MethodKind::Static,
            };
            if yes(5)? {
                if let Some(i) = methods.iter().zip(&inherited).position(|(m, i): (&Method, &bool)| *i && m.subprogram.name == method_name) {
                    methods.remove(i);
                    inherited.remove(i);
                }
            }
            inherited.push(yes(6)?);
            let subprogram = Subprogram { name: method_name, overload: r.get(1)?, arguments: vec![] };
            methods.push(Method { kind, is_final: yes(3)?, instantiable: yes(4)?, subprogram });
        }
        if methods.is_empty() {
            return Ok(methods);
        }
        let results = self.query(
            "select to_char(method_no), result_type_name from all_method_results where owner = :1 and type_name = :2",
            &(owner, name),
        )?;
        let arguments = self.query(
            "select to_char(method_no), param_type_name, param_name, param_mode from all_method_params \
             where owner = :1 and type_name = :2 order by method_no, param_no",
            &(owner, name),
        )?;
        for (r, is_result) in results.map(|r| (r, true)).chain(arguments.map(|r| (r, false))) {
            let r = r?;
            let number: Option<String> = r.get(0)?;
            let Some(m) = methods.iter_mut().find(|m| m.subprogram.overload == number) else { continue };
            let data_type: String = r.get(1)?;
            let mut a = Argument { base_type: data_type.clone(), data_type, mode: "OUT".into(), ..Argument::default() };
            if !is_result {
                a.name = r.get(2)?;
                a.mode = r.get::<String>(3)?.replace(' ', "/");
            }
            if a.name != "SELF" {
                m.subprogram.arguments.push(a);
            } else if m.kind == MethodKind::Static {
                m.kind = MethodKind::Member;
            }
        }
        self.mark_defaults(owner, name, &mut methods)?;
        Ok(methods)
    }

    /// Finds out which arguments of methods have a default. Only ALL_ARGUMENTS tells, for each type without what it
    /// inherits and with other numbers, so that methods are matched by the names of their arguments.
    fn mark_defaults(&self, owner: &str, name: &str, methods: &mut [Method]) -> Result<()> {
        if self.protocol_version() < 5 {
            return Ok(());
        }
        fn names(s: &Subprogram) -> impl Iterator<Item = &str> {
            s.arguments.iter().map(|a| a.name.as_str()).filter(|n| !n.is_empty() && *n != "SELF")
        }
        let mut open: Vec<&mut Method> = methods.iter_mut().filter(|m| names(&m.subprogram).next().is_some()).collect();
        let mut current = Some((owner.to_string(), name.to_string()));
        while let Some((owner, name)) = current.filter(|_| !open.is_empty()) {
            for s in self.subprograms(&owner, Some(&name), None)? {
                let same = |m: &&mut Method| m.subprogram.name == s.name && names(&m.subprogram).eq(names(&s));
                let Some(i) = open.iter().position(same) else { continue };
                for a in &mut open.remove(i).subprogram.arguments {
                    a.has_default = s.arguments.iter().any(|b| b.has_default && b.name == a.name);
                }
            }
            let parent = self.query_row(
                "select supertype_owner, supertype_name from all_types where owner = :1 and type_name = :2 and supertype_name is not null",
                &(&owner, &name),
            )?;
            current = parent.map(|r| Ok::<_, Error>((r.get(0)?, r.get(1)?))).transpose()?;
        }
        Ok(())
    }

    fn subprograms(&self, owner: &str, package: Option<&str>, name: Option<&str>) -> Result<Vec<Subprogram>> {
        let mut out: Vec<Subprogram> = vec![];
        // ALL_ARGUMENTS has a row without a type for subprograms that take no arguments.
        let defaulted = if self.protocol_version() < 5 { "null" } else { "defaulted" };
        let rows = self.query(
            &format!(
                "select object_name, overload, argument_name, nvl(type_name, data_type), in_out, {defaulted}, \
                 data_type, data_length, data_precision, data_scale from all_arguments \
                 where owner = :o and nvl(package_name, ' ') = nvl(:p, ' ') and object_name = nvl(:n, object_name) and data_level = 0 \
                 order by object_name, to_number(overload), position"
            ),
            &(owner, package, name),
        )?;
        for r in rows {
            let r = r?;
            let (name, overload): (String, Option<String>) = (r.get(0)?, r.get(1)?);
            if out.last().is_none_or(|s| s.name != name || s.overload != overload) {
                out.push(Subprogram { name, overload, arguments: vec![] });
            }
            if let Some(data_type) = r.get::<Option<String>>(3)? {
                let a = Argument {
                    name: r.get::<Option<String>>(2)?.unwrap_or_default(),
                    data_type,
                    base_type: r.get(6)?,
                    length: r.get(7)?,
                    precision: r.get(8)?,
                    scale: r.get(9)?,
                    mode: r.get(4)?,
                    has_default: r.get::<Option<String>>(5)?.as_deref() == Some("Y"),
                };
                out.last_mut().expect("pushed above").arguments.push(a);
            }
        }
        // Since 18c, ALL_ARGUMENTS leaves out subprograms without arguments.
        if let (Some(package), true) = (package, self.server_version()[0] >= 18) {
            let rows = self.query(
                "select procedure_name, overload from all_procedures where owner = :1 and object_name = :2 \
                 and procedure_name = nvl(:3, procedure_name)",
                &(owner, package, name),
            )?;
            for r in rows {
                let r = r?;
                let (name, overload): (String, Option<String>) = (r.get(0)?, r.get(1)?);
                if !out.iter().any(|s| s.name == name && s.overload == overload) {
                    out.push(Subprogram { name, overload, arguments: vec![] });
                }
            }
            out.sort_by_key(|s| (s.name.clone(), s.overload.as_ref().and_then(|o| o.parse::<u32>().ok())));
        }
        Ok(out)
    }
}

fn column(r: &Row) -> Result<ColumnInfo> {
    Ok(ColumnInfo {
        name: r.get(0)?,
        data_type: r.get(1)?,
        type_owner: r.get(2)?,
        length: r.get(3)?,
        precision: r.get(4)?,
        scale: r.get(5)?,
        nullable: r.get::<String>(6)? == "Y",
        char_semantics: r.get::<Option<String>>(7)?.as_deref() == Some("C"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_split_and_folded() {
        assert_eq!(split_name("hr.emp").unwrap(), ["HR", "EMP"]);
        assert_eq!(split_name("\"My.Schema\".Pkg.proc").unwrap(), ["My.Schema", "PKG", "PROC"]);
        for bad in ["", "a.", ".a", "\"a", "\"a\"b"] {
            assert!(split_name(bad).is_err(), "{bad}");
        }
    }
}
