// Small things everything else stands on: paths, times, text, files.
use std::ffi::c_void;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::core::{GUID, HSTRING, PCWSTR};
use windows::Win32::Globalization::{CompareStringEx, CSTR_EQUAL, CSTR_LESS_THAN, NORM_IGNORECASE};
use windows::Win32::Storage::FileSystem::{ReplaceFileW, REPLACE_FILE_FLAGS};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::{
    SHFileOperationW, SHGetKnownFolderPath, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE,
    KNOWN_FOLDER_FLAG, SHFILEOPSTRUCTW,
};

pub type Res<T> = Result<T, String>;

pub fn text<E: std::fmt::Display>(error: E) -> String {
    error.to_string()
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let raw = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let path = raw.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(raw.0 as *const c_void));
        path
    }
}

pub fn local_app_data() -> PathBuf {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_LocalAppData).unwrap_or_else(|| PathBuf::from("."))
}

// "yyyy-MM-ddTHH:mm:ss.fff" in local time; the callers cut what they need.
fn now_parts() -> (u16, u16, u16, u16, u16, u16, u16) {
    let t = unsafe { GetLocalTime() };
    (t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds)
}

pub fn now_sortable() -> String {
    let (y, mo, d, h, mi, s, _) = now_parts();
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}")
}

pub fn now_day() -> String {
    let (y, mo, d, ..) = now_parts();
    format!("{y:04}{mo:02}{d:02}")
}

pub fn now_stamp() -> String {
    let (y, mo, d, h, mi, s, _) = now_parts();
    format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}")
}

pub fn now_stamp_ms() -> String {
    format!("{}-{:03}", now_stamp(), now_parts().6)
}

// "2026-12-24T09:05:00" as "24 Dec 2026, 09:05"; "" when it is no date.
pub fn friendly_time(sortable: &str) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let numbers: Vec<usize> = sortable.split(['-', 'T', ':', '.']).filter_map(|p| p.parse().ok()).collect();
    match numbers[..] {
        [y, m @ 1..=12, d, h, mi, ..] => format!("{d} {} {y}, {h:02}:{mi:02}", MONTHS[m - 1]),
        _ => String::new(),
    }
}

pub fn same_text(a: &str, b: &str) -> bool {
    a == b || compare(a, b) == std::cmp::Ordering::Equal
}

// The user's own sort order, capitals ignored, as Windows does it.
pub fn compare(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (x, y): (Vec<u16>, Vec<u16>) = (a.encode_utf16().collect(), b.encode_utf16().collect());
    if x.is_empty() || y.is_empty() {
        return x.len().cmp(&y.len());
    }
    let answer = unsafe { CompareStringEx(PCWSTR::null(), NORM_IGNORECASE, &x, &y, None, None, None) };
    if answer == CSTR_EQUAL {
        Ordering::Equal
    } else if answer == CSTR_LESS_THAN {
        Ordering::Less
    } else if answer.0 == 0 {
        a.to_lowercase().cmp(&b.to_lowercase())
    } else {
        Ordering::Greater
    }
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    let plain = |p: &Path| {
        let full = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
        full.to_string_lossy().trim_end_matches('\\').to_lowercase()
    };
    plain(a) == plain(b)
}

// Extension files can sit deeper than the 260 characters Windows allows by
// default. A path written this way has no such limit.
pub fn long(path: &Path) -> PathBuf {
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let shown = full.to_string_lossy();
    if shown.starts_with(r"\\?\") {
        full
    } else if let Some(share) = shown.strip_prefix(r"\\") {
        PathBuf::from(format!(r"\\?\UNC\{share}"))
    } else {
        PathBuf::from(format!(r"\\?\{shown}"))
    }
}

pub fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

// "png" with its dot and in small letters, or "".
pub fn extension(path: &Path) -> String {
    path.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default()
}

// Puts temp in the place of path in one step, so a crash leaves one or the
// other whole and never half of either.
pub fn swap_in(temp: &Path, path: &Path) -> Res<()> {
    if !path.exists() {
        return fs::rename(temp, path).map_err(text);
    }
    let (to, from) = (HSTRING::from(path.as_os_str()), HSTRING::from(temp.as_os_str()));
    unsafe { ReplaceFileW(&to, &from, PCWSTR::null(), REPLACE_FILE_FLAGS(0), None, None) }
        .map_err(|e| format!("Could not save {}: {}", file_name(path), e.message()))
}

pub fn write_whole(path: &Path, bytes: &[u8]) -> Res<()> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(".cps-tmp");
    let temp = PathBuf::from(temp);
    let write = || -> io::Result<()> {
        use io::Write;
        let mut file = fs::File::create(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()
    };
    write().map_err(text)?;
    swap_in(&temp, path)
}

// Deleting this way stays recoverable until the bin is emptied.
pub fn recycle(path: &Path) -> Res<()> {
    let full = std::path::absolute(path).map_err(text)?;
    let mut from = wide(&full.to_string_lossy());
    from.push(0); // the list of paths ends with a second zero
    let mut job = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 as u16,
        ..Default::default()
    };
    let code = unsafe { SHFileOperationW(&mut job) };
    if code != 0 || job.fAnyOperationsAborted.as_bool() {
        return Err(format!("Windows could not move {} to the Recycle Bin (code {code}).", file_name(path)));
    }
    Ok(())
}

pub fn sha(path: &Path) -> Res<String> {
    use sha2::{Digest, Sha256};
    let mut file = fs::File::open(path).map_err(text)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 81920];
    loop {
        let count = file.read(&mut buffer).map_err(text)?;
        if count == 0 {
            return Ok(hex(&hasher.finalize()));
        }
        hasher.update(&buffer[..count]);
    }
}

pub fn sha_of(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex(&Sha256::digest(bytes))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

pub fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}

pub fn age(path: &Path) -> Option<Duration> {
    Some(SystemTime::now().duration_since(modified(path)?).unwrap_or_default())
}

// Unlike anything made before on this PC; not a secret.
pub fn unique() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{nanos:x}{:x}{:x}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed))
}

pub fn humanise(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    if bytes >= 1 << 30 {
        format!("{:.1} GB", bytes as f64 / (MB * 1024.0))
    } else if bytes >= 1 << 20 {
        format!("{:.0} MB", bytes as f64 / MB)
    } else {
        format!("{} KB", (bytes / 1024).max(1))
    }
}

pub fn safe_file_name(name: &str) -> String {
    let bad = |c: char| (c as u32) < 32 || r#""<>|:*?\/"#.contains(c);
    name.chars().map(|c| if bad(c) { ' ' } else { c }).collect::<String>().trim().to_string()
}

pub fn prefix_chars(s: &str, count: usize) -> String {
    s.chars().take(count).collect()
}

// Free bytes on the drive a folder is, or will be, on.
pub fn free_space(folder: &Path) -> Option<u64> {
    let root = folder.components().take(2).collect::<PathBuf>();
    let mut free = 0;
    unsafe {
        windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            &windows::core::HSTRING::from(root.as_os_str()),
            Some(&mut free),
            None,
            None,
        )
    }
    .ok()?;
    Some(free)
}
