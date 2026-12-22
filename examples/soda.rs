//! Document collections (SODA). Needs Oracle 18c and the role SODA_APP.
mod common;
use oraclient::soda::Document;
use oraclient::{Json, Result};

const NAME: &str = "oraclient_demo_people";

fn main() -> Result<()> {
    let c = common::connect()?;
    if c.server_version()[0] < 18 {
        println!("this server has no SODA");
        return Ok(());
    }
    let soda = c.soda();
    soda.drop_collection(NAME)?;
    let people = soda.create_collection(NAME, None)?;
    let done = demo(&people);
    c.commit()?;
    println!("dropped: {}", soda.drop_collection(NAME)?);
    done
}

fn demo(people: &oraclient::soda::Collection) -> Result<()> {
    let json = |s: &str| s.parse::<Json>();
    let ada = people.insert(&json(r#"{"name": "Ada", "born": 1815}"#)?.into())?;
    println!("key {} version {}", ada.key, ada.version);
    let more: Vec<Document> = [r#"{"name": "Grace", "born": 1906}"#, r#"{"name": "Edsger", "born": 1930}"#].iter().map(|s| Ok(json(s)?.into())).collect::<Result<_>>()?;
    people.insert_many(&more)?;

    // A query by example.
    let modern = json(r#"{"$query": {"born": {"$gt": 1900}}, "$orderby": [{"path": "born", "datatype": "number", "order": "desc"}]}"#)?;
    for d in people.find().filter(&modern).documents()? {
        println!("{}", d.json()?);
    }

    // Replaces only the version that was read: nobody else's change is lost.
    let new = json(r#"{"name": "Ada Lovelace", "born": 1815}"#)?.into();
    println!("replaced: {}", people.find().key(&ada.key).version(&ada.version).replace(&new)?);
    println!("replaced again: {}", people.find().key(&ada.key).version(&ada.version).replace(&new)?);
    println!("removed: {}, left: {}", people.find().key(&ada.key).remove()?, people.find().count()?);
    Ok(())
}
