//! Fingers on a touchscreen as the mouse: a tap is a click, dragging points, and holding still, or a second finger, is
//! the right button. Three fingers bring up a menu (`touch_menu`).
//!
//! A tap clicks as the finger lifts, so that it can first turn into one of the others. While the blaster is being
//! aimed there's no waiting: the finger is the trigger from the moment it touches, so three fingers cost a shot there.

use std::time::{Duration, Instant};

pub const LEFT: u32 = 1;
pub const RIGHT: u32 = 2;
/// not a button: three fingers are down
pub const MENU: u32 = 4;
/// how long a finger stays still to be the right button
const HOLD: Duration = Duration::from_millis(500);
/// how long two fingers wait for a third before they're the right button
const THIRD: Duration = Duration::from_millis(120);

#[derive(Clone, Copy, PartialEq)]
enum State {
    /// one finger down, not yet known for what
    Waiting { since: Instant, at: (f64, f64) },
    /// it moved: it's pointing, and clicks where it lifts
    Pointing,
    /// the trigger while aiming
    Firing,
    /// two fingers down: the right button, unless a third comes
    Two { since: Instant },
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
            State::Spent => 0,
            _ if self.fingers.len() > 2 => {
                self.state = State::Spent;
                MENU
            }
            State::Right => 0,
            _ => {
                self.state = State::Two { since: now };
                0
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
        let click = match self.state {
            State::Waiting { .. } | State::Pointing if self.fingers.is_empty() => LEFT,
            State::Two { .. } => RIGHT,
            _ => 0,
        };
        self.state = State::Spent;
        click
    }

    /// The system took the touch away, or the window: nothing's down, and nothing was clicked.
    pub fn cancel(&mut self) {
        *self = Touch::default();
    }

    /// Called often, for the finger that's holding still, if `holds` says that means something here, and the two that may
    /// be three.
    pub fn tick(&mut self, now: Instant, holds: bool) -> u32 {
        match self.state {
            State::Waiting { since, .. } if holds && now.saturating_duration_since(since) >= HOLD => {
                self.state = State::Right;
                RIGHT
            }
            State::Two { since } if now.saturating_duration_since(since) >= THIRD => {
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
        assert_eq!(t.tick(now + HOLD * 3, true), 0);
        assert!(t.points(0));
        assert_eq!(t.up(0), LEFT);
    }

    #[test]
    fn holding_still_is_the_right_button_and_not_a_click() {
        let (mut t, now) = (Touch::default(), Instant::now());
        t.down(0, AT, false, now);
        t.moved(0, (105.0, 100.0), 20.0);
        assert_eq!(t.tick(now + HOLD / 2, true), 0);
        assert_eq!((t.tick(now + HOLD, true), t.held()), (RIGHT, RIGHT));
        assert_eq!(t.tick(now + HOLD * 2, true), 0);
        assert_eq!((t.up(0), t.held()), (0, 0));
        // where that means nothing it's still a tap, or a drag to come
        t.down(0, AT, false, now);
        assert_eq!((t.tick(now + HOLD, false), t.held()), (0, 0));
    }

    #[test]
    fn two_fingers_are_the_right_button_and_never_a_click() {
        for lift in [[0, 1], [1, 0]] {
            let (mut t, now) = (Touch::default(), Instant::now());
            assert_eq!(t.down(0, AT, false, now), 0);
            assert_eq!((t.down(1, AT, false, now), t.held()), (0, 0));
            assert_eq!((t.tick(now + THIRD, true), t.held()), (RIGHT, RIGHT));
            assert_eq!(t.tick(now + THIRD * 2, true), 0);
            assert_eq!((t.up(lift[0]), t.up(lift[1]), t.held()), (0, 0, 0));
            t.down(0, AT, false, now);
            assert_eq!(t.up(0), LEFT);
        }
    }

    #[test]
    fn a_quick_tap_of_two_fingers_is_the_right_button_as_the_first_lifts() {
        let (mut t, now) = (Touch::default(), Instant::now());
        t.down(0, AT, false, now);
        t.down(1, AT, false, now);
        assert_eq!((t.up(0), t.held(), t.up(1)), (RIGHT, 0, 0));
    }

    #[test]
    fn three_fingers_are_the_menu_and_neither_button() {
        for aiming in [false, true] {
            let (mut t, now) = (Touch::default(), Instant::now());
            assert_eq!(t.down(0, AT, aiming, now), if aiming { LEFT } else { 0 });
            assert_eq!(t.down(1, AT, aiming, now), 0);
            assert_eq!((t.down(2, AT, aiming, now), t.held()), (MENU, 0));
            assert_eq!((t.down(3, AT, aiming, now), t.tick(now + HOLD, true)), (0, 0));
            assert_eq!((t.up(1), t.up(3), t.up(0), t.up(2)), (0, 0, 0, 0));
        }
        // however slowly the third comes
        let (mut t, now) = (Touch::default(), Instant::now());
        t.down(0, AT, false, now);
        t.down(1, AT, false, now);
        t.tick(now + THIRD, true);
        assert_eq!((t.down(2, AT, false, now), t.held()), (MENU, 0));
    }

    #[test]
    fn aiming_fires_at_once_and_never_waits() {
        let (mut t, now) = (Touch::default(), Instant::now());
        assert_eq!((t.down(0, AT, true, now), t.held()), (LEFT, LEFT));
        assert_eq!((t.tick(now + HOLD, true), t.held()), (0, LEFT));
        assert_eq!((t.down(1, AT, true, now), t.held()), (0, 0));
        assert_eq!((t.tick(now + THIRD, true), t.held()), (RIGHT, RIGHT));
        assert_eq!((t.up(1), t.up(0), t.held()), (0, 0, 0));
    }

    #[test]
    fn a_cancelled_touch_does_nothing_and_leaves_nothing_behind() {
        let (mut t, now) = (Touch::default(), Instant::now());
        t.down(0, AT, false, now);
        t.cancel();
        assert_eq!((t.tick(now + HOLD, true), t.up(0), t.held()), (0, 0, 0));
        t.down(5, AT, false, now);
        assert_eq!(t.up(5), LEFT);
    }
}
