//! Windows: keyboard hook, foreground window, clipboard and paste.
use crate::hotkey::{self, Action, Combination, Hotkey, Key, Mode, Recorder};
use crate::settings::{Insertion, Position};
use crate::Code;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, OnceLock, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc::UnboundedSender, oneshot};
use windows_sys::Win32::Foundation::{
    GetLastError, GlobalFree, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows_sys::Win32::System::Ole::{
    CF_BITMAP, CF_ENHMETAFILE, CF_GDIOBJFIRST, CF_METAFILEPICT, CF_OWNERDISPLAY, CF_PALETTE,
    CF_PRIVATEFIRST, CF_UNICODETEXT,
};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Marks our own key events, so that the hook ignores them.
const OWN: usize = 0x534f_4e41;
/// Unassigned key. Pressing it keeps Windows from opening the start menu on release.
const MASK_KEY: u16 = 0xE8;

const MODIFIERS: [(u16, u8); 8] = [
    (VK_LCONTROL, hotkey::CTRL_LEFT),
    (VK_RCONTROL, hotkey::CTRL_RIGHT),
    (VK_LWIN, hotkey::WIN_LEFT),
    (VK_RWIN, hotkey::WIN_RIGHT),
    (VK_LSHIFT, hotkey::SHIFT_LEFT),
    (VK_RSHIFT, hotkey::SHIFT_RIGHT),
    (VK_LMENU, hotkey::ALT),
    (VK_RMENU, hotkey::ALT_GR),
];

/// Set by the hook on start and cleared by the app when a dictation is over.
pub static ACTIVE: AtomicBool = AtomicBool::new(false);
/// True while the user can choose between waiting for the correction and the original.
pub static CORRECTING: AtomicBool = AtomicBool::new(false);
static ACTIONS: OnceLock<UnboundedSender<Action>> = OnceLock::new();
static HOTKEY: LazyLock<Mutex<Hotkey>> = LazyLock::new(Mutex::default);
static RECORDING: Mutex<Option<Recording>> = Mutex::new(None);
/// Without a result by then, the keys belong to the applications again.
const RECORDING_LIMIT: Duration = Duration::from_secs(15);

/// The user chooses new keys in this window. In any other window the keys keep working.
struct Recording {
    recorder: Recorder,
    window: Window,
    done: oneshot::Sender<Result<Combination, Code>>,
}

/// Waits for the keys of a new combination. Meanwhile no key reaches an application.
pub async fn record(window: Window) -> Result<Combination, Code> {
    let (done, result) = oneshot::channel();
    *RECORDING.lock().unwrap_or_else(PoisonError::into_inner) = Some(Recording {
        recorder: Recorder::default(),
        window,
        done,
    });
    match tokio::time::timeout(RECORDING_LIMIT, result).await {
        Ok(result) => result.unwrap_or(Err("cancelled")),
        Err(_) => {
            cancel_recording();
            Err("timeout")
        }
    }
}

pub fn cancel_recording() {
    *RECORDING.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

/// Offers a key to the recording. None if there is none, otherwise whether to swallow the key.
fn record_key(vk: u16, modifier: Option<u8>, down: bool) -> Option<bool> {
    let mut recording = RECORDING.lock().unwrap_or_else(PoisonError::into_inner);
    if recording.as_ref()?.window != Window::foreground() {
        *recording = None;
        return None;
    }
    let (swallow, result) = recording.as_mut()?.recorder.event(vk, modifier, down);
    if let Some(result) = result {
        let _ = recording.take()?.done.send(result);
    }
    Some(swallow)
}

/// Applies at once.
pub fn use_hotkey(combination: Combination, mode: Mode) {
    *HOTKEY.lock().unwrap_or_else(PoisonError::into_inner) = Hotkey::new(combination, mode);
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// False if Sona already runs. A second hook would insert every dictation twice.
pub fn first_instance() -> bool {
    let name = wide("Local\\de.sona.desktop");
    // The handle stays open until the process ends.
    unsafe {
        !CreateMutexW(null(), 0, name.as_ptr()).is_null() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// Tags of the display languages, the preferred one first. Empty if Windows does not tell.
pub fn languages() -> Vec<String> {
    let (mut count, mut size) = (0, 0);
    let mut names = Vec::new();
    unsafe {
        // The first call only asks for the size.
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, null_mut(), &mut size) == 0 {
            return Vec::new();
        }
        names.resize(size as usize, 0u16);
        let names = names.as_mut_ptr();
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, names, &mut size) == 0 {
            return Vec::new();
        }
    }
    let names = names.split(|c| *c == 0).filter(|name| !name.is_empty());
    names.map(String::from_utf16_lossy).collect()
}

fn is_down(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(vk.into()) < 0 }
}

unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let event = &*(lparam as *const KBDLLHOOKSTRUCT);
        if event.dwExtraInfo != OWN {
            let vk = event.vkCode as u16;
            let down = matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let modifier = MODIFIERS.iter().find(|(code, _)| *code == vk);
            let modifier = modifier.map(|(_, bit)| *bit);
            match record_key(vk, modifier, down) {
                Some(true) => return 1,
                Some(false) => return CallNextHookEx(null_mut(), code, wparam, lparam),
                None => {}
            }
            let mut hotkey = HOTKEY.lock().unwrap_or_else(PoisonError::into_inner);
            let key = match modifier {
                Some(bit) => Key::Modifier(bit),
                None if vk == VK_ESCAPE => Key::Escape,
                None if vk == VK_TAB => Key::Tab,
                None if hotkey.main() == Some(vk) => Key::Main,
                None => Key::Other,
            };
            let held = MODIFIERS
                .iter()
                .filter(|(vk, _)| is_down(*vk))
                .fold(0, |h, (_, b)| h | b);
            let active = ACTIVE.load(Ordering::SeqCst);
            let correcting = CORRECTING.load(Ordering::SeqCst);
            let out = hotkey.event(held, key, down, Instant::now(), active, correcting);
            // Sending keys calls this hook again.
            drop(hotkey);
            if out.mask_menu {
                send_keys(&[(MASK_KEY, true), (MASK_KEY, false)]);
            }
            if let Some(action) = out.action {
                if action == Action::Start {
                    ACTIVE.store(true, Ordering::SeqCst);
                }
                if let Some(actions) = ACTIONS.get() {
                    let _ = actions.send(action);
                }
            }
            if out.swallow {
                return 1;
            }
        }
    }
    CallNextHookEx(null_mut(), code, wparam, lparam)
}

/// A button of the overlay. Counts only while the correction runs.
pub fn click(action: Action) {
    if CORRECTING.load(Ordering::SeqCst) {
        if let Some(actions) = ACTIONS.get() {
            let _ = actions.send(action);
        }
    }
}

/// Windows drops hooks that answer slowly, so the hook gets a thread of its own.
pub fn listen(actions: UnboundedSender<Action>) -> Result<(), String> {
    ACTIONS.set(actions).map_err(|_| "hook already installed")?;
    let (ready, installed) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), GetModuleHandleW(null()), 0);
        let error = GetLastError();
        let _ = ready.send(if hook.is_null() { Err(error) } else { Ok(()) });
        let mut msg = std::mem::zeroed();
        while !hook.is_null() && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {}
    });
    match installed.recv() {
        Ok(Ok(())) => Ok(()),
        Ok(Err(code)) => Err(format!("keyboard hook refused, Windows error {code}")),
        Err(_) => Err("keyboard hook thread ended".into()),
    }
}

fn send_keys(keys: &[(u16, bool)]) -> bool {
    let strokes: Vec<Stroke> = keys.iter().map(|&(vk, down)| (vk, 0, down)).collect();
    send(&strokes)
}

/// Virtual key, or 0 and a UTF-16 unit. Then whether it goes down.
type Stroke = (u16, u16, bool);

fn send(strokes: &[Stroke]) -> bool {
    let inputs: Vec<INPUT> = strokes
        .iter()
        .map(|&(vk, unit, down)| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: unit,
                    dwFlags: if vk == 0 { KEYEVENTF_UNICODE } else { 0 }
                        | if down { 0 } else { KEYEVENTF_KEYUP },
                    time: 0,
                    dwExtraInfo: OWN,
                },
            },
        })
        .collect();
    let count = inputs.len() as u32;
    unsafe { SendInput(count, inputs.as_ptr(), size_of::<INPUT>() as i32) == count }
}

/// A window handle as a number, because raw pointers cannot move between threads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window(pub isize);

impl Window {
    pub fn foreground() -> Self {
        Self(unsafe { GetForegroundWindow() } as isize)
    }
    fn hwnd(self) -> HWND {
        self.0 as HWND
    }

    /// The window can never take the focus, not even by a click.
    pub fn never_activate(self) {
        let style = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        unsafe {
            let old = GetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE);
            SetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE, old | style as isize);
        }
    }

    /// Lets the mouse reach the window, or pass through it to whatever lies below. Changes only this
    /// one style, because Tauri would rewrite all of them.
    pub fn accept_clicks(self, accept: bool) {
        unsafe {
            let old = GetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE);
            let through = WS_EX_TRANSPARENT as isize;
            let new = if accept {
                old & !through
            } else {
                old | through
            };
            SetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE, new);
        }
    }

    pub fn activate(self) {
        unsafe { SetForegroundWindow(self.hwnd()) };
    }

    /// Shows the window at the bottom or top centre of the screen that shows `target`.
    pub fn show_near(self, target: Window, position: Position) {
        const KEEP: u32 = SWP_NOACTIVATE | SWP_NOSIZE;
        unsafe {
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(
                MonitorFromWindow(target.hwnd(), MONITOR_DEFAULTTOPRIMARY),
                &mut info,
            );
            let area = info.rcWork;
            // The size can change with the scaling of the new screen, so place it a second time.
            for flags in [KEEP, KEEP | SWP_SHOWWINDOW] {
                let mut own: RECT = std::mem::zeroed();
                GetWindowRect(self.hwnd(), &mut own);
                let (width, height) = (own.right - own.left, own.bottom - own.top);
                let x = area.left + (area.right - area.left - width) / 2;
                let y = match position {
                    Position::Bottom => area.bottom - height - height / 4,
                    Position::Top => area.top + height / 4,
                };
                SetWindowPos(self.hwnd(), HWND_TOPMOST, x, y, 0, 0, flags);
            }
        }
    }

    pub fn hide(self) {
        unsafe { ShowWindow(self.hwnd(), SW_HIDE) };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inserted {
    Pasted,
    /// Pasting was unsafe or failed. The text waits in the clipboard.
    Clipboard,
}

/// The keys that write one character.
fn strokes(c: char) -> Vec<Stroke> {
    match c {
        '\r' => vec![],
        // Enter alone would send the message in a chat.
        '\n' => vec![
            (VK_SHIFT, 0, true),
            (VK_RETURN, 0, true),
            (VK_RETURN, 0, false),
            (VK_SHIFT, 0, false),
        ],
        // Tab would move to the next field.
        '\t' => strokes(' '),
        c => c
            .encode_utf16(&mut [0; 2])
            .iter()
            .flat_map(|&unit| [(0, unit, true), (0, unit, false)])
            .collect(),
    }
}

/// Stops as soon as another window comes to the front.
fn type_text(text: &str, target: Window) -> bool {
    let characters: Vec<_> = text.chars().map(strokes).collect();
    characters.chunks(16).all(|part| {
        let sent = Window::foreground() == target && send(&part.concat());
        // Leaves the program time to read, so that a change of the window is noticed early.
        sleep(Duration::from_millis(10));
        sent
    })
}

/// Brings the text into `target`. If that is unsafe or fails, it waits in the clipboard. Pasting
/// restores the clipboard and blocks for about half a second.
pub fn insert(
    text: &str,
    insertion: Insertion,
    target: Window,
    owner: Window,
) -> Result<Inserted, String> {
    // Held keys would turn Ctrl + V into another shortcut.
    let released = insertion == Insertion::Copy
        || wait(Duration::from_millis(1500), || {
            ![VK_CONTROL, VK_LWIN, VK_RWIN, VK_SHIFT, VK_MENU]
                .iter()
                .any(|vk| is_down(*vk))
        });
    let safe = || released && target.0 != 0 && Window::foreground() == target;
    if insertion == Insertion::Type && safe() && type_text(text, target) {
        return Ok(Inserted::Pasted);
    }
    let before = {
        let clipboard = Clipboard::open(owner)?;
        let before = clipboard.save();
        clipboard.replace(&[(CF_UNICODETEXT.into(), text_bytes(text))])?;
        before
    };
    let ours = unsafe { GetClipboardSequenceNumber() };
    let v = b'V' as u16;
    let ctrl = VK_CONTROL;
    let paste = insertion == Insertion::Paste && safe();
    if !paste || !send_keys(&[(ctrl, true), (v, true), (v, false), (ctrl, false)]) {
        return Ok(Inserted::Clipboard);
    }
    // Applications read the clipboard some time after the key press.
    sleep(Duration::from_millis(400));
    let clipboard = Clipboard::open(owner)?;
    if unsafe { GetClipboardSequenceNumber() } == ours {
        clipboard.replace(&before)?;
    }
    Ok(Inserted::Pasted)
}

fn wait(limit: Duration, done: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while !done() {
        if start.elapsed() > limit {
            return false;
        }
        sleep(Duration::from_millis(10));
    }
    true
}

fn text_bytes(text: &str) -> Vec<u8> {
    wide(text).into_iter().flat_map(u16::to_le_bytes).collect()
}

type Formats = Vec<(u32, Vec<u8>)>;
struct Clipboard;

impl Clipboard {
    fn open(owner: Window) -> Result<Self, String> {
        // Another application may hold the clipboard for a moment.
        wait(Duration::from_millis(500), || unsafe {
            OpenClipboard(owner.hwnd()) != 0
        })
        .then_some(Self)
        .ok_or_else(|| "clipboard is busy".into())
    }

    /// Everything that is plain memory. Windows derives bitmaps and metafiles from the other formats.
    fn save(&self) -> Formats {
        let mut formats = Vec::new();
        let mut format = 0;
        loop {
            format = unsafe { EnumClipboardFormats(format) };
            if format == 0 {
                return formats;
            }
            let handles = [
                CF_BITMAP,
                CF_PALETTE,
                CF_METAFILEPICT,
                CF_ENHMETAFILE,
                CF_OWNERDISPLAY,
            ];
            let owned = CF_PRIVATEFIRST.into()..=u32::from(CF_GDIOBJFIRST) + 0xFF;
            if handles.iter().any(|h| u32::from(*h) == format) || owned.contains(&format) {
                continue;
            }
            unsafe {
                let handle = GetClipboardData(format);
                let data = if handle.is_null() {
                    null_mut()
                } else {
                    GlobalLock(handle)
                };
                if !data.is_null() {
                    let bytes = std::slice::from_raw_parts(data.cast::<u8>(), GlobalSize(handle));
                    formats.push((format, bytes.to_vec()));
                    GlobalUnlock(handle);
                }
            }
        }
    }

    /// Also asks Windows to keep the content out of the clipboard history and the cloud.
    fn replace(&self, formats: &[(u32, Vec<u8>)]) -> Result<(), String> {
        if unsafe { EmptyClipboard() } == 0 {
            return Err("clipboard refused".into());
        }
        for (format, bytes) in formats {
            put(*format, bytes)?;
        }
        if !formats.is_empty() {
            for name in [
                "ExcludeClipboardContentFromMonitorProcessing",
                "CanIncludeInClipboardHistory",
                "CanUploadToCloudClipboard",
            ] {
                let format = unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) };
                if !formats.iter().any(|(known, _)| *known == format) {
                    put(format, &0u32.to_le_bytes())?;
                }
            }
        }
        Ok(())
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}

/// On success the memory belongs to Windows.
fn put(format: u32, bytes: &[u8]) -> Result<(), String> {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1));
        let data = if memory.is_null() {
            null_mut()
        } else {
            GlobalLock(memory)
        };
        if data.is_null() {
            return Err("out of memory for the clipboard".into());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), data.cast(), bytes.len());
        GlobalUnlock(memory);
        if SetClipboardData(format, memory).is_null() {
            GlobalFree(memory);
            return Err("clipboard refused".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_never_submits_or_leaves_the_field() {
        assert_eq!(strokes('ü'), [(0, 0xFC, true), (0, 0xFC, false)]);
        let emoji: Vec<u16> = strokes('😀').iter().map(|stroke| stroke.1).collect();
        assert_eq!(emoji, [0xD83D, 0xD83D, 0xDE00, 0xDE00]);
        let line = strokes('\n');
        assert_eq!(line.first(), Some(&(VK_SHIFT, 0, true)));
        assert_eq!(line.last(), Some(&(VK_SHIFT, 0, false)));
        assert!(strokes('\r').is_empty());
        assert_eq!(strokes('\t'), strokes(' '));
    }
}
