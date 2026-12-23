//! `SET AUTOTRACE`: execution plans and statistics of statements.
use crate::app::SqlPlus;
use crate::message::{sp2, Failure, Outcome};
use crate::report::wrap_characters;
use crate::settings::{AutoTrace, Flagger, RecordSeparator};
use oraclient::Connection;

/// The statistics that are shown, in order.
const STATISTICS: &[&str] = &[
    "recursive calls",
    "db block gets",
    "consistent gets",
    "physical reads",
    "redo size",
    "bytes sent via SQL*Net to client",
    "bytes received via SQL*Net from client",
    "SQL*Net roundtrips to/from client",
    "sorts (memory)",
    "sorts (disk)",
];

const RULE: &str = "----------------------------------------------------------";

/// Values of the statistics before a statement.
pub struct Snapshot {
    /// The values after the statement.
    after: Option<Vec<i64>>,
    before: Vec<i64>,
    /// Rows that the statement processed.
    pub rows: u64,
}

/// A second session reads the statistics, so that this does not change them.
fn read_statistics(c: &Connection, session: i64) -> oraclient::Result<Vec<i64>> {
    let names: Vec<String> = STATISTICS.iter().map(|n| format!("'{n}'")).collect();
    let sql = format!(
        "SELECT N.NAME, S.VALUE FROM SYS.V_$SESSTAT S, SYS.V_$STATNAME N WHERE S.SID = :1 AND S.STATISTIC# = N.STATISTIC# AND N.NAME IN ({}) ORDER BY S.STATISTIC#",
        names.join(",")
    );
    let mut values = vec![0; STATISTICS.len()];
    for row in c.prepare(&sql).prefetch(1).query(&(session,))? {
        let row = row?;
        let name: String = row.get(0)?;
        if let Some(i) = STATISTICS.iter().position(|n| *n == name) {
            values[i] = row.get(1)?;
        }
    }
    Ok(values)
}

impl SqlPlus {
    /// Changes the reports.
    pub fn set_autotrace(&mut self, trace: AutoTrace) -> Outcome {
        self.tracer = None;
        self.settings.autotrace = trace;
        let checked = self.prepare_autotrace();
        if checked.is_err() {
            self.settings.autotrace = AutoTrace::default();
        }
        checked
    }

    /// Checks that the reports are possible. Without a session this is done when there is one.
    pub fn prepare_autotrace(&mut self) -> Outcome {
        let trace = self.settings.autotrace;
        let Some(session) = self.session.as_ref().filter(|_| trace.is_on()) else { return Ok(()) };
        let c = session.connection.clone();
        if trace.explain && c.query_row("SELECT 1 FROM PLAN_TABLE WHERE 1 = 0", &()).is_err() {
            return Err(Failure::Usage(format!(
                "{}\n{}",
                sp2!(613, "Unable to verify PLAN_TABLE format or existence"),
                sp2!(611, "Error enabling EXPLAIN report")
            )));
        }
        if trace.statistics {
            let id =
                c.query_row("SELECT DISTINCT SID FROM V$MYSTAT", &()).ok().flatten().and_then(|r| r.get(0).ok()).ok_or_else(
                    || {
                        Failure::Usage(format!(
                            "{}\n{}",
                            sp2!(618, "Cannot find the Session Identifier.  Check PLUSTRACE role is enabled"),
                            sp2!(611, "Error enabling STATISTICS report")
                        ))
                    },
                )?;
            let observer = c.config().connect().map_err(|_| sp2!(619, "Error while connecting"))?;
            self.tracer = Some((observer, id));
        }
        Ok(())
    }

    /// Reads the statistics before a statement. Before DML, the original does this in the session itself, so that the
    /// reading counts too.
    pub fn start_statistics(&mut self, is_dml: bool) -> Outcome<Option<Snapshot>> {
        let (Some((observer, id)), Some(session)) = (&self.tracer, &self.session) else { return Ok(None) };
        let reader = if is_dml { &session.connection } else { observer };
        Ok(Some(Snapshot { before: read_statistics(reader, *id)?, rows: 0, after: None }))
    }

    /// Reads the statistics after a statement, before anything else can change them.
    pub fn end_statistics(&self, snapshot: &mut Snapshot, rows: u64) -> Outcome {
        snapshot.rows = rows;
        if let Some((observer, id)) = &self.tracer {
            snapshot.after = Some(read_statistics(observer, *id)?);
        }
        Ok(())
    }

    /// Prints how the statistics changed.
    pub fn show_statistics(&mut self, snapshot: Snapshot) -> Outcome {
        let Some(after) = snapshot.after else { return Ok(()) };
        let changes: Vec<(i64, &str)> =
            STATISTICS.iter().zip(snapshot.before).zip(after).map(|((name, before), after)| (after - before, *name)).collect();
        self.heading("Statistics");
        if self.out.has_tables() {
            self.out.markup("<br>");
            self.out.statistics_table(&changes);
            self.out.message(&format!("{:11}  rows processed", snapshot.rows));
            self.out.markup("<p>\n");
            return Ok(());
        }
        for (change, name) in changes {
            self.out.message(&format!("{change:11}  {name}"));
        }
        self.out.message(&format!("{:11}  rows processed\n", snapshot.rows));
        Ok(())
    }

    fn heading(&mut self, text: &str) {
        self.out.blank_lines(1);
        if self.out.is_html() {
            self.out.markup("<p>");
        }
        self.out.message(text);
        self.out.message(&RULE[..RULE.len().min(self.settings.line_size as usize)]);
    }

    /// Prints the execution plan of a statement.
    pub fn show_plan(&mut self, sql: &str) -> Outcome {
        // The original also sends the character that ends its texts, as the statement's identifier shows.
        const CLEAR: &str = "DELETE FROM PLAN_TABLE WHERE STATEMENT_ID=:1\0";
        const PLAN: &str = "SELECT PLAN_TABLE_OUTPUT FROM TABLE(DBMS_XPLAN.DISPLAY('PLAN_TABLE', :1))\0";
        let Some(s) = &self.session else { return Ok(()) };
        let c = s.connection.clone();
        // Plans of statements with unknown binds are those the optimizer guesses.
        let id: i64 =
            c.query_row("SELECT USERENV('SESSIONID') FROM DUAL", &())?.map(|r| r.get(0)).transpose()?.unwrap_or_default();
        let id = format!("PLUS{id}");
        self.run_identified(CLEAR, &(id.as_str(),))?;
        let mut explain = c.prepare(&format!("EXPLAIN PLAN SET STATEMENT_ID='{id}' FOR {sql}"));
        explain.execute(&())?;
        self.note_sql_id(explain.sql_id());
        self.heading("Execution Plan");
        self.show_sql_id();
        if c.server_version()[0] >= 10 {
            let mut plan = c.prepare(PLAN);
            let rows = plan.query(&(id.as_str(),))?;
            let lines: oraclient::Result<Vec<Option<String>>> = rows.map(|row| row?.get(0)).collect();
            let lines: Vec<String> = lines?.into_iter().map(|l| l.unwrap_or_default().trim_end().to_string()).collect();
            let csv = self.settings.markup.csv;
            if csv.on {
                for line in lines {
                    self.out.markup(&csv.text(if line.is_empty() { " " } else { &line }));
                }
            } else {
                let lines: Vec<String> = lines.iter().flat_map(|line| self.plan_line(line)).collect();
                self.out.preformatted_with_tabs(&lines.join("\n"));
            }
            self.note_sql_id(plan.sql_id());
            self.show_sql_id();
        } else {
            self.show_old_plan(&id)?;
        }
        self.out.blank_lines(1);
        self.run_identified(CLEAR, &(id.as_str(),))
    }

    /// A line of the plan as a row of a report: if it is wrapped, a record separator follows.
    fn plan_line(&self, line: &str) -> Vec<String> {
        let settings = &self.settings;
        let width = settings.line_size as usize;
        let mut parts = wrap_characters(line, width);
        if !settings.wrap {
            parts.truncate(1);
        }
        let separated = match settings.record_separator {
            RecordSeparator::Off => false,
            RecordSeparator::Wrapped => parts.len() > 1,
            RecordSeparator::Each => true,
        };
        if separated {
            parts.push(settings.record_separator_char.unwrap_or(' ').to_string().repeat(width).trim_end().to_string());
        }
        parts
    }

    /// The plan as a report, for servers before 10.1.
    fn show_old_plan(&mut self, id: &str) -> Outcome {
        const SQL: &str = "SELECT ID ID_PLUS_EXP,PARENT_ID PARENT_ID_PLUS_EXP,LPAD(' ',2*(LEVEL-1))||OPERATION||DECODE(OTHER_TAG,NULL,'','*')||\
             DECODE(OPTIONS,NULL,'',' ('||OPTIONS||')')||DECODE(OBJECT_NAME,NULL,'',' OF '''||OBJECT_NAME||'''')||\
             DECODE(OBJECT_TYPE,NULL,'',' ('||OBJECT_TYPE||')')||DECODE(ID,0,DECODE(OPTIMIZER,NULL,'',' Optimizer='||OPTIMIZER))||\
             DECODE(COST,NULL,'',' (Cost='||COST||DECODE(CARDINALITY,NULL,'',' Card='||CARDINALITY)||DECODE(BYTES,NULL,'',' Bytes='||BYTES)||')') \
             PLAN_PLUS_EXP,OBJECT_NODE OBJECT_NODE_PLUS_EXP FROM PLAN_TABLE START WITH ID=0 AND STATEMENT_ID=:1 \
             CONNECT BY PRIOR ID=PARENT_ID AND STATEMENT_ID=:1 ORDER BY ID,POSITION";
        const REMOTE: &str = "SELECT ID ID_PLUS_EXP,OTHER_TAG OTHER_TAG_PLUS_EXP,OTHER OTHER_PLUS_EXP FROM PLAN_TABLE \
             WHERE STATEMENT_ID=:1 AND OTHER_TAG IS NOT NULL ORDER BY ID";
        let c = self.connected("SET AUTOTRACE")?.connection.clone();
        let page_size = std::mem::replace(&mut self.settings.page_size, 0);
        let result = c.query(SQL, &(id, id)).map_err(Into::into).and_then(|rows| self.show_all_rows(rows)).and_then(|_| {
            let rows = c.query(REMOTE, &(id,))?;
            self.out.message("");
            self.show_all_rows(rows)
        });
        self.settings.page_size = page_size;
        result.map(|_| ())
    }

    /// `SET FLAGGER`
    pub fn set_flagger(&mut self, level: Flagger) -> Outcome {
        self.run_quietly(&format!("alter session set flagger = {level}"))?;
        self.settings.flagger = level;
        Ok(())
    }
}
