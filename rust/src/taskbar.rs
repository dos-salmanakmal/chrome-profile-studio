// Chrome points each profile window's taskbar button at the profile's Google
// Profile.ico, so that file holds the plain picture, and is put back whenever
// Chrome rewrites it. The windows are given the same picture as their icon.
//
// Chrome also lays a small badge over the button, drawn from its built-in art,
// so it never matches the picture. Windows lets only Chrome set that badge,
// but it belongs to the button: taking the button away and adding it again
// leaves it off. That moves the button to the end, so it is done only where a
// badge is seen (see badges.rs), or where the button cannot be found.
use crate::archive::TASKBAR_ICON;
use crate::badges::{self, Face, Strip};
use crate::core::{Core, Paths};
use crate::data::Profile;
use crate::util::*;
use crate::wins::{self, Win};
use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::{FOLDERID_CommonPrograms, FOLDERID_Programs, ITaskbarList, TaskbarList};
use windows::Win32::UI::WindowsAndMessaging::{ICON_BIG, ICON_SMALL, WM_GETICON, WM_SETICON};

struct Wearing {
    icon: PathBuf,
    written: Option<SystemTime>,
    big: isize,
    small: isize,
    face: Option<Face>,
    face_tried: bool,
}

#[derive(Default)]
pub struct Taskbar {
    pub watching: bool, // off in tests: it touches every Chrome window
    pub pictures_changed: bool,
    pub state_checked: Option<SystemTime>,
    icons_stale: bool,
    icon_seen: HashMap<PathBuf, SystemTime>,
    browser_id: OnceCell<String>,
    map: Option<HashMap<String, Wearing>>,
    map_built: Option<Instant>,
    next_look: Option<Instant>,
    dressed: HashMap<Win, isize>, // each window, and the icon it was given
    badge_due: HashMap<Win, Instant>,
    order: Vec<Win>, // oldest first, so buttons put back together keep their order
    // Window IDs of the profiles Chrome already had, or has shown since. A
    // window with any other ID is a profile Chrome has only just met.
    settled: HashSet<String>,
    listed_before: HashSet<String>,
    pub badges_back: bool, // Chrome's list changed, so its badges are back on
    drawn_twice: HashSet<String>,
    cleared: HashSet<Win>,
    met_without: HashSet<String>,
    open: Option<BTreeSet<String>>,
    looked: bool,
    last_strips: Option<Vec<Strip>>,
    suspects: HashSet<Win>,
    // A badge that will not go: tried three times, then left for a while.
    removals: HashMap<Win, u32>,
    rest_until: HashMap<Win, Instant>,
    renewing: VecDeque<Win>,
    next_renew: Option<Instant>,
    shell_window: Win,
    list: Option<ITaskbarList>,
}

fn due(at: Option<Instant>) -> bool {
    at.is_none_or(|at| Instant::now() >= at)
}

impl Taskbar {
    // A picture or profile came or went: the next look starts afresh.
    pub fn forget(&mut self) {
        self.map_built = None;
        self.next_look = None;
    }

    // Google Profile.ico gets the same picture; Chrome rewrites it now and
    // then with its logo and a small badge.
    fn sync_icon(&mut self, icon: &Path) {
        let chrome_ico = icon.with_file_name("Google Profile.ico");
        let (Some(ours), theirs) = (modified(icon), modified(&chrome_ico)) else { return };
        if theirs.is_some_and(|t| t >= ours && self.icon_seen.get(&chrome_ico) == Some(&t)) {
            return;
        }
        let same = match (fs::read(icon), fs::read(&chrome_ico)) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        };
        if !same {
            if fs::copy(icon, &chrome_ico).is_err() {
                return;
            }
            crate::shell::icon_changed(&chrome_ico);
            self.icons_stale = true;
        }
        if let Some(now) = modified(&chrome_ico) {
            self.icon_seen.insert(chrome_ico, now);
        }
    }

    // Explorer restarted: every button is new, and Chrome badges it again.
    fn restarted(&mut self) -> bool {
        let now = wins::find_class("Shell_TrayWnd");
        if now == 0 || now == self.shell_window {
            return false;
        }
        let first = std::mem::replace(&mut self.shell_window, now) == 0;
        if !first {
            self.list = None;
        }
        !first
    }

    fn renew_button(&mut self, win: Win) {
        // Closed while it waited its turn: adding it would leave a dead button.
        if !wins::visible(win) {
            return;
        }
        unsafe {
            if self.list.is_none() {
                let made: Option<ITaskbarList> = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).ok();
                self.list = made.filter(|list| list.HrInit().is_ok());
            }
            if let Some(list) = &self.list {
                let _ = list.DeleteTab(wins::hwnd(win));
                let _ = list.AddTab(wins::hwnd(win));
            }
        }
    }

    fn badge_due(&mut self, win: Win, wait: u64) {
        if !self.order.contains(&win) {
            self.order.push(win);
        }
        self.badge_due.insert(win, Instant::now() + Duration::from_secs(wait));
    }

    fn drop_window(&mut self, win: Win) {
        self.badge_due.remove(&win);
        self.order.retain(|w| *w != win);
        self.suspects.remove(&win);
        self.removals.remove(&win);
        self.rest_until.remove(&win);
    }

    fn badge_on(&mut self, win: Win, strips: &[Strip], seen: &mut HashMap<String, Option<bool>>) -> Option<bool> {
        let id = wins::app_id_of(win)?;
        let wear = self.map.as_mut()?.get_mut(&id)?;
        if let Some(known) = seen.get(&id) {
            return *known;
        }
        if !wear.face_tried {
            wear.face_tried = true;
            wear.face = badges::face_of(&wear.icon);
        }
        let badge = wear.face.as_ref().and_then(|face| badges::worn(strips, face));
        seen.insert(id, badge);
        badge
    }

    fn look_for_badges(&mut self) {
        self.looked = !self.looked;
        if self.looked {
            return; // every other time is enough
        }
        if self.dressed.is_empty() || !self.badge_due.is_empty() || !self.renewing.is_empty() {
            self.last_strips = None;
            return;
        }
        let strips = badges::strips();
        // Nothing moved since a look that found nothing to do.
        if self.suspects.is_empty() && self.last_strips.as_ref() == Some(&strips) {
            return;
        }
        let mut seen = HashMap::new();
        for win in self.dressed.keys().copied().collect::<Vec<_>>() {
            let badge = self.badge_on(win, &strips, &mut seen);
            if badge != Some(true) {
                self.suspects.remove(&win);
                if badge == Some(false) {
                    self.removals.remove(&win);
                    self.rest_until.remove(&win);
                }
                continue;
            }
            if self.rest_until.get(&win).is_some_and(|until| Instant::now() < *until) {
                self.suspects.remove(&win);
                continue;
            }
            // Seen twice running: a button sliding or fading is not it.
            if self.suspects.insert(win) {
                continue;
            }
            self.suspects.remove(&win);
            let tried = self.removals.entry(win).or_insert(0);
            if *tried >= 3 {
                self.removals.remove(&win);
                self.rest_until.insert(win, Instant::now() + Duration::from_secs(300));
                continue;
            }
            *tried += 1;
            self.badge_due(win, 0);
        }
        self.last_strips = Some(strips);
    }

    fn remove_badges(&mut self) {
        if self.badge_due.is_empty() || self.badge_due.values().any(|at| Instant::now() < *at) {
            return;
        }
        // A button seen to be clean stays where it is.
        let strips = badges::strips();
        let mut seen = HashMap::new();
        for win in self.order.clone() {
            if self.badge_due.contains_key(&win)
                && !self.renewing.contains(&win)
                && self.badge_on(win, &strips, &mut seen) != Some(false)
            {
                self.renewing.push_back(win);
            }
        }
        self.badge_due.clear();
        self.next_renew = Some(Instant::now() + Duration::from_millis(500));
    }
}

impl Core {
    // Mirrors Chrome's own rule, checked against a real window:
    // "Chrome.UserData.Profile9". The default profile of the default folder is
    // plain "Chrome"; any other is "<user data folder>.<profile folder>"
    // keeping only letters, digits, '_' and '.'.
    pub fn app_id(&self, profile: &Profile) -> String {
        let browser = self.taskbar.browser_id.get_or_init(|| {
            // "Chrome" for a system-wide install, "Chrome.<code>" for a
            // per-user one, read off Chrome's own Start Menu shortcut.
            [FOLDERID_Programs, FOLDERID_CommonPrograms]
                .iter()
                .filter_map(known_folder)
                .find_map(|place| wins::app_id_of_link(&place.join("Google Chrome.lnk")))
                .unwrap_or_else(|| "Chrome".into())
        });
        if same_path(&profile.root, &Paths::chrome_default()) && profile.dir.eq_ignore_ascii_case("Default") {
            return browser.clone();
        }
        let kept = |c: &char| c.is_ascii_alphanumeric() || *c == '_' || *c == '.';
        let joined = format!("{}.{}", file_name(&profile.root), profile.dir);
        // Chrome caps the whole ID at 128 characters, split evenly.
        const PER_PART: usize = 128 / 2 - 1;
        let suffix: String = joined.chars().filter(kept).take(PER_PART).collect();
        format!("{}.{suffix}", prefix_chars(browser, PER_PART))
    }

    // The profile's windows that are open now.
    pub fn windows_of_profile(&self, profile: &Profile) -> Vec<Win> {
        wins::windows_with(&self.app_id(profile))
    }

    // Gives a profile its plain picture, kept in the profile's folder so it
    // goes wherever the profile goes and is gone when the profile is.
    pub(crate) fn taskbar_apply(&mut self, profile: &Profile, picture: &Path, force: bool) -> Res<()> {
        let icon = profile.folder().join(TASKBAR_ICON);
        if !picture.is_file() || !profile.folder().is_dir() || (!force && icon.exists()) {
            return Ok(());
        }
        crate::icons::save_ico(&crate::icons::load_square(picture, 256)?, &icon)?;
        self.taskbar.sync_icon(&icon);
        self.taskbar.pictures_changed = true;
        self.taskbar.icons_stale = true;
        self.taskbar.forget();
        Ok(())
    }

    pub(crate) fn taskbar_remove(&mut self, profile: &Profile) {
        let _ = fs::remove_file(profile.folder().join(TASKBAR_ICON));
        self.taskbar.forget();
    }

    pub fn watch_taskbar(&mut self) {
        self.taskbar.watching = true;
        self.taskbar.icons_stale = true;
        self.taskbar.pictures_changed = true;
    }

    // Called many times a second; looks at the windows every second and a half.
    pub fn taskbar_tick(&mut self) {
        if !self.taskbar.watching {
            return;
        }
        // One button at a time: Windows drops a second request that arrives
        // together with the first, and that window keeps its badge.
        if !self.taskbar.renewing.is_empty() && due(self.taskbar.next_renew) {
            if let Some(win) = self.taskbar.renewing.pop_front() {
                self.taskbar.renew_button(win);
            }
            self.taskbar.next_renew = Some(Instant::now() + Duration::from_millis(500));
        }
        if due(self.taskbar.next_look) {
            // A profile window the map has not met yet, one just opened, is
            // looked at again at once rather than left in Chrome's logo.
            while self.look() {
                self.taskbar.forget();
            }
            self.taskbar.next_look = Some(Instant::now() + Duration::from_millis(1500));
        }
    }

    // Waits without leaving the taskbar alone.
    pub fn rest(&mut self, millis: u64) {
        self.taskbar_tick();
        std::thread::sleep(Duration::from_millis(millis));
    }

    fn look(&mut self) -> bool {
        if self.taskbar.map_built.is_none_or(|at| at.elapsed().as_secs() > 15) {
            self.build_map();
        }
        // Other apps built on Chrome have windows of the same kind.
        let ours = self.app_id(&Profile::at(&self.paths.user_root, "Profile"));
        let bar = &mut self.taskbar;
        if std::mem::take(&mut bar.icons_stale) {
            crate::shell::refresh_all_icons();
        }
        let mut seen = HashSet::new();
        let mut twice = HashSet::new();
        let mut open = BTreeSet::new();
        let mut newcomer = false;
        let mut redrawn = bar.restarted();
        for win in wins::chrome_windows() {
            let Some(id) = wins::app_id_of(win) else { continue };
            open.insert(id.clone());
            if id.starts_with(&ours) && bar.settled.insert(id.clone()) {
                redrawn = true;
            }
            let Some(wear) = bar.map.as_ref().and_then(|m| m.get(&id)) else {
                if bar.met_without.insert(id.clone()) {
                    newcomer = true;
                }
                if bar.drawn_twice.contains(&id) {
                    twice.insert(win);
                    if bar.cleared.insert(win) {
                        bar.badge_due(win, 3);
                    }
                }
                continue;
            };
            let (big, small, icon) = (wear.big, wear.small, wear.icon.clone());
            if big == 0 {
                continue;
            }
            seen.insert(win);
            // Chrome may put its logo back (a theme change, a new window
            // reusing the handle); the icon it holds now says so.
            let given = bar.dressed.get(&win).copied();
            if given == Some(big) && wins::send(win, WM_GETICON, ICON_BIG as usize, 0) as isize == big {
                continue;
            }
            // A window just opened: Chrome may have rewritten the icon file
            // its taskbar button reads.
            if given.is_none() {
                bar.sync_icon(&icon);
            }
            wins::send(win, WM_SETICON, ICON_BIG as usize, big);
            wins::send(win, WM_SETICON, ICON_SMALL as usize, small);
            if given != Some(big) {
                bar.badge_due(win, 3);
            }
            bar.dressed.insert(win, big);
        }

        for gone in bar.dressed.keys().copied().filter(|w| !seen.contains(w)).collect::<Vec<_>>() {
            bar.dressed.remove(&gone);
            bar.drop_window(gone);
        }
        for gone in bar.cleared.iter().copied().filter(|w| !twice.contains(w)).collect::<Vec<_>>() {
            bar.cleared.remove(&gone);
            if !bar.dressed.contains_key(&gone) {
                bar.drop_window(gone);
            }
        }
        if std::mem::take(&mut bar.badges_back) || redrawn {
            for win in bar.dressed.keys().chain(&bar.cleared).copied().collect::<Vec<_>>() {
                bar.badge_due(win, 3);
            }
        }
        bar.look_for_badges();
        bar.remove_badges();

        // A profile window opened or closed: the window's Open and Close
        // buttons follow it.
        if bar.open.as_ref() != Some(&open) {
            let first = bar.open.replace(open).is_none();
            if !first {
                self.host.changed();
            }
        }
        newcomer
    }

    fn build_map(&mut self) {
        let everyone = self.list_all();
        let twice = self.drawn_twice_ids();
        let mut listed = HashSet::new();
        let mut map = HashMap::new();
        let mut old = self.taskbar.map.take();
        let first = old.is_none();
        for profile in &everyone {
            let id = self.app_id(profile);
            listed.insert(id.clone());
            let icon = profile.folder().join(TASKBAR_ICON);
            if !icon.exists() {
                continue;
            }
            self.taskbar.sync_icon(&icon);
            let written = modified(&icon);
            let before = old.as_mut().and_then(|o| o.remove(&id)).filter(|w| w.icon == icon && w.written == written);
            // The icons must outlive this: Chrome's window keeps pointing at
            // them for as long as it wears them. Those replaced are left alive
            // on purpose, as destroying one still worn would blank it.
            let wear = before.unwrap_or_else(|| {
                let load = |side| badges::load_icon(&icon, side).map_or(0, |i| i.0 as isize);
                Wearing { big: load(32), small: load(16), icon, written, face: None, face_tried: false }
            });
            map.insert(id, wear);
        }
        let bar = &mut self.taskbar;
        if first {
            bar.settled.extend(listed.iter().cloned());
        } else if !listed.is_empty() {
            // Only what was listed before can have been removed: a profile
            // Chrome has just made is written to its records a little late.
            let before = bar.settled.len();
            let was = &bar.listed_before;
            bar.settled.retain(|id| !was.contains(id) || listed.contains(id));
            bar.badges_back |= bar.settled.len() != before;
        }
        if !listed.is_empty() {
            bar.listed_before = listed;
        }
        bar.met_without.retain(|id| !map.contains_key(id));
        bar.map = Some(map);
        bar.drawn_twice = twice;
        bar.map_built = Some(Instant::now());
    }
}
