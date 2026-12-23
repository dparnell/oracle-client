//! Runs commands without a connection and compares the output with that of the original, release 11.2.0.4.
//!
//! The files `golden/*.out` are what `sqlplus -S /nolog < golden/*.in` printed. Settings that came with later releases
//! are left out of the comparison.
use crate::app::SqlPlus;
use crate::input::Input;
use crate::output::Output;
use std::io::{self, Write};
use std::sync::{Arc, Mutex};

/// A terminal whose output can be looked at later.
#[derive(Clone, Default)]
struct Screen(Arc<Mutex<Vec<u8>>>);

impl Write for Screen {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn run(commands: &'static str) -> String {
    let screen = Screen::default();
    let mut app = SqlPlus::new(Input::new(Box::new(commands.as_bytes())), Output::new(Box::new(screen.clone())));
    app.silent = true;
    app.run();
    drop(app);
    let bytes = screen.0.lock().unwrap().clone();
    String::from_utf8(bytes).unwrap().replace('\r', "")
}

/// Starts of the lines about settings that release 11.2 does not have, in `SHOW` and `STORE SET`.
const NEWER: &[&str] = &[
    "colinvisible ",
    "coljson ",
    "fullcolname ",
    "history is ",
    "jsonprint ",
    "lobprefetch ",
    "markup CSV ",
    "rowlimit ",
    "rowprefetch ",
];

/// Ranges that later releases extended, with the present ones.
const EXTENDED: &[(&str, &str)] = &[
    ("arraysize option 0 out of range (1 through 5000)", "arraysize option 0 out of range (1 through 100000)"),
    ("arraysize option -1 out of range (1 through 5000)", "arraysize option -1 out of range (1 through 100000)"),
    ("(7.3.4 through 11.2.0)", "(7.3.4 through 21.9.0)"),
];

fn is_newer(line: &str) -> bool {
    let line = line.strip_prefix("set ").unwrap_or(line);
    NEWER.iter().any(|start| line.starts_with(start))
}

fn compare(commands: &'static str, expected: &str) {
    const DAY_OF_THE_ORIGINAL: &str = "22-DEC-26";
    let today = crate::timing::today("%d-%b-%y").to_uppercase();
    let mut expected = expected.replace(DAY_OF_THE_ORIGINAL, &today);
    for (old, new) in EXTENDED {
        expected = expected.replace(old, new);
    }
    // This newer setting cannot be shown without a connection.
    const NOT_SHOWN: &str = "SP2-0640: Not connected\nSP2-0641: \"SHOW STATEMENTCACHE\" requires connection to server\n";
    let output = run(commands).replace(NOT_SHOWN, "");
    let output: Vec<&str> = output.lines().filter(|line| !is_newer(line)).collect();
    for (i, (ours, theirs)) in output.iter().copied().zip(expected.lines()).enumerate() {
        assert_eq!(ours, theirs, "line {}", i + 1);
    }
    assert_eq!(output.len(), expected.lines().count());
}

macro_rules! golden {
    ($($name:ident)*) => {
        $(#[test]
        fn $name() {
            compare(
                include_str!(concat!("golden/", stringify!($name), ".in")),
                include_str!(concat!("golden/", stringify!($name), ".out")),
            );
        })*
    };
}

golden!(ampersands buffer columns continuation reports settings_a_to_o settings_p_to_z statements variables);
