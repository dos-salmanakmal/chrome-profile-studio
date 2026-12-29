// Other programs' windows and processes, and a small canvas for GDI.
use crate::util::wide;
use std::ffi::c_void;
use std::path::Path;
use windows::core::{BOOL, GUID, HSTRING, PWSTR};
use windows::Wdk::System::Threading::{NtQueryInformationProcess, PROCESSINFOCLASS};
use windows::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, HWND, LPARAM, PROPERTYKEY, RECT, UNICODE_STRING, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToStringAlloc};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub type Win = isize;

pub fn hwnd(win: Win) -> HWND {
    HWND(win as *mut c_void)
}

unsafe extern "system" fn collect(win: HWND, into: LPARAM) -> BOOL {
    // SAFETY: into is the Vec that children() below keeps alive for the call.
    unsafe { (*(into.0 as *mut Vec<Win>)).push(win.0 as Win) };
    BOOL(1)
}

pub fn top_windows() -> Vec<Win> {
    let mut found: Vec<Win> = Vec::new();
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&mut found as *mut _ as isize)) };
    found
}

pub fn children(parent: Win) -> Vec<Win> {
    let mut found: Vec<Win> = Vec::new();
    let _ = unsafe { EnumChildWindows(Some(hwnd(parent)), Some(collect), LPARAM(&mut found as *mut _ as isize)) };
    found
}

pub fn class_of(win: Win) -> String {
    let mut name = [0u16; 64];
    let count = unsafe { GetClassNameW(hwnd(win), &mut name) };
    String::from_utf16_lossy(&name[..count.max(0) as usize])
}

pub fn title_of(win: Win) -> String {
    let mut title = [0u16; 256];
    let count = unsafe { GetWindowTextW(hwnd(win), &mut title) };
    String::from_utf16_lossy(&title[..count.max(0) as usize])
}

pub fn visible(win: Win) -> bool {
    unsafe { IsWindowVisible(hwnd(win)) }.as_bool()
}

pub fn exists(win: Win) -> bool {
    unsafe { IsWindow(Some(hwnd(win))) }.as_bool()
}

// Every ordinary Chrome window on screen, of any profile.
pub fn chrome_windows() -> Vec<Win> {
    let owned = |win: Win| unsafe { GetWindow(hwnd(win), GW_OWNER) }.is_ok_and(|o| !o.is_invalid());
    let mut found = top_windows();
    found.retain(|w| visible(*w) && class_of(*w) == "Chrome_WidgetWin_1" && !owned(*w));
    found
}

pub fn windows_with(app_id: &str) -> Vec<Win> {
    let mut found = chrome_windows();
    found.retain(|w| app_id_of(*w).as_deref() == Some(app_id));
    found
}

pub fn windows_of(pids: &[u32]) -> Vec<Win> {
    let mut found = chrome_windows();
    found.retain(|w| pids.contains(&process_of(*w)));
    found
}

pub fn process_of(win: Win) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd(win), Some(&mut pid)) };
    pid
}

pub fn root_owner(win: Win) -> Win {
    unsafe { GetAncestor(hwnd(win), GA_ROOTOWNER) }.0 as Win
}

// The same as clicking the window's X: Chrome saves its tabs first.
pub fn close(win: Win) {
    let _ = unsafe { PostMessageW(Some(hwnd(win)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

pub fn hide(win: Win) {
    let _ = unsafe { ShowWindow(hwnd(win), SW_HIDE) };
}

pub fn foreground() -> Win {
    unsafe { GetForegroundWindow() }.0 as Win
}

pub fn set_foreground(win: Win) {
    let _ = unsafe { SetForegroundWindow(hwnd(win)) };
}

// Up from the taskbar, restored if minimised.
pub fn bring_to_front(win: Win) {
    if unsafe { IsIconic(hwnd(win)) }.as_bool() {
        let _ = unsafe { ShowWindow(hwnd(win), SW_RESTORE) };
    }
    set_foreground(win);
}

pub fn send(win: Win, message: u32, wparam: usize, lparam: isize) -> usize {
    let mut answer = 0usize;
    unsafe { SendMessageTimeoutW(hwnd(win), message, WPARAM(wparam), LPARAM(lparam), SMTO_ABORTIFHUNG, 200, Some(&mut answer)) };
    answer
}

pub fn find_class(class: &str) -> Win {
    unsafe { FindWindowW(&HSTRING::from(class), None) }.map(|w| w.0 as Win).unwrap_or(0)
}

// ------------------------------------------------------- the taskbar's IDs --
const APP_ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };

fn app_id_in(store: IPropertyStore) -> Option<String> {
    unsafe {
        let mut value = store.GetValue(&APP_ID).ok()?;
        let raw: Option<PWSTR> = PropVariantToStringAlloc(&value).ok();
        let _ = PropVariantClear(&mut value);
        let raw = raw?;
        let found = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const c_void));
        found.filter(|id| !id.is_empty())
    }
}

pub fn app_id_of(win: Win) -> Option<String> {
    app_id_in(unsafe { SHGetPropertyStoreForWindow(hwnd(win)) }.ok()?)
}

pub fn app_id_of_link(link: &Path) -> Option<String> {
    app_id_in(unsafe { SHGetPropertyStoreFromParsingName(&HSTRING::from(link.as_os_str()), None, GPS_DEFAULT) }.ok()?)
}

// --------------------------------------------------------------- processes --
// Every chrome.exe with its command line, "" where Windows keeps that back.
// None when the processes cannot be listed at all.
pub fn chrome_processes() -> Option<Vec<(u32, String)>> {
    let mut found = Vec::new();
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut entry).is_ok();
        while more {
            let end = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
            if String::from_utf16_lossy(&entry.szExeFile[..end]).eq_ignore_ascii_case("chrome.exe") {
                if let Some(line) = command_line(entry.th32ProcessID) {
                    found.push((entry.th32ProcessID, line));
                }
            }
            more = Process32NextW(list, &mut entry).is_ok();
        }
        let _ = CloseHandle(list);
    }
    Some(found)
}

// None when the process has ended.
fn command_line(pid: u32) -> Option<String> {
    const COMMAND_LINE: PROCESSINFOCLASS = PROCESSINFOCLASS(60);
    unsafe {
        let process = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(process) => process,
            Err(error) if error.code() == ERROR_INVALID_PARAMETER.to_hresult() => return None,
            Err(_) => return Some(String::new()),
        };
        let mut needed = 0u32;
        let _ = NtQueryInformationProcess(process, COMMAND_LINE, std::ptr::null_mut(), 0, &mut needed);
        // u64s, so the structure at the start is aligned.
        let mut buffer = vec![0u64; needed as usize / 8 + 2];
        let size = (buffer.len() * 8) as u32;
        let status = NtQueryInformationProcess(process, COMMAND_LINE, buffer.as_mut_ptr().cast(), size, &mut needed);
        let _ = CloseHandle(process);
        if status.is_err() {
            return Some(String::new());
        }
        // SAFETY: on success the buffer starts with a UNICODE_STRING whose
        // text lies in the same buffer.
        let line = &*(buffer.as_ptr() as *const UNICODE_STRING);
        if line.Buffer.is_null() {
            return Some(String::new());
        }
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(line.Buffer.0, line.Length as usize / 2)))
    }
}

pub fn kill(pid: u32) {
    unsafe {
        if let Ok(process) = OpenProcess(PROCESS_TERMINATE, false, pid) {
            let _ = TerminateProcess(process, 1);
            let _ = CloseHandle(process);
        }
    }
}

// ------------------------------------------------------------------ canvas --
// 32-bit pixels, top row first, blue green red alpha, that GDI can draw on.
pub struct Canvas {
    pub dc: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    bits: *mut u8,
    pub width: i32,
    pub height: i32,
}

impl Canvas {
    pub fn new(width: i32, height: i32) -> Option<Canvas> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            let before = SelectObject(dc, bitmap.into());
            Some(Canvas { dc, bitmap, before, bits: bits.cast(), width, height })
        }
    }

    pub fn pixels(&mut self) -> &mut [u8] {
        // SAFETY: the DIB section holds exactly this many bytes until drop.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.width * self.height * 4) as usize)
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.before);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

pub fn rect_of(win: Win) -> Option<RECT> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(hwnd(win), &mut rect) }.ok()?;
    Some(rect)
}

pub fn shot(area: RECT) -> Option<Canvas> {
    let made = Canvas::new(area.right - area.left, area.bottom - area.top)?;
    unsafe {
        let screen = GetDC(None);
        let copied = BitBlt(made.dc, 0, 0, made.width, made.height, Some(screen), area.left, area.top, SRCCOPY);
        ReleaseDC(None, screen);
        copied.ok()?;
    }
    Some(made)
}

// How much white one letter puts on each pixel of a square, 0 to 255.
pub fn letter_mask(letter: &str, side: i32, height: i32, down: i32) -> Option<Vec<u8>> {
    let mut canvas = Canvas::new(side, side)?;
    unsafe {
        let face = HSTRING::from("Segoe UI Semibold");
        let font = CreateFontW(
            -height, 0, 0, 0, FW_BOLD.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY, 0, &face,
        );
        let before = SelectObject(canvas.dc, font.into());
        SetTextColor(canvas.dc, windows::Win32::Foundation::COLORREF(0xFFFFFF));
        SetBkMode(canvas.dc, TRANSPARENT);
        let mut chars = wide(letter);
        chars.pop();
        let mut area = RECT { left: 0, top: down, right: side, bottom: side + down };
        DrawTextW(canvas.dc, &mut chars, &mut area, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(canvas.dc, before);
        let _ = DeleteObject(font.into());
    }
    Some(canvas.pixels().chunks_exact(4).map(|p| p[1]).collect())
}
