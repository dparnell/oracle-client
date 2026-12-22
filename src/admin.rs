//! Instance startup and shutdown.
use crate::connection::{Config, Connection, Privilege};
use crate::error::{DbError, Error, Result};
use crate::rpc::{msg, op};
use crate::ttc::codec::Read;

/// How the instance is started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Startup {
    #[default]
    Normal,
    /// Shuts a running instance down with ABORT first.
    Force,
    /// Admits only users with the RESTRICTED SESSION privilege.
    Restrict,
}

/// How far [`Config::startup`] brings the database up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum StartupLevel {
    Instance,
    Mount,
    #[default]
    Open,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shutdown {
    /// Waits for users to disconnect.
    Normal,
    /// Waits for transactions to end.
    Transactional,
    /// Waits for local transactions only.
    TransactionalLocal,
    /// Rolls transactions back and disconnects users.
    Immediate,
    /// Second step, after the database was closed and dismounted.
    Final,
    /// Kills the instance; recovery is needed at the next startup.
    Abort,
}

impl Connection {
    fn start_stop(&self, function: u8, mode: i64) -> Result<()> {
        let mut c = self.lock()?;
        let mut w = c.writer();
        w.sb4(mode as i32).ptr(true);
        let mut state = 0;
        let r = c.rpc(function, &w.buf, &mut |c, m| {
            if m == msg::PARAMETER {
                state = c.net.ub4()?;
            }
            Ok(m == msg::PARAMETER)
        });
        // The instance may go away before it can answer an abort.
        if !(function == op::SHUTDOWN && mode == 64 && matches!(r, Err(Error::Io(_) | Error::Net { .. }))) {
            r?.check()?;
        }
        if state == 3 { Err(Error::Usage("the server reported a startup/shutdown failure".into())) } else { Ok(()) }
    }

    /// Starts the instance (NOMOUNT) with the server's own parameter file. Needs a preliminary
    /// connection, see [`Config::startup`].
    pub fn startup_instance(&self, how: Startup) -> Result<()> {
        let mut c = self.lock()?;
        let b = c.builder(op::PFILE)?.out("spfpmsg").int("spfpbfl", 100).out("spfprtl").out("spfperc");
        c.call(op::PFILE, b, &mut |c, m| {
            if m == msg::PARAMETER {
                let n = c.net.ub2()? as usize;
                let text = c.net.bytes(n)?;
                if n > 1 {
                    c.warnings.push(DbError { code: 0, message: String::from_utf8_lossy(&text).trim_end_matches('\0').into(), ..Default::default() });
                }
                c.net.ub2()?;
                c.net.ub2()?;
            }
            Ok(m == msg::PARAMETER)
        })?
        .check()?;
        drop(c);
        self.start_stop(
            op::STARTUP,
            match how {
                Startup::Normal => 0,
                Startup::Force => 16,
                Startup::Restrict => 1,
            },
        )
    }

    /// Issues one shutdown step. [`Connection::shutdown_database`] performs the whole sequence.
    pub fn shutdown_instance(&self, how: Shutdown) -> Result<()> {
        self.start_stop(
            op::SHUTDOWN,
            match how {
                Shutdown::Normal => 4,
                Shutdown::Transactional => 128,
                Shutdown::TransactionalLocal => 256,
                Shutdown::Immediate => 2,
                Shutdown::Final => 8,
                Shutdown::Abort => 64,
            },
        )
    }

    /// Shuts the database down completely. Needs SYSDBA or SYSOPER.
    pub fn shutdown_database(&self, how: Shutdown) -> Result<()> {
        self.shutdown_instance(how)?;
        if matches!(how, Shutdown::Abort | Shutdown::Final) {
            return Ok(());
        }
        // ORA-01109/01507: not open, not mounted.
        for sql in ["ALTER DATABASE CLOSE NORMAL", "ALTER DATABASE DISMOUNT"] {
            match self.execute(sql, &()) {
                Err(e) if matches!(e.code(), Some(1109 | 1507)) => {}
                r => drop(r?),
            }
        }
        self.shutdown_instance(Shutdown::Final)
    }
}

impl Config {
    /// Starts an idle instance and optionally mounts and opens the database.
    ///
    /// The listener must know the service statically, since an idle instance does not register.
    pub fn startup(&self, how: Startup, level: StartupLevel) -> Result<()> {
        let mut c = self.clone();
        if !matches!(c.privilege, Privilege::Sysdba | Privilege::Sysoper | Privilege::Sysasm) {
            c.privilege = Privilege::Sysdba;
        }
        c.prelim = true;
        c.connect()?.startup_instance(how)?;
        if level > StartupLevel::Instance {
            c.prelim = false;
            let conn = c.connect()?;
            conn.execute("ALTER DATABASE MOUNT", &())?;
            if level == StartupLevel::Open {
                conn.execute("ALTER DATABASE OPEN", &())?;
            }
        }
        Ok(())
    }
}
