//! Runs one statement given on the command line and prints the result.
//!
//! `ORA_USER`, `ORA_PASSWORD` and `ORA_CONNECT` name the database.
use oraclient::{Connection, Result};

fn main() -> Result<()> {
    let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("set {k}"));
    let sql = std::env::args().nth(1).expect("usage: sql <statement>");
    let conn = Connection::connect(&var("ORA_USER"), &var("ORA_PASSWORD"), &var("ORA_CONNECT"))?;
    let is_query = ["select", "with"].iter().any(|w| sql.trim_start().to_lowercase().starts_with(w));
    if !is_query {
        let r = conn.execute(&sql, &())?;
        println!("{} rows", r.rows);
        return conn.commit();
    }
    for row in conn.query(&sql, &())? {
        println!("{}", row?.values().iter().map(|v| v.get::<Option<String>>().ok().flatten().unwrap_or_else(|| format!("{v:?}"))).collect::<Vec<_>>().join(" | "));
    }
    Ok(())
}
