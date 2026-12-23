//! Sona for the desktop. So far only for Windows: hotkey, microphone, overlay and insertion.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[cfg(not(windows))]
compile_error!("The desktop scaffold supports only Windows so far.");

mod audio;
mod hotkey;
mod platform;
mod provider;

use audio::{level, Microphone, Silence};
use hotkey::{Action, Combination, Mode};
use platform::{Inserted, Window, ACTIVE};
use serde::Serialize;
use sona_core::{Error, Phase, Session, Snapshot, Transcriber, FRAME_SAMPLES};
use std::str::FromStr;
use std::sync::{atomic::Ordering, Arc};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio::time::sleep;

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
enum State {
    Connecting,
    Recording,
    Finishing,
    Inserted,
    Clipboard,
    Error,
}

#[derive(Clone, Serialize)]
struct View<'a> {
    state: State,
    text: &'a str,
}

/// Frames of 20 ms per bar of the level meter.
const FRAMES_PER_BAR: usize = 3;

#[derive(Clone, Serialize)]
struct Bar {
    level: f32,
    voice: bool,
}

struct Overlay {
    app: AppHandle,
    window: Window,
}

impl Overlay {
    fn set(&self, state: State, text: &str) {
        if cfg!(debug_assertions) {
            eprintln!("{state:?}");
        }
        let _ = self.app.emit("overlay", View { state, text });
    }

    /// Red as soon as the microphone delivers. Until the provider is connected the audio is queued.
    fn show(&self, s: &Snapshot) {
        if matches!(s.phase, Phase::Connecting | Phase::Listening) {
            self.set(State::Recording, &preview(s));
        }
    }

    fn hide(&self) {
        self.window.hide();
        // Clears the words while hidden, so the next dictation does not start with them.
        self.set(State::Connecting, "");
    }
}

/// Names a failure for the overlay, which holds the texts. Never contains dictated words.
type Code = &'static str;

fn session_code(e: &Error) -> Code {
    eprintln!("{e}");
    match e {
        Error::NoSpeech | Error::EmptyAudio => "no-speech",
        Error::Unauthorized | Error::Rejected(401 | 403) => "login",
        Error::Rejected(429) => "quota",
        Error::ProfileBusy => "busy",
        Error::Storage => "storage",
        Error::Transport | Error::Timeout => "network",
        _ => "failed",
    }
}

fn microphone_code(e: &cpal::Error) -> Code {
    eprintln!("{e}");
    match e.kind() {
        cpal::ErrorKind::PermissionDenied => "microphone-denied",
        cpal::ErrorKind::DeviceNotAvailable => "microphone-missing",
        _ => "microphone",
    }
}

fn preview(s: &Snapshot) -> String {
    format!("{} {}", s.committed, s.pending).trim().to_owned()
}

/// Records until stop, or hands-free until nobody has spoken for a while. None if the dictation was
/// dropped.
async fn record(
    overlay: &Overlay,
    provider: Arc<dyn Transcriber>,
    actions: &mut UnboundedReceiver<Action>,
) -> Option<Result<String, Code>> {
    // The session queues the audio while the provider connects, so the first syllable is kept.
    let mut microphone = Microphone::open();
    let session = match Session::start(provider, provider::LANGUAGE) {
        Ok(session) => session,
        Err(e) => return Some(Err(session_code(&e))),
    };
    let mut updates = session.updates();
    let mut frames = 0;
    let mut loudest = 0.0_f32;
    let mut hands_free = false;
    let mut silence = Silence::default();
    let mut heard = String::new();
    loop {
        tokio::select! {
            action = actions.recv() => match action {
                Some(Action::Stop) => microphone.stop(),
                Some(Action::HandsFree) => hands_free = true,
                Some(Action::Start) => {}
                Some(Action::Cancel) | None => {
                    session.cancel().await;
                    return None;
                }
            },
            frame = microphone.next() => match frame {
                Some(Ok(frame)) => {
                    if let Err(e) = session.try_push(&frame) {
                        return Some(Err(session_code(&e)));
                    }
                    if frames == 0 {
                        overlay.show(&updates.latest());
                    }
                    frames += 1;
                    loudest = loudest.max(level(&frame));
                    if frames % FRAMES_PER_BAR == 0 {
                        let voice = silence.push(loudest, FRAMES_PER_BAR * FRAME_SAMPLES);
                        let _ = overlay.app.emit("level", Bar { level: loudest, voice });
                        loudest = 0.0;
                        if hands_free && silence.too_long() {
                            microphone.stop();
                        }
                    }
                }
                Some(Err(e)) => return Some(Err(microphone_code(&e))),
                None => break,
            },
            Some(s) = updates.next() => {
                let text = preview(&s);
                if text != heard {
                    heard = text;
                    silence.reset();
                }
                if frames > 0 {
                    overlay.show(&s);
                }
            }
        }
    }
    overlay.set(State::Finishing, &preview(&updates.latest()));
    let finish = session.finish();
    tokio::pin!(finish);
    loop {
        tokio::select! {
            result = &mut finish => return Some(result.map_err(|e| session_code(&e))),
            action = actions.recv() => if matches!(action, Some(Action::Cancel) | None) {
                return None;
            },
        }
    }
}

/// Waits for the next dictation. False once the app ends.
async fn started(actions: &mut UnboundedReceiver<Action>) -> bool {
    while let Some(action) = actions.recv().await {
        if action == Action::Start {
            return true;
        }
    }
    false
}

async fn run(
    overlay: Overlay,
    provider: Result<Arc<dyn Transcriber>, Code>,
    mut actions: UnboundedReceiver<Action>,
) {
    let mut again = false;
    while again || started(&mut actions).await {
        again = false;
        let target = Window::foreground();
        overlay.set(State::Connecting, "");
        overlay.window.show_near(target);
        let result = match &provider {
            Ok(provider) => record(&overlay, provider.clone(), &mut actions).await,
            Err(code) => Some(Err(*code)),
        };
        let Some(result) = result else {
            overlay.hide();
            ACTIVE.store(false, Ordering::SeqCst);
            continue;
        };
        let owner = overlay.window;
        let done = match result {
            Ok(text) => {
                let insert = move || platform::insert(&text, target, owner);
                tauri::async_runtime::spawn_blocking(insert)
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
                    .map_err(|e| {
                        eprintln!("{e}");
                        "failed"
                    })
            }
            Err(code) => Err(code),
        };
        ACTIVE.store(false, Ordering::SeqCst);
        let (state, text, visible) = match done {
            Ok(Inserted::Pasted) => (State::Inserted, "", 1200),
            Ok(Inserted::Clipboard) => (State::Clipboard, "", 3000),
            Err(code) => (State::Error, code, 4000),
        };
        overlay.set(state, text);
        // A new dictation does not wait for the message to disappear.
        again = tokio::select! {
            _ = sleep(Duration::from_millis(visible)) => false,
            start = started(&mut actions) => start,
        };
        overlay.hide();
    }
}

/// Reads a choice from the environment until the settings exist.
fn choice<T: Default + FromStr<Err = String>>(name: &str) -> Result<T, String> {
    match std::env::var(name) {
        Ok(text) => text.parse().map_err(|e| format!("{name}: {e}")),
        Err(std::env::VarError::NotPresent) => Ok(T::default()),
        Err(e) => Err(format!("{name}: {e}")),
    }
}

/// The keys and what they do.
fn hotkey_choice() -> Result<(Combination, Mode), String> {
    Ok((choice("SONA_HOTKEY")?, choice("SONA_HOTKEY_MODE")?))
}

fn main() {
    if !platform::first_instance() {
        eprintln!("Sona is already running.");
        return;
    }
    tauri::Builder::default()
        .setup(|app| {
            let window = app
                .get_webview_window("overlay")
                .ok_or("overlay window missing")?;
            window.set_ignore_cursor_events(true)?;
            let overlay = Window(window.hwnd()?.0 as isize);
            overlay.never_activate();

            // The default keys still react to a wrong choice, so that the overlay can name it.
            let ((combination, mode), valid) = match hotkey_choice() {
                Ok(chosen) => (chosen, true),
                Err(e) => {
                    eprintln!("{e}");
                    (Default::default(), false)
                }
            };
            let verb = if mode == Mode::Toggle {
                "drücken"
            } else {
                "halten"
            };
            let quit = MenuItem::with_id(app, "quit", "Sona beenden", true, None::<&str>)?;
            let mut tray = TrayIconBuilder::new()
                .tooltip(format!("Sona · {combination} {verb}"))
                .menu(&Menu::with_items(app, &[&quit])?)
                .on_menu_event(|app, event| {
                    if event.id() == "quit" {
                        app.exit(0)
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;

            let (sender, actions) = unbounded_channel();
            let overlay = Overlay {
                app: app.handle().clone(),
                window: overlay,
            };
            // The CLI signs in here until the settings exist. It creates only the last directory.
            let profiles = app.path().app_config_dir()?;
            std::fs::create_dir_all(&profiles)?;
            tauri::async_runtime::spawn(async move {
                // The hotkey works once the model is loaded.
                let provider = if valid {
                    tauri::async_runtime::spawn_blocking(move || provider::load(&profiles))
                        .await
                        .unwrap_or(Err("failed"))
                } else {
                    Err("hotkey")
                };
                if let Err(e) = platform::listen(combination, mode, sender) {
                    eprintln!("{e}");
                    overlay.app.exit(1);
                    return;
                }
                run(overlay, provider, actions).await;
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Sona could not start");
}
