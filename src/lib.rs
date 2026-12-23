//! A from-scratch Oracle Database client.
//!
//! ```no_run
//! use oraclient::Connection;
//! # fn main() -> oraclient::Result<()> {
//! let conn = Connection::connect("scott", "tiger", "//localhost:1521/orcl")?;
//! for row in conn.query("select ename, sal from emp where deptno = :1", &[&10])? {
//!     let row = row?;
//!     println!("{} earns {}", row.get::<String>("ename")?, row.get::<f64>("sal")?);
//! }
//! # Ok(()) }
//! ```
pub mod admin;
pub mod aq;
pub mod auth;
pub mod connection;
pub mod describe;
pub mod direct;
pub mod error;
pub mod exec;
pub mod failover;
pub mod lob;
pub mod net;
pub mod notify;
pub mod pool;
pub mod rpc;
pub mod soda;
pub mod sql;
pub mod statement;
pub mod ttc;
pub mod txn;
pub mod types;

pub use connection::{AccessToken, Config, Connection, Privilege, Purity};
pub use error::{BatchError, DbError, Error, Result};
pub use failover::{Failover, FailoverEvent, FailoverMode};
pub use lob::Lob;
pub use rpc::ClientInfo;
pub use statement::{Bind, Column, Cursor, Dir, Executed, Params, Row, Rows, Scroll, Statement, ToBind};
pub use ttc::codec::{ByteOrder, Encoding, Layout, Representations};
pub use types::{FromValue, IntervalDS, IntervalYM, Json, Number, Object, ObjectType, Rowid, SqlType, Timestamp, TypeKind, Value, Xml, Zone};

/// Compiles the examples in the guide.
#[cfg(doctest)]
#[doc = include_str!("../docs/guide.md")]
struct Guide;
