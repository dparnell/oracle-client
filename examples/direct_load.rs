//! Loads rows by direct path and compares the speed with an array insert.
mod common;
use oraclient::direct::DirectOptions;
use oraclient::Result;
use std::time::Instant;

fn main() -> Result<()> {
    let c = common::connect()?;
    let _t = common::demo(&c, "create table oraclient_demo_load (id number, name varchar2(40))", "drop table oraclient_demo_load purge")?;
    let rows: Vec<(i32, String)> = (0..50_000).map(|i| (i, format!("row number {i}"))).collect();

    let t = Instant::now();
    let mut load = c.direct_load("ORACLIENT_DEMO_LOAD", &["ID", "NAME"], &DirectOptions::default())?;
    for (id, name) in &rows {
        load.row(&[id, name])?;
    }
    println!("direct path: {} rows in {:?}", load.finish()?, t.elapsed());
    c.commit()?;

    let t = Instant::now();
    let mut s = c.prepare("insert into oraclient_demo_load values (:1, :2)");
    for part in rows.chunks(5000) {
        s.execute_batch(part)?;
    }
    println!("array insert: {} rows in {:?}", rows.len(), t.elapsed());
    c.commit()
}
