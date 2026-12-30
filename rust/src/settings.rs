// The app's settings, one to a line, and whether it starts with Windows.
use crate::jsn::Obj;
use crate::util::*;
use serde_json::{json, Value};
use std::path::Path;
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub chrome: String,
    provider: String, // from a retired window, kept as it was found
    pub shortcuts: bool,
    pub store_url: String,
    pub extension: bool,
    pub start_with_windows: bool,
    pub tray_hint_shown: bool,
    pub leave_docs: bool, // Google Docs' offline pictures, out of backups
}

impl Settings {
    pub fn load(file: &Path) -> Settings {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        let lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
        let line = |at: usize| lines.get(at).copied();
        Settings {
            chrome: line(0).filter(|p| Path::new(p).is_file()).map(String::from).unwrap_or_else(crate::data::find_chrome),
            provider: line(1).unwrap_or("Browsec").into(),
            shortcuts: line(2).is_none_or(|v| v == "1"),
            store_url: line(3).unwrap_or("").into(),
            extension: line(4) == Some("1"),
            start_with_windows: line(5) != Some("0"),
            tray_hint_shown: line(6) == Some("1"),
            leave_docs: line(7) != Some("0"),
        }
    }

    // What goes along to another PC: not where Chrome is, which differs.
    pub fn to_carry(&self) -> Value {
        json!({
            "shortcuts": self.shortcuts, "storeUrl": self.store_url, "extension": self.extension,
            "startWithWindows": self.start_with_windows, "leaveDocs": self.leave_docs,
        })
    }

    pub fn take_over(&mut self, from: &Obj) {
        let flag = |name: &str, now: bool| from.get(name).and_then(Value::as_bool).unwrap_or(now);
        self.shortcuts = flag("shortcuts", self.shortcuts);
        self.store_url = crate::jsn::str_or(from, "storeUrl", &self.store_url);
        self.extension = flag("extension", self.extension);
        self.start_with_windows = flag("startWithWindows", self.start_with_windows);
        self.leave_docs = flag("leaveDocs", self.leave_docs);
    }

    pub fn save(&self, file: &Path) -> Res<()> {
        let flag = |on: bool| if on { "1" } else { "0" };
        let lines = [
            self.chrome.as_str(),
            &self.provider,
            flag(self.shortcuts),
            &self.store_url,
            flag(self.extension),
            flag(self.start_with_windows),
            flag(self.tray_hint_shown),
            flag(self.leave_docs),
        ];
        write_whole(file, (lines.join("\r\n") + "\r\n").as_bytes())
    }
}

// A value under the person's own Run key, nothing else.
pub fn start_with_windows(on: bool) -> Res<()> {
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let name = w!("Chrome Profile Studio");
    if on {
        let exe = std::env::current_exe().map_err(text)?;
        let line = HSTRING::from(format!("\"{}\" --tray", exe.display()));
        let bytes = (line.len() as u32 + 1) * 2;
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_SZ.0, Some(line.as_ptr().cast()), bytes) }
            .ok()
            .map_err(text)
    } else {
        match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name) } {
            ERROR_FILE_NOT_FOUND => Ok(()),
            other => other.ok().map_err(text),
        }
    }
}

fn read(key: &str, name: &str) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut size = std::mem::size_of_val(&buffer) as u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            &HSTRING::from(name),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    }
    .ok()
    .ok()?;
    Some(String::from_utf16_lossy(&buffer[..(size as usize / 2).saturating_sub(1)]))
}

// An early version forced an extension on Chrome with a policy. Takes that
// one rule back out, and only if it still says what this app wrote.
pub fn remove_policy() -> bool {
    const POLICY: &str = "Software\\Policies\\Google\\Chrome\\ExtensionInstallForcelist";
    const STATE: &str = "Software\\ChromeProfileStudio\\Settings";
    let ours = read(STATE, "ExtensionId").filter(|v| !v.is_empty()).zip(read(STATE, "PolicyValueName").filter(|v| !v.is_empty()));
    let drop = |key: &str, name: &str| unsafe {
        RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name)).is_ok()
    };
    let removed = ours.is_some_and(|(id, name)| {
        let written = format!("{id};https://clients2.google.com/service/update2/crx");
        read(POLICY, &name).is_some_and(|v| v.eq_ignore_ascii_case(&written)) && drop(POLICY, &name)
    });
    for name in ["ExtensionId", "PolicyValueName", "TemporaryInstall"] {
        drop(STATE, name);
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::Settings;

    #[test]
    fn settings_survive_a_round_trip() {
        let file = std::env::temp_dir().join(format!("cps-{}.ini", crate::util::unique()));
        std::fs::write(&file, "C:\\Windows\\explorer.exe\r\nVeePN\r\n0\r\nhttps://x\r\n1\r\n0\r\n1\r\n0\r\n").unwrap();
        let read = Settings::load(&file);
        assert!(!read.shortcuts && read.extension && !read.start_with_windows && read.tray_hint_shown && !read.leave_docs);
        read.save(&file).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "C:\\Windows\\explorer.exe\r\nVeePN\r\n0\r\nhttps://x\r\n1\r\n0\r\n1\r\n0\r\n");
        std::fs::remove_file(&file).unwrap();
    }
}
