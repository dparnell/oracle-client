//! `SHOW` options that query the data dictionary.
use crate::app::SqlPlus;
use crate::message::{not_connected, sp2, Outcome};
use oraclient::Params;

impl SqlPlus {
    /// Prints the rows of a query of SQL*Plus itself. Its columns have predefined formats.
    fn show_query(&mut self, sql: &str, parameters: &impl Params) -> Outcome<u64> {
        let rows = self.session.as_ref().ok_or_else(not_connected)?.connection.query(sql, parameters)?;
        self.show_rows(rows, false)
    }

    /// `SHOW PARAMETERS [text]`
    pub fn show_parameters(&mut self, name: Option<String>) -> Outcome {
        // DISPLAY_VALUE came with 10.1.
        let session = self.session.as_ref().ok_or_else(not_connected)?;
        let value = if session.connection.server_version()[0] >= 10 { "DISPLAY_VALUE" } else { "VALUE" };
        let sql = format!(
            "SELECT NAME NAME_COL_PLUS_SHOW_PARAM,DECODE(TYPE,1,'boolean',2,'string',3,'integer',4,'file',5,'number',\
             6,'big integer','unknown') TYPE,{value} VALUE_COL_PLUS_SHOW_PARAM FROM V$PARAMETER \
             WHERE UPPER(NAME) LIKE UPPER(:NMBIND_SHOW_OBJ) ORDER BY NAME_COL_PLUS_SHOW_PARAM,ROWNUM"
        );
        self.show_query(&sql, &(pattern(name),))?;
        Ok(())
    }

    /// `SHOW SPPARAMETERS [text]`
    pub fn show_server_parameters(&mut self, name: Option<String>) -> Outcome {
        const SQL: &str = "SELECT SID SID_COL_PLUS_SHOW_SPPARAM, NAME NAME_COL_PLUS_SHOW_SPPARAM, TYPE, DISPLAY_VALUE VALUE_COL_PLUS_SHOW_SPPARAM \
             FROM V$SPPARAMETER WHERE UPPER(NAME) LIKE UPPER(:NMBIND_SHOW_OBJ) ORDER BY NAME_COL_PLUS_SHOW_SPPARAM,VALUE_COL_PLUS_SHOW_SPPARAM";
        self.show_query(SQL, &(pattern(name),))?;
        Ok(())
    }

    /// `SHOW RECYCLEBIN [name]`
    pub fn show_recycle_bin(&mut self, name: Option<String>) -> Outcome {
        const SQL: &str =
            "SELECT ORIGINAL_NAME ORIGNAME_PLUS_SHOW_RECYC,OBJECT_NAME OBJECTNAME_PLUS_SHOW_RECYC,TYPE OBJTYPE_PLUS_SHOW_RECYC,\
             DROPTIME DROPTIME_PLUS_SHOW_RECYC FROM USER_RECYCLEBIN WHERE CAN_UNDROP='YES'";
        self.connected("SHOW RECYCLEBIN")?;
        let count = match name {
            Some(n) => {
                self.show_query(&format!("{SQL} AND ORIGINAL_NAME = UPPER(:NMBIND_SHOW_OBJ) ORDER BY ORIGINAL_NAME"), &(n,))?
            }
            None => self.show_query(&format!("{SQL} ORDER BY ORIGINAL_NAME"), &())?,
        };
        if count == 0 {
            return Err(sp2!(564, "Object \"\" is INVALID, it may not be described.").into());
        }
        Ok(())
    }

    /// `SHOW EDITION`
    pub fn show_edition(&mut self) -> Outcome<String> {
        if self.session.as_ref().is_none_or(|s| s.connection.server_version() < [11, 0, 0, 0, 0]) {
            self.report(sp2!(614, "Server version too low for this feature").into());
            return Err(sp2!(1539, "Edition requires Oracle Database 11g or later.").into());
        }
        self.show_query("select sys_context('USERENV', 'CURRENT_EDITION_NAME') NAME_COL_PLUS_SHOW_EDITION from dual", &())?;
        Ok(String::new())
    }

    /// `SHOW SGA`
    pub fn show_sga(&mut self) -> Outcome<String> {
        // The report has no headings.
        let page_size = std::mem::replace(&mut self.settings.page_size, 0);
        let result = self.show_query("SELECT DECODE(null,'','Total System Global Area','') NAME_COL_PLUS_SHOW_SGA, SUM(VALUE), DECODE (null,'', 'bytes','') units_col_plus_show_sga \
             FROM V$SGA UNION ALL SELECT NAME NAME_COL_PLUS_SHOW_SGA, VALUE, DECODE (null,'', 'bytes','') units_col_plus_show_sga FROM V$SGA",
            &(),
        );
        self.settings.page_size = page_size;
        result?;
        Ok(String::new())
    }
}

/// The pattern for names that contain a text.
fn pattern(name: Option<String>) -> String {
    name.map_or_else(|| "%".into(), |n| format!("%{n}%"))
}
