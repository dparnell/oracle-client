//! SQL*Plus, written with this crate.
//!
//! It behaves like the program that Oracle ships with release 11.2: the same commands with the same abbreviations,
//! settings, prompts, messages and report layout.
//!
//! Some features of later releases are there too, and behave as in release 21: `SET MARKUP CSV`, `HISTORY`,
//! `SET FEEDBACK ONLY` and `SQL_ID`, `SET ROWLIMIT`, `VARIABLE` with a value, `SHOW PDBS`, `CON_NAME` and `CON_ID`,
//! the privileges from `SYSBACKUP` to `SYSRAC`, and `SET ROWPREFETCH`, `LOBPREFETCH` and `STATEMENTCACHE`. Usage notes and
//! `HELP` are those of release 11.2 and do not mention them.
//!
//! ```text
//! cargo run --example sqlplus -- scott/tiger@//localhost:1521/XEPDB1
//! cargo run --example sqlplus -- -S /nolog @script.sql argument
//! ```
//!
//! The modules, roughly from the outside in:
//!
//! - `cli` evaluates the command line, `app` holds the state and reads and dispatches commands.
//! - `input`, `interrupt`, `lexer`, `command`, `substitution`, `buffer` and `history` deal with what is typed.
//! - `settings`, `columns`, `breaks`, `titles`, `binds`, `timing` and `exit` are the commands that change the state.
//! - `session`, `execute`, `describe`, `autotrace`, `copy`, `admin`, `dictionary`, `xquery` and `errorlog` talk to the
//!   database.
//! - `report`, `format`, `nls`, `feedback`, `message` and `output` produce what is shown.
mod admin;
mod app;
mod autotrace;
mod binds;
mod breaks;
mod buffer;
mod cli;
mod columns;
mod command;
mod copy;
mod describe;
mod dictionary;
mod errorlog;
mod execute;
mod exit;
mod feedback;
mod files;
mod format;
#[cfg(test)]
mod golden;
mod history;
mod html;
mod input;
mod interrupt;
mod lexer;
mod message;
mod nls;
mod output;
mod prompts;
mod report;
mod session;
mod settings;
mod substitution;
mod timing;
mod titles;
mod xquery;

use cli::{Action, Arguments};
use input::Input;
use output::Output;
use std::io::{stdin, stdout, BufWriter};

fn main() {
    let mut out = Output::new(Box::new(BufWriter::new(stdout())));
    let status = match Arguments::parse(std::env::args().skip(1), &mut out) {
        Ok(a) if a.action == Action::Run => app::SqlPlus::new(Input::new(Box::new(stdin().lock())), out).main(a),
        Ok(a) => {
            match a.action {
                Action::Usage => cli::print_usage(&mut out),
                _ => out.markup(&cli::banner(false)),
            }
            out.flush();
            0
        }
        Err(cli::Mistake) => {
            cli::print_usage(&mut out);
            out.flush();
            0
        }
    };
    std::process::exit(status);
}
