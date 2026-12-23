//! Starting with the system. Only the system knows the state, because it can be changed there too.
use crate::Code;
use auto_launch::{AutoLaunch, AutoLaunchBuilder, Error, WindowsEnableMode};
use std::io::ErrorKind;

fn entry() -> auto_launch::Result<AutoLaunch> {
    let program = std::env::current_exe()?;
    AutoLaunchBuilder::new()
        .set_app_name("Sona")
        .set_app_path(&program.to_string_lossy())
        // The default would register Sona for every user when it runs as administrator.
        .set_windows_enable_mode(WindowsEnableMode::CurrentUser)
        .build()
}

fn code(e: Error) -> Code {
    eprintln!("autostart: {e}");
    "autostart"
}

pub fn enabled() -> Result<bool, Code> {
    entry().and_then(|entry| entry.is_enabled()).map_err(code)
}

pub fn set(on: bool) -> Result<(), Code> {
    let entry = entry().map_err(code)?;
    match if on { entry.enable() } else { entry.disable() } {
        // Already off.
        Err(Error::Io(e)) if !on && e.kind() == ErrorKind::NotFound => Ok(()),
        result => result.map_err(code),
    }
}
