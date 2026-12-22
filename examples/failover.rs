//! Continues a query after its session was killed. Needs ALTER SYSTEM; kills only its own session.
mod common;
use oraclient::{Failover, FailoverEvent, FailoverMode, Result};
use std::time::Duration;

fn main() -> Result<()> {
    let admin = common::connect()?;
    let mut cfg = common::config();
    cfg.failover = Some(Failover::new(FailoverMode::Select).retries(10, Duration::from_secs(1)).callback(|e| match e {
        FailoverEvent::Begin => println!("-- session lost"),
        FailoverEvent::Retry { attempt, error } => println!("-- attempt {attempt}: {error}"),
        FailoverEvent::End(c) => println!("-- continuing in session {:?}", c.session_id()),
        FailoverEvent::Abort => println!("-- giving up"),
    }));
    let c = cfg.connect()?;
    let mut s = c.prepare("select level from dual connect by level <= 9");
    for row in s.fetch_size(3).query(&())? {
        let n: i32 = row?.get(0)?;
        println!("row {n}");
        if n == 4 {
            let (sid, serial) = c.session_id().expect("connected");
            // The answer to this statement may be an error although the session is gone.
            let _ = admin.execute(&format!("alter system disconnect session '{sid},{serial}' immediate"), &());
        }
    }
    Ok(())
}
