//! Runs commands without a connection and compares the output with that of the original, release 11.2.0.4.
//!
//! The files `golden/*.out` are what `sqlplus -S /nolog < golden/*.in` printed.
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

fn compare(commands: &'static str, expected: &str) {
    const DAY_OF_THE_ORIGINAL: &str = "22-DEC-26";
    let today = crate::timing::today("%d-%b-%y").to_uppercase();
    let expected = expected.replace(DAY_OF_THE_ORIGINAL, &today);
    let output = run(commands);
    for (i, (ours, theirs)) in output.lines().zip(expected.lines()).enumerate() {
        assert_eq!(ours, theirs, "line {}", i + 1);
    }
    assert_eq!(output.lines().count(), expected.lines().count());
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

golden!(buffer columns continuation reports settings_a_to_o settings_p_to_z statements variables);
