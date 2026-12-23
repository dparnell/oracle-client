use super::*;
use oraclient::Column;

fn employees() -> (Vec<Column>, Vec<Vec<Value>>) {
    let columns = vec![
        Column::new("DEPTNO", SqlType::Number, 22),
        Column::new("ENAME", SqlType::Varchar, 10),
        Column::new("SAL", SqlType::Number, 22),
    ];
    let row = |d: i64, name: &str, salary: Option<i64>| {
        vec![Value::from(d), Value::Text(name.into()), salary.map_or(Value::Null, Value::from)]
    };
    let rows = vec![
        row(10, "CLARK", Some(2450)),
        row(10, "KING", Some(5000)),
        row(20, "SMITH", Some(800)),
        row(20, "FORD", None),
        row(30, "MARTIN", Some(1250)),
    ];
    (columns, rows)
}

/// Output of the report on employees after some commands.
fn report(commands: &str) -> String {
    let mut app = SqlPlus::for_tests();
    for line in commands.lines() {
        app.execute_line(line.trim().to_string());
    }
    let (columns, rows) = employees();
    app.captured(|app| {
        let mut r = Report::new(app, &columns, false);
        for row in rows {
            r.row(app, row).unwrap();
        }
        r.finish(app).unwrap();
    })
}

/// Compares line by line without the blanks at the ends.
fn check(commands: &str, expected: &str) {
    let output = report(commands);
    let output: Vec<&str> = output.lines().map(str::trim_end).collect();
    assert_eq!(output.join("\n"), expected.trim_end_matches(' '), "after {commands}");
}

#[test]
fn plain() {
    check(
        "",
        "
    DEPTNO ENAME             SAL
---------- ---------- ----------
        10 CLARK            2450
        10 KING             5000
        20 SMITH             800
        20 FORD
        30 MARTIN           1250",
    );
    check(
        "set pagesize 0\nset colsep |\nset null n/a",
        "        10|CLARK     |      2450
        10|KING      |      5000
        20|SMITH     |       800
        20|FORD      |n/a
        30|MARTIN    |      1250",
    );
}

#[test]
fn comma_separated_values() {
    // Neither pages, titles nor breaks interrupt the rows.
    check(
        "set markup csv on\nset pagesize 3\nttitle left T\nbreak on deptno\ncolumn sal format 9,999\ncolumn ename heading 'a \"b\"'",
        "
\"DEPTNO\",\"a \"b\"\",\"SAL\"
10,\"CLARK\",\"2,450\"
10,\"KING\",\"5,000\"
20,\"SMITH\",\"800\"
20,\"FORD\",
30,\"MARTIN\",\"1,250\"",
    );
    check(
        "set markup csv on delimiter ; quote off\nset heading off",
        "10;CLARK;2450\n10;KING;5000\n20;SMITH;800\n20;FORD;\n30;MARTIN;1250",
    );
    // Only the heading of a column with NOPRINT is missing.
    check(
        "set markup csv on delimiter |\ncolumn deptno noprint\ncolumn ename noprint",
        "
\"\"|\"\"|\"SAL\"
10|\"CLARK\"|2450
10|\"KING\"|5000
20|\"SMITH\"|800
20|\"FORD\"|
30|\"MARTIN\"|1250",
    );
}

#[test]
fn only_the_number_of_rows() {
    let mut app = SqlPlus::for_tests();
    app.execute_line("set feedback only".into());
    app.execute_line("column sal new_value last".into());
    let (columns, rows) = employees();
    let output = app.captured(|app| {
        let mut r = Report::new(app, &columns, app.settings.feedback.only);
        for row in rows {
            r.row(app, row).unwrap();
        }
        r.finish(app).unwrap();
        app.row_count(r.rows());
    });
    assert_eq!(output, "\n5 rows selected.\n\n");
    assert_eq!(app.defines.text("LAST"), "      1250");
}

#[test]
fn breaks_and_computes() {
    check(
        "set pagesize 50\nbreak on deptno skip 1 on report\ncompute sum avg of sal on deptno\ncompute count label rows of sal on report",
        "
    DEPTNO ENAME             SAL
---------- ---------- ----------
        10 CLARK            2450
           KING             5000
**********            ----------
avg                         3725
sum                         7450

        20 SMITH             800
           FORD
**********            ----------
avg                          800
sum                          800

        30 MARTIN           1250
**********            ----------
avg                         1250
sum                         1250

                      ----------
rows                           4",
    );
}

#[test]
fn skipped_lines_continue_on_the_next_page() {
    check(
        "set pagesize 6\nset underline off\nset newpage none\nttitle left '--'\nbreak on deptno skip 3",
        "--
    DEPTNO ENAME             SAL
        10 CLARK            2450
           KING             5000


--
    DEPTNO ENAME             SAL

        20 SMITH             800
           FORD

--
    DEPTNO ENAME             SAL


        30 MARTIN           1250


",
    );
}

#[test]
fn no_page_starts_with_skipped_lines_without_headings() {
    let commands = "set pagesize 4\nset heading off\nset newpage 1\nbreak on deptno skip 2";
    check(
        commands,
        "
        10 CLARK            2450
           KING             5000


        20 SMITH             800
           FORD


        30 MARTIN           1250

",
    );
}

#[test]
fn formats_and_wrapping() {
    check(
        "col sal heading 'Monthly|salary' format $9,999.00\ncol ename format a3\ncol deptno noprint\nset pagesize 50\nset recsep off",
        "
       Monthly
ENA     salary
--- ----------
CLA  $2,450.00
RK
KIN  $5,000.00
G
SMI    $800.00
TH
FOR
D
MAR  $1,250.00
TIN",
    );
}

#[test]
fn titles_and_pages() {
    check(
        "set pagesize 8\nset newpage none\nttitle left 'Page' format 99 sql.pno\nbtitle left 'end'",
        "Page  1
    DEPTNO ENAME             SAL
---------- ---------- ----------
        10 CLARK            2450
        10 KING             5000
        20 SMITH             800
        20 FORD
end
Page  2
    DEPTNO ENAME             SAL
---------- ---------- ----------
        30 MARTIN           1250



end",
    );
}

#[test]
fn html() {
    let output = report("set markup html on table ''\ncol ename entmap off\ncol deptno noprint");
    assert!(output.starts_with("<p>\n<table>\n<tr>\n<th scope=\"col\">\nENAME\n</th>\n"));
    assert!(output.contains("<tr>\n<td>\nFORD\n</td>\n<td align=\"right\">\n&nbsp;\n</td>\n</tr>\n"));
    assert!(output.ends_with("</table>\n<p>\n"));
}

#[test]
fn texts_are_wrapped() {
    assert_eq!(wrap_characters("abcdef\n\ngh", 4), ["abcd", "ef", "", "gh"]);
    assert_eq!(wrap_words("one two  three", 8), ["one two", "three"]);
    assert_eq!(wrap_words("abcdefghij k", 4), ["abcd", "efgh", "ij k"]);
    assert_eq!(wrap_words("a\n \nb\n", 4), ["a", "", "b"]);
    assert_eq!(wrap_error("a\n \nb\n", 4), ["a ", "b "]);
    // The line break after a full line counts as a line.
    assert_eq!(wrap_characters("abcd\nef\n", 4), ["abcd", "", "ef"]);
    assert_eq!(wrap_words("abcd\nef\n", 4), ["abcd", "", "ef"]);
    assert_eq!(wrap_words("ab cd\n", 4), ["ab", "cd"]);
    // These treat it like any other character.
    assert_eq!(chunks("ab\ncdef", 4), ["ab\nc", "def"]);
    assert_eq!(chunks_of_words(" ab\n cd  ef", 4), ["ab\n", "cd", "ef"]);
    assert_eq!(chunks_of_words("abcdef", 4), ["abcd", "ef"]);
    // The lines of errors are one shorter, unless a word fills them.
    assert_eq!(wrap_error("one two  three", 8), ["one two ", "three "]);
    assert_eq!(wrap_error("one two  three", 7), ["one ", "two  ", "three "]);
    assert_eq!(wrap_error("abcd efghi", 4), ["abcd", "efgh", "i "]);
}
