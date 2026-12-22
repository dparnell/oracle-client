//! Parameters, batches, RETURNING, typed results, scrolling and describing.
mod common;
use oraclient::{named, params, Bind, Result, Scroll, SqlType, Timestamp};

fn main() -> Result<()> {
    let c = common::connect()?;
    let _t = common::demo(&c, "create table oraclient_demo_emp (id number(4) primary key, name varchar2(30), hired date, pay number(9,2))", "drop table oraclient_demo_emp purge")?;

    // One round trip for all rows; failed rows are reported instead of stopping the batch.
    let hired = Timestamp::date(2020, 5, 17)?;
    let rows = [(1, "Ada", hired, 5100.5), (2, "Grace", hired, 6200.0), (2, "Duplicate", hired, 1.0), (3, "Edsger", hired, 4800.25)];
    let r = c.prepare("insert into oraclient_demo_emp values (:1, :2, :3, :4)").batch_errors(true).execute_batch(&rows)?;
    println!("{} rows inserted", r.rows);
    for e in &r.errors {
        println!("  row {} failed: {}", e.row, e.message.trim());
    }

    // Named parameters and RETURNING INTO.
    let r = c.execute("update oraclient_demo_emp set pay = pay * :f where pay > :min returning name into :who", &named! { "f" => 1.1, "min" => 5000, "who" => Bind::out_sized(SqlType::Varchar, 30) })?;
    println!("raised: {:?}", r.out_all::<String>("who")?);
    c.commit()?;

    let mut s = c.prepare("select id, name, hired, pay from oraclient_demo_emp where hired < :1 order by id");
    for col in s.describe()?.iter() {
        println!("column {} {:?} nullable={}", col.name, col.ty, col.nullable);
    }
    for row in s.fetch_size(500).query(&params![Timestamp::date(2024, 1, 1)?])? {
        let row = row?;
        println!("{} {:8} {} {}", row.get::<i32>("id")?, row.get::<String>("name")?, row.get::<Timestamp>("hired")?.to_text("DD Mon YYYY")?, row.get::<oraclient::Number>("pay")?.to_text("$99,990.00")?);
    }

    // Any row in any order.
    let mut rows = c.prepare("select name from oraclient_demo_emp order by id").query_scroll(&())?;
    for to in [Scroll::Last, Scroll::Prior, Scroll::Absolute(1), Scroll::Relative(2)] {
        println!("{to:?}: {:?}", rows.fetch(to)?.map(|r| r.get::<String>(0)).transpose()?);
    }

    let e = c.query("select nmae from oraclient_demo_emp", &()).err().expect("misspelt column");
    println!("error: {e}");
    Ok(())
}
