//! Transparent application failover: reconnecting after the session was lost.
//!
//! Set [`Config::failover`](crate::Config::failover), or put
//! `(FAILOVER_MODE=(TYPE=select)(RETRIES=10)(DELAY=2))` into the `CONNECT_DATA` of the connect
//! descriptor. The next use of the connection then opens a new session. Session state such as
//! `ALTER SESSION` settings, temporary LOBs and package variables is gone; use the callback to
//! restore what is needed.
use crate::connection::Connection;
use crate::error::Error;
use crate::net::descriptor::Description;
use std::sync::Arc;
use std::time::Duration;

/// What to continue on the new session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FailoverMode {
    /// Only the session: open result sets fail with ORA-25401.
    #[default]
    Session,
    /// Also result sets: the query runs again and the rows already delivered are skipped, after
    /// checking that they are the same.
    Select,
}

/// Progress of a failover, reported to the callback.
#[derive(Debug)]
pub enum FailoverEvent<'a> {
    /// The session was found lost; reconnecting starts.
    Begin,
    /// An attempt failed.
    Retry { attempt: u32, error: &'a Error },
    /// The new session is ready. The connection may be used from the callback.
    End(&'a Connection),
    /// All attempts failed.
    Abort,
}

type Callback = Arc<dyn Fn(&FailoverEvent) + Send + Sync>;

/// Failover settings.
#[derive(Clone)]
pub struct Failover {
    pub mode: FailoverMode,
    /// Attempts after the first one.
    pub retries: u32,
    /// Pause between attempts.
    pub delay: Duration,
    pub(crate) callback: Option<Callback>,
}

impl Default for Failover {
    fn default() -> Failover {
        Failover { mode: FailoverMode::Session, retries: 5, delay: Duration::from_secs(1), callback: None }
    }
}

impl std::fmt::Debug for Failover {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Failover({:?}, {} retries, {:?})", self.mode, self.retries, self.delay)
    }
}

impl Failover {
    pub fn new(mode: FailoverMode) -> Failover {
        Failover { mode, ..Default::default() }
    }
    pub fn retries(mut self, n: u32, delay: Duration) -> Failover {
        self.retries = n;
        self.delay = delay;
        self
    }
    /// Called at every step, on the thread that uses the connection.
    pub fn callback(mut self, f: impl Fn(&FailoverEvent) + Send + Sync + 'static) -> Failover {
        self.callback = Some(Arc::new(f));
        self
    }
    pub(crate) fn report(&self, e: FailoverEvent) {
        if let Some(c) = &self.callback {
            c(&e);
        }
    }
    /// Reads `FAILOVER_MODE` from the connect data.
    pub(crate) fn from_description(d: &Description) -> Option<Failover> {
        let m = d.connect_data.child("FAILOVER_MODE")?;
        let mode = match m.get("TYPE")?.to_ascii_uppercase().as_str() {
            "SESSION" => FailoverMode::Session,
            "SELECT" => FailoverMode::Select,
            _ => return None,
        };
        let num = |k: &str| m.get(k).and_then(|v| v.parse::<u32>().ok());
        let d = Failover::default();
        Some(Failover { mode, retries: num("RETRIES").unwrap_or(d.retries), delay: num("DELAY").map_or(d.delay, |s| Duration::from_secs(s.into())), callback: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::descriptor::parse_descriptor;

    #[test]
    fn descriptor_settings() {
        let get = |m: &str| Failover::from_description(&parse_descriptor(&format!("(DESCRIPTION=(ADDRESS=(HOST=h))(CONNECT_DATA=(SID=x){m}))")).unwrap()[0]);
        let f = get("(FAILOVER_MODE=(TYPE=select)(METHOD=basic)(RETRIES=7)(DELAY=3))").unwrap();
        assert_eq!((f.mode, f.retries, f.delay), (FailoverMode::Select, 7, Duration::from_secs(3)));
        assert_eq!(get("(FAILOVER_MODE=(TYPE=session))").unwrap().mode, FailoverMode::Session);
        assert!(get("(FAILOVER_MODE=(TYPE=none))").is_none() && get("").is_none());
    }
}
