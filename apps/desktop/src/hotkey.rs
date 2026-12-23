//! Decides what the held modifier combination means. Knows no other key codes and stores none.
use std::time::{Duration, Instant};

pub const HOLD: Duration = Duration::from_millis(250);

pub const CTRL_LEFT: u8 = 1;
pub const CTRL_RIGHT: u8 = 2;
pub const WIN_LEFT: u8 = 4;
pub const WIN_RIGHT: u8 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Modifier(u8),
    Escape,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Start,
    /// The keys were only tapped, so the dictation continues without them.
    HandsFree,
    Stop,
    /// Drops the dictation. Sent for Esc and when the keys turn out to be a system shortcut.
    Cancel,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub action: Option<Action>,
    /// The key must not reach the application.
    pub swallow: bool,
    /// The combination was just completed, so Windows must not open the start menu.
    pub mask_menu: bool,
}

#[derive(Default)]
pub struct Hotkey {
    held: u8,
    pressed: Option<Instant>,
    listening: bool,
    escape: bool,
}

fn complete(held: u8) -> bool {
    held & (CTRL_LEFT | CTRL_RIGHT) != 0 && held & (WIN_LEFT | WIN_RIGHT) != 0
}

impl Hotkey {
    /// `held` is what the system reports for the modifiers before this event. Key releases can get
    /// lost, for example on the lock screen. `active` stays true until the text is inserted.
    pub fn event(&mut self, held: u8, key: Key, down: bool, now: Instant, active: bool) -> Outcome {
        let mut out = Outcome::default();
        self.listening &= active;
        if self.pressed.is_some() && !complete(held) {
            self.pressed = None;
            out.action = self.drop_dictation();
        }
        self.held = held;
        match key {
            Key::Modifier(bit) => {
                let before = complete(self.held);
                self.held = if down {
                    self.held | bit
                } else {
                    self.held & !bit
                };
                match (before, complete(self.held)) {
                    (false, true) => {
                        out.mask_menu = true;
                        if self.listening {
                            self.listening = false;
                            out.action = Some(Action::Stop);
                        } else if !active {
                            self.listening = true;
                            self.pressed = Some(now);
                            out.action = Some(Action::Start);
                        }
                    }
                    (true, false) => {
                        // A short tap keeps listening until the next press.
                        let long = self.pressed.take().is_some_and(|at| now - at >= HOLD);
                        if long && self.listening {
                            self.listening = false;
                            out.action = Some(Action::Stop);
                        } else if self.listening {
                            out.action = Some(Action::HandsFree);
                        }
                    }
                    _ => {}
                }
            }
            Key::Escape if down && (active || self.escape) => {
                out.swallow = true;
                if !self.escape {
                    self.listening = false;
                    self.pressed = None;
                    out.action = Some(Action::Cancel);
                }
                self.escape = true;
            }
            Key::Escape => out.swallow = std::mem::take(&mut self.escape),
            Key::Other if down && self.pressed.take().is_some() => {
                out.action = self.drop_dictation();
            }
            Key::Other => {}
        }
        out
    }

    fn drop_dictation(&mut self) -> Option<Action> {
        std::mem::take(&mut self.listening).then_some(Action::Cancel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays events as (key, down, milliseconds) and tracks what the system would report as held.
    struct Keys {
        hotkey: Hotkey,
        held: u8,
        active: bool,
        zero: Instant,
    }

    impl Keys {
        fn new() -> Self {
            Self {
                hotkey: Hotkey::default(),
                held: 0,
                active: false,
                zero: Instant::now(),
            }
        }
        fn send(&mut self, key: Key, down: bool, ms: u64) -> Outcome {
            let now = self.zero + Duration::from_millis(ms);
            let out = self.hotkey.event(self.held, key, down, now, self.active);
            if let Key::Modifier(bit) = key {
                self.held = if down {
                    self.held | bit
                } else {
                    self.held & !bit
                };
            }
            match out.action {
                Some(Action::Start) => self.active = true,
                Some(Action::Cancel) => self.active = false,
                _ => {}
            }
            out
        }
        fn act(&mut self, key: Key, down: bool, ms: u64) -> Option<Action> {
            self.send(key, down, ms).action
        }
    }

    const CTRL: Key = Key::Modifier(CTRL_LEFT);
    const WIN: Key = Key::Modifier(WIN_LEFT);

    #[test]
    fn holding_records_until_release() {
        for (first, second) in [(CTRL, WIN), (WIN, CTRL)] {
            let mut k = Keys::new();
            assert_eq!(k.act(first, true, 0), None);
            let start = k.send(second, true, 10);
            assert_eq!((start.action, start.mask_menu), (Some(Action::Start), true));
            assert_eq!(k.act(second, true, 200), None, "auto repeat");
            assert_eq!(k.act(second, false, 260), Some(Action::Stop));
            assert_eq!(k.act(first, false, 270), None);
        }
    }

    #[test]
    fn tapping_records_until_the_next_press() {
        let mut k = Keys::new();
        k.act(CTRL, true, 0);
        assert_eq!(k.act(WIN, true, 0), Some(Action::Start));
        assert_eq!(k.act(WIN, false, 249), Some(Action::HandsFree));
        assert_eq!(k.act(CTRL, false, 250), None);
        assert_eq!(
            k.act(Key::Other, true, 900),
            None,
            "typing does not stop a tapped dictation"
        );
        k.act(CTRL, true, 2000);
        assert_eq!(k.act(WIN, true, 2000), Some(Action::Stop));
        assert_eq!(k.act(WIN, false, 2900), None);
    }

    #[test]
    fn a_system_shortcut_drops_the_dictation_and_stays_usable() {
        let mut k = Keys::new();
        k.act(CTRL, true, 0);
        k.act(WIN, true, 0);
        let out = k.send(Key::Other, true, 100);
        assert_eq!((out.action, out.swallow), (Some(Action::Cancel), false));
        assert_eq!(k.act(WIN, false, 900), None);
    }

    #[test]
    fn escape_is_swallowed_only_during_a_dictation() {
        let mut k = Keys::new();
        assert_eq!(k.send(Key::Escape, true, 0), Outcome::default());
        k.send(Key::Escape, false, 1);
        k.act(CTRL, true, 10);
        k.act(WIN, true, 10);
        k.act(WIN, false, 20);
        k.act(CTRL, false, 20);
        let out = k.send(Key::Escape, true, 500);
        assert_eq!((out.action, out.swallow), (Some(Action::Cancel), true));
        let repeat = k.send(Key::Escape, true, 530);
        assert_eq!((repeat.action, repeat.swallow), (None, true));
        assert!(k.send(Key::Escape, false, 540).swallow);
        assert!(!k.send(Key::Escape, true, 600).swallow);
    }

    #[test]
    fn a_press_while_finishing_is_ignored() {
        let mut k = Keys::new();
        k.act(CTRL, true, 0);
        k.act(WIN, true, 0);
        assert_eq!(k.act(WIN, false, 300), Some(Action::Stop));
        assert_eq!(k.act(WIN, true, 350), None);
        assert_eq!(k.act(WIN, false, 900), None);
        k.active = false;
        assert_eq!(k.act(WIN, true, 1000), Some(Action::Start));
    }

    #[test]
    fn lost_key_releases_drop_the_dictation() {
        let mut k = Keys::new();
        k.act(CTRL, true, 0);
        k.act(WIN, true, 0);
        k.held = 0;
        assert_eq!(k.act(Key::Other, true, 5000), Some(Action::Cancel));
    }

    #[test]
    fn a_failed_dictation_does_not_block_the_next_one() {
        let mut k = Keys::new();
        k.act(CTRL, true, 0);
        k.act(WIN, true, 0);
        k.act(WIN, false, 50);
        k.active = false;
        assert_eq!(k.act(WIN, true, 1000), Some(Action::Start));
    }
}
