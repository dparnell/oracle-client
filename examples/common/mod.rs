//! Shared by the examples.
#![allow(dead_code)]
use oraclient::{Config, Connection, Encoding, Result};

/// Settings from `ORA_USER`, `ORA_PASSWORD` and `ORA_CONNECT`; `ORA_ENCODING=native` asks for the
/// native encoding.
pub fn config() -> Config {
    let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("set {k}"));
    let mut c = Config::new(&var("ORA_USER"), &var("ORA_PASSWORD"), &var("ORA_CONNECT"));
    if std::env::var("ORA_ENCODING").as_deref() == Ok("native") {
        c.encoding = Encoding::Native;
    }
    c
}

pub fn connect() -> Result<Connection> {
    config().connect()
}

/// A database object that is dropped at the end of the example.
pub struct Demo<'a>(&'a Connection, &'static str);

pub fn demo<'a>(c: &'a Connection, create: &str, drop: &'static str) -> Result<Demo<'a>> {
    let _ = c.execute(drop, &());
    c.execute(create, &())?;
    Ok(Demo(c, drop))
}

impl Drop for Demo<'_> {
    fn drop(&mut self) {
        let _ = self.0.rollback();
        if let Err(e) = self.0.execute(self.1, &()) {
            eprintln!("{}: {e}", self.1);
        }
    }
}
