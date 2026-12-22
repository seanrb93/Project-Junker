//! Fingers on a touchscreen as the mouse: a tap is a click, dragging points, and holding still, or a second finger, is
//! the right button.
//!
//! A tap clicks as the finger lifts, so that it can first turn into one of the others. While the blaster is being
//! aimed there's no waiting: the finger is the trigger from the moment it touches.

use std::time::{Duration, Instant};

pub const LEFT: u32 = 1;
pub const RIGHT: u32 = 2;
/// how long a finger stays still to be the right button
const HOLD: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, PartialEq)]
enum State {
    /// one finger down, not yet known for what
    Waiting { since: Instant, at: (f64, f64) },
    /// it moved: it's pointing, and clicks where it lifts
    Pointing,
    /// the trigger while aiming
    Firing,
    Right,
    /// nothing more until every finger's up
    Spent,
}

/// Each event returns the buttons it newly pressed; `held` has those down now.
pub struct Touch {
    fingers: Vec<u64>,
    state: State,
}

impl Default for Touch {
    fn default() -> Touch {
        Touch { fingers: Vec::new(), state: State::Spent }
    }
}

impl Touch {
    pub fn down(&mut self, id: u64, at: (f64, f64), aiming: bool, now: Instant) -> u32 {
        self.fingers.retain(|&f| f != id);
        self.fingers.push(id);
        if self.fingers.len() == 1 {
            self.state = if aiming { State::Firing } else { State::Waiting { since: now, at } };
            return self.held();
        }
        match self.state {
            State::Right | State::Spent => 0,
            _ => {
                self.state = State::Right;
                RIGHT
            }
        }
    }

    /// `slop` is how far a finger may stray and still be holding still.
    pub fn moved(&mut self, id: u64, to: (f64, f64), slop: f64) {
        if let State::Waiting { at, .. } = self.state {
            if self.points(id) && (to.0 - at.0).hypot(to.1 - at.1) > slop {
                self.state = State::Pointing;
            }
        }
    }

    pub fn up(&mut self, id: u64) -> u32 {
        self.fingers.retain(|&f| f != id);
        let click = self.fingers.is_empty() && matches!(self.state, State::Waiting { .. } | State::Pointing);
        self.state = State::Spent;
        if click { LEFT } else { 0 }
    }

    /// The system took the touch away, or the window: nothing's down, and nothing was clicked.
    pub fn cancel(&mut self) {
        *self = Touch::default();
    }

    /// Called often, for the finger that's holding still.
    pub fn tick(&mut self, now: Instant) -> u32 {
        match self.state {
            State::Waiting { since, .. } if now.saturating_duration_since(since) >= HOLD => {
                self.state = State::Right;
                RIGHT
            }
            _ => 0,
        }
    }

    pub fn held(&self) -> u32 {
        match self.state {
            State::Firing => LEFT,
            State::Right => RIGHT,
            _ => 0,
        }
    }

    /// Whether this finger is the pointer: the first one down.
    pub fn points(&self, id: u64) -> bool {
        self.fingers.first() == Some(&id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: (f64, f64) = (100.0, 100.0);

    #[test]
    fn a_tap_clicks_as_it_lifts() {
        let mut t = Touch::default();
        assert_eq!((t.down(7, AT, false, Instant::now()), t.held()), (0, 0));
        assert_eq!((t.up(7), t.held()), (LEFT, 0));
        assert_eq!(t.up(7), 0);
    }

    #[test]
    fn a_drag_points_and_clicks_where_it_ends_however_long_it_takes() {
        let (mut t, now) = (Touch::default(), Instant::now());
        t.down(0, AT, false, now);
        t.moved(0, (140.0, 100.0), 20.0);
        assert_eq!(t.tick(now + HOLD * 3), 0);
        assert!(t.points(0));
        assert_eq!(t.up(0), LEFT);
    }

    #[test]
    fn holding_still_is_the_right_button_and_not_a_click() {
        let (mut t, now) = (Touch::default(), Instant::now());
        t.down(0, AT, false, now);
        t.moved(0, (105.0, 100.0), 20.0);
        assert_eq!(t.tick(now + HOLD / 2), 0);
        assert_eq!((t.tick(now + HOLD), t.held()), (RIGHT, RIGHT));
        assert_eq!(t.tick(now + HOLD * 2), 0);
        assert_eq!((t.up(0), t.held()), (0, 0));
    }

    #[test]
    fn two_fingers_are_the_right_button_and_never_a_click() {
        for lift in [[0, 1], [1, 0]] {
            let (mut t, now) = (Touch::default(), Instant::now());
            assert_eq!(t.down(0, AT, false, now), 0);
            assert_eq!((t.down(1, AT, false, now), t.held()), (RIGHT, RIGHT));
            assert_eq!(t.down(2, AT, false, now), 0);
            assert_eq!(t.up(2), 0);
            assert_eq!((t.up(lift[0]), t.up(lift[1]), t.held()), (0, 0, 0));
            t.down(0, AT, false, now);
            assert_eq!(t.up(0), LEFT);
        }
    }

    #[test]
    fn aiming_fires_at_once_and_never_waits() {
        let (mut t, now) = (Touch::default(), Instant::now());
        assert_eq!((t.down(0, AT, true, now), t.held()), (LEFT, LEFT));
        assert_eq!((t.tick(now + HOLD), t.held()), (0, LEFT));
        assert_eq!((t.down(1, AT, true, now), t.held()), (RIGHT, RIGHT));
        assert_eq!((t.up(1), t.up(0), t.held()), (0, 0, 0));
    }

    #[test]
    fn a_cancelled_touch_does_nothing_and_leaves_nothing_behind() {
        let (mut t, now) = (Touch::default(), Instant::now());
        t.down(0, AT, false, now);
        t.cancel();
        assert_eq!((t.tick(now + HOLD), t.up(0), t.held()), (0, 0, 0));
        t.down(5, AT, false, now);
        assert_eq!(t.up(5), LEFT);
    }
}
