//! Decides what the chosen keys mean. Learns of any other key only that it was pressed, except while
//! the user records a new combination.
use crate::Code;
use serde::{Deserialize, Serialize};
use sona_texts::Texts;
use std::str::FromStr;
use std::time::{Duration, Instant};

/// A press this long means holding. Anything shorter would be too short to say something, because the
/// microphone needs a moment to open.
pub const HOLD: Duration = Duration::from_millis(500);

pub const CTRL_LEFT: u8 = 1;
pub const CTRL_RIGHT: u8 = 2;
pub const WIN_LEFT: u8 = 4;
pub const WIN_RIGHT: u8 = 8;
pub const SHIFT_LEFT: u8 = 16;
pub const SHIFT_RIGHT: u8 = 32;
/// Only the left key. Windows reports AltGr as Ctrl and right Alt, so typing @ would dictate.
pub const ALT: u8 = 64;
/// Never part of a combination, but tells AltGr + E from Ctrl + E.
pub const ALT_GR: u8 = 128;

/// Name in the configuration and accepted keys. The texts have a label for each name.
const NAMES: [(&str, u8); 10] = [
    ("ctrl", CTRL_LEFT | CTRL_RIGHT),
    ("left-ctrl", CTRL_LEFT),
    ("right-ctrl", CTRL_RIGHT),
    ("win", WIN_LEFT | WIN_RIGHT),
    ("left-win", WIN_LEFT),
    ("right-win", WIN_RIGHT),
    ("shift", SHIFT_LEFT | SHIFT_RIGHT),
    ("left-shift", SHIFT_LEFT),
    ("right-shift", SHIFT_RIGHT),
    ("alt", ALT),
];

const PAUSE: u16 = 0x13;
const SCROLL: u16 = 0x91;
const ESCAPE: u16 = 0x1B;

const SPECIAL: [(&str, u16); 5] = [
    ("space", 0x20),
    ("pause", PAUSE),
    ("scroll", SCROLL),
    ("insert", 0x2D),
    ("menu", 0x5D),
];

/// Name of a key that is not a modifier, from its virtual key code.
fn main_name(code: u16) -> Option<String> {
    if let Some((name, _)) = SPECIAL.iter().find(|(_, special)| *special == code) {
        return Some((*name).into());
    }
    match code {
        0x30..=0x39 | 0x41..=0x5A => {
            let c = char::from(code as u8);
            Some(c.to_ascii_lowercase().into())
        }
        0x70..=0x87 => Some(format!("f{}", code - 0x6F)),
        _ => None,
    }
}

/// Virtual key code of a key that is not a modifier.
fn main_key(name: &str) -> Option<u16> {
    (0..=0xFF).find(|code| main_name(*code).as_deref() == Some(name))
}

/// Keys that write text or a space. Alone or with Shift they must keep doing so.
fn types_text(code: u16) -> bool {
    code == 0x20 || (0x30..=0x5A).contains(&code)
}

/// The keys to press: modifiers, each as its accepted keys and its name, and at most one other key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Combination {
    modifiers: Vec<(u8, &'static str)>,
    main: Option<(u16, String)>,
}

impl Combination {
    /// Code of the key that is not a modifier.
    pub fn main(&self) -> Option<u16> {
        self.main.as_ref().map(|(code, _)| *code)
    }
    fn uses(&self, bits: u8) -> bool {
        self.modifiers.iter().any(|(keys, _)| keys & bits != 0)
    }
    fn complete(&self, held: u8) -> bool {
        self.modifiers.iter().all(|(keys, _)| keys & held != 0)
    }
    /// Complete and without further modifiers, which would make it another shortcut.
    fn exact(&self, held: u8) -> bool {
        let used = self.modifiers.iter().fold(0, |all, (keys, _)| all | keys);
        self.complete(held) && held & !used == 0
    }
    /// From the pressed keys. Together with others a modifier counts on both sides. Alone it keeps its
    /// side, so that the other one stays free.
    fn pressed(held: u8, main: Option<u16>) -> Result<Self, Code> {
        let alone = main.is_none() && held.count_ones() == 1;
        let modifiers = NAMES.iter().filter(|(_, keys)| {
            if alone {
                *keys == held
            } else {
                keys & held != 0 && (*keys == ALT || keys.count_ones() == 2)
            }
        });
        let main = match main {
            Some(code) => Some((code, main_name(code).ok_or("unknown")?)),
            None => None,
        };
        Self {
            modifiers: modifiers.map(|(name, keys)| (*keys, *name)).collect(),
            main,
        }
        .check()
    }
    fn check(self) -> Result<Self, Code> {
        let ctrl = self.uses(CTRL_LEFT | CTRL_RIGHT);
        let win = self.uses(WIN_LEFT | WIN_RIGHT);
        match self.main() {
            Some(code) if types_text(code) && !(ctrl || win || self.uses(ALT)) => {
                Err("needs-modifier")
            }
            Some(PAUSE | SCROLL) if ctrl => Err("break"),
            Some(0x4C) if win => Err("lock"),
            _ => Ok(self),
        }
    }
}

/// What holding and tapping do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Holding records until release, tapping until the next press.
    #[default]
    Both,
    /// Records only while the keys are held. A tap is dropped as a slip.
    Hold,
    /// Every press starts or stops, however long it lasts.
    Toggle,
}

impl Default for Combination {
    fn default() -> Self {
        Self {
            modifiers: vec![
                (CTRL_LEFT | CTRL_RIGHT, "ctrl"),
                (WIN_LEFT | WIN_RIGHT, "win"),
            ],
            main: None,
        }
    }
}

/// The error is a code for the window.
impl FromStr for Combination {
    type Err = Code;
    fn from_str(s: &str) -> Result<Self, Code> {
        let mut chosen = Self {
            modifiers: Vec::new(),
            main: None,
        };
        for part in s.split('+') {
            let part = part.trim().to_ascii_lowercase();
            if let Some((name, keys)) = NAMES.iter().find(|(name, _)| *name == part) {
                if chosen.uses(*keys) {
                    return Err("twice");
                }
                chosen.modifiers.push((*keys, *name));
            } else {
                let key = main_key(&part).ok_or("unknown")?;
                if chosen.main.replace((key, part)).is_some() {
                    return Err("too-many");
                }
            }
        }
        chosen.check()
    }
}

impl TryFrom<String> for Combination {
    type Error = Code;
    fn try_from(s: String) -> Result<Self, Code> {
        s.parse()
    }
}

impl From<Combination> for String {
    fn from(keys: Combination) -> Self {
        keys.names().collect::<Vec<_>>().join("+")
    }
}

impl Combination {
    fn names(&self) -> impl Iterator<Item = &str> {
        let main = self.main.iter().map(|(_, name)| name.as_str());
        self.modifiers.iter().map(|(_, name)| *name).chain(main)
    }
    pub fn label(&self, texts: &Texts) -> String {
        let label = |name: &str| {
            let key = format!("key.{name}");
            match texts.get(&key) {
                // Letters, digits and function keys are called the same everywhere.
                same if same == key => name.to_ascii_uppercase(),
                label => label.to_owned(),
            }
        };
        let labels: Vec<_> = self.names().map(label).collect();
        labels.join(" + ")
    }
}

/// Collects the keys the user presses for a new combination, until all of them are released.
#[derive(Default)]
pub struct Recorder {
    down: Vec<u16>,
    held: u8,
    main: Option<u16>,
    /// A second key that is not a modifier.
    extra: bool,
}

impl Recorder {
    /// Whether to keep the key from applications, and the result once there is one. `modifier` is the
    /// bit of the key, if it has one.
    pub fn event(
        &mut self,
        code: u16,
        modifier: Option<u8>,
        down: bool,
    ) -> (bool, Option<Result<Combination, Code>>) {
        if !down {
            // Pressed before the recording began, for example Enter on the button.
            let Some(at) = self.down.iter().position(|c| *c == code) else {
                return (false, None);
            };
            self.down.swap_remove(at);
            let result = self.down.is_empty().then(|| match self.extra {
                true => Err("too-many"),
                false => Combination::pressed(self.held, self.main),
            });
            return (true, result);
        }
        if code == ESCAPE {
            return (true, Some(Err("cancelled")));
        }
        if modifier == Some(ALT_GR) {
            return (true, Some(Err("alt-gr")));
        }
        if !self.down.contains(&code) {
            self.down.push(code);
        }
        match modifier {
            Some(bit) => self.held |= bit,
            None => self.extra |= self.main.replace(code).is_some_and(|old| old != code),
        }
        (true, None)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Modifier(u8),
    /// The key of the combination that is not a modifier.
    Main,
    Escape,
    Tab,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Start,
    /// The keys were only tapped, so the dictation continues without them.
    HandsFree,
    Stop,
    /// Insert the recognized text without waiting for the correction.
    Original,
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
    mode: Mode,
    held: u8,
    /// Set while the main key is down: whether the press was ours and is kept from applications.
    main: Option<bool>,
    pressed: Option<Instant>,
    listening: bool,
    escape: bool,
    tab: bool,
}

impl Hotkey {
    pub fn new(combination: Combination, mode: Mode) -> Self {
        Self {
            combination,
            mode,
            ..Self::default()
        }
    }

    /// Code of the key to report as `Key::Main`.
    pub fn main(&self) -> Option<u16> {
        self.combination.main()
    }

    /// `held` is what the system reports for the modifiers before this event. Key releases can get
    /// lost, for example on the lock screen. `active` stays true until the text is inserted,
    /// `correcting` only while the correction runs.
    pub fn event(
        &mut self,
        held: u8,
        key: Key,
        down: bool,
        now: Instant,
        active: bool,
        correcting: bool,
    ) -> Outcome {
        let key = match key {
            // Alt + Tab and the like keep working.
            Key::Tab if !(self.tab || down && correcting && held == 0) => Key::Other,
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
                    (false, true) if self.main().is_none() => {
                        out.mask_menu = true;
                        out.action = self.press(now, active);
                    }
                    (true, false) => out.action = self.release(now).or(out.action),
                    _ => {}
                }
            }
            Key::Main if down => {
                // Auto repeat keeps the first decision, even if the modifiers are gone by now.
                if self.main.is_none() {
                    let ours = self.combination.exact(held);
                    self.main = Some(ours);
                    if ours {
                        out.mask_menu = true;
                        out.action = self.press(now, active);
                    }
                }
                out.swallow = self.main == Some(true);
            }
            Key::Main => {
                out.swallow = self.main.take() == Some(true);
                if out.swallow {
                    out.action = self.release(now).or(out.action);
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
            // Swallowed until released, so that a held key does not reach the field after insertion.
            Key::Tab => {
                out.swallow = true;
                if down && !self.tab {
                    out.action = Some(Action::Original);
                }
                self.tab = down;
            }
            // A main key already tells the combination from a system shortcut.
            Key::Other if down && self.main().is_none() && self.pressed.take().is_some() => {
                out.action = self.drop_dictation();
            }
            Key::Other => {}
        }
        out
    }

    fn press(&mut self, now: Instant, active: bool) -> Option<Action> {
        if self.listening {
            self.listening = false;
            return Some(Action::Stop);
        }
        if active {
            return None;
        }
        self.listening = true;
        self.pressed = Some(now);
        Some(Action::Start)
    }

    fn release(&mut self, now: Instant) -> Option<Action> {
        let long = now - self.pressed.take()? >= HOLD;
        if !self.listening {
            return None;
        }
        match self.mode {
            Mode::Hold if !long => self.drop_dictation(),
            Mode::Both | Mode::Hold if long => {
                self.listening = false;
                Some(Action::Stop)
            }
            _ => Some(Action::HandsFree),
        }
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
        correcting: bool,
        zero: Instant,
    }

    impl Keys {
        fn new() -> Self {
            Self::with("ctrl+win")
        }
        fn with(combination: &str) -> Self {
            Self::in_mode(combination, Mode::Both)
        }
        fn in_mode(combination: &str, mode: Mode) -> Self {
            Self {
                hotkey: Hotkey::new(combination.parse().unwrap(), mode),
                held: 0,
                active: false,
                correcting: false,
                zero: Instant::now(),
            }
        }
        fn send(&mut self, key: Key, down: bool, ms: u64) -> Outcome {
            let now = self.zero + Duration::from_millis(ms);
            let out = self
                .hotkey
                .event(self.held, key, down, now, self.active, self.correcting);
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
            assert_eq!(k.act(second, false, 510), Some(Action::Stop));
            assert_eq!(k.act(first, false, 520), None);
        }
    }

    #[test]
    fn tapping_records_until_the_next_press() {
        let mut k = Keys::new();
        k.act(CTRL, true, 0);
        assert_eq!(k.act(WIN, true, 0), Some(Action::Start));
        assert_eq!(k.act(WIN, false, 499), Some(Action::HandsFree));
        assert_eq!(k.act(CTRL, false, 500), None);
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
        assert_eq!(k.act(WIN, false, 600), Some(Action::Stop));
        assert_eq!(k.act(WIN, true, 650), None);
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
        assert_eq!(k.act(right, false, 600), Some(Action::Stop));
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
    fn a_main_key_is_kept_from_applications_until_released() {
        let mut k = Keys::with("ctrl+space");
        assert_eq!(k.send(Key::Main, true, 0), Outcome::default());
        k.send(Key::Main, false, 10);
        assert_eq!(k.act(CTRL, true, 20), None);
        let start = k.send(Key::Main, true, 30);
        assert_eq!((start.action, start.swallow), (Some(Action::Start), true));
        assert!(start.mask_menu);
        assert_eq!(k.act(Key::Other, true, 100), None, "typing goes on");
        assert_eq!(k.act(CTRL, false, 600), Some(Action::Stop));
        let repeat = k.send(Key::Main, true, 610);
        assert_eq!((repeat.action, repeat.swallow), (None, true));
        let up = k.send(Key::Main, false, 620);
        assert_eq!((up.action, up.swallow), (None, true));
    }

    #[test]
    fn a_main_key_works_alone_but_not_with_further_modifiers() {
        let mut k = Keys::with("f9");
        k.act(CTRL, true, 0);
        assert_eq!(k.send(Key::Main, true, 10), Outcome::default());
        assert!(!k.send(Key::Main, false, 20).swallow);
        k.act(CTRL, false, 30);
        assert_eq!(k.act(Key::Main, true, 40), Some(Action::Start));
        assert_eq!(k.act(Key::Main, false, 90), Some(Action::HandsFree));
        assert_eq!(k.act(Key::Main, true, 2000), Some(Action::Stop));
    }

    #[test]
    fn alt_gr_is_not_ctrl_and_modifiers_alone_change_nothing() {
        let mut k = Keys::with("ctrl+e");
        let alt_gr = Key::Modifier(ALT_GR);
        k.act(CTRL, true, 0);
        k.act(alt_gr, true, 0);
        assert_eq!(k.send(Key::Main, true, 10), Outcome::default());
        k.act(Key::Main, false, 20);
        k.act(alt_gr, false, 30);
        assert_eq!(k.act(Key::Main, true, 40), Some(Action::Start));
        assert_eq!(k.act(Key::Main, false, 50), Some(Action::HandsFree));
        assert_eq!(k.act(CTRL, false, 60), None);
        assert_eq!(k.act(CTRL, true, 70), None);
        assert_eq!(k.act(CTRL, false, 900), None);
    }

    #[test]
    fn hold_mode_drops_a_tap() {
        let mut k = Keys::in_mode("f9", Mode::Hold);
        assert_eq!(k.act(Key::Main, true, 0), Some(Action::Start));
        assert_eq!(k.act(Key::Main, false, 100), Some(Action::Cancel));
        assert_eq!(k.act(Key::Main, true, 1000), Some(Action::Start));
        assert_eq!(k.act(Key::Main, false, 1500), Some(Action::Stop));
    }

    #[test]
    fn toggle_mode_ignores_how_long_a_press_lasts() {
        let mut k = Keys::in_mode("ctrl+win", Mode::Toggle);
        k.act(CTRL, true, 0);
        assert_eq!(k.act(WIN, true, 0), Some(Action::Start));
        assert_eq!(k.act(WIN, false, 900), Some(Action::HandsFree));
        assert_eq!(k.act(WIN, true, 3000), Some(Action::Stop));
        assert_eq!(k.act(WIN, false, 3900), None);
    }

    #[test]
    fn a_combination_is_recorded_until_all_keys_are_released() {
        /// Presses the keys in order and releases them in order.
        fn record(keys: &[(u16, Option<u8>)]) -> Result<String, Code> {
            let mut recorder = Recorder::default();
            for (code, bit) in keys {
                // Twice, because a held key repeats.
                for _ in 0..2 {
                    match recorder.event(*code, *bit, true) {
                        (true, None) => {}
                        (swallow, result) => {
                            assert!(swallow);
                            return result.unwrap().map(String::from);
                        }
                    }
                }
            }
            let (last, first) = keys.split_last().unwrap();
            for (code, bit) in first {
                assert_eq!(recorder.event(*code, *bit, false), (true, None));
            }
            let (swallow, result) = recorder.event(last.0, last.1, false);
            assert!(swallow);
            result.unwrap().map(String::from)
        }
        let ctrl = (0xA2, Some(CTRL_LEFT));
        let right = (0xA3, Some(CTRL_RIGHT));
        let win = (0x5B, Some(WIN_LEFT));
        let shift = (0xA0, Some(SHIFT_LEFT));
        let alt = (0xA4, Some(ALT));
        let key = |code: u16| (code, None);
        assert_eq!(record(&[win, ctrl]), Ok("ctrl+win".into()));
        assert_eq!(record(&[right]), Ok("right-ctrl".into()));
        assert_eq!(record(&[alt]), Ok("alt".into()));
        assert_eq!(record(&[right, key(0x20)]), Ok("ctrl+space".into()));
        assert_eq!(record(&[ctrl, shift, key(0x44)]), Ok("ctrl+shift+d".into()));
        assert_eq!(record(&[key(0x87)]), Ok("f24".into()));
        assert_eq!(record(&[shift, key(0x41)]), Err("needs-modifier"));
        assert_eq!(record(&[win, key(0x4C)]), Err("lock"));
        assert_eq!(record(&[ctrl, key(PAUSE)]), Err("break"));
        // Tab and 1 on the number pad.
        assert_eq!(record(&[ctrl, key(0x09)]), Err("unknown"));
        assert_eq!(record(&[ctrl, key(0x61)]), Err("unknown"));
        assert_eq!(record(&[ctrl, key(0x41), key(0x42)]), Err("too-many"));
        assert_eq!(record(&[ctrl, (0xA5, Some(ALT_GR))]), Err("alt-gr"));
        assert_eq!(record(&[ctrl, key(ESCAPE)]), Err("cancelled"));

        let mut recorder = Recorder::default();
        assert_eq!(recorder.event(0x0D, None, false), (false, None));
    }

    #[test]
    fn combinations_are_read_from_text() {
        let german = Texts::new(["de"]);
        let label = |s: &str| s.parse::<Combination>().map(|c| c.label(&german));
        assert_eq!("ctrl+win".parse(), Ok(Combination::default()));
        assert_eq!(label(" Win + ALT "), Ok("Win + Alt".into()));
        assert_eq!(label("right-ctrl"), Ok("Strg rechts".into()));
        assert_eq!(
            label("ctrl+shift+space"),
            Ok("Strg + Umschalt + Leertaste".into())
        );
        assert_eq!(label("win+y"), Ok("Win + Y".into()));
        assert_eq!(label("ctrl+f5"), Ok("Strg + F5".into()));
        let english = Texts::new(["en"]);
        let keys: Combination = "right-ctrl+space".parse().unwrap();
        assert_eq!(keys.label(&english), "Right Ctrl + Space");
        for (name, _) in NAMES {
            assert_ne!(english.get(&format!("key.{name}")), format!("key.{name}"));
        }
        for text in ["ctrl+win", "right-ctrl", "ctrl+shift+space", "alt+7", "f24"] {
            assert_eq!(String::from(text.parse::<Combination>().unwrap()), text);
        }
        let code = |s: &str| s.parse::<Combination>().unwrap().main();
        assert_eq!((code("f1"), code("F24")), (Some(0x70), Some(0x87)));
        assert_eq!((code("pause"), code("alt+7")), (Some(0x13), Some(0x37)));
        for wrong in [
            "",
            "ctrl+",
            "space",
            "shift+a",
            "f0",
            "f25",
            "f01",
            "ctrl+a+b",
            "ctrl+ä",
            "win+l",
            "ctrl+pause",
            "escape",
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

    #[test]
    fn tab_takes_the_original_only_during_the_correction() {
        let mut k = Keys::new();
        k.active = true;
        assert_eq!(k.send(Key::Tab, true, 0), Outcome::default());
        assert_eq!(k.send(Key::Tab, false, 10), Outcome::default());

        k.correcting = true;
        let first = k.send(Key::Tab, true, 20);
        assert_eq!(
            (first.action, first.swallow),
            (Some(Action::Original), true)
        );
        // Still held after the insertion.
        k.correcting = false;
        k.active = false;
        let repeat = k.send(Key::Tab, true, 500);
        assert_eq!((repeat.action, repeat.swallow), (None, true));
        assert!(k.send(Key::Tab, false, 510).swallow);
        assert!(!k.send(Key::Tab, true, 520).swallow);
    }

    #[test]
    fn tab_with_a_modifier_stays_a_system_shortcut() {
        let mut k = Keys::new();
        k.active = true;
        k.correcting = true;
        k.send(Key::Modifier(ALT), true, 0);
        assert_eq!(k.send(Key::Tab, true, 10), Outcome::default());
        assert_eq!(k.send(Key::Tab, false, 20), Outcome::default());
    }

    #[test]
    fn tab_during_a_held_combination_drops_the_dictation() {
        let mut k = Keys::new();
        k.act(CTRL, true, 0);
        assert_eq!(k.act(WIN, true, 0), Some(Action::Start));
        let tab = k.send(Key::Tab, true, 50);
        assert_eq!((tab.action, tab.swallow), (Some(Action::Cancel), false));
    }
}
