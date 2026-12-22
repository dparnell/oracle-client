//! OUT and IN OUT parameters, PL/SQL tables, REF CURSORs and compilation errors.
mod common;
use oraclient::{named, Bind, Cursor, Dir, Result, SqlType};

fn main() -> Result<()> {
    let c = common::connect()?;
    let r = c.execute(
        "begin :greeting := 'Hello, ' || :name; :counter := :counter + 1; end;",
        &named! { "greeting" => Bind::out_sized(SqlType::Varchar, 100), "name" => "world", "counter" => Bind::in_out(41, SqlType::Number) },
    )?;
    println!("{} {}", r.out::<String>("greeting")?, r.out::<i32>("counter")?);

    // Index-by tables, in and out.
    let sql = "declare type nums is table of number index by binary_integer; a nums := :a; b nums;
               begin for i in 1 .. a.count loop b(i) := a(i) ** 2; end loop; :b := b; end;";
    let empty = Bind::array(SqlType::Number, Vec::<i32>::new(), 100).with_dir(Dir::Out);
    let r = c.execute(sql, &(Bind::array(SqlType::Number, 1..=5, 5), empty))?;
    println!("squares: {:?}", r.out_all::<i64>(1)?);

    let r = c.execute("begin open :c for select level, sqrt(level) from dual connect by level <= 3; end;", &[&Bind::out(SqlType::Cursor)])?;
    for row in r.out::<Cursor>(0)?.rows() {
        let row = row?;
        println!("{} {:.4}", row.get::<i32>(0)?, row.get::<f64>(1)?);
    }

    let r = c.execute("create or replace procedure oraclient_demo_bad as begin nonsense; end;", &())?;
    println!("compiled with errors: {}", r.compiled_with_errors);
    for row in c.query("select line, text from user_errors where name = 'ORACLIENT_DEMO_BAD' order by sequence", &())? {
        println!("  line {}: {}", row.as_ref().unwrap().get::<i32>(0)?, row?.get::<String>(1)?.lines().next().unwrap_or(""));
    }
    c.execute("drop procedure oraclient_demo_bad", &())?;
    Ok(())
}
