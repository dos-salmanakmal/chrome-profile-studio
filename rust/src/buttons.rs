// Chrome's extension prompt has no command line, so its button is found in
// Chrome's accessibility tree and pressed. Only one profile's own windows are
// searched, so a button is never pressed in a window somebody else is using.
use crate::core::Core;
use crate::wins::{self, Win};
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{AccessibleObjectFromWindow, IAccessible};
use windows::Win32::UI::WindowsAndMessaging::OBJID_CLIENT;

const PUSH_BUTTON: i32 = 0x2B; // ROLE_SYSTEM_PUSHBUTTON
const OUT_OF_REACH: i32 = 0x1 | 0x8000 | 0x10000; // unavailable, invisible, off screen

impl Core {
    pub fn wait_and_click(&mut self, button: &str, seconds: u64, app_id: &str) -> bool {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        while Instant::now() < deadline {
            if try_click(button, app_id) {
                return true;
            }
            self.rest(300);
        }
        false
    }
}

fn try_click(button: &str, app_id: &str) -> bool {
    let own = wins::windows_with(app_id);
    if own.is_empty() {
        return false;
    }
    let mine = |w: &Win| own.contains(w) || own.contains(&wins::root_owner(*w));
    for top in wins::top_windows().into_iter().filter(mine) {
        for win in std::iter::once(top).chain(wins::children(top)) {
            let Some(root) = accessible(win) else { continue };
            if let Some((owner, child)) = find(&root, &button.to_lowercase(), 0, &mut 2500) {
                wins::bring_to_front(top);
                return unsafe { owner.accDoDefaultAction(&child) }.is_ok();
            }
        }
    }
    false
}

fn accessible(win: Win) -> Option<IAccessible> {
    let mut raw: *mut c_void = std::ptr::null_mut();
    unsafe {
        AccessibleObjectFromWindow(wins::hwnd(win), OBJID_CLIENT.0 as u32, &IAccessible::IID, &mut raw).ok()?;
        (!raw.is_null()).then(|| IAccessible::from_raw(raw))
    }
}

fn find(node: &IAccessible, button: &str, depth: u32, left: &mut i32) -> Option<(IAccessible, VARIANT)> {
    if depth > 18 {
        return None;
    }
    let number = |v: windows::core::Result<VARIANT>| v.ok().and_then(|v| i32::try_from(&v).ok());
    for i in 1..=unsafe { node.accChildCount() }.ok()? {
        if *left <= 0 {
            return None;
        }
        *left -= 1;
        let child = VARIANT::from(i);
        unsafe {
            let name = node.get_accName(&child).map(|n| String::from_utf16_lossy(&n).to_lowercase()).unwrap_or_default();
            let reachable = number(node.get_accState(&child)).unwrap_or(0) & OUT_OF_REACH == 0;
            if name.contains(button) && reachable && number(node.get_accRole(&child)) == Some(PUSH_BUTTON) {
                return Some((node.clone(), child));
            }
            let inner = node.get_accChild(&child).ok().and_then(|c| c.cast::<IAccessible>().ok());
            if let Some(found) = inner.and_then(|c| find(&c, button, depth + 1, left)) {
                return Some(found);
            }
        }
    }
    None
}
