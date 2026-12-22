//! Session attributes, time limits and cancelling a call from another thread.
mod common;
use oraclient::{ClientInfo, Result};
use std::time::{Duration, Instant};

fn main() -> Result<()> {
    let c = common::connect()?;
    c.set_client_info(ClientInfo { module: Some("demo".into()), action: Some("wait".into()), ..Default::default() })?;
    println!("{:?}", c.query_row("select sys_context('userenv', 'module') m from dual", &())?.unwrap().get::<Option<String>>("m")?);

    let watcher = c.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(1));
        watcher.interrupt()
    });
    let start = Instant::now();
    let e = c.execute("begin dbms_lock.sleep(30); end;", &()).unwrap_err();
    t.join().unwrap()?;
    println!("cancelled after {:?}: {}", start.elapsed(), e.to_string().lines().next().unwrap_or(""));
    // The session is still good.
    c.ping()
}
