//! `XQUERY`: evaluates an expression through the SQL function `XMLTABLE`.
use crate::app::SqlPlus;
use crate::message::{not_connected, Outcome};
use crate::settings::XQueryOptions;

/// The query for an expression, with the static context that `SET XQUERY` defines.
fn query(expression: &str, options: &XQueryOptions) -> String {
    let mut prolog = String::new();
    if !options.base_uri.is_empty() {
        prolog += &format!(" declare base-uri \"{}\"; ", options.base_uri);
    }
    match options.ordering {
        "ORDERED" => prolog += " declare ordering ordered; ",
        "UNORDERED" => prolog += " declare ordering unordered; ",
        _ => {}
    }
    match options.node {
        "BYREFERENCE" => prolog += " declare node byreference; ",
        "BYVALUE" => prolog += " declare node byvalue; ",
        _ => {}
    }
    let context = if options.context.is_empty() {
        String::new()
    } else {
        format!(" passing xmlquery('{}' returning content)", options.context.replace('\'', "''"))
    };
    format!("SELECT COLUMN_VALUE RESULT_PLUS_XQUERY FROM XMLTABLE('{prolog}{}'{context})", expression.replace('\'', "''"))
}

impl SqlPlus {
    /// Executes a statement that begins with `XQUERY`.
    pub fn xquery(&mut self, statement: &str) -> Outcome {
        let expression = statement.trim_start().get("xquery".len()..).unwrap_or_default().trim();
        let sql = query(expression, &self.settings.xquery);
        let session = self.session.as_ref().ok_or_else(not_connected)?;
        let mut prepared = session.connection.prepare(&sql);
        let rows = prepared.query(&())?;
        let count = self.show_rows(rows, false)?;
        let sql_id = prepared.sql_id();
        let least = self.settings.least_reported();
        if least > 0 && count > 0 && count >= least {
            self.out.message(&format!("\n{count} item(s) selected.\n"));
        } else if least > 0 {
            self.out.message("");
        }
        self.note_sql_id(sql_id);
        self.show_sql_id();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expressions_become_queries() {
        assert_eq!(query("'a'", &XQueryOptions::default()), "SELECT COLUMN_VALUE RESULT_PLUS_XQUERY FROM XMLTABLE('''a''')");
        let options = XQueryOptions { base_uri: "/x".into(), context: "1".into(), node: "BYVALUE", ordering: "ORDERED" };
        assert_eq!(
            query(".", &options),
            "SELECT COLUMN_VALUE RESULT_PLUS_XQUERY FROM XMLTABLE(' declare base-uri \"/x\";  declare ordering ordered;  declare node byvalue; .' passing xmlquery('1' returning content))"
        );
    }
}
