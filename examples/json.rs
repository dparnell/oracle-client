//! JSON values, stored as text on servers before 21c and in the JSON type from there on.
mod common;
use oraclient::{Json, Result};

fn main() -> Result<()> {
    let c = common::connect()?;
    let ty = if c.server_version()[0] >= 21 { "json" } else { "clob" };
    let _table = common::demo(&c, &format!("create table oraclient_demo_json (id number, doc {ty})"), "drop table oraclient_demo_json purge")?;

    let order: Json = r#"{"customer": "Ada", "items": [{"sku": "A1", "price": 9.99}, {"sku": "B7", "price": 120}], "paid": false}"#.parse()?;
    let note = Json::object([("text", Json::from("naïve ✓")), ("words", Json::from(vec![1, 2, 3]))]);
    c.execute("insert into oraclient_demo_json values (:1, :2)", &(1, &order))?;
    c.execute("insert into oraclient_demo_json values (:1, :2)", &(2, &note))?;

    for row in c.query("select id, doc from oraclient_demo_json order by id", &())? {
        let row = row?;
        println!("{}: {}", row.get::<i32>(0)?, row.get::<Json>(1)?);
    }
    let back: Json = c.query_row("select doc from oraclient_demo_json where id = 1", &())?.expect("inserted").get(0)?;
    let total: f64 = back["items"].items().iter().filter_map(|i| i["price"].as_f64()).sum();
    println!("{} owes {total}", back["customer"].as_str().unwrap_or("?"));
    Ok(())
}
