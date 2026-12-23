//! `TIMING`, `SET TIMING` and the clock.
use crate::app::SqlPlus;
use crate::lexer::{Keyword, Words};
use crate::message::{sp2, Outcome};
use oraclient::Timestamp;
use std::time::{Duration, Instant};

/// The local date and time in a `strftime` format.
pub fn today(format: &str) -> String {
    chrono::Local::now().format(format).to_string()
}

/// A time, in the time zone of this computer.
pub fn local_time(time: &Timestamp) -> String {
    use chrono::TimeZone;
    let local = chrono::Local.timestamp_opt(time.unix_seconds(), 0).single();
    local.map_or_else(|| time.to_string(), |t| t.format("%a %b %d %Y %H:%M:%S %:z").to_string())
}

/// `Elapsed: HH:MM:SS.CC`
fn elapsed(d: Duration) -> String {
    let (seconds, hundredths) = (d.as_secs(), d.subsec_millis() / 10);
    format!("Elapsed: {:02}:{:02}:{:02}.{hundredths:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
}

struct Timer {
    name: String,
    start: Instant,
}

/// Running timers, the newest last.
#[derive(Default)]
pub struct Timers(Vec<Timer>);

impl SqlPlus {
    /// `TIMING [START [text] | SHOW | STOP]`
    pub fn timing(&mut self, args: &str) -> Outcome {
        let mut words = Words::new(args);
        let Some(w) = words.next()? else {
            self.out.message(&match self.timers.0.len() {
                0 => "no timing elements in use".into(),
                1 => "1 timing element in use".into(),
                n => format!("{n} timing elements in use"),
            });
            return Ok(());
        };
        let none = |verb: &str| sp2!(325, "no timing elements to {verb}");
        if w.is(Keyword("start", 0)) {
            let name = words.next()?.map_or_else(String::new, |w| w.text);
            self.timers.0.push(Timer { name, start: Instant::now() });
        } else if w.is(Keyword("show", 0)) {
            let i = self.timers.0.len().checked_sub(1).ok_or_else(|| none("show"))?;
            self.show_timer(i);
        } else if w.is(Keyword("stop", 0)) {
            let i = self.timers.0.len().checked_sub(1).ok_or_else(|| none("stop"))?;
            self.show_timer(i);
            self.timers.0.pop();
        } else {
            return Err(sp2!(158, "unknown TIMING option \"{}\"", w.text).into());
        }
        Ok(())
    }

    fn show_timer(&mut self, i: usize) {
        let timer = &self.timers.0[i];
        let name = if timer.name.is_empty() { String::new() } else { format!("timing for: {}\n", timer.name) };
        self.out.message(&(name + &elapsed(timer.start.elapsed())));
    }

    /// `CLEAR TIMING`
    pub fn clear_timers(&mut self) {
        while let Some(i) = self.timers.0.len().checked_sub(1) {
            self.show_timer(i);
            self.timers.0.pop();
        }
    }

    /// Shows how long a statement took, with `SET TIMING ON`.
    pub fn show_elapsed(&mut self, start: Instant) {
        if self.settings.timing {
            self.out.message(&elapsed(start.elapsed()));
        }
    }

    /// Keeps `_DATE` current.
    pub fn refresh_date(&mut self) {
        let date = match (&self.session, now()) {
            (Some(s), Some(now)) => s.nls.date_text(&now),
            _ => today("%d-%b-%y").to_uppercase(),
        };
        self.defines.set_text("_DATE", date);
    }
}

fn now() -> Option<Timestamp> {
    Timestamp::from_text(&today("%Y-%m-%d %H:%M:%S"), "YYYY-MM-DD HH24:MI:SS").ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elapsed_times() {
        assert_eq!(elapsed(Duration::from_millis(3_725_049)), "Elapsed: 01:02:05.04");
    }
}
