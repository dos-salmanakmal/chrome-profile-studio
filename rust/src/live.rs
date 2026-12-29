// Working on profiles while the rest of Chrome keeps running. Measured on a
// throwaway Chrome:
//   - closing one profile's windows unloads it, and its folder is free within
//     a second, while every other profile stays open;
//   - a running Chrome takes in a prepared folder opened with
//     --profile-directory, reading its name and picture from Preferences;
//   - Chrome rewrites Local State every few seconds, so an edit made to it
//     while Chrome runs is lost. Those edits wait here, in a queue, and are
//     written the moment Chrome exits;
//   - a profile moved out while Chrome runs stays in Chrome's menu, and
//     opening it from there makes Chrome build a blank one in its place. The
//     watcher spots that and puts the real profile back;
//   - so the old entry is taken out of the menu by Chrome itself: a stand-in
//     marked temporary is opened in the empty folder and closed, and Chrome
//     deletes a temporary profile, entry and all, when its last window closes.
use crate::avatar;
use crate::core::{Buttons, Core, Paths, Tone};
use crate::data::{back_up_once, start, Profile, QUIET};
use crate::jsn::{self, Obj};
use crate::util::*;
use crate::wins::{self, Win};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

// ------------------------------------------------------------- the queue --
// What Chrome's list still has to be told, by profile folder. Kept on disk, so
// a change made before the app closes is still written later.
#[derive(Clone, Debug, PartialEq)]
struct Pending {
    remove: bool,
    add: bool,
    name: Option<String>,
    avatar: i32,
    archive: String,
    // Moved to a new folder while Chrome ran: Chrome's old entry leads here.
    moved: String,
    // Chrome has taken the entry out of its menu. Kept until Chrome exits all
    // the same: until then it will not open a new profile in this folder name.
    dropped: bool,
    // A stand-in has gone into the folder. Until this is settled what is there
    // is never a profile someone opened: the real data must not go in.
    stand_in: bool,
}

impl Default for Pending {
    fn default() -> Pending {
        Pending {
            remove: false,
            add: false,
            name: None,
            avatar: -1,
            archive: String::new(),
            moved: String::new(),
            dropped: false,
            stand_in: false,
        }
    }
}

#[derive(Default)]
pub struct Queue(Vec<(String, Pending)>);

impl Queue {
    pub fn load(root: &Obj) -> Queue {
        let mut found = Queue::default();
        for (dir, value) in jsn::at(root, &["profiles"]).into_iter().flatten() {
            let Some(v) = value.as_object() else { continue };
            let on = |key| jsn::int(v, key, 0) == 1;
            *found.slot(dir) = Pending {
                remove: on("remove"),
                add: on("add"),
                name: jsn::text_at(v, "name"),
                avatar: jsn::int(v, "avatar", -1) as i32,
                archive: jsn::str_or(v, "archive", ""),
                moved: jsn::str_or(v, "moved", ""),
                dropped: on("dropped"),
                stand_in: on("standin"),
            };
        }
        found
    }

    fn save(&self, path: &Path) -> Res<()> {
        if self.0.is_empty() {
            return match fs::remove_file(path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(text(error)),
                _ => Ok(()),
            };
        }
        let mut root = Obj::new();
        let profiles = jsn::child(&mut root, "profiles");
        for (dir, item) in &self.0 {
            let mut v = Obj::new();
            v.insert("remove".into(), json!(item.remove as i32));
            v.insert("add".into(), json!(item.add as i32));
            if let Some(name) = &item.name {
                v.insert("name".into(), json!(name));
            }
            v.insert("avatar".into(), json!(item.avatar));
            v.insert("archive".into(), json!(item.archive));
            if !item.moved.is_empty() {
                v.insert("moved".into(), json!(item.moved));
            }
            for (key, on) in [("dropped", item.dropped), ("standin", item.stand_in)] {
                if on {
                    v.insert(key.into(), json!(1));
                }
            }
            profiles.insert(dir.clone(), Value::Object(v));
        }
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).map_err(text)?;
        }
        jsn::write(path, &root)
    }

    fn get(&self, dir: &str) -> Option<&Pending> {
        self.0.iter().find(|(d, _)| d.eq_ignore_ascii_case(dir)).map(|(_, item)| item)
    }

    fn slot(&mut self, dir: &str) -> &mut Pending {
        let at = self.0.iter().position(|(d, _)| d.eq_ignore_ascii_case(dir)).unwrap_or_else(|| {
            self.0.push((dir.to_string(), Pending::default()));
            self.0.len() - 1
        });
        &mut self.0[at].1
    }

    pub fn is_removed(&self, dir: &str) -> bool {
        self.get(dir).is_some_and(|i| i.remove && !i.dropped)
    }

    pub fn has(&self, dir: &str) -> bool {
        self.get(dir).is_some()
    }

    pub fn dirs(&self) -> Vec<String> {
        self.0.iter().map(|(dir, _)| dir.clone()).collect()
    }

    pub fn added(&self) -> Vec<String> {
        self.0.iter().filter(|(_, i)| i.add).map(|(dir, _)| dir.clone()).collect()
    }

    // What Chrome's list will say once the queue is in.
    pub fn overlay(&self, profile: &mut Profile) {
        if let Some(item) = self.get(&profile.dir).filter(|i| !i.remove) {
            if let Some(name) = &item.name {
                profile.name = name.clone();
            }
            if item.avatar >= 0 {
                profile.avatar = item.avatar;
            }
        }
    }
}

// ----------------------------------------------------------- the watcher --
#[derive(Default)]
pub struct LiveState {
    pids: RefCell<Option<(Instant, Vec<u32>)>>,
    last_try: HashMap<String, Instant>,
    unmet: HashMap<String, Instant>,
    intro_tries: HashMap<String, u32>,
    drop_tries: HashMap<String, u32>,
    unlisted: HashMap<String, Instant>,
    ghost_seen: HashMap<String, Instant>,
    stand_in_made: HashMap<String, Instant>,
    next_ghost_look: Option<Instant>,
}

fn since(map: &mut HashMap<String, Instant>, dir: &str) -> Option<Duration> {
    let known = map.get(dir).map(|at| at.elapsed());
    if known.is_none() {
        map.insert(dir.to_string(), Instant::now());
    }
    known
}

// Opens a file for itself alone: refused when Chrome holds it.
fn alone(path: &Path) -> std::io::Result<fs::File> {
    fs::OpenOptions::new().read(true).share_mode(0).open(path)
}

// Can everything in it be read? Quicker than folder_free, which tries
// thousands of extension files: Chrome opens these for itself alone for as
// long as it has the profile loaded.
pub fn readable(folder: &Path) -> bool {
    ["History", "Web Data", "Login Data", r"Network\Cookies", "Cookies"].iter().all(|name| match alone(&folder.join(name)) {
        Ok(_) => true,
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    })
}

// Free means Chrome holds none of its files. A loaded profile keeps well over
// a hundred of them locked.
pub fn folder_free(folder: &Path) -> bool {
    fn free(folder: &Path) -> std::io::Result<bool> {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                if !free(&entry.path())? {
                    return Ok(false);
                }
            } else if let Err(error) = alone(&entry.path()) {
                use std::io::ErrorKind::{NotFound, PermissionDenied};
                // 32 is "in use"; no permission at all is not Chrome's doing.
                if error.raw_os_error() == Some(32) || !matches!(error.kind(), NotFound | PermissionDenied) {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
    !folder.is_dir() || free(&long(folder)).unwrap_or(false)
}

fn names(names: &[String]) -> String {
    let quoted: Vec<String> = names.iter().map(|n| format!("\"{n}\"")).collect();
    match quoted.split_last() {
        None => "those profiles".into(),
        Some((one, [])) => one.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}

// The folder a Chrome was started on, or None for the usual one.
fn root_in(line: &str) -> Option<&str> {
    const FLAG: &str = "--user-data-dir=";
    let at = line.to_ascii_lowercase().find(FLAG)?;
    let rest = line[at + FLAG.len()..].trim_start();
    Some(match rest.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next().unwrap_or(""),
        // Chrome's own children and shortcuts can quote the whole flag.
        None => rest.split(" --").next().unwrap_or("").trim_end_matches('"').trim(),
    })
}

const STAND_IN: &str = "Profile Studio stand-in.txt";

impl Core {
    // Only the Chrome on the normal User Data folder counts: a separate one
    // keeps its own list and is left alone.
    pub fn main_pids(&self) -> Vec<u32> {
        if let Some((at, pids)) = &*self.live.pids.borrow() {
            if at.elapsed() < Duration::from_millis(800) {
                return pids.clone();
            }
        }
        // Without the process list, assume the worst: Chrome is open.
        let found = wins::chrome_processes().unwrap_or_else(|| vec![(0, String::new())]);
        let ours = |line: &str| match root_in(line) {
            Some(root) => self.is_main_root(Path::new(root)),
            None => self.is_main_root(&Paths::chrome_default()),
        };
        let pids: Vec<u32> = found
            .into_iter()
            .filter(|(pid, line)| *pid == 0 || (!line.to_ascii_lowercase().contains("--type=") && ours(line)))
            .map(|(pid, _)| pid)
            .collect();
        *self.live.pids.borrow_mut() = Some((Instant::now(), pids.clone()));
        pids
    }

    pub fn main_running(&self) -> bool {
        !self.main_pids().is_empty()
    }

    pub fn recheck(&self) {
        *self.live.pids.borrow_mut() = None;
    }

    pub fn is_main_root(&self, root: &Path) -> bool {
        same_path(root, &self.paths.user_root)
    }

    // ------------------------------------------------- freeing profiles --
    // Closes the Chrome windows of just these profiles and waits until Chrome
    // has let go of their folders. Everything else stays open. ask is false
    // when the person was already told that the windows will close.
    pub fn free_profiles(&mut self, profiles: &[Profile], because: &str, ask: bool, is_free: fn(&Path) -> bool) -> bool {
        if profiles.is_empty() || !self.main_running() {
            return true;
        }
        let mut windows: Vec<Win> = Vec::new();
        let mut named = Vec::new();
        for profile in profiles {
            let own = self.windows_of_profile(profile);
            if !own.is_empty() {
                named.push(profile.name.clone());
            }
            windows.extend(own);
        }
        if !windows.is_empty() && ask {
            let body = format!(
                "Chrome is open. For {because}, the Chrome {} of {} will close now.\n\nEvery other profile stays open. \
                 Their tabs come back when they reopen, but anything half-typed into a page in those windows is lost.",
                if windows.len() == 1 { "window" } else { "windows" },
                names(&named)
            );
            if !self.confirm("Close those windows?", &body, Buttons::OkCancel, Tone::Question) {
                return false;
            }
        }
        windows.into_iter().for_each(wins::close);

        let deadline = Instant::now() + Duration::from_secs(15);
        while !profiles.iter().all(|p| self.windows_of_profile(p).is_empty() && is_free(&p.folder())) {
            if Instant::now() > deadline {
                let held: Vec<String> =
                    profiles.iter().filter(|p| !is_free(&p.folder())).map(|p| p.name.clone()).collect();
                let body = format!(
                    "Chrome is still holding {} even with {} windows closed. Usually an extension or app that keeps \
                     running in the background does that.\n\nNothing was changed. Close Chrome completely and try again.",
                    names(if held.is_empty() { &named } else { &held }),
                    if held.len() == 1 { "its" } else { "their" }
                );
                self.tell("Chrome still has it open", &body, Tone::Info);
                return false;
            }
            self.rest(250);
        }
        true
    }

    // Opens a profile so its last session comes back, the way clicking it in
    // Chrome's menu would. No --new-window: that skips the restore.
    pub fn launch(&mut self, profile: &Profile) {
        self.open_website(profile, "");
    }

    // Opens the profile, with a website as a new tab unless it is "".
    pub fn open_website(&mut self, profile: &Profile, website: &str) {
        let exe = self.chrome();
        if !Path::new(&exe).is_file() {
            return;
        }
        self.prevent_badges(); // the last moment it can be set
        let sites: Vec<String> = Some(website.to_string()).filter(|w| !w.is_empty()).into_iter().collect();
        if let Err(error) = start(&exe, profile, QUIET, &sites) {
            self.host.status(&format!("Chrome could not be started: {error}"));
        }
        self.recheck();
        self.taskbar.forget(); // so its window gets its picture straight away
    }

    // --------------------------------------------------- the queue's edits --
    fn save_queue(&self) {
        if let Err(error) = self.queue.save(&self.paths.file("chrome-pending.json")) {
            self.host.status(&format!("Changes waiting for Chrome could not be saved: {error}"));
        }
    }

    pub fn queue_remove(&mut self, dir: &str) {
        *self.queue.slot(dir) = Pending { remove: true, ..Default::default() };
        self.live.drop_tries.remove(dir);
        self.save_queue();
    }

    // Ties a removal to the archived copy, so a blank one built by Chrome can
    // be swapped for the real profile.
    pub fn link_archive(&mut self, dir: &str, id: &str) {
        if self.queue.get(dir).is_some_and(|i| i.remove) {
            self.queue.slot(dir).archive = id.into();
            self.save_queue();
        }
    }

    pub fn queue_add(&mut self, dir: &str, name: &str, slot: i32) {
        *self.queue.slot(dir) = Pending { add: true, name: Some(name.into()), avatar: slot, ..Default::default() };
        self.live.unmet.remove(dir);
        self.live.intro_tries.remove(dir);
        self.save_queue();
    }

    pub fn queue_set(&mut self, dir: &str, name: Option<&str>, slot: i32) {
        let item = self.queue.slot(dir);
        item.remove = false;
        item.dropped = false;
        item.stand_in = false;
        if let Some(name) = name {
            item.name = Some(name.into());
        }
        if slot >= 0 {
            item.avatar = slot;
        }
        self.live.unmet.remove(dir);
        self.save_queue();
    }

    // Writes the queue into Local State. Only ever with the main Chrome shut.
    // True when something was written.
    pub fn apply_queue(&mut self) -> Res<bool> {
        if self.queue.0.is_empty() {
            return Ok(false);
        }
        self.recheck();
        if self.main_running() {
            return Ok(false);
        }
        let root = self.paths.user_root.clone();
        let state_path = Core::state_path(&root);
        if state_path.exists() {
            back_up_once(&state_path)?;
            let mut state = jsn::read(&state_path)?;
            self.write_queue_into(&root, jsn::child(&mut state, "profile"));
            jsn::write(&state_path, &state)?;
        }
        self.queue.0.clear();
        self.save_queue();
        Ok(true)
    }

    fn write_queue_into(&self, root: &Path, profile_root: &mut Obj) {
        let mut order = jsn::list(profile_root, "profiles_order").to_vec();
        let is = |o: &Value, dir: &str| o.as_str().is_some_and(|s| s.eq_ignore_ascii_case(dir));
        let cache = jsn::child(profile_root, "info_cache");
        for (dir, item) in &self.queue.0 {
            let folder = root.join(dir);
            if item.dropped || item.remove {
                if item.dropped {
                    // Chrome did this one itself; only the stand-in may be left.
                    if item.stand_in {
                        let _ = fs::remove_dir_all(&folder);
                    }
                    if folder.is_dir() {
                        continue;
                    }
                } else if folder.is_dir() {
                    // A blank profile Chrome built there, which the watcher
                    // could not swap back: recycled, never deleted.
                    let _ = recycle(&folder);
                }
                cache.remove(dir);
                order.retain(|o| !is(o, dir));
                continue;
            }
            if !folder.is_dir() {
                continue;
            }
            let info = jsn::child(cache, dir);
            if let Some(name) = &item.name {
                info.insert("name".into(), json!(name));
                info.insert("shortcut_name".into(), json!(name));
                info.insert("is_using_default_name".into(), json!(false));
            }
            if item.avatar >= 0 {
                info.insert("avatar_icon".into(), json!(avatar::url(item.avatar)));
                info.insert("use_gaia_picture".into(), json!(false));
                info.insert("is_using_default_avatar".into(), json!(false));
            }
            if item.add {
                info.entry("background_apps").or_insert(json!(false));
                if !order.iter().any(|o| is(o, dir)) {
                    order.push(json!(dir));
                }
            }
        }
        // Chrome starts in the last profile used. If that one is gone it would
        // rebuild it blank, so it is pointed at one that still exists.
        let listed: HashSet<String> = cache.keys().cloned().collect();
        let there = |dir: &str| listed.contains(dir) && root.join(dir).is_dir();
        let last_used = jsn::str_or(profile_root, "last_used", "");
        if !last_used.is_empty() && !there(&last_used) {
            match order.iter().filter_map(Value::as_str).find(|dir| there(dir)) {
                Some(dir) => profile_root.insert("last_used".into(), json!(dir)),
                None => profile_root.remove("last_used"),
            };
        }
        if let Some(Value::Array(active)) = profile_root.get_mut("last_active_profiles") {
            active.retain(|o| o.as_str().is_some_and(|dir| listed.contains(dir)));
        }
        profile_root.insert("profiles_order".into(), Value::Array(order));
    }

    // --------------------------------------------------- moving a profile --
    // Chrome keeps its own copy of every profile's name and picture and
    // ignores a new one in Preferences. A folder it has never seen is read
    // fresh, though, so a rename or new picture with Chrome open moves the
    // profile to a new folder. Opening the old entry is sent on to the new.
    // Returns the profile in its new folder, or None if it stayed put, and
    // whether it had a window open.
    pub fn relocate(&mut self, profile: &Profile, because: &str, ask: bool) -> (Option<Profile>, bool) {
        let was_open = !self.windows_of_profile(profile).is_empty();
        if !self.free_profiles(std::slice::from_ref(profile), because, ask, folder_free) {
            return (None, was_open);
        }
        let moved = self.next_dir().and_then(|dir| {
            let moved = Profile { dir, google_photo: None, ..profile.clone() };
            fs::rename(profile.folder(), moved.folder()).map(|_| moved).map_err(text)
        });
        let moved = match moved {
            Ok(moved) => moved,
            Err(error) => {
                let again = if was_open { " Open it again from the list." } else { "" };
                let body = format!(
                    "Could not move \"{}\" to its new folder: {error}\n\nNothing was changed.{again}",
                    profile.name
                );
                self.tell("Not changed", &body, Tone::Info);
                return (None, was_open);
            }
        };
        // Chrome starts a folder it has not opened before on a New Tab unless
        // it is set to continue where it left off.
        let _ = self.set_restore_session(&moved.folder());
        self.queue_add(&moved.dir, &profile.name, profile.avatar);
        *self.queue.slot(&profile.dir) = Pending { remove: true, moved: moved.dir.clone(), ..Default::default() };
        self.save_queue();

        // Everything the app knows about it follows it, and the old folder is
        // not mistaken for a deletion in Chrome.
        self.move_note(&profile.key(), &moved.key());
        self.archive_moved(&profile.key(), &moved.key());
        self.mark_handled(&profile.key());
        self.save_archive();
        self.drop_safety_copy(&profile.key());
        self.taskbar.forget();
        (Some(moved), was_open)
    }

    // Closes and clears the blank profile Chrome built in a folder whose real
    // one lives elsewhere. False when Chrome will not let go of it yet.
    fn clear_blank(&mut self, dir: &str) -> bool {
        let blank = Profile::at(&self.paths.user_root, dir);
        self.windows_of_profile(&blank).into_iter().for_each(wins::close);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !folder_free(&blank.folder()) {
            if Instant::now() > deadline {
                return false;
            }
            self.rest(250);
        }
        fs::remove_dir_all(long(&blank.folder())).is_ok()
    }

    // Chrome's old entry for a moved profile was opened: the real one opens.
    fn redirect(&mut self, dir: &str, moved_to: &str) -> Option<String> {
        if !self.clear_blank(dir) {
            return None;
        }
        // Moved more than once: follow it to where it is now.
        let mut to = moved_to.to_string();
        for _ in 0..10 {
            match self.queue.get(&to).map(|i| i.moved.clone()).filter(|m| !m.is_empty()) {
                Some(next) => to = next,
                None => break,
            }
        }
        let real = Profile::at(&self.paths.user_root, &to);
        if !real.folder().is_dir() {
            return None;
        }
        let real = self.find(&real.key()).unwrap_or(real);
        let open = self.windows_of_profile(&real);
        if open.is_empty() {
            self.launch(&real);
        }
        open.into_iter().for_each(wins::bring_to_front);
        Some(format!("Chrome's old menu entry was opened, so \"{}\" was opened instead.", real.name))
    }

    // Someone opened a parked profile from Chrome's menu, so Chrome built a
    // blank one. The real one goes back in its place and opens again.
    fn reclaim(&mut self, dir: &str, archive_id: &str) -> Option<String> {
        let entry = self.archived(archive_id)?.clone();
        // Already back, in another folder: the old entry is sent there.
        if entry.restored && !entry.restored_key.is_empty() {
            let back = self.find(&entry.restored_key)?;
            return self.redirect(dir, &back.dir);
        }
        if entry.restored || !self.archived_folder(&entry.id).is_dir() {
            return None;
        }
        // A parked single profile has no project; it comes back plain.
        let project = self.project(&entry.project);
        if (project.is_none() && !entry.project.is_empty()) || !self.clear_blank(dir) {
            return None;
        }
        self.queue.0.retain(|(d, _)| !d.eq_ignore_ascii_case(dir));
        self.save_queue();
        let said = self.reopen(project.as_ref(), std::slice::from_ref(&entry.id), Some(dir));
        self.taskbar.forget();
        let first = said.first().cloned().unwrap_or_default();
        if !self.archived(&entry.id).is_some_and(|e| e.restored) {
            return Some(first); // it could not be brought back; this says why
        }
        let from = project.map(|p| format!(" from \"{}\"", p.name)).unwrap_or_default();
        let more = if said.len() > 1 { format!("  {first}") } else { String::new() };
        Some(format!(
            "\"{}\" was opened from Chrome's menu, so it was brought back{from} with its tabs and logins.{more}",
            entry.name
        ))
    }

    // Every two seconds, between commands.
    pub fn live_tick(&mut self) {
        if let Some(said) = self.clear_ghosts() {
            self.say_changed(&said);
        }
        if self.queue.0.is_empty() {
            self.prevent_badges();
            return;
        }
        self.recheck();
        if !self.main_running() {
            if self.apply_queue() == Ok(true) {
                self.say_changed("Chrome closed, so its profile list was brought up to date.");
            }
            self.prevent_badges();
            return;
        }
        for dir in self.queue.dirs() {
            let Some(item) = self.queue.get(&dir).cloned() else { continue };
            if !item.remove || item.dropped || (item.stand_in && !self.settle_stand_in(&dir)) {
                continue;
            }
            if !self.paths.user_root.join(&dir).is_dir() {
                self.drop_entry(&dir);
                continue;
            }
            if self.live.last_try.get(&dir).is_some_and(|at| at.elapsed().as_secs() < 10) {
                continue;
            }
            self.live.last_try.insert(dir.clone(), Instant::now());
            let said =
                if item.moved.is_empty() { self.reclaim(&dir, &item.archive) } else { self.redirect(&dir, &item.moved) };
            if let Some(said) = said.filter(|s| !s.is_empty()) {
                self.say_changed(&said);
            }
        }
        self.introduce_next();
    }

    fn say_changed(&self, line: &str) {
        self.host.status(line);
        self.host.changed();
    }

    // Chrome's own list as last written to disk, a few seconds behind. When it
    // cannot be read the profile counts as listed.
    fn chrome_lists(&self, dir: &str) -> bool {
        jsn::read(&Core::state_path(&self.paths.user_root))
            .map_or(true, |s| jsn::at(&s, &["profile", "info_cache"]).is_some_and(|c| c.contains_key(dir)))
    }

    // --------------------------------------- profiles Chrome has not met --
    // A running Chrome lists a new profile only once it has been opened. So
    // each is opened for a moment, hidden, one at a time.
    fn introduce_next(&mut self) {
        let exe = self.chrome();
        if !Path::new(&exe).is_file() || wins::windows_of(&self.main_pids()).is_empty() {
            return;
        }
        for dir in self.queue.added() {
            let profile = Profile::at(&self.paths.user_root, &dir);
            let preferences = profile.folder().join("Preferences");
            if !preferences.exists() || self.chrome_lists(&dir) || !self.windows_of_profile(&profile).is_empty() {
                self.live.unmet.remove(&dir);
                continue;
            }
            // Chrome's list on disk runs behind, and the app may still have
            // just written the profile's name or picture.
            let waited = since(&mut self.live.unmet, &dir).is_some_and(|w| w.as_secs() >= 10);
            let tries = self.live.intro_tries.get(&dir).copied().unwrap_or(0);
            if !waited || age(&preferences).is_none_or(|a| a.as_secs() < 10) || tries >= 3 {
                continue;
            }
            self.live.intro_tries.insert(dir.clone(), tries + 1);
            self.introduce(&exe, &profile);
            self.live.unmet.insert(dir, Instant::now() + Duration::from_secs(20));
            return;
        }
    }

    fn introduce(&mut self, exe: &str, profile: &Profile) {
        let before = wins::foreground();
        // A title of its own, so only this window is hidden and closed.
        let mark = format!("ProfileStudio-{}-{}", profile.dir.replace(' ', "-"), unique());
        let flags = format!("{QUIET} --window-size=200,120 --app=\"data:text/html,<title>{mark}</title>\"");
        if start(exe, profile, &flags, &[]).is_err() {
            return;
        }
        let mut window: Option<Win> = None;
        let mut asked: Option<Instant> = None;
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline {
            if window.is_none() {
                window = wins::windows_of(&self.main_pids()).into_iter().find(|w| wins::title_of(*w).contains(&mark));
                window.into_iter().for_each(wins::hide);
            }
            if let Some(win) = window {
                if !wins::exists(win) {
                    break;
                }
                if asked.is_none_or(|at| at.elapsed().as_millis() >= 500) {
                    asked = Some(Instant::now());
                    wins::close(win);
                }
            }
            self.rest(10);
        }
        if window.is_none() {
            return;
        }
        if before != 0 && wins::foreground() != before {
            wins::set_foreground(before);
        }
        // Until Chrome lets go of it, or it was opened for real meanwhile.
        let deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < deadline && self.windows_of_profile(profile).is_empty() && !readable(&profile.folder()) {
            self.rest(100);
        }
        self.taskbar.badges_back = true;
    }

    // ----------------------------------------- entries without a folder --
    // Chrome goes on listing a profile whose folder is gone, and opening it
    // there would build a blank one. Such an entry is taken off the list.
    fn clear_ghosts(&mut self) -> Option<String> {
        if self.live.next_ghost_look.is_some_and(|at| Instant::now() < at) {
            return None;
        }
        self.live.next_ghost_look = Some(Instant::now() + Duration::from_secs(10));
        let root = self.paths.user_root.clone();
        let state = jsn::read(&Core::state_path(&root)).ok()?;
        let mut ghosts: Vec<(String, String)> = Vec::new();
        let mut waiting = false;
        for (dir, value) in jsn::at(&state, &["profile", "info_cache"])? {
            let Some(info) = value.as_object() else { continue };
            if !dir.to_lowercase().starts_with("profile ") {
                continue;
            }
            if self.queue.has(dir) || root.join(dir).is_dir() {
                self.live.ghost_seen.remove(dir);
                continue;
            }
            // Chrome lists a profile it is making a moment before its folder
            // is there, so it has to stay this way for a while.
            match since(&mut self.live.ghost_seen, dir) {
                Some(gone) if gone.as_secs() >= 30 => ghosts.push((dir.clone(), jsn::str_or(info, "name", ""))),
                _ => waiting = true,
            }
        }
        // All of them together: two entries can be the same profile.
        if waiting || ghosts.is_empty() {
            return None;
        }
        let everyone = self.list_all();
        let key = |dir: &str| Profile::at(&root, dir).key();
        let mut back = Vec::new();
        for (_, name) in ghosts.iter().filter(|(_, name)| !name.is_empty()) {
            // Of several entries with this name, one knows the picture.
            let same: Vec<_> = ghosts.iter().filter(|(_, n)| n == name).map(|(dir, _)| self.note(&key(dir))).collect();
            let note = same.iter().find(|n| n.has_picture()).or(same.first());
            back.extend(self.bring_back_lost(name, note, &everyone).map(|e| e.name));
        }
        for (dir, _) in &ghosts {
            self.forget_note(&key(dir));
            self.live.ghost_seen.remove(dir);
            self.queue_remove(dir); // apply_queue or drop_entry does the rest
        }
        Some(if back.is_empty() {
            "Old entries were taken out of Chrome's profile list.".into()
        } else {
            format!("\"{}\" had lost its folder, so its saved copy is back, parked.", back.join("\", \""))
        })
    }

    fn mark_dropped(&mut self, dir: &str) {
        if self.queue.get(dir).is_some_and(|i| i.remove) {
            self.queue.slot(dir).dropped = true;
            self.save_queue();
            self.taskbar.badges_back = true;
        }
    }

    // Where an entry stands whose stand-in was opened earlier. True when it is
    // to be started over.
    fn settle_stand_in(&mut self, dir: &str) -> bool {
        // Off the list: Chrome has dealt with it.
        if !self.chrome_lists(dir) {
            self.mark_dropped(dir);
            return false;
        }
        // Still listed a good while later: Chrome never took it up.
        if since(&mut self.live.stand_in_made, dir).is_none_or(|w| w.as_secs() < 60) {
            return false;
        }
        let folder = self.paths.user_root.join(dir);
        if folder.is_dir() {
            let ours = folder.join(STAND_IN).exists();
            if !ours || !folder_free(&folder) || fs::remove_dir_all(&folder).is_err() {
                return false;
            }
        }
        self.queue.slot(dir).stand_in = false;
        self.save_queue();
        true
    }

    // Takes a parked or moved profile out of Chrome's menu while Chrome runs.
    // Its own data has already left this folder: what is opened here is an
    // empty stand-in, and Chrome deletes only that.
    fn drop_entry(&mut self, dir: &str) {
        let exe = self.chrome();
        // Chrome on its way out is left alone; apply_queue does the rest then.
        if !Path::new(&exe).is_file() || wins::windows_of(&self.main_pids()).is_empty() {
            return;
        }
        // Brought back and parked again without ever being opened: Chrome does
        // not know it. Its list on disk runs a little behind, hence the wait.
        if !self.chrome_lists(dir) {
            if since(&mut self.live.unlisted, dir).is_some_and(|w| w.as_secs() >= 15) {
                self.live.unlisted.remove(dir);
                self.mark_dropped(dir);
            }
            return;
        }
        self.live.unlisted.remove(dir);
        let tries = self.live.drop_tries.entry(dir.to_string()).or_insert(0);
        if *tries >= 3 {
            return;
        }
        *tries += 1;
        self.queue.slot(dir).stand_in = true;
        self.save_queue();
        self.live.stand_in_made.insert(dir.to_string(), Instant::now());

        let stand_in = Profile::at(&self.paths.user_root, dir);
        let folder: PathBuf = stand_in.folder();
        let mut prefs = Obj::new();
        jsn::child(&mut prefs, "profile").insert("ephemeral_mode".into(), json!(true));
        let mark = "Made by Chrome Profile Studio to clear an old entry from Chrome's menu.";
        let made = fs::create_dir_all(&folder)
            .and_then(|_| fs::write(folder.join(STAND_IN), mark))
            .map_err(text)
            .and_then(|_| jsn::write(&folder.join("Preferences"), &prefs));
        if made.is_err() || start(&exe, &stand_in, &format!("{QUIET} about:blank"), &[]).is_err() {
            return;
        }
        // Its window is hidden and closed the moment it shows.
        let mut closed: HashSet<Win> = HashSet::new();
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut next_look = Instant::now();
        while folder.is_dir() && Instant::now() < deadline {
            // An extension Chrome is still adding can keep the folder busy
            // until Chrome exits. Off the list is what counts.
            if !closed.is_empty() && Instant::now() >= next_look {
                if !self.chrome_lists(dir) {
                    break;
                }
                next_look = Instant::now() + Duration::from_secs(1);
            }
            for win in self.windows_of_profile(&stand_in) {
                if closed.insert(win) {
                    wins::hide(win);
                    wins::close(win);
                }
            }
            self.rest(if closed.is_empty() { 15 } else { 100 });
        }
        if !self.chrome_lists(dir) {
            self.mark_dropped(dir);
        }
    }
}
