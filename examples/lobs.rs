//! LOB locators: streaming, random access, temporary LOBs.
mod common;
use oraclient::{Lob, Result, SqlType};
use std::io::{Read, Write};

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let c = common::connect()?;
    let _t = common::demo(&c, "create table oraclient_demo_doc (id number, body clob, image blob)", "drop table oraclient_demo_doc purge")?;
    c.execute("insert into oraclient_demo_doc values (1, empty_clob(), empty_blob())", &())?;

    let row = c.query_row("select body, image from oraclient_demo_doc where id = 1 for update", &())?.expect("just inserted");
    let (body, image): (Lob, Lob) = (row.get(0)?, row.get(1)?);
    body.write_text(0, "Once upon a time")?;
    body.append_text(", there was a größeres Beispiel.")?;
    body.write_text(0, "ONCE")?;
    println!("{} characters: {}", body.len()?, body.read_to_string()?);
    println!("part: {:?}", body.read_text(5, 4)?);

    // LobWriter and LobReader work with anything built on std::io.
    let mut w = image.writer(0);
    for i in 0..100u8 {
        w.write_all(&[i; 5000])?;
    }
    w.flush()?;
    let mut sum = 0u64;
    let mut buf = [0; 32 * 1024];
    let mut r = image.reader();
    loop {
        let n = r.read(&mut buf)?;
        if n == 0 {
            break;
        }
        sum += buf[..n].iter().map(|b| *b as u64).sum::<u64>();
    }
    println!("blob of {} bytes, sum {sum}, chunk size {}", image.len()?, image.chunk_size()?);
    c.commit()?;

    // A temporary LOB is freed when its last clone is dropped.
    let t = c.create_temp_lob(&SqlType::Clob)?;
    t.append_lob(&body)?;
    t.truncate(4)?;
    println!("temporary: {}", t.read_to_string()?);
    simple(&c)?;
    Ok(())
}

/// Most of the time no locator is needed at all.
fn simple(c: &oraclient::Connection) -> Result<()> {
    let text = "x".repeat(100_000);
    c.execute("insert into oraclient_demo_doc (id, body) values (2, :1)", &[&text])?;
    let back: String = c.query_row("select body from oraclient_demo_doc where id = 2", &())?.unwrap().get(0)?;
    println!("round trip intact: {}", back == text);
    Ok(())
}
