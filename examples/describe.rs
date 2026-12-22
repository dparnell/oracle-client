//! Describes the schema object named on the command line.
mod common;
use oraclient::Result;

fn main() -> Result<()> {
    let name = std::env::args().nth(1).unwrap_or_else(|| "DBMS_LOB.SUBSTR".into());
    println!("{:#?}", common::connect()?.describe(&name)?);
    Ok(())
}
