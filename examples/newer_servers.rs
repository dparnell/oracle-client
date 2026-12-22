//! What came after 11.2: implicit results, row counts, PL/SQL BOOLEAN and long strings.
mod common;
use oraclient::{Bind, Result, SqlType};

fn main() -> Result<()> {
    let c = common::connect()?;
    println!("field version {}", c.protocol_version());
    if c.server_version()[0] < 12 {
        println!("this server is too old");
        return Ok(());
    }

    // Result sets a block returns without a REF CURSOR parameter.
    let r = c.execute(
        "declare a sys_refcursor; b sys_refcursor; begin
           open a for select level from dual connect by level <= 3; dbms_sql.return_result(a);
           open b for select 'x', sysdate from dual; dbms_sql.return_result(b); end;",
        &(),
    )?;
    for (i, cursor) in r.results.iter().enumerate() {
        println!("result {i}: {} columns, {} rows", cursor.columns().len(), cursor.rows().count());
    }

    let r = c.execute("begin :1 := not :2; end;", &(Bind::out(SqlType::Boolean), Bind::typed(false, SqlType::Boolean)))?;
    println!("not false = {}", r.out::<bool>(0)?);

    let _table = common::demo(&c, "create table oraclient_demo_counts as select mod(level, 3) g from dual connect by level <= 10", "drop table oraclient_demo_counts purge")?;
    let mut s = c.prepare("delete from oraclient_demo_counts where g = :1");
    let r = s.row_counts(true).execute_batch(&[(0,), (1,), (2,), (3,)])?;
    println!("{} rows, by iteration {:?}, SQL id {}", r.rows, r.row_counts, s.sql_id().unwrap_or_default());

    let long = "x".repeat(32_767);
    let r = c.execute("begin :1 := length(:2); end;", &(Bind::out(SqlType::Number), long))?;
    println!("a string of {} bytes", r.out::<i32>(0)?);
    Ok(())
}
