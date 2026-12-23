//! The faster settings of `SQLPLUS -F`, which `SET FEEDBACK ONLY` and `SET MARKUP CSV ON` choose for as long as they are
//! in force.
use super::Settings;

/// A setting that gets a faster value if it has the usual one.
struct Tuned {
    field: fn(&mut Settings) -> &mut u32,
    usual: u32,
    fast: u32,
    /// Belongs to the layout, which `SET FEEDBACK ONLY` leaves alone.
    is_layout: bool,
}

const TUNED: [Tuned; 5] = [
    Tuned { field: |s| &mut s.arraysize, usual: 15, fast: 100, is_layout: false },
    Tuned { field: |s| &mut s.row_prefetch, usual: 1, fast: 2, is_layout: false },
    Tuned { field: |s| &mut s.lob_prefetch, usual: 0, fast: 16384, is_layout: false },
    Tuned { field: |s| &mut s.statement_cache, usual: 0, fast: 20, is_layout: false },
    Tuned { field: |s| &mut s.page_size, usual: 14, fast: 50000, is_layout: true },
];

/// Which of the settings were changed for a while.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SpedUp([bool; TUNED.len()]);

/// Which settings to speed up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    WithoutLayout,
    All,
}

impl Settings {
    /// Chooses the faster values until [`Settings::slow_down`]. What the user has set stays.
    pub fn speed_up(&mut self, scope: Scope) {
        for (i, tuned) in TUNED.iter().enumerate() {
            let field = (tuned.field)(self);
            if *field == tuned.usual && !(tuned.is_layout && scope == Scope::WithoutLayout) {
                *field = tuned.fast;
                self.sped_up.0[i] = true;
            }
        }
    }

    /// Goes back to the usual values, except for what the user has set in the meantime.
    pub fn slow_down(&mut self) {
        let changed = std::mem::take(&mut self.sped_up).0;
        for (tuned, _) in TUNED.iter().zip(changed).filter(|(_, changed)| *changed) {
            let field = (tuned.field)(self);
            if *field == tuned.fast {
                *field = tuned.usual;
            }
        }
    }

    /// Chooses the faster values for good.
    pub fn stay_fast(&mut self) {
        self.speed_up(Scope::All);
        self.sped_up = SpedUp::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(s: &Settings) -> [u32; 5] {
        let mut s = s.clone();
        std::array::from_fn(|i| *(TUNED[i].field)(&mut s))
    }

    #[test]
    fn values_of_the_user_stay() {
        let mut s = Settings::default();
        s.speed_up(Scope::WithoutLayout);
        assert_eq!(values(&s), [100, 2, 16384, 20, 14]);
        s.arraysize = 50;
        s.slow_down();
        assert_eq!(values(&s), [50, 1, 0, 0, 14]);
        s.speed_up(Scope::All);
        assert_eq!(values(&s), [50, 2, 16384, 20, 50000]);
        s.slow_down();
        assert_eq!(values(&s), [50, 1, 0, 0, 14]);
        s.stay_fast();
        s.slow_down();
        assert_eq!(values(&s), [50, 2, 16384, 20, 50000]);
    }
}
