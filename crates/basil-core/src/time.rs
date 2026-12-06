//! The fourth dimension. Scenes are always evaluated at a [`Timestamp`]. Entities carry a
//! [`Lifespan`] (for example a schedule activity's start and finish), and visibility is a
//! pure function of `(lifespan, t)`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A point in project time: seconds since the Unix epoch, UTC.
///
/// Seconds (not milliseconds) keep values far inside JavaScript's safe-integer range.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS,
)]
#[serde(transparent)]
#[ts(type = "number")]
pub struct Timestamp(pub i64);

impl Timestamp {
    pub const MIN: Timestamp = Timestamp(i64::MIN);
    pub const MAX: Timestamp = Timestamp(i64::MAX);

    pub const fn from_secs(secs: i64) -> Self {
        Timestamp(secs)
    }

    pub const fn secs(self) -> i64 {
        self.0
    }
}

/// The half-open interval `[start, end)` during which an entity exists.
/// `None` means unbounded on that side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
pub struct Lifespan {
    #[ts(optional = nullable)]
    pub start: Option<Timestamp>,
    #[ts(optional = nullable)]
    pub end: Option<Timestamp>,
}

impl Lifespan {
    /// Exists at all times.
    pub const ALWAYS: Lifespan = Lifespan {
        start: None,
        end: None,
    };

    pub const fn between(start: Timestamp, end: Timestamp) -> Self {
        Lifespan {
            start: Some(start),
            end: Some(end),
        }
    }

    pub const fn from(start: Timestamp) -> Self {
        Lifespan {
            start: Some(start),
            end: None,
        }
    }

    /// `start <= t < end`, with missing bounds treated as unbounded.
    #[inline]
    /// Removal, if any, comes after installation.
    pub fn is_valid(&self) -> bool {
        match (self.start, self.end) {
            (Some(s), Some(e)) => e > s,
            _ => true,
        }
    }

    pub fn contains(&self, t: Timestamp) -> bool {
        self.start.is_none_or(|s| t >= s) && self.end.is_none_or(|e| t < e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_open_interval() {
        let l = Lifespan::between(Timestamp(10), Timestamp(20));
        assert!(!l.contains(Timestamp(9)));
        assert!(l.contains(Timestamp(10)));
        assert!(l.contains(Timestamp(19)));
        assert!(!l.contains(Timestamp(20)));
    }

    #[test]
    fn unbounded_sides() {
        assert!(Lifespan::ALWAYS.contains(Timestamp::MIN));
        assert!(Lifespan::ALWAYS.contains(Timestamp::MAX));
        assert!(Lifespan::from(Timestamp(5)).contains(Timestamp::MAX));
        assert!(!Lifespan::from(Timestamp(5)).contains(Timestamp(4)));
    }
}
