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
    Type { attributes: Vec<ColumnInfo>, collection: Option<String>, methods: Vec<Subprogram> },
    Sequence { min: String, max: String, increment: String, cache: i64, cycle: bool, order: bool },
    /// Target of a synonym that could not be followed further.
    Synonym { owner: String, name: String, link: Option<String> },
    Other(String),
}

/// A table column or type attribute.
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnInfo {
    pub name: String,
    pub data_type: String,
    pub type_owner: Option<String>,
    pub length: i64,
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

#[derive(Debug, Clone, PartialEq)]
pub struct Argument {
    pub name: String,
    pub data_type: String,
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
        self.query(
            "select column_name, data_type, data_type_owner, decode(char_used, 'C', char_length, data_length), data_precision, data_scale, nullable \
             from all_tab_columns where owner = :1 and table_name = :2 order by column_id",
            &(owner, table),
        )?
        .map(|r| column(&r?))
        .collect()
    }

    fn describe_type(&self, owner: &str, name: &str) -> Result<Detail> {
        let attributes = self
            .query(
                "select attr_name, attr_type_name, attr_type_owner, nvl(length, 0), precision, scale, 'Y' from all_type_attrs \
                 where owner = :1 and type_name = :2 order by attr_no",
                &(owner, name),
            )?
            .map(|r| column(&r?))
            .collect::<Result<_>>()?;
        let collection = match self.query_row(
            "select coll_type || nvl2(upper_bound, '(' || upper_bound || ')', '') || ' OF ' || nvl2(elem_type_owner, elem_type_owner || '.', '') || elem_type_name \
             from all_coll_types where owner = :1 and type_name = :2",
            &(owner, name),
        )? {
            Some(r) => Some(r.get(0)?),
            None => None,
        };
        let methods = self
            .query("select method_name, to_char(method_no) from all_type_methods where owner = :1 and type_name = :2 order by method_no", &(owner, name))?
            .map(|r| {
                let r = r?;
                Ok(Subprogram { name: r.get(0)?, overload: r.get(1)?, arguments: vec![] })
            })
            .collect::<Result<_>>()?;
        Ok(Detail::Type { attributes, collection, methods })
    }

    fn subprograms(&self, owner: &str, package: Option<&str>, name: Option<&str>) -> Result<Vec<Subprogram>> {
        let mut out: Vec<Subprogram> = vec![];
        // ALL_ARGUMENTS has a row without a type for subprograms that take no arguments.
        let defaulted = if self.protocol_version() < 5 { "null" } else { "defaulted" };
        let rows = self.query(
            &format!(
                "select object_name, overload, argument_name, nvl(type_name, data_type), in_out, {defaulted} from all_arguments \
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
                let a = Argument { name: r.get::<Option<String>>(2)?.unwrap_or_default(), data_type, mode: r.get(4)?, has_default: r.get::<Option<String>>(5)?.as_deref() == Some("Y") };
                out.last_mut().expect("pushed above").arguments.push(a);
            }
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
