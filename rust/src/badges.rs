// Windows does not say whether a taskbar button carries a badge, so the
// taskbar is looked at. A button is found by the part of the profile's picture
// a badge never covers; if the bottom right corner is then not the picture's
// own, a badge is on it. The look is at the taskbar strip only, kept in memory
// and dropped.
use crate::archive::TASKBAR_ICON;
use crate::avatar;
use crate::core::Core;
use crate::data::{back_up_once, deleted_by_chrome, Profile};
use crate::jsn::{self, Obj};
use crate::util::*;
use crate::wins;
use serde_json::json;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use windows::core::HSTRING;
use windows::Win32::UI::WindowsAndMessaging::*;

// The worker thread is not DPI aware, so Windows hands it the taskbar as if at
// 100%, where a button's picture is 24 pixels.
const SIDE: usize = 24;

pub struct Face {
    rgb: [u8; SIDE * SIDE * 3],
    keep: Vec<usize>,   // points a badge never covers
    corner: Vec<usize>, // points it always does
}

fn drawn(icon: HICON, ground: u8) -> Option<Vec<u8>> {
    let mut canvas = wins::Canvas::new(SIDE as i32, SIDE as i32)?;
    canvas.pixels().fill(ground);
    unsafe { DrawIconEx(canvas.dc, 0, 0, icon, SIDE as i32, SIDE as i32, 0, None, DI_NORMAL) }.ok()?;
    Some(canvas.pixels().to_vec())
}

pub fn load_icon(path: &Path, side: i32) -> Option<HICON> {
    let name = HSTRING::from(path.as_os_str());
    unsafe { LoadImageW(None, &name, IMAGE_ICON, side, side, LR_LOADFROMFILE) }.ok().map(|h| HICON(h.0))
}

pub fn face_of(icon: &Path) -> Option<Face> {
    // Drawn over black and over white: where the two agree it is solid.
    let handle = load_icon(icon, SIDE as i32)?;
    let both = drawn(handle, 0).zip(drawn(handle, 255));
    let _ = unsafe { DestroyIcon(handle) };
    let (dark, light) = both?;
    let mut face = Face { rgb: [0; SIDE * SIDE * 3], keep: Vec::new(), corner: Vec::new() };
    for at in 0..SIDE * SIDE {
        let (x, y) = (at % SIDE, at / SIDE);
        let (c, over) = (&dark[at * 4..at * 4 + 3], &light[at * 4..at * 4 + 3]);
        face.rgb[at * 3..at * 3 + 3].copy_from_slice(&[c[2], c[1], c[0]]);
        if c.iter().zip(over).any(|(c, o)| *o as i32 - *c as i32 > 12) {
            continue; // the taskbar shows through
        }
        if x < 10 || y < 8 {
            face.keep.push(at);
        } else if (13..22).contains(&x) && (13..22).contains(&y) {
            face.corner.push(at);
        }
    }
    // A wrong place is given up sooner when the points compared first are
    // spread over the picture.
    let mut dice = 7u32;
    for i in (1..face.keep.len()).rev() {
        dice = dice.wrapping_mul(1664525).wrapping_add(1013904223);
        face.keep.swap(i, (dice >> 8) as usize % (i + 1));
    }
    Some(face)
}

#[derive(PartialEq)]
pub struct Strip {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

// The running-apps part of every taskbar on screen.
pub fn strips() -> Vec<Strip> {
    let bar = |w: &wins::Win| matches!(wins::class_of(*w).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd");
    let fits = |v: i32| (SIDE as i32..=8000).contains(&v);
    let mut found = Vec::new();
    for child in wins::top_windows().into_iter().filter(bar).flat_map(wins::children) {
        if wins::class_of(child) != "MSTaskListWClass" {
            continue;
        }
        let Some(area) = wins::rect_of(child) else { continue };
        if !fits(area.right - area.left) || !fits(area.bottom - area.top) {
            continue;
        }
        let Some(mut shot) = wins::shot(area) else { continue }; // the lock screen, for one
        let (width, height) = (shot.width as usize, shot.height as usize);
        found.push(Strip { width, height, pixels: shot.pixels().to_vec() });
    }
    found
}

// Some(true): on a button there, with a badge. Some(false): there without one.
// None: not found, as when the taskbar is hidden or covered.
pub fn worn(strips: &[Strip], face: &Face) -> Option<bool> {
    let mut found = None;
    for strip in strips {
        match worn_on(strip, face) {
            Some(true) => return Some(true),
            Some(false) => found = Some(false),
            None => {}
        }
    }
    found
}

// Average difference per colour. Measured: the right button is 6 to 10 off;
// its corner 9 to 13 when plain, 85 to 96 with a badge.
const MATCH_WITHIN: u32 = 24;
const BADGE_FROM: u32 = 40;

fn worn_on(strip: &Strip, face: &Face) -> Option<bool> {
    if face.keep.len() < 60 || face.corner.len() < 30 {
        return None;
    }
    // On a one-row taskbar the pictures sit in the middle.
    let (mut top, mut bottom) = (0, strip.height - SIDE);
    if strip.height < 2 * 40 {
        let middle = (strip.height - SIDE) / 2;
        top = middle.saturating_sub(3);
        bottom = bottom.min(middle + 3);
    }
    // A profile with several windows can have several buttons: each is looked
    // at, and one with a badge is enough.
    let mut past: Vec<(usize, usize)> = Vec::new();
    while past.len() < 12 {
        let mut best = face.keep.len() as u32 * 3 * MATCH_WITHIN;
        let mut place = None;
        for y in top..=bottom {
            for x in 0..=strip.width - SIDE {
                if past.iter().any(|p| p.0.abs_diff(x) < SIDE && p.1.abs_diff(y) < SIDE) {
                    continue;
                }
                let sum = differ(strip, x, y, face, &face.keep, best);
                if sum < best {
                    best = sum;
                    place = Some((x, y));
                }
            }
        }
        let Some((x, y)) = place else { break };
        if differ(strip, x, y, face, &face.corner, u32::MAX) / (face.corner.len() as u32 * 3) > BADGE_FROM {
            return Some(true);
        }
        past.push((x, y));
    }
    (!past.is_empty()).then_some(false)
}

fn differ(strip: &Strip, x: usize, y: usize, face: &Face, points: &[usize], stop_at: u32) -> u32 {
    let mut sum = 0;
    for &at in points {
        let p = ((y + at / SIDE) * strip.width + x + at % SIDE) * 4;
        for colour in 0..3 {
            sum += strip.pixels[p + 2 - colour].abs_diff(face.rgb[at * 3 + colour]) as u32;
        }
        if sum >= stop_at {
            break;
        }
    }
    sum
}

pub fn has_picture(folder: &Path) -> bool {
    folder.join(TASKBAR_ICON).exists()
}

// A profile without a picture or a Google account, whose badge is in its icon
// file (Chrome gives the Default profile a plain one) and is laid over its
// taskbar button as well.
fn drawn_twice(profile: &Profile, info: &Obj) -> bool {
    let folder = profile.folder();
    !profile.dir.eq_ignore_ascii_case("Default")
        && !has_picture(&folder)
        && folder.join("Google Profile.ico").exists()
        && !signed_in(info)
        && !jsn::is_on(info, "use_gaia_picture")
}

fn signed_in(info: &Obj) -> bool {
    ["gaia_id", "gaia_picture_file_name"].iter().any(|k| !jsn::str_or(info, k, "").is_empty())
}

// A picture slot held by a profile whose own settings say it wears its Google
// photo.
fn hides_slot(profile: &Profile, info: &Obj) -> Res<bool> {
    if !avatar::is_picture(avatar::from_url(jsn::text_at(info, "avatar_icon").as_deref())) {
        return Ok(false);
    }
    let prefs = jsn::read(&profile.folder().join("Preferences"))?;
    Ok(jsn::at(&prefs, &["profile"]).is_some_and(|p| jsn::is_on(p, "using_gaia_avatar")))
}

impl Core {
    // The window IDs of the profiles whose badge shows twice until Chrome is
    // next closed, from Chrome's list on disk.
    pub(crate) fn drawn_twice_ids(&self) -> HashSet<String> {
        let root = &self.paths.user_root;
        let Ok(state) = jsn::read(&Core::state_path(root)) else { return HashSet::new() };
        let cache = jsn::at(&state, &["profile", "info_cache"]);
        let rows = cache.into_iter().flatten().filter_map(|(dir, v)| Some((Profile::at(root, dir), v.as_object()?)));
        rows.filter(|(own, info)| drawn_twice(own, info)).map(|(own, _)| self.app_id(&own)).collect()
    }

    // Chrome holds "lockfile" open for exactly as long as it runs. A power cut
    // can leave one behind that nobody holds.
    fn root_in_use(&self) -> bool {
        let path = self.paths.user_root.join("lockfile");
        match fs::File::open(&path) {
            Ok(_) => self.main_running(),
            Err(error) => error.kind() != std::io::ErrorKind::NotFound,
        }
    }

    // Chrome draws no badge for a profile set to wear its Google account's
    // photo while there is no photo; it then shows the ordinary picture, the
    // one this app put there. The setting can only be written while Chrome is
    // closed; until then badges are cleared by sight. A profile signed in to
    // Google has a real photo, which would take the place of the app's
    // picture, so that one keeps the setting off.
    //
    // Called often: does nothing unless Chrome is closed and something has
    // changed since last time. What fails is tried again on the next look.
    pub fn prevent_badges(&mut self) {
        let _ = self.try_prevent_badges();
    }

    fn try_prevent_badges(&mut self) -> Res<()> {
        let root = self.paths.user_root.clone();
        let state_path = Core::state_path(&root);
        if !state_path.exists() || self.root_in_use() {
            return Ok(());
        }
        let mut written = modified(&state_path);
        if !self.taskbar.pictures_changed && written == self.taskbar.state_checked {
            return Ok(());
        }
        let mut state = jsn::read(&state_path)?;
        let mut change = false;
        let mut freed = Vec::new();
        for (dir, value) in jsn::child_at(&mut state, &["profile", "info_cache"]).iter_mut() {
            let Some(info) = value.as_object_mut() else { continue };
            let own = Profile::at(&root, dir);
            if has_picture(&own.folder()) {
                let wanted = !signed_in(info);
                if jsn::is_on(info, "use_gaia_picture") != wanted {
                    info.insert("use_gaia_picture".into(), json!(wanted));
                    change = true;
                }
                continue;
            }
            // Chrome's list lost the Google photo although the profile is
            // still set to wear it: its toolbar, badge and this app differ.
            let wears_photo = self.google_photo(&own, info).is_some();
            if !wears_photo && !drawn_twice(&own, info) {
                continue;
            }
            if !jsn::is_on(info, "use_gaia_picture") {
                info.insert("use_gaia_picture".into(), json!(true));
                change = true;
            }
            if wears_photo && hides_slot(&own, info)? {
                // The slot under the photo is never seen: let it go. With
                // Chrome's grey default there, Chrome also prefers the photo.
                info.insert("avatar_icon".into(), json!(avatar::url(avatar::PLACEHOLDER)));
                info.insert("is_using_default_avatar".into(), json!(true));
                freed.push(own);
                change = true;
            }
        }
        if self.spare_reused(&mut state) {
            change = true;
        }
        if change {
            back_up_once(&state_path)?;
            self.recheck();
            if self.main_running() || self.root_in_use() {
                return Ok(());
            }
            for own in freed {
                let path = own.folder().join("Preferences");
                let mut prefs = jsn::read(&path)?;
                let profile = jsn::child(&mut prefs, "profile");
                profile.insert("avatar_index".into(), json!(avatar::PLACEHOLDER));
                profile.insert("using_default_avatar".into(), json!(true));
                jsn::write(&path, &prefs)?;
            }
            jsn::write(&state_path, &state)?;
            written = modified(&state_path);
        }
        let everyone = self.list_all();
        self.clear_leftovers(&everyone);
        self.taskbar.state_checked = written;
        self.taskbar.pictures_changed = false;
        Ok(())
    }

    // Earlier versions could put a profile in a folder Chrome had marked for
    // wiping. Chrome takes a profile off its list when it marks the folder, so
    // one that is on both is in use.
    fn spare_reused(&self, state: &mut Obj) -> bool {
        let mut marked = deleted_by_chrome(state);
        let before = marked.len();
        let listed = jsn::at(state, &["profile", "info_cache"]);
        marked.retain(|dir| {
            let used = listed.is_some_and(|l| l.contains_key(dir));
            !(used && !self.queue.is_removed(dir) && self.paths.user_root.join(dir).is_dir())
        });
        if marked.len() == before {
            return false;
        }
        jsn::child(state, "profiles").insert("profile_basenames_deleted".into(), json!(marked));
        true
    }
}
