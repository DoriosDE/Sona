//! Decides what the held modifier combination means. Knows no other key codes and stores none.
use std::fmt;
use std::str::FromStr;
use std::time::{Duration, Instant};

pub const HOLD: Duration = Duration::from_millis(250);

pub const CTRL_LEFT: u8 = 1;
pub const CTRL_RIGHT: u8 = 2;
pub const WIN_LEFT: u8 = 4;
pub const WIN_RIGHT: u8 = 8;
pub const SHIFT_LEFT: u8 = 16;
pub const SHIFT_RIGHT: u8 = 32;
/// Only the left key. Windows reports AltGr as Ctrl and right Alt, so typing @ would dictate.
pub const ALT: u8 = 64;

/// Name in the configuration, accepted keys and label.
const NAMES: [(&str, u8, &str); 10] = [
    ("ctrl", CTRL_LEFT | CTRL_RIGHT, "Strg"),
    ("left-ctrl", CTRL_LEFT, "Strg links"),
    ("right-ctrl", CTRL_RIGHT, "Strg rechts"),
    ("win", WIN_LEFT | WIN_RIGHT, "Win"),
    ("left-win", WIN_LEFT, "Win links"),
    ("right-win", WIN_RIGHT, "Win rechts"),
    ("shift", SHIFT_LEFT | SHIFT_RIGHT, "Umschalt"),
    ("left-shift", SHIFT_LEFT, "Umschalt links"),
    ("right-shift", SHIFT_RIGHT, "Umschalt rechts"),
    ("alt", ALT, "Alt"),
];

/// The modifiers to hold, each as its accepted keys and its label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Combination(Vec<(u8, &'static str)>);

impl Combination {
    fn uses(&self, bit: u8) -> bool {
        self.0.iter().any(|(keys, _)| keys & bit != 0)
    }
    fn complete(&self, held: u8) -> bool {
        self.0.iter().all(|(keys, _)| keys & held != 0)
    }
}

impl Default for Combination {
    fn default() -> Self {
        Self(vec![
            (CTRL_LEFT | CTRL_RIGHT, "Strg"),
            (WIN_LEFT | WIN_RIGHT, "Win"),
        ])
    }
}

impl FromStr for Combination {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let mut chosen = Self(Vec::new());
        for part in s.split('+') {
            let part = part.trim().to_ascii_lowercase();
            let (_, keys, label) = NAMES
                .iter()
                .find(|(name, ..)| *name == part)
                .ok_or_else(|| format!("unknown key \"{part}\""))?;
            if chosen.uses(*keys) {
                return Err(format!("key \"{part}\" is given twice"));
            }
            chosen.0.push((*keys, *label));
        }
        Ok(chosen)
    }
}

impl fmt::Display for Combination {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let labels: Vec<_> = self.0.iter().map(|(_, label)| *label).collect();
        f.write_str(&labels.join(" + "))
    }
}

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
    combination: Combination,
    held: u8,
    pressed: Option<Instant>,
    listening: bool,
    escape: bool,
}

impl Hotkey {
    pub fn new(combination: Combination) -> Self {
        Self {
            combination,
            ..Self::default()
        }
    }

    /// `held` is what the system reports for the modifiers before this event. Key releases can get
    /// lost, for example on the lock screen. `active` stays true until the text is inserted.
    pub fn event(&mut self, held: u8, key: Key, down: bool, now: Instant, active: bool) -> Outcome {
        let key = match key {
            Key::Modifier(bit) if !self.combination.uses(bit) => Key::Other,
            key => key,
        };
        let mut out = Outcome::default();
        self.listening &= active;
        if self.pressed.is_some() && !self.combination.complete(held) {
            self.pressed = None;
            out.action = self.drop_dictation();
        }
        self.held = held;
        match key {
            Key::Modifier(bit) => {
                let before = self.combination.complete(self.held);
                self.held = if down {
                    self.held | bit
                } else {
                    self.held & !bit
                };
                match (before, self.combination.complete(self.held)) {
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
            Self::with("ctrl+win")
        }
        fn with(combination: &str) -> Self {
            Self {
                hotkey: Hotkey::new(combination.parse().unwrap()),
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
    fn a_single_key_works_only_on_its_side() {
        let right = Key::Modifier(CTRL_RIGHT);
        let mut k = Keys::with("right-ctrl");
        assert_eq!(k.act(CTRL, true, 0), None);
        assert_eq!(k.act(CTRL, false, 10), None);
        assert_eq!(k.act(right, true, 20), Some(Action::Start));
        assert_eq!(k.act(right, false, 400), Some(Action::Stop));
        k.active = false;
        assert_eq!(k.act(right, true, 1000), Some(Action::Start));
        assert_eq!(k.act(right, false, 1050), Some(Action::HandsFree));
        assert_eq!(k.act(right, true, 2000), Some(Action::Stop));
        k.act(right, false, 2050);
        k.active = false;
        assert_eq!(k.act(right, true, 3000), Some(Action::Start));
        assert_eq!(k.act(Key::Other, true, 3050), Some(Action::Cancel));
    }

    #[test]
    fn a_modifier_outside_the_combination_is_a_system_shortcut() {
        let mut k = Keys::new();
        k.act(CTRL, true, 0);
        k.act(WIN, true, 0);
        let shift = Key::Modifier(SHIFT_LEFT);
        assert_eq!(k.act(shift, true, 100), Some(Action::Cancel));
    }

    #[test]
    fn combinations_are_read_from_text() {
        let label = |s: &str| s.parse::<Combination>().map(|c| c.to_string());
        assert_eq!("ctrl+win".parse(), Ok(Combination::default()));
        assert_eq!(label(" Win + ALT "), Ok("Win + Alt".into()));
        assert_eq!(label("right-ctrl"), Ok("Strg rechts".into()));
        for wrong in [
            "",
            "ctrl+",
            "space",
            "right-alt",
            "ctrl+ctrl",
            "ctrl+left-ctrl",
        ] {
            assert!(label(wrong).is_err(), "{wrong}");
        }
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
