//! `SHOW` options that query the data dictionary.
use crate::app::SqlPlus;
use crate::message::{not_connected, sp2, Outcome};
use crate::settings::RecordSeparator;
use oraclient::{Params, Rows};

impl SqlPlus {
    /// Prints the rows of a query of SQL*Plus itself. Its columns have predefined formats.
    pub fn show_query(&mut self, sql: &str, parameters: &impl Params) -> Outcome<u64> {
        let mut statement = self.session.as_ref().ok_or_else(not_connected)?.connection.prepare(sql);
        let rows = statement.query(parameters)?;
        let separator = std::mem::replace(&mut self.settings.record_separator, RecordSeparator::Off);
        let shown = self.show_all_rows(rows);
        self.settings.record_separator = separator;
        self.note_sql_id(statement.sql_id());
        self.show_sql_id();
        self.out.end_command();
        shown
    }

    /// Prints rows of SQL*Plus itself, for which there is no limit.
    pub fn show_all_rows(&mut self, rows: Rows) -> Outcome<u64> {
        let limit = self.settings.row_limit.take();
        let shown = self.show_rows(rows, false);
        self.settings.row_limit = limit;
        shown
    }

    /// `SHOW PARAMETERS [text]`
    pub fn show_parameters(&mut self, name: Option<String>) -> Outcome {
        // DISPLAY_VALUE came with 10.1.
        let session = self.session.as_ref().ok_or_else(not_connected)?;
        let value = if session.connection.server_version()[0] >= 10 { "DISPLAY_VALUE" } else { "VALUE" };
        let sql = format!(
            "SELECT NAME NAME_COL_PLUS_SHOW_PARAM,DECODE(TYPE,1,'boolean',2,'string',3,'integer',4,'file',5,'number',\
            \x20       6,'big integer', 'unknown') TYPE,{value} VALUE_COL_PLUS_SHOW_PARAM FROM V$PARAMETER \
             WHERE UPPER(NAME) LIKE UPPER(:NMBIND_SHOW_OBJ) ORDER BY NAME_COL_PLUS_SHOW_PARAM,ROWNUM"
        );
        if self.show_query(&sql, &(pattern(name),))? == 0 {
            self.page.count(1);
        }
        Ok(())
    }

    /// `SHOW SPPARAMETERS [text]`
    pub fn show_server_parameters(&mut self, name: Option<String>) -> Outcome {
        const SQL: &str = "SELECT SID SID_COL_PLUS_SHOW_SPPARAM, NAME NAME_COL_PLUS_SHOW_SPPARAM, TYPE, DISPLAY_VALUE VALUE_COL_PLUS_SHOW_SPPARAM \
             FROM V$SPPARAMETER WHERE UPPER(NAME) LIKE UPPER(:NMBIND_SHOW_OBJ) ORDER BY NAME_COL_PLUS_SHOW_SPPARAM,VALUE_COL_PLUS_SHOW_SPPARAM";
        self.check_release_11()?;
        self.show_query(SQL, &(pattern(name),))?;
        Ok(())
    }

    /// `SHOW RECYCLEBIN [name]`
    pub fn show_recycle_bin(&mut self, name: Option<String>) -> Outcome {
        const SQL: &str =
            "SELECT ORIGINAL_NAME ORIGNAME_PLUS_SHOW_RECYC,OBJECT_NAME OBJECTNAME_PLUS_SHOW_RECYC,TYPE OBJTYPE_PLUS_SHOW_RECYC,\
             DROPTIME DROPTIME_PLUS_SHOW_RECYC FROM USER_RECYCLEBIN WHERE CAN_UNDROP='YES'";
        const ORDER: &str = "ORDER BY ORIGINAL_NAME,DROPTIME DESC,OBJECT_NAME";
        self.connected("SHOW RECYCLEBIN")?;
        // The report has a layout of its own, without pages.
        let settings = self.settings.clone();
        let titles = std::mem::take(&mut self.titles);
        self.settings.page_size = 20_000;
        self.settings.new_page = None;
        self.settings.heading = true;
        self.settings.underline = Some('-');
        self.settings.column_separator = " ".into();
        let shown = match name {
            Some(n) => self.show_query(&format!("{SQL} AND ORIGINAL_NAME=UPPER(:NMBIND_SHOW_OBJ) {ORDER}"), &(n,)),
            None => self.show_query(&format!("{SQL} {ORDER}"), &()),
        };
        (self.settings, self.titles) = (settings, titles);
        if shown? == 0 {
            self.page.count(1);
        }
        Ok(())
    }

    /// Fails without a connection to a server of release 11 or later.
    fn check_release_11(&mut self) -> Outcome {
        if self.session.as_ref().is_none_or(|s| s.connection.server_version() < [11, 0, 0, 0, 0]) {
            self.report(sp2!(614, "Server version too low for this feature").into());
            return Err(sp2!(1539, "Edition requires Oracle Database 11g or later.").into());
        }
        Ok(())
    }

    /// `SHOW EDITION`
    pub fn show_edition(&mut self) -> Outcome {
        self.check_release_11()?;
        self.show_query("select sys_context('USERENV', 'CURRENT_EDITION_NAME') NAME_COL_PLUS_SHOW_EDITION from sys.dual", &())?;
        Ok(())
    }

    /// `SHOW SGA`
    pub fn show_sga(&mut self) -> Outcome<String> {
        self.session.as_ref().ok_or_else(not_connected)?;
        // The report has no headings.
        let page_size = self.settings.page_size;
        if !self.out.has_tables() {
            self.settings.page_size = 0;
            if !self.settings.markup.csv.on {
                self.out.blank_lines(1);
            }
        }
        let heading = std::mem::replace(&mut self.settings.heading, false);
        let result = self.show_query(
            "SELECT DECODE(null,'','Total System Global Area','') NAME_COL_PLUS_SHOW_SGA,   SUM(VALUE), \
             DECODE (null,'', 'bytes','') units_col_plus_show_sga FROM V$SGA    UNION ALL    \
             SELECT NAME NAME_COL_PLUS_SHOW_SGA , VALUE,    DECODE (null,'', 'bytes','') units_col_plus_show_sga FROM V$SGA",
            &(),
        );
        self.settings.page_size = page_size;
        self.settings.heading = heading;
        self.page.restart(page_size, result?);
        Ok(String::new())
    }
}

/// The pattern for names that contain a text.
fn pattern(name: Option<String>) -> String {
    name.map_or_else(|| "%".into(), |n| format!("%{n}%"))
}
