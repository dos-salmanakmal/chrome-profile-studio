// Starting: one copy at a time, and what a second start asks the first to do.
use crate::util::*;
use std::path::{Path, PathBuf};
use windows::core::w;
use windows::Win32::Foundation::{GetLastError, APPMODEL_ERROR_NO_PACKAGE, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject, INFINITE};
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Show,
    Tray, // a start with Windows: stay in the notification area
    Project(String),
    Quit,
}

const OPEN_PROJECT: &str = "open-project:";

pub fn request(arguments: impl IntoIterator<Item = String>) -> Request {
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        if argument.eq_ignore_ascii_case("--tray") {
            return Request::Tray;
        }
        if argument.eq_ignore_ascii_case("--open-project") {
            if let Some(id) = arguments.next() {
                return Request::Project(id);
            }
        }
    }
    Request::Show
}

fn line(app_root: &Path) -> PathBuf {
    app_root.join("request.txt")
}

fn signal() -> windows::core::Result<HANDLE> {
    unsafe { CreateEventW(None, false, false, w!("Local\\ChromeProfileStudio.Request")) }
}

// False when another copy is running already. The mark lasts as long as the
// app does.
pub fn first() -> bool {
    let made = unsafe { CreateMutexW(None, true, w!("Local\\ChromeProfileStudio.Single")) };
    let had = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    !(made.is_ok() && had)
}

pub fn send(app_root: &Path, request: &Request) {
    let words = match request {
        Request::Project(id) => format!("{OPEN_PROJECT}{id}"),
        _ => "show".into(),
    };
    let _ = std::fs::create_dir_all(app_root);
    let _ = std::fs::write(line(app_root), words);
    unsafe {
        // This start was a click, so it may bring windows forward; that right
        // is passed on to the running app.
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        if let Ok(signal) = signal() {
            let _ = SetEvent(signal);
        }
    }
}

pub fn listen(app_root: PathBuf, on_request: impl Fn(Request) + Send + 'static) {
    std::thread::spawn(move || {
        let Ok(signal) = signal() else { return };
        loop {
            unsafe { WaitForSingleObject(signal, INFINITE) };
            let words = std::fs::read_to_string(line(&app_root)).unwrap_or_default();
            let _ = std::fs::remove_file(line(&app_root));
            on_request(match words.trim().strip_prefix(OPEN_PROJECT) {
                Some(id) => Request::Project(id.into()),
                None => Request::Show,
            });
        }
    });
}

// Started by a Store-style app, Windows gives this one a private copy of its
// data folder: everything saved there is missing at the next normal start. So
// it starts itself again through Explorer. True when it did.
pub fn moved_out_of_package() -> bool {
    let mut length = 0;
    if unsafe { GetCurrentPackageFullName(&mut length, None) } == APPMODEL_ERROR_NO_PACKAGE {
        return false;
    }
    let Ok(exe) = std::env::current_exe().map_err(text) else { return false };
    std::process::Command::new("explorer.exe").arg(exe).spawn().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_a_start_asks_for() {
        let ask = |words: &str| request(words.split(' ').map(String::from));
        assert_eq!(ask("app.exe"), Request::Show);
        assert_eq!(ask("app.exe --TRAY"), Request::Tray);
        assert_eq!(ask("app.exe --open-project cleaning"), Request::Project("cleaning".into()));
        assert_eq!(ask("app.exe --open-project"), Request::Show);
    }
}
