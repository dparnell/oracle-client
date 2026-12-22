//! Connects and prints facts about the session.
//!
//! Set `ORA_USER`, `ORA_PASSWORD` and `ORA_CONNECT` first.
use oraclient::{Connection, Result};

fn main() -> Result<()> {
    let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("set {k}"));
    let conn = Connection::connect(&var("ORA_USER"), &var("ORA_PASSWORD"), &var("ORA_CONNECT"))?;
    println!("{}", conn.server_banner()?);
    println!("version {:?}, protocol {}, session {:?}", conn.server_version(), conn.protocol_version(), conn.session_id());
    let sql = "select user, sys_context('userenv', 'db_name'), sysdate, systimestamp from dual";
    for row in conn.query(sql, &())? {
        let row = row?;
        for (c, v) in row.columns().iter().zip(row.values()) {
            println!("{:45} {v:?}", c.name);
        }
    }
    Ok(())
}
