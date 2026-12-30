// The icon in the notification area, and the small shield that catches the
// second half of a double click on the X. Both live on a thread of their own.
use crate::start::Request;
use std::sync::{Mutex, OnceLock};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const FROM_ICON: u32 = WM_APP + 1;
const SHIELD: u32 = WM_APP + 2;
const HINT: u32 = WM_APP + 3;
const OPEN: usize = 1;
const QUIT: usize = 2;
const NAME: &str = "Chrome Profile Studio";

type Tell = Box<dyn Fn(Request) + Send>;
static TELL: OnceLock<Mutex<Tell>> = OnceLock::new();
static WINDOW: OnceLock<isize> = OnceLock::new();
static HINTS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
static RESTARTED: OnceLock<u32> = OnceLock::new();

fn tell(request: Request) {
    if let Some(tell) = TELL.get().and_then(|t| t.lock().ok()) {
        tell(request);
    }
}

fn window() -> Option<HWND> {
    WINDOW.get().map(|w| HWND(*w as *mut _))
}

fn post(message: u32, lparam: isize) {
    if let Some(window) = window() {
        let _ = unsafe { PostMessageW(Some(window), message, WPARAM(0), LPARAM(lparam)) };
    }
}

pub fn start(on_request: impl Fn(Request) + Send + 'static) {
    let _ = TELL.set(Mutex::new(Box::new(on_request)));
    std::thread::spawn(|| unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        for (class, proc) in [(w!("ProfileStudioTray"), tray_proc as WndProc), (w!("ProfileStudioShield"), shield_proc)] {
            let made = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module.into(), lpszClassName: class, ..Default::default() };
            RegisterClassW(&made);
        }
        let _ = RESTARTED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        // An ordinary window, never shown: a message-only one is not told
        // when the taskbar starts again.
        let made = CreateWindowExW(
            Default::default(), w!("ProfileStudioTray"), w!("Chrome Profile Studio tray"), WS_POPUP,
            0, 0, 0, 0, None, None, Some(module.into()), None,
        );
        let Ok(made) = made else { return };
        let _ = WINDOW.set(made.0 as isize);
        add_icon(made);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
    });
}

type WndProc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

fn icon_data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: 1, ..Default::default() }
}

fn fit<const N: usize>(words: &str) -> [u16; N] {
    let mut fitted = [0; N];
    for (to, from) in fitted[..N - 1].iter_mut().zip(words.encode_utf16()) {
        *to = from;
    }
    fitted
}

unsafe fn add_icon(window: HWND) {
    let mut data = icon_data(window);
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    data.uCallbackMessage = FROM_ICON;
    data.szTip = fit(NAME);
    let side = GetSystemMetrics(SM_CXSMICON).max(16) * 2;
    let art = crate::icons::resize(&crate::ui::look::app_icon(), side as u32);
    let bytes = crate::icons::png(&art).unwrap_or_default();
    data.hIcon = CreateIconFromResourceEx(&bytes, true, 0x30000, side, side, LR_DEFAULTCOLOR).unwrap_or_default();
    let _ = Shell_NotifyIconW(NIM_ADD, &data);
}

pub fn remove() {
    if let Some(window) = window() {
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &icon_data(window)) };
    }
}

pub fn hint(title: &str, line: &str) {
    if let Ok(mut hints) = HINTS.lock() {
        hints.push((title.into(), line.into()));
    }
    post(HINT, 0);
}

unsafe extern "system" fn tray_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        FROM_ICON => match lparam.0 as u32 {
            WM_LBUTTONDBLCLK | NIN_BALLOONUSERCLICK => tell(Request::Show),
            WM_RBUTTONUP => show_menu(window),
            _ => {}
        },
        WM_COMMAND => match wparam.0 & 0xFFFF {
            OPEN => tell(Request::Show),
            QUIT => tell(Request::Quit),
            _ => {}
        },
        HINT => {
            for (title, line) in HINTS.lock().map(|mut h| std::mem::take(&mut *h)).unwrap_or_default() {
                let mut data = icon_data(window);
                data.uFlags = NIF_INFO;
                data.dwInfoFlags = NIIF_INFO;
                data.szInfoTitle = fit(&title);
                data.szInfo = fit(&line);
                let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
            }
        }
        SHIELD => raise_shield(),
        _ if Some(&message) == RESTARTED.get() => add_icon(window),
        _ => return DefWindowProcW(window, message, wparam, lparam),
    }
    LRESULT(0)
}

unsafe fn show_menu(window: HWND) {
    let Ok(menu) = CreatePopupMenu() else { return };
    let _ = AppendMenuW(menu, MF_STRING, OPEN, w!("Open Chrome Profile Studio"));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(menu, MF_STRING, QUIT, w!("Quit"));
    let mut at = POINT::default();
    let _ = GetCursorPos(&mut at);
    // Without this the menu stays when something else is clicked.
    let _ = SetForegroundWindow(window);
    let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, at.x, at.y, None, window, None);
    let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
    let _ = DestroyMenu(menu);
}

// ---------------------------------------------------------------- the shield --
// The X hides the window at once, and a maximized window behind it has its own
// X in the very same corner, so the second half of a double click closed that
// window too. For a moment after the X, this small, all but invisible window
// stays under the mouse and takes any further click. Closed any other way
// (Alt+F4, the taskbar), the mouse is elsewhere: no shield.
pub fn cover(closing: isize) {
    let (mut mouse, mut title) = (POINT::default(), RECT::default());
    let inside = unsafe {
        GetCursorPos(&mut mouse).is_ok()
            && GetWindowRect(HWND(closing as *mut _), &mut title).is_ok()
            && (title.left..title.right).contains(&mouse.x)
            && (title.top..title.top + 3 * GetSystemMetrics(SM_CYCAPTION)).contains(&mouse.y)
    };
    if inside {
        post(SHIELD, 0);
    }
}

unsafe fn raise_shield() {
    let mut mouse = POINT::default();
    let _ = GetCursorPos(&mut mouse);
    let (across, down) = (GetSystemMetrics(SM_CXSIZE) * 2, GetSystemMetrics(SM_CYSIZE) * 2);
    let made = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        w!("ProfileStudioShield"), w!(""), WS_POPUP,
        mouse.x - across, mouse.y - down, across * 2, down * 2, None, None, None, None,
    );
    let Ok(made) = made else { return };
    let _ = SetLayeredWindowAttributes(made, COLORREF(0), 3, LWA_ALPHA); // at 0 Windows lets clicks through
    let _ = ShowWindow(made, SW_SHOWNOACTIVATE);
    SetTimer(Some(made), 1, GetDoubleClickTime() + 250, None);
}

unsafe extern "system" fn shield_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        // Someone still clicking gets the same time again.
        WM_LBUTTONDOWN => drop(SetTimer(Some(window), 1, GetDoubleClickTime() + 250, None)),
        WM_TIMER => drop(DestroyWindow(window)),
        _ => return DefWindowProcW(window, message, wparam, lparam),
    }
    LRESULT(0)
}
