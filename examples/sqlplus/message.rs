//! `SP2-nnnn` messages. Texts and numbers are those of the original program.
use std::fmt;

/// One message, printed as `SP2-0042: unknown command ...`. A few have no number; their code is zero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub code: u16,
    pub text: String,
}

impl fmt::Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.number(), self.text)
    }
}

impl Message {
    /// The number as it stands before the text.
    pub fn number(&self) -> String {
        match self.code {
            0 => String::new(),
            code => format!("SP2-{code:04}: "),
        }
    }
}

/// Builds a [`Message`] from its number and a format string.
macro_rules! sp2 {
    ($code:literal, $($format:tt)+) => {
        $crate::message::Message { code: $code, text: format!($($format)+) }
    };
}
pub(crate) use sp2;

/// Why a command did not do its work.
///
/// The variants differ in how they are printed and in which `WHENEVER` clause applies to them.
#[derive(Debug)]
pub enum Failure {
    /// The command itself was wrong. Neither `WHENEVER` clause applies.
    Command(Message),
    /// Text that is printed as it is: usage notes and the few messages without a number.
    Usage(String),
    /// The database or the network reported an error (`WHENEVER SQLERROR`).
    Database {
        error: oraclient::Error,
        sql: String,
        /// The place in the statement is shown.
        place: bool,
    },
    /// A database error that was already printed.
    Reported(oraclient::Error),
    /// The operating system reported an error (`WHENEVER OSERROR`).
    System { message: Message, error: std::io::Error },
}

pub type Outcome<T = ()> = Result<T, Failure>;

impl From<Message> for Failure {
    fn from(m: Message) -> Failure {
        Failure::Command(m)
    }
}

impl From<oraclient::Error> for Failure {
    fn from(error: oraclient::Error) -> Failure {
        Failure::Database { error, sql: String::new(), place: false }
    }
}

impl Failure {
    /// A message followed by the syntax of the command.
    pub fn with_usage(message: Message, usage: &str) -> Failure {
        Failure::Usage(format!("{message}\n{usage}"))
    }

    /// The error of a command that needs a connection.
    pub fn needs_connection(command: &str) -> Failure {
        Failure::Usage(format!("{}\n{}", not_connected(), sp2!(641, "\"{command}\" requires connection to server")))
    }
}

pub fn not_connected() -> Message {
    sp2!(640, "Not connected")
}
