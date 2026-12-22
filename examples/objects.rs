//! Object types, collections, REFs, ANYDATA and XMLTYPE.
mod common;
use oraclient::{Object, Result};

fn main() -> Result<()> {
    let c = common::connect()?;
    let _a = common::demo(&c, "create type oraclient_demo_point as object (x number, y number)", "drop type oraclient_demo_point force")?;
    let _b = common::demo(&c, "create type oraclient_demo_path as table of oraclient_demo_point", "drop type oraclient_demo_path force")?;
    let _t = common::demo(&c, "create table oraclient_demo_points of oraclient_demo_point", "drop table oraclient_demo_points purge")?;

    let (point, path) = (c.object_type("ORACLIENT_DEMO_POINT")?, c.object_type("ORACLIENT_DEMO_PATH")?);
    let mut p = point.new_object();
    p.set("x", 3)?;
    p.set("y", 4)?;
    let mut route = path.new_object();
    route.push(p.clone())?;
    route.push(point.with_values(vec![6.into(), 8.into()])?)?;
    let far: f64 = c.query_row("select max(sqrt(x * x + y * y)) from table(:1)", &[&route])?.unwrap().get(0)?;
    println!("farthest point: {far}");

    c.execute("insert into oraclient_demo_points values (:1)", &[&p])?;
    let r = c.query_row("select ref(p) from oraclient_demo_points p", &())?.unwrap();
    let target = c.deref(&r.values()[0], &point)?.expect("not dangling");
    println!("REF leads to ({}, {})", target.get::<i32>("X")?, target.get::<i32>("Y")?);

    let any = c.any_data("a string in an ANYDATA")?;
    println!("{}", c.query_row("select sys.anydata.gettypename(:1) from dual", &[&any])?.unwrap().get::<String>(0)?);
    let any: Object = c.query_row("select sys.anydata.convertobject(oraclient_demo_point(1, 2)) from dual", &())?.unwrap().get(0)?;
    println!("{:?}", any.values());

    println!("{}", c.query_row("select xmlelement(\"greeting\", 'hi') from dual", &())?.unwrap().get::<String>(0)?);
    Ok(())
}
