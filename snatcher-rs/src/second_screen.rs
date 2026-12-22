//! The dialogue log on a second screen, for Android devices that have one (SnatcherActivity.java puts it there). The
//! game's thread leaves the log's text here, and Android's own thread comes to fetch what it hasn't got yet.

use crate::textlog::TextLog;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};

/// What's connected.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Second {
    None,
    /// a TV or the like: it may be there to show the game
    External,
    /// part of the device
    BuiltIn,
}

static CONNECTED: AtomicU8 = AtomicU8::new(0);
/// the player's choice: 0 none yet, 1 off, 2 on; 3 until the game starts
static CHOSEN: AtomicU8 = AtomicU8::new(3);

pub fn connected() -> Second {
    match CONNECTED.load(Ordering::Relaxed) {
        0 => Second::None,
        1 => Second::External,
        _ => Second::BuiltIn,
    }
}

/// Whether the log goes there: as the player chose, and until then only on a screen of the device's own.
pub fn on(chosen: Option<bool>) -> bool {
    on_with(connected(), chosen)
}

fn on_with(second: Second, chosen: Option<bool>) -> bool {
    second != Second::None && chosen.unwrap_or(second == Second::BuiltIn)
}

/// Android's side says what's connected, and is told whether to show the log there.
pub fn report(kind: u8) -> bool {
    CONNECTED.store(kind, Ordering::Relaxed);
    match CHOSEN.load(Ordering::Relaxed) {
        0 => on(None),
        1 => on(Some(false)),
        2 => on(Some(true)),
        _ => false,
    }
}

/// The player's choice. It counts at once, even while the game's stopped.
pub fn choose(chosen: Option<bool>) {
    CHOSEN.store(chosen.map_or(0, |on| 1 + on as u8), Ordering::Relaxed);
}

/// The log as text. A page is its rows, each with its colour's digit first, and line breaks between.
#[derive(Default)]
struct Feed {
    pages: Vec<String>,
    /// the page still being printed
    current: String,
    /// how many of the log's pages have been looked at
    seen: usize,
}

static FEED: Mutex<Feed> = Mutex::new(Feed { pages: Vec::new(), current: String::new(), seen: 0 });

impl Feed {
    fn take(&mut self, log: &TextLog) {
        let new = log.added() - self.seen;
        self.seen = log.added();
        self.pages.extend(log.last_pages(new).map(page_text));
        self.current = log.current_page().map(page_text).unwrap_or_default();
    }

    /// How many pages there are, the one being printed, and those from number `from` on.
    fn since(&self, from: usize) -> Vec<String> {
        let mut v = vec![self.pages.len().to_string(), self.current.clone()];
        v.extend(self.pages.iter().skip(from).cloned());
        v
    }
}

fn page_text(page: &[crate::textlog::Line]) -> String {
    let mut lines: Vec<_> = page.iter().collect();
    lines.sort_by_key(|l| l.y);
    // the font is ASCII but for its last character
    lines.iter().map(|l| format!("{}{}", l.colour % 10, l.text().trim_end().replace('\u{7F}', "\u{A9}"))).collect::<Vec<_>>().join("\n")
}

/// Once a frame, from the game's thread. It's kept up without a second screen too, as one can come while the game's stopped.
pub fn update(log: &TextLog, chosen: Option<bool>) {
    if cfg!(target_os = "android") {
        choose(chosen);
        FEED.lock().unwrap().take(log);
    }
}

pub fn since(from: usize) -> Vec<String> {
    FEED.lock().unwrap().since(from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hw::TextEvent;

    fn say(log: &mut TextLog, rows: &[(u8, &str)]) {
        for (i, (colour, text)) in rows.iter().enumerate() {
            log.feed(TextEvent::Start(0));
            for (x, code) in text.bytes().enumerate() {
                log.feed(TextEvent::Glyph { code, x: x as u8, y: i as u8 * 9, colour: *colour });
            }
        }
    }

    #[test]
    fn pages_go_over_once_and_the_one_being_printed_as_it_grows() {
        let (mut log, mut feed) = (TextLog::default(), Feed::default());
        say(&mut log, &[(2, "ONE:"), (1, "First.\x7F ")]);
        feed.take(&log);
        assert_eq!(feed.since(0), ["0", "2ONE:\n1First.\u{A9}"]);
        log.feed(TextEvent::Clear);
        feed.take(&log);
        feed.take(&log);
        assert_eq!(feed.since(0), ["1", "", "2ONE:\n1First.\u{A9}"]);
        say(&mut log, &[(3, "Two")]);
        log.feed(TextEvent::Clear);
        // the same page again is left out of the log, and so here
        say(&mut log, &[(3, "Two")]);
        log.feed(TextEvent::Clear);
        feed.take(&log);
        assert_eq!(feed.since(1), ["2", "", "3Two"]);
        assert_eq!(feed.since(2), ["2", ""]);
        // a screen connected later gets what the log still has
        let mut late = Feed::default();
        late.take(&log);
        assert_eq!(late.since(0).len(), 4);
    }

    #[test]
    fn only_a_screen_of_the_devices_own_is_used_unasked() {
        use Second::*;
        for (second, chosen, want) in [(None, Option::None, false), (None, Some(true), false), (External, Option::None, false), (External, Some(true), true), (BuiltIn, Option::None, true), (BuiltIn, Some(false), false)] {
            assert_eq!(on_with(second, chosen), want, "{second:?} {chosen:?}");
        }
    }
}
