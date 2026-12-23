//! `SHOW` options that query the data dictionary.
use crate::app::SqlPlus;
use crate::message::{not_connected, sp2, Outcome};
use crate::session::Session;
use crate::settings::RecordSeparator;
use oraclient::{Params, Privilege, Rows};

impl SqlPlus {
    /// Prints the rows of a query of SQL*Plus itself. Its columns have predefined formats.
    fn show_query(&mut self, sql: &str, parameters: &impl Params) -> Outcome<u64> {
        let rows = self.session.as_ref().ok_or_else(not_connected)?.connection.query(sql, parameters)?;
        let separator = std::mem::replace(&mut self.settings.record_separator, RecordSeparator::Off);
        let shown = self.show_all_rows(rows);
        self.settings.record_separator = separator;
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
             6,'big integer','unknown') TYPE,{value} VALUE_COL_PLUS_SHOW_PARAM FROM V$PARAMETER \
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
        self.show_query(SQL, &(pattern(name),))?;
        Ok(())
    }

    /// `SHOW RECYCLEBIN [name]`
    pub fn show_recycle_bin(&mut self, name: Option<String>) -> Outcome {
        const SQL: &str =
            "SELECT ORIGINAL_NAME ORIGNAME_PLUS_SHOW_RECYC,OBJECT_NAME OBJECTNAME_PLUS_SHOW_RECYC,TYPE OBJTYPE_PLUS_SHOW_RECYC,\
             DROPTIME DROPTIME_PLUS_SHOW_RECYC FROM USER_RECYCLEBIN WHERE CAN_UNDROP='YES'";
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
            Some(n) => {
                self.show_query(&format!("{SQL} AND ORIGINAL_NAME = UPPER(:NMBIND_SHOW_OBJ) ORDER BY ORIGINAL_NAME"), &(n,))
            }
            None => self.show_query(&format!("{SQL} ORDER BY ORIGINAL_NAME"), &()),
        };
        (self.settings, self.titles) = (settings, titles);
        if shown? == 0 {
            self.page.count(1);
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

    /// `SHOW CON_NAME`
    pub fn show_container_name(&mut self) -> Outcome<String> {
        self.check_containers("SHOW CONTAINER")?;
        self.show_query("select sys_context('USERENV', 'CON_NAME') NAME_COL_PLUS_PDB_CONTAINER from sys.dual", &())?;
        Ok(String::new())
    }

    /// `SHOW CON_ID`
    pub fn show_container_id(&mut self) -> Outcome<String> {
        self.check_containers("SHOW CONTAINER")?;
        self.show_query("select sys_context('USERENV', 'CON_ID') NAME_COL_PLUS_PDB_CONTAINERID from sys.dual", &())?;
        Ok(String::new())
    }

    /// `SHOW PDBS`, which only administrators may use.
    pub fn show_pluggable_databases(&mut self) -> Outcome<String> {
        let session = self.check_containers("SHOW PDBS")?;
        if session.connection.config().privilege == Privilege::None {
            return Err(sp2!(382, "The SHOW PDBS command is not available").into());
        }
        const SQL: &str = "SELECT CON_ID NAME_COL_PLUS_PDB_CON_ID, NAME NAME_COL_PLUS_PDB_NAME, \
             OPEN_MODE NAME_COL_PLUS_PDB_OPEN_MODE, RESTRICTED NAME_COL_PLUS_PDB_RESTRICTED FROM V$PDBS";
        self.show_query(SQL, &())?;
        Ok(String::new())
    }

    /// Containers came with 12.1.
    fn check_containers(&mut self, command: &str) -> Outcome<&Session> {
        let session = &*self.connected(command)?;
        if session.connection.server_version()[0] < 12 {
            return Err(sp2!(614, "Server version too low for this feature").into());
        }
        Ok(session)
    }

    /// `SHOW SGA`
    pub fn show_sga(&mut self) -> Outcome<String> {
        // The report has no headings.
        if !self.settings.markup.csv.on {
            self.out.blank_lines(1);
        }
        let page_size = std::mem::replace(&mut self.settings.page_size, 0);
        let heading = std::mem::replace(&mut self.settings.heading, false);
        let result = self.show_query("SELECT DECODE(null,'','Total System Global Area','') NAME_COL_PLUS_SHOW_SGA, SUM(VALUE), DECODE (null,'', 'bytes','') units_col_plus_show_sga \
             FROM V$SGA UNION ALL SELECT NAME NAME_COL_PLUS_SHOW_SGA, VALUE, DECODE (null,'', 'bytes','') units_col_plus_show_sga FROM V$SGA",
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
