//! Stops and starts an instance. THIS DISCONNECTS EVERY USER of the database.
//!
//! `ORA_USER` must have SYSDBA rights and `ORA_CONNECT` a statically registered service.
mod common;
use oraclient::admin::{Shutdown, Startup, StartupLevel};
use oraclient::{Privilege, Result};

fn main() -> Result<()> {
    let cfg = common::config().privilege(Privilege::Sysdba);
    match std::env::args().nth(1).as_deref() {
        Some("stop") => cfg.connect()?.shutdown_database(Shutdown::Immediate),
        Some("start") => cfg.startup(Startup::Normal, StartupLevel::Open),
        _ => {
            println!("usage: admin stop|start");
            Ok(())
        }
    }
}
