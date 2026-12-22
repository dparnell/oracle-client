//! Error types.
use std::fmt;

/// An error reported by the database server (an `ORA-nnnnn` error).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DbError {
    /// The numeric ORA code, e.g. `942`.
    pub code: u32,
    /// Full message text as sent by the server, including the `ORA-` prefix.
    pub message: String,
    /// Byte offset in the SQL text where parsing failed, when the server supplied one.
    pub offset: i32,
    /// Rows processed before the error.
    pub rows: u64,
}

/// One failing iteration of an array DML run in batch-error mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchError {
    /// Zero-based index of the failing row.
    pub row: u32,
    pub code: u32,
    pub message: String,
}

#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// Socket failure.
    Io(std::io::Error),
    /// Error returned by the server.
    Db(DbError),
    /// The listener or transport refused or dropped the connection.
    Net { code: u32, message: String },
    /// A connect string, tnsnames.ora entry or option was invalid.
    Config(String),
    /// The peer sent something this client does not understand.
    Protocol(String),
    /// A value could not be converted.
    Convert(String),
    /// The API was used incorrectly (wrong bind count, closed handle, ...).
    Usage(String),
    /// The call was interrupted by a break/reset exchange. Handled internally.
    #[doc(hidden)]
    Break,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// The ORA code if this is a server error.
    pub fn code(&self) -> Option<u32> {
        match self {
            Error::Db(e) => Some(e.code),
            Error::Net { code, .. } if *code != 0 => Some(*code),
            _ => None,
        }
    }

    /// True when the session is gone and the connection cannot be reused.
    pub fn is_fatal(&self) -> bool {
        match self {
            // Reported after a successful failover.
            Error::Net { code: 25401 | 25402 | 25408, .. } => false,
            Error::Io(_) | Error::Net { .. } | Error::Protocol(_) => true,
            Error::Db(e) => matches!(
                e.code,
                22 | 28 | 31 | 45 | 378 | 600 | 602 | 603 | 609 | 1012 | 1041 | 1043 | 1089 | 1092
                    | 2396 | 3113 | 3114 | 3122 | 3135 | 12153 | 12537 | 12547 | 12570 | 12583 | 27146
                    | 28511 | 56600
            ),
            _ => false,
        }
    }

    pub(crate) fn proto(msg: impl Into<String>) -> Error {
        Error::Protocol(msg.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "network I/O error: {e}"),
            Error::Db(e) => f.write_str(e.message.trim_end()),
            Error::Net { code: 0, message } => write!(f, "network error: {message}"),
            Error::Net { code, message } => write!(f, "TNS-{code:05}: {message}"),
            Error::Config(m) => write!(f, "configuration error: {m}"),
            Error::Protocol(m) => write!(f, "protocol error: {m}"),
            Error::Convert(m) => write!(f, "conversion error: {m}"),
            Error::Usage(m) => write!(f, "usage error: {m}"),
            Error::Break => f.write_str("call interrupted"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}
