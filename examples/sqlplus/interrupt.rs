//! Ctrl+C: cancels the running statement, or ends the program when there is none.
use oraclient::Connection;
use std::sync::{Arc, Mutex, PoisonError};

/// The connection that is executing a statement, shared with the handler of Ctrl+C.
#[derive(Clone, Default)]
pub struct Interrupt {
    running: Arc<Mutex<Option<Connection>>>,
}

impl Interrupt {
    /// Handles Ctrl+C from now on.
    pub fn install(&self) {
        let running = Arc::clone(&self.running);
        // Without a handler Ctrl+C just ends the program.
        let _ = ctrlc::set_handler(move || {
            const INTERRUPTED: i32 = 130;
            match running.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
                // The statement fails with ORA-01013, which is shown like any other error.
                Some(connection) => drop(connection.interrupt()),
                None => std::process::exit(INTERRUPTED),
            }
        });
    }

    /// Makes Ctrl+C cancel what the connection does until the result is dropped.
    pub fn cancels(&self, connection: &Connection) -> Running {
        *self.running.lock().unwrap_or_else(PoisonError::into_inner) = Some(connection.clone());
        Running(self.clone())
    }
}

/// A statement is running.
pub struct Running(Interrupt);

impl Drop for Running {
    fn drop(&mut self) {
        *self.0.running.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}
