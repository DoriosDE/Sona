//! Sona for the desktop. So far a Windows scaffold: hotkey, overlay and insertion with a mock text.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[cfg(not(windows))]
compile_error!("The desktop scaffold supports only Windows so far.");

mod hotkey;
mod platform;

use hotkey::Action;
use platform::{Inserted, Window, ACTIVE};
use serde::Serialize;
use sona_core::{Phase, Session, Snapshot, FRAME_SAMPLES};
use sona_mock::Mock;
use std::sync::{atomic::Ordering, Arc};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio::time::{interval, sleep};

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
}

fn preview(s: &Snapshot) -> String {
    format!("{} {}", s.committed, s.pending).trim().to_owned()
}

/// Records until stop. None if the dictation was dropped.
async fn record(
    overlay: &Overlay,
    actions: &mut UnboundedReceiver<Action>,
) -> Option<sona_core::Result<String>> {
    let session = match Session::start(Arc::new(Mock::default()), "de") {
        Ok(session) => session,
        Err(e) => return Some(Err(e)),
    };
    let mut updates = session.updates();
    // Silence stands in for the microphone. The mock answers each frame with one word.
    let mut frames = interval(Duration::from_millis(200));
    loop {
        tokio::select! {
            action = actions.recv() => match action {
                Some(Action::Stop) => break,
                Some(Action::Start) => {}
                Some(Action::Cancel) | None => {
                    session.cancel().await;
                    return None;
                }
            },
            _ = frames.tick() => if let Err(e) = session.push(&[0; FRAME_SAMPLES]).await {
                return Some(Err(e));
            },
            Some(s) = updates.next() => if s.phase == Phase::Listening {
                overlay.set(State::Recording, &preview(&s));
            },
        }
    }
    overlay.set(State::Finishing, &preview(&updates.latest()));
    let finish = session.finish();
    tokio::pin!(finish);
    loop {
        tokio::select! {
            result = &mut finish => return Some(result),
            action = actions.recv() => if matches!(action, Some(Action::Cancel) | None) {
                return None;
            },
        }
    }
}

async fn run(overlay: Overlay, mut actions: UnboundedReceiver<Action>) {
    let mut next = None;
    loop {
        let action = match next.take() {
            Some(action) => action,
            None => match actions.recv().await {
                Some(action) => action,
                None => return,
            },
        };
        if action != Action::Start {
            continue;
        }
        let target = Window::foreground();
        overlay.set(State::Connecting, "");
        overlay.window.show_near(target);
        let Some(result) = record(&overlay, &mut actions).await else {
            overlay.window.hide();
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
            }
            Err(e) => Err(e.to_string()),
        };
        ACTIVE.store(false, Ordering::SeqCst);
        let (state, visible) = match done {
            Ok(Inserted::Pasted) => (State::Inserted, 900),
            Ok(Inserted::Clipboard) => (State::Clipboard, 4000),
            Err(e) => {
                eprintln!("{e}");
                (State::Error, 4000)
            }
        };
        overlay.set(state, "");
        // A new dictation does not wait for the message to disappear.
        tokio::select! {
            _ = sleep(Duration::from_millis(visible)) => {}
            action = actions.recv() => next = action,
        }
        overlay.window.hide();
    }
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

            let quit = MenuItem::with_id(app, "quit", "Sona beenden", true, None::<&str>)?;
            let mut tray = TrayIconBuilder::new()
                .tooltip("Sona · Strg + Win halten")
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
            platform::listen(sender)?;
            let overlay = Overlay {
                app: app.handle().clone(),
                window: overlay,
            };
            tauri::async_runtime::spawn(run(overlay, actions));
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Sona could not start");
}
