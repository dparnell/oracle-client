//! Waits for changes to a table. The database host must be able to connect to this machine.
mod common;
use oraclient::notify::{Event, SubscribeOptions};
use oraclient::Result;
use std::time::Duration;

fn main() -> Result<()> {
    let (c, other) = (common::connect()?, common::connect()?);
    let _t = common::demo(&c, "create table oraclient_demo_watch (id number)", "drop table oraclient_demo_watch purge")?;
    let sub = c.subscribe_changes(&SubscribeOptions { rowids: true, timeout: 60, ..Default::default() })?;
    sub.register("select id from oraclient_demo_watch", &())?.0.for_each(drop);
    println!("listening on port {}", sub.port());

    other.execute("insert into oraclient_demo_watch values (1)", &())?;
    other.commit()?;
    match sub.recv_timeout(Duration::from_secs(20))? {
        Some(Event::Change(e)) => e.tables.iter().for_each(|t| println!("{} changed: {:?}", t.table, t.rows)),
        Some(e) => println!("{e:?}"),
        None => println!("no event arrived; is a firewall in the way?"),
    }
    sub.unsubscribe()
}
