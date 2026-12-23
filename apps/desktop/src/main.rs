//! Sona for the desktop. So far only for Windows: hotkey, microphone, overlay and insertion.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[cfg(not(windows))]
compile_error!("The desktop scaffold supports only Windows so far.");

mod accounts;
mod audio;
mod autostart;
mod desk;
mod hotkey;
mod platform;
mod provider;
mod settings;

use accounts::Accounts;
use audio::{level, Microphone, Silence};
use desk::{Desk, View as DeskView};
use hotkey::{Action, Mode};
use platform::{Inserted, Window, ACTIVE, CORRECTING};
use provider::Correcting;
use serde::Serialize;
use settings::{Corrector, General, Model, Service, Speech, Theme};
use sona_core::{Correction, Error, Outcome, Phase, Session, Snapshot, Transcriber, FRAME_SAMPLES};
use sona_texts::Texts;
use sona_vosk::Models;
use std::path::PathBuf;
use std::sync::{atomic::Ordering, Arc};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::plugin::TauriPlugin;
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, DeviceEventFilter, Emitter, Manager, WebviewWindow, WindowEvent};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio::time::sleep;

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
enum State {
    Connecting,
    Recording,
    Finishing,
    Correcting,
    Inserted,
    /// Inserted without the wanted correction.
    Original,
    Clipboard,
    Error,
}

#[derive(Clone, Serialize)]
struct View<'a> {
    state: State,
    text: &'a str,
    general: General,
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
        let general = self.general();
        let view = View {
            state,
            text,
            general,
        };
        let _ = self.app.emit("overlay", view);
    }

    fn general(&self) -> General {
        self.app.state::<Arc<Desk>>().general()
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

fn correction_code(e: &Error) -> Code {
    let code = session_code(e);
    match e {
        Error::Timeout => "timeout",
        Error::ModelUnavailable => "correction-model",
        _ => code,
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
    language: &str,
    actions: &mut UnboundedReceiver<Action>,
) -> Option<Result<String, Code>> {
    // The session queues the audio while the provider connects, so the first syllable is kept.
    let mut microphone = Microphone::open();
    let session = match Session::start(provider, language) {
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
                Some(Action::Start | Action::Original) => {}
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

/// The text to insert, and why it is not corrected although it should be.
type Text = (String, Option<Code>);

/// Waits for the correction or the user. None if the dictation was dropped.
async fn decide(correction: Correction, actions: &mut UnboundedReceiver<Action>) -> Option<Text> {
    let original = correction.original().to_owned();
    // Leaving drops the correction, which aborts the request and discards a late answer.
    let finish = correction.finish();
    tokio::pin!(finish);
    loop {
        tokio::select! {
            biased;
            action = actions.recv() => match action {
                Some(Action::Original) => return Some((original, None)),
                Some(Action::Cancel) | None => return None,
                Some(_) => {}
            },
            outcome = &mut finish => return Some(match outcome {
                Outcome::Unavailable { original, error } => (original, Some(correction_code(&error))),
                outcome => (outcome.text().to_owned(), None),
            }),
        }
    }
}

async fn correct(
    overlay: &Overlay,
    correcting: &Correcting,
    original: String,
    language: &str,
    target: Window,
    actions: &mut UnboundedReceiver<Action>,
) -> Option<Text> {
    let correction = Correction::start(Some(correcting.corrector.clone()), original, language);
    overlay.set(State::Correcting, &correcting.model);
    overlay.window.accept_clicks(true);
    CORRECTING.store(true, Ordering::SeqCst);
    let text = decide(correction, actions).await;
    CORRECTING.store(false, Ordering::SeqCst);
    overlay.window.accept_clicks(false);
    // The web view may take the focus on a click. Any other window was the user's choice.
    if Window::foreground() == overlay.window {
        target.activate();
    }
    text
}

#[tauri::command]
fn choose(original: bool) {
    platform::click(if original {
        Action::Original
    } else {
        Action::Cancel
    });
}

type Shared<'a> = tauri::State<'a, Arc<Desk>>;

#[tauri::command]
async fn view(desk: Shared<'_>) -> Result<DeskView, ()> {
    Ok(desk.view().await)
}

#[tauri::command]
async fn sign_in(desk: Shared<'_>, service: Service) -> Result<(), Code> {
    desk.sign_in(service).await
}

#[tauri::command]
fn enter_code(desk: Shared<'_>, code: String) {
    desk.enter(code);
}

#[tauri::command]
fn cancel_sign_in(desk: Shared<'_>) {
    desk.cancel();
}

#[tauri::command]
async fn sign_out(desk: Shared<'_>, service: Service) -> Result<Code, Code> {
    desk.sign_out(service).await
}

#[tauri::command]
async fn use_speech(desk: Shared<'_>, speech: Speech) -> Result<(), Code> {
    desk.use_speech(speech).await
}

#[tauri::command]
async fn use_vosk_model(desk: Shared<'_>, name: String) -> Result<(), Code> {
    desk.use_vosk_model(&name).await
}

#[tauri::command]
async fn download_model(desk: Shared<'_>, name: String) -> Result<(), Code> {
    desk.download_model(&name).await
}

#[tauri::command]
fn cancel_download(desk: Shared<'_>) {
    desk.cancel_download();
}

#[tauri::command]
async fn delete_model(desk: Shared<'_>, name: String) -> Result<(), Code> {
    desk.delete_model(&name)
}

#[tauri::command]
async fn use_correction(desk: Shared<'_>, on: bool) -> Result<(), Code> {
    desk.use_correction(on).await
}

#[tauri::command]
async fn use_corrector(desk: Shared<'_>, corrector: Corrector) -> Result<(), Code> {
    desk.use_corrector(corrector).await
}

#[tauri::command]
async fn models(desk: Shared<'_>) -> Result<Vec<Model>, Code> {
    desk.models().await
}

#[tauri::command]
async fn use_model(desk: Shared<'_>, model: Model) -> Result<(), Code> {
    desk.use_model(model).await
}

/// The supplied standard instruction, for the reset button.
#[tauri::command]
fn standard_text() -> &'static str {
    sona_core::correction_prompt("", provider::window_language())
}

#[tauri::command]
async fn use_style(desk: Shared<'_>, id: u32) -> Result<(), Code> {
    desk.use_style(id).await
}

#[tauri::command]
async fn save_style(
    desk: Shared<'_>,
    id: Option<u32>,
    name: String,
    text: String,
) -> Result<(), Code> {
    desk.save_style(id, &name, &text).await
}

#[tauri::command]
async fn delete_style(desk: Shared<'_>, id: u32) -> Result<(), Code> {
    desk.delete_style(id).await
}

/// The tray repeats what to press.
fn show_hotkey(app: &AppHandle, desk: &Desk) {
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(format!("Sona · {}", desk.hotkey())));
    }
}

#[tauri::command]
async fn record_hotkey(window: WebviewWindow, desk: Shared<'_>) -> Result<(), Code> {
    let own = window.hwnd().map_err(|_| "cancelled")?;
    desk.record_hotkey(Window(own.0 as isize)).await?;
    show_hotkey(window.app_handle(), &desk);
    Ok(())
}

#[tauri::command]
fn cancel_recording() {
    platform::cancel_recording();
}

#[tauri::command]
async fn use_hotkey_mode(app: AppHandle, desk: Shared<'_>, mode: Mode) -> Result<(), Code> {
    desk.use_hotkey_mode(mode)?;
    show_hotkey(&app, &desk);
    Ok(())
}

fn apply_theme(app: &AppHandle, theme: Theme) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_theme(match theme {
            Theme::System => None,
            Theme::Light => Some(tauri::Theme::Light),
            Theme::Dark => Some(tauri::Theme::Dark),
        });
    }
}

#[tauri::command]
async fn use_general(app: AppHandle, desk: Shared<'_>, general: General) -> Result<(), Code> {
    desk.use_general(general)?;
    apply_theme(&app, general.theme);
    Ok(())
}

#[tauri::command]
async fn autostart() -> Result<bool, Code> {
    autostart::enabled()
}

#[tauri::command]
async fn use_autostart(on: bool) -> Result<(), Code> {
    autostart::set(on)
}

#[tauri::command]
fn discard_last(desk: Shared<'_>) {
    desk.discard();
}

fn open_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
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

async fn run(overlay: Overlay, desk: Arc<Desk>, mut actions: UnboundedReceiver<Action>) {
    let mut again = false;
    while again || started(&mut actions).await {
        again = false;
        let providers = desk.providers();
        desk.changed();
        let target = Window::foreground();
        overlay.set(State::Connecting, "");
        overlay.window.show_near(target, overlay.general().position);
        let result = match &providers.transcriber {
            Ok(provider) => {
                record(
                    &overlay,
                    provider.clone(),
                    &providers.language,
                    &mut actions,
                )
                .await
            }
            Err(code) => Some(Err(*code)),
        };
        let result = match (result, &providers.correcting) {
            (Some(Ok(text)), Some(Ok(correcting))) => correct(
                &overlay,
                correcting,
                text,
                &providers.language,
                target,
                &mut actions,
            )
            .await
            .map(Ok),
            (Some(Ok(text)), Some(Err(code))) => Some(Ok((text, Some(*code)))),
            (result, _) => result.map(|text| text.map(|text| (text, None))),
        };
        let Some(result) = result else {
            overlay.hide();
            ACTIVE.store(false, Ordering::SeqCst);
            desk.changed();
            continue;
        };
        let owner = overlay.window;
        let done = match result {
            Ok((text, uncorrected)) => {
                desk.keep(&text);
                let insertion = overlay.general().insertion;
                let insert = move || platform::insert(&text, insertion, target, owner);
                tauri::async_runtime::spawn_blocking(insert)
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
                    .map_err(|e| {
                        eprintln!("{e}");
                        "failed"
                    })
                    .map(|inserted| (inserted, uncorrected))
            }
            Err(code) => Err(code),
        };
        ACTIVE.store(false, Ordering::SeqCst);
        desk.changed();
        let (state, text, visible) = match done {
            Ok((Inserted::Pasted, None)) => (State::Inserted, "", 1200),
            Ok((Inserted::Pasted, Some(code))) => (State::Original, code, 3000),
            Ok((Inserted::Clipboard, uncorrected)) => {
                (State::Clipboard, uncorrected.unwrap_or(""), 3000)
            }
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

/// Hands the texts to both pages before their own scripts run.
fn pages<R: tauri::Runtime>(texts: &Texts) -> TauriPlugin<R> {
    let (language, json) = (texts.language, texts.json);
    tauri::plugin::Builder::new("texts")
        .js_init_script(format!(
            "window.LANGUAGE = \"{language}\"; window.TEXTS = {json};"
        ))
        .build()
}

/// The app's configuration. In a debug build, `SONA_DEBUG_PORT` lets a test control the windows.
fn context() -> tauri::Context {
    let mut context = tauri::generate_context!();
    let port = cfg!(debug_assertions)
        .then(|| std::env::var("SONA_DEBUG_PORT").ok())
        .flatten()
        .and_then(|port| port.parse::<u16>().ok());
    if let Some(port) = port {
        // Replaces the defaults of wry, so they are repeated. Windows sharing a data directory need the same arguments.
        let arguments = format!("--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required --remote-debugging-port={port}");
        for window in &mut context.config_mut().app.windows {
            window.additional_browser_args = Some(arguments.clone());
        }
    }
    context
}

fn main() {
    if !platform::first_instance() {
        eprintln!("Sona is already running.");
        return;
    }
    let texts = Texts::new(platform::languages());
    tauri::Builder::default()
        .plugin(pages(&texts))
        // Raw input for the own window would keep the keys from the hotkey hook while it has the focus.
        .device_event_filter(DeviceEventFilter::Always)
        .invoke_handler(tauri::generate_handler![
            choose,
            view,
            sign_in,
            enter_code,
            cancel_sign_in,
            sign_out,
            use_speech,
            use_vosk_model,
            download_model,
            cancel_download,
            delete_model,
            use_correction,
            use_corrector,
            models,
            use_model,
            standard_text,
            use_style,
            save_style,
            delete_style,
            record_hotkey,
            cancel_recording,
            use_hotkey_mode,
            use_general,
            autostart,
            use_autostart,
            discard_last
        ])
        .on_window_event(|window, event| {
            // Sona keeps running in the tray.
            if let (WindowEvent::CloseRequested { api, .. }, "main") = (event, window.label()) {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .setup(move |app| {
            let window = app
                .get_webview_window("overlay")
                .ok_or("overlay window missing")?;
            window.set_ignore_cursor_events(true)?;
            let overlay = Window(window.hwnd()?.0 as isize);
            overlay.never_activate();

            let quit = MenuItem::with_id(app, "quit", texts.get("tray.quit"), true, None::<&str>)?;
            let open = MenuItem::with_id(app, "open", texts.get("tray.open"), true, None::<&str>)?;
            let mut tray = TrayIconBuilder::with_id("main")
                .menu(&Menu::with_items(app, &[&open, &quit])?)
                // Otherwise the menu would cover the first half of a double click.
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "open" => open_window(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    let left = MouseButton::Left;
                    if matches!(event, TrayIconEvent::DoubleClick { button, .. } if button == left)
                    {
                        open_window(tray.app_handle());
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
            // Holds one directory per account. The accounts create only that last directory.
            let profiles = app.path().app_config_dir()?;
            std::fs::create_dir_all(&profiles)?;
            // Tests use their own file.
            let file = std::env::var_os("SONA_SETTINGS")
                .map_or_else(|| profiles.join("settings.json"), PathBuf::from);
            let handle = app.handle().clone();
            let desk = Arc::new(Desk::new(
                Accounts::new(&profiles),
                // Too large for the roaming profile.
                Models::new(app.path().app_local_data_dir()?.join("models")),
                texts,
                file,
                move || {
                    let _ = handle.emit_to("main", "changed", ());
                },
            ));
            app.manage(desk.clone());
            desk.apply_hotkey();
            show_hotkey(app.handle(), &desk);
            apply_theme(app.handle(), desk.general().theme);
            // Until the providers are ready, the overlay says so.
            let loading = desk.clone();
            tauri::async_runtime::spawn(async move { loading.reload().await });
            tauri::async_runtime::spawn(async move {
                if let Err(e) = platform::listen(sender) {
                    eprintln!("{e}");
                    overlay.app.exit(1);
                    return;
                }
                run(overlay, desk, actions).await;
            });
            Ok(())
        })
        .run(context())
        .expect("Sona could not start");
}

#[cfg(test)]
mod tests {
    use super::*;
    use sona_mock::ScriptedCorrector;

    async fn outcome(corrector: ScriptedCorrector, pressed: &[Action]) -> Option<Text> {
        let (sender, mut actions) = unbounded_channel();
        for action in pressed {
            sender.send(*action).unwrap();
        }
        let corrector = Arc::new(corrector.reply("roh", "sauber"));
        decide(
            Correction::start(Some(corrector), "roh".into(), "de"),
            &mut actions,
        )
        .await
    }

    #[tokio::test]
    async fn inserts_the_correction() {
        let text = outcome(ScriptedCorrector::new(), &[]).await;
        assert_eq!(text, Some(("sauber".into(), None)));
    }

    #[tokio::test]
    async fn the_user_decides_before_the_answer() {
        let slow = || ScriptedCorrector::new().delay(Duration::from_secs(60));
        let original = outcome(slow(), &[Action::Stop, Action::Original]).await;
        assert_eq!(original, Some(("roh".into(), None)));
        assert_eq!(outcome(slow(), &[Action::Cancel]).await, None);
    }

    #[tokio::test]
    async fn a_failure_keeps_the_original_and_names_the_reason() {
        for (error, code) in [
            (Error::Unauthorized, "login"),
            (Error::Rejected(429), "quota"),
            (Error::Timeout, "timeout"),
            (Error::ModelUnavailable, "correction-model"),
        ] {
            let text = outcome(ScriptedCorrector::new().fail(error), &[]).await;
            assert_eq!(text, Some(("roh".into(), Some(code))));
        }
    }
}
