//! Native network encryption, or TLS when `ORA_CONNECT` names a TCPS address and the crate is built
//! with `--features tls`.
mod common;
use oraclient::net::security::{Checksum, Encryption, Level, Security};
use oraclient::Result;

fn main() -> Result<()> {
    let mut cfg = common::config();
    cfg.security = Some(Security {
        encryption: Level::Required,
        encryption_types: vec![Encryption::Aes256, Encryption::Aes128],
        checksum: Level::Required,
        checksum_types: vec![Checksum::Sha1],
    });
    // For TCPS: cfg.tls.ca_file = Some("ca.pem".into());
    let c = cfg.connect()?;
    println!("protected by {:?}", c.protection()?);
    for row in c.query("select network_service_banner from v$session_connect_info where sid = sys_context('userenv', 'sid')", &())? {
        println!("  server: {}", row?.get::<Option<String>>(0)?.unwrap_or_default());
    }
    Ok(())
}
