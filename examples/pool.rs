//! A session pool shared by several threads.
mod common;
use oraclient::pool::{Acquire, PoolConfig};
use oraclient::Result;
use std::sync::Arc;

fn main() -> Result<()> {
    let mut cfg = PoolConfig::new(common::config(), 1, 4);
    cfg.on_create = Some(Arc::new(|c| c.execute("alter session set nls_date_format = 'YYYY-MM-DD'", &()).map(drop)));
    let pool = cfg.build()?;
    std::thread::scope(|s| {
        for i in 0..8 {
            let pool = &pool;
            s.spawn(move || {
                let c = pool.get().unwrap();
                let day: String = c.query_row("select to_char(sysdate + :1) from dual", &[&i]).unwrap().unwrap().get(0).unwrap();
                println!("thread {i}, session {:?}: {day}", c.session_id());
            });
        }
    });
    println!("{:?}", pool.status());
    // Tags mark sessions whose state is worth finding again.
    let mut c = pool.get()?;
    let first = c.session_id();
    c.set_tag("prepared");
    drop(c);
    let c = pool.get_with(&Acquire { tag: "prepared".into(), ..Default::default() })?;
    println!("same session again: {}", c.session_id() == first && c.tag() == "prepared");
    Ok(())
}
