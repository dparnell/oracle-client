//! A global (XA) transaction moved between two sessions and committed in two phases.
mod common;
use oraclient::txn::{Prepared, XaOptions, XaStart, Xid};
use oraclient::Result;

fn main() -> Result<()> {
    let (a, b) = (common::connect()?, common::connect()?);
    let _t = common::demo(&a, "create table oraclient_demo_xa (id number)", "drop table oraclient_demo_xa purge")?;
    let xid = Xid::new(0x4f52, format!("demo-{}", std::process::id()), "branch-1")?;

    a.xa_start(&xid, XaStart::New, XaOptions { timeout: 60, ..Default::default() })?;
    a.execute("insert into oraclient_demo_xa values (1)", &())?;
    a.xa_end(&xid, true)?; // suspended, ready to be picked up elsewhere

    b.xa_start(&xid, XaStart::Resume, XaOptions { timeout: 5, ..Default::default() })?;
    b.execute("insert into oraclient_demo_xa values (2)", &())?;
    b.xa_end(&xid, false)?;
    match b.xa_prepare(&xid)? {
        Prepared::Ready => b.xa_commit(&xid, false)?,
        done => println!("nothing to commit: {done:?}"),
    }
    println!("{} rows", a.query_row("select count(*) from oraclient_demo_xa", &())?.unwrap().get::<i32>(0)?);
    println!("in doubt: {:?}", a.xa_recover()?);
    Ok(())
}
