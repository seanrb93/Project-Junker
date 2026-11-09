//! Quick load: the latest save back with a key, as a player would bring it back: the game started again, the intro
//! skipped with Start, CONTINUE on the title menu, and the slot chosen on the Investigation File. The host restarts the
//! machine when `wants_reset` says so, then feeds the presses `step` gives, one pad state a frame, while it runs the game
//! as fast as it can with the sound off.

use crate::title_menu::TitleMenu;

const START: u16 = 0x80;
/// Frames between Starts while the intro plays: long enough that one can't land on the title menu as it comes up.
const START_GAP: u32 = 60;
/// Frames to wait for the Investigation File after choosing CONTINUE, or to leave it after choosing the slot, before
/// trying again.
const RETRY: u32 = 240;
/// Frames before giving up altogether.
const GIVE_UP: u32 = 20_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Reset,
    Intro,
    Title,
    File,
    Chosen,
}

/// What the host sees of the game this frame.
pub struct Seen<'a> {
    pub title: &'a TitleMenu,
    /// the Investigation File's cursor, while it's up
    pub file_cursor: Option<usize>,
    pub in_play: bool,
    /// the presses given before have all gone to the game
    pub idle: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// these pad states next, one a frame
    Press(Vec<u16>),
    Wait,
    /// the save is loaded and the game under way
    Done,
    Failed,
}

#[derive(Debug)]
pub struct QuickLoad {
    /// 0 to 3
    pub slot: usize,
    stage: Stage,
    frames: u32,
    since: u32,
}

impl QuickLoad {
    pub fn new(slot: usize) -> QuickLoad {
        QuickLoad { slot, stage: Stage::Reset, frames: 0, since: 0 }
    }

    /// The machine is to be started again now.
    pub fn wants_reset(&self) -> bool {
        self.stage == Stage::Reset
    }

    pub fn reset_done(&mut self) {
        self.stage = Stage::Intro;
        self.since = START_GAP / 2;
    }

    /// One frame: what to press next.
    pub fn step(&mut self, seen: &Seen) -> Step {
        self.frames += 1;
        self.since += 1;
        if self.frames > GIVE_UP {
            return Step::Failed;
        }
        let to = |q: &mut QuickLoad, stage: Stage| {
            q.stage = stage;
            q.since = 0;
        };
        match self.stage {
            Stage::Reset => Step::Wait,
            Stage::Intro if seen.file_cursor.is_some() => {
                to(self, Stage::File);
                Step::Wait
            }
            Stage::Intro if seen.title.active => {
                if !seen.idle {
                    return Step::Wait;
                }
                to(self, Stage::Title);
                // CONTINUE is the second line
                let mut p = seen.title.move_presses(1);
                p.extend([START, START, 0, 0]);
                Step::Press(p)
            }
            Stage::Intro => {
                if seen.idle && self.since >= START_GAP {
                    self.since = 0;
                    Step::Press(vec![START, START, 0, 0])
                } else {
                    Step::Wait
                }
            }
            Stage::Title => {
                if seen.file_cursor.is_some() {
                    to(self, Stage::File);
                } else if self.since > RETRY {
                    to(self, Stage::Intro);
                }
                Step::Wait
            }
            Stage::File => match seen.file_cursor {
                None => {
                    if self.since > RETRY {
                        to(self, Stage::Intro);
                    }
                    Step::Wait
                }
                Some(_) if !seen.idle => Step::Wait,
                Some(now) if now == self.slot => {
                    to(self, Stage::Chosen);
                    Step::Press(crate::save_screen::choose_presses())
                }
                // a step at a time, as loading skips the empty slots
                Some(now) => Step::Press(crate::save_screen::step_presses(now, self.slot)),
            },
            Stage::Chosen => {
                if seen.file_cursor.is_none() && seen.in_play {
                    Step::Done
                } else {
                    if seen.file_cursor.is_some() && self.since > RETRY {
                        to(self, Stage::File);
                    }
                    Step::Wait
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(title: &TitleMenu, file_cursor: Option<usize>, in_play: bool) -> Seen<'_> {
        Seen { title, file_cursor, in_play, idle: true }
    }

    #[test]
    fn it_skips_the_intro_then_finds_the_slot_and_chooses_it() {
        let title = TitleMenu::default();
        let mut q = QuickLoad::new(2);
        assert!(q.wants_reset());
        q.reset_done();
        // Start now and then through the intro, never sooner than the gap
        let presses: Vec<Step> = (0..START_GAP * 2).map(|_| q.step(&seen(&title, None, false))).collect();
        let starts = presses.iter().filter(|s| matches!(s, Step::Press(_))).count();
        assert_eq!(starts, 2);
        // the Investigation File up, the cursor elsewhere: a step towards the slot, then chosen there
        assert_eq!(q.step(&seen(&title, Some(0), false)), Step::Wait);
        assert_eq!(q.step(&seen(&title, Some(0), false)), Step::Press(crate::save_screen::step_presses(0, 2)));
        assert_eq!(q.step(&seen(&title, Some(2), false)), Step::Press(crate::save_screen::choose_presses()));
        assert_eq!(q.step(&seen(&title, Some(2), false)), Step::Wait);
        assert_eq!(q.step(&seen(&title, None, true)), Step::Done);
    }

    #[test]
    fn it_gives_up_in_the_end() {
        let title = TitleMenu::default();
        let mut q = QuickLoad::new(0);
        q.reset_done();
        let last = (0..=GIVE_UP).map(|_| q.step(&seen(&title, None, false))).last();
        assert_eq!(last, Some(Step::Failed));
    }
}
