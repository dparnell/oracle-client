//! Minimal SQL scanner: statement classification and bind variable discovery.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Query,
    Dml,
    PlSql,
    Ddl,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    pub kind: Kind,
    /// Bind names in position order, normalised to upper case unless quoted. SQL statements list
    /// every occurrence; PL/SQL blocks list each name once.
    pub binds: Vec<String>,
    /// Index of the first `RETURNING ... INTO` bind, if any.
    pub returning_from: Option<usize>,
}

pub fn parse(sql: &str) -> Parsed {
    let b = sql.as_bytes();
    let (mut i, mut words, mut binds) = (0, 0, Vec::<String>::new());
    let (mut first, mut second) = (String::new(), String::new());
    let (mut returning, mut returning_from) = (false, None);
    let at = |i: usize| b.get(i).copied().unwrap_or(0);
    let ident = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'$' | b'#') || c >= 0x80;
    while i < b.len() {
        match b[i] {
            b'-' if at(i + 1) == b'-' => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if at(i + 1) == b'*' => {
                i += 2;
                while i < b.len() && !(b[i] == b'*' && at(i + 1) == b'/') {
                    i += 1;
                }
                i += 2;
            }
            q @ (b'\'' | b'"') => {
                i += 1;
                while i < b.len() && b[i] != q {
                    i += 1;
                }
                i += 1;
            }
            b':' if at(i + 1) == b'=' => i += 2,
            b':' => {
                i += 1;
                while at(i).is_ascii_whitespace() {
                    i += 1;
                }
                let start = i;
                let name = if at(i) == b'"' {
                    i += 1;
                    while i < b.len() && b[i] != b'"' {
                        i += 1;
                    }
                    i += 1;
                    sql.get(start + 1..i - 1).unwrap_or("").to_string()
                } else {
                    while i < b.len() && ident(b[i]) {
                        i += 1;
                    }
                    sql[start..i].to_uppercase()
                };
                // `:new.col` / `:old.col` in trigger bodies are not binds.
                let trigger = first == "CREATE" || first == "ALTER";
                if !name.is_empty() && !trigger {
                    if returning && returning_from.is_none() {
                        returning_from = Some(binds.len());
                    }
                    binds.push(name);
                }
            }
            c if c.is_ascii_digit() => {
                while i < b.len() && (ident(b[i]) || b[i] == b'.') {
                    i += 1;
                }
            }
            c if ident(c) => {
                let start = i;
                while i < b.len() && ident(b[i]) {
                    i += 1;
                }
                let w = sql[start..i].to_ascii_uppercase();
                if (w == "Q" || w == "NQ") && at(i) == b'\'' {
                    let close = match at(i + 1) {
                        b'[' => b']',
                        b'{' => b'}',
                        b'(' => b')',
                        b'<' => b'>',
                        c => c,
                    };
                    i += 2;
                    while i < b.len() && !(b[i] == close && at(i + 1) == b'\'') {
                        i += 1;
                    }
                    i += 2;
                    continue;
                }
                match words {
                    0 => first = w,
                    1 => second = w,
                    _ if w == "RETURNING" || w == "RETURN" => returning = true,
                    _ => {}
                }
                words += 1;
            }
            _ => i += 1,
        }
    }
    let kind = match first.as_str() {
        "SELECT" | "WITH" => Kind::Query,
        "INSERT" | "UPDATE" | "DELETE" | "MERGE" => Kind::Dml,
        "BEGIN" | "DECLARE" | "CALL" => Kind::PlSql,
        "CREATE" | "ALTER" | "DROP" | "GRANT" | "REVOKE" | "TRUNCATE" | "ANALYZE" | "AUDIT" | "NOAUDIT" | "COMMENT" | "RENAME" | "PURGE" | "FLASHBACK" => Kind::Ddl,
        _ => Kind::Other,
    };
    let _ = second;
    if kind == Kind::PlSql {
        let mut seen = Vec::new();
        binds.retain(|n| {
            let new = !seen.contains(n);
            if new {
                seen.push(n.clone());
            }
            new
        });
    }
    if kind != Kind::Dml {
        returning_from = None;
    }
    Parsed { kind, binds, returning_from }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binds_and_kinds() {
        let p = parse("select :a, ':no', \":no\", /* :no */ q'[it's :no]' -- :no\n from t where x = :a and y=:\"Mixed\" and z = :1");
        assert_eq!(p.kind, Kind::Query);
        assert_eq!(p.binds, ["A", "A", "Mixed", "1"]);
        let p = parse("begin :x := f(:y, :x); end;");
        assert_eq!((p.kind, p.binds), (Kind::PlSql, vec!["X".to_string(), "Y".into()]));
        assert_eq!(parse("  (select 1 from dual)").kind, Kind::Query);
        assert_eq!(parse("/* c */ WITH x as (select 1 from dual) select * from x").kind, Kind::Query);
        assert_eq!(parse("create trigger t before insert on x for each row begin :new.id := 1; end;").binds.len(), 0);
        assert_eq!(parse("commit").kind, Kind::Other);
    }

    #[test]
    fn returning_clause() {
        let p = parse("insert into t(a,b) values(:a,:b) returning id, rowid into :id, :rid");
        assert_eq!((p.binds.len(), p.returning_from), (4, Some(2)));
        assert_eq!(parse("update t set a=:1").returning_from, None);
    }

    #[test]
    fn unterminated_input_does_not_panic() {
        for s in ["'", "\"", "/*", ":", ":\"", "q'[", "q'", "--", "sélect :é"] {
            parse(s);
        }
    }
}
