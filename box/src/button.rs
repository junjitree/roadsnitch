//! Telling a short press of a button from a long one.

use std::time::{Duration, Instant};

const LONG: Duration = Duration::from_millis(600);
/// A press shorter than this is the contact bouncing.
const BOUNCE: Duration = Duration::from_millis(30);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Short,
    Long,
}

#[derive(Default)]
pub struct Button {
    since: Option<Instant>,
}

impl Button {
    /// Call often with whether the button is down. Reports a press on release.
    pub fn poll(&mut self, down: bool) -> Option<Press> {
        if down {
            self.since.get_or_insert_with(Instant::now);
            return None;
        }
        match self.since.take()?.elapsed() {
            held if held < BOUNCE => None,
            held if held < LONG => Some(Press::Short),
            _ => Some(Press::Long),
        }
    }
}
