// Chrome's profiles: listing, making, renaming and starting them.
use crate::avatar;
use crate::core::Core;
use crate::jsn::{self, Obj};
use crate::util::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub root: PathBuf, // the Chrome user-data folder it lives in
    pub dir: String,   // its folder there, such as "Profile 63"
    pub name: String,
    pub avatar: i32,
    pub google_photo: Option<PathBuf>,
    pub legacy: bool, // a separate Chrome from the old numbered mode
}

impl Profile {
    pub fn at(root: &Path, dir: &str) -> Profile {
        Profile { root: root.into(), dir: dir.into(), name: dir.into(), avatar: -1, google_photo: None, legacy: false }
    }

    pub fn folder(&self) -> PathBuf {
        self.root.join(&self.dir)
    }

    pub fn key(&self) -> String {
        format!("{}|{}", self.root.display(), self.dir).to_lowercase()
    }
}

pub fn dir_number(dir: &str) -> Option<i64> {
    let head = dir.get(..8)?;
    head.eq_ignore_ascii_case("Profile ").then(|| dir[8..].parse().ok())?
}

pub fn find_chrome() -> String {
    use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86};
    [FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86, FOLDERID_LocalAppData]
        .iter()
        .filter_map(known_folder)
        .map(|base| base.join(r"Google\Chrome\Application\chrome.exe"))
        .find(|path| path.is_file())
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default()
}

// One copy a day of any Chrome file about to be rewritten.
pub fn back_up_once(path: &Path) -> Res<()> {
    let (true, Some(parent)) = (path.exists(), path.parent()) else { return Ok(()) };
    let folder = parent.join("_ProfileStudioBackups");
    fs::create_dir_all(&folder).map_err(text)?;
    let target = folder.join(format!("{}.before_{}", file_name(path), now_day()));
    if !target.exists() {
        fs::copy(path, target).map_err(text)?;
    }
    Ok(())
}

// The folder names Chrome will wipe at its next start.
pub fn deleted_by_chrome(state: &Obj) -> Vec<String> {
    jsn::at(state, &["profiles"]).map(|p| jsn::texts(p, "profile_basenames_deleted")).unwrap_or_default()
}

// What was typed as a website, as a full address. Nothing in it can end
// Chrome's argument.
pub fn full_address(typed: &str) -> String {
    let site = typed.trim().replace('"', "%22").replace(' ', "%20").replace('\\', "%5C");
    let small = site.to_lowercase();
    if site.is_empty() || site.find("://").is_some_and(|at| at > 0) || small.starts_with("about:") {
        return site;
    }
    let local = small.starts_with("localhost") || small.starts_with("127.0.0.1");
    format!("{}{site}", if local { "http://" } else { "https://" })
}

// Why a typed address cannot be opened, or "" when it can.
pub fn website_problem(typed: &str) -> &'static str {
    if typed.trim().is_empty() {
        return "Type or paste a website first.";
    }
    let fine = url::Url::parse(&full_address(typed)).is_ok_and(|uri| {
        let host = uri.host_str().unwrap_or("");
        matches!(uri.scheme(), "http" | "https")
            && !host.is_empty()
            && !host.contains('%')
            && !host.contains("..")
            && (host.find('.').is_some_and(|at| at > 0)
                || host.starts_with('[')
                || host == "localhost"
                || typed.find("://").is_some_and(|at| at > 0))
    });
    if fine {
        ""
    } else {
        "That does not look like a website. Try something like example.com."
    }
}

// The websites a new profile opens the first time: the shared one and its own.
pub fn first_websites(shared: &str, own: &str) -> Vec<String> {
    let mut sites = vec![full_address(shared), full_address(own)];
    if sites[0].eq_ignore_ascii_case(&sites[1]) {
        sites.remove(0);
    }
    sites.retain(|s| !s.is_empty());
    sites
}

pub fn extension_id(store_url: &str) -> Option<String> {
    let uri = url::Url::parse(store_url.trim()).ok()?;
    if uri.scheme() != "https" || !matches!(uri.host_str()?, "chromewebstore.google.com" | "chrome.google.com") {
        return None;
    }
    let found = uri.path_segments()?.map(str::to_lowercase).find(|part| is_extension_id(part));
    found
}

pub fn is_extension_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

pub fn has_extension(profile_folder: &Path, id: &str) -> bool {
    profile_folder.join("Extensions").join(id).is_dir()
}

// Starts Chrome on one profile. The paths and addresses are quoted here.
pub fn start(exe: &str, profile: &Profile, flags: &str, sites: &[String]) -> Res<Child> {
    let mut line = format!("--user-data-dir=\"{}\" --profile-directory=\"{}\"", profile.root.display(), profile.dir);
    if !flags.is_empty() {
        line = format!("{line} {flags}");
    }
    for site in sites {
        line = format!("{line} \"{site}\"");
    }
    Command::new(exe).raw_arg(line).spawn().map_err(text)
}

pub const QUIET: &str = "--no-first-run --no-default-browser-check";

impl Core {
    pub fn state_path(root: &Path) -> PathBuf {
        root.join("Local State")
    }

    pub fn list_all(&self) -> Vec<Profile> {
        let mut found = self.read_profiles(&self.paths.user_root, false);
        // Separate Chromes made by older versions of the numbered mode.
        for entry in fs::read_dir(self.paths.file("Profiles")).into_iter().flatten().flatten() {
            let folder = file_name(&entry.path());
            let Some(number) = folder.strip_prefix("Profile-") else { continue };
            for mut profile in self.read_profiles(&entry.path(), true) {
                profile.name = format!("Profile {number} (separate)");
                found.push(profile);
            }
        }
        found.sort_by(|a, b| a.legacy.cmp(&b.legacy).then_with(|| compare(&a.name, &b.name)));
        found
    }

    fn read_profiles(&self, root: &Path, legacy: bool) -> Vec<Profile> {
        let mut found = Vec::new();
        let Ok(state) = jsn::read(&Self::state_path(root)) else { return found };
        let empty = Obj::new();
        let cache = jsn::at(&state, &["profile", "info_cache"]).unwrap_or(&empty);
        for (dir, value) in cache {
            let Some(info) = value.as_object() else { continue };
            if !root.join(dir).is_dir() || (!legacy && self.queue.is_removed(dir)) {
                continue;
            }
            let mut profile = Profile::at(root, dir);
            profile.legacy = legacy;
            profile.avatar = avatar::from_url(jsn::text_at(info, "avatar_icon").as_deref());
            if let Some(name) = jsn::text_at(info, "name").filter(|n| !n.is_empty()) {
                profile.name = name;
            }
            // Changes waiting for Chrome to exit are part of the app's view.
            if !legacy {
                self.queue.overlay(&mut profile);
            }
            profile.google_photo = self.google_photo(&profile, info);
            found.push(profile);
        }
        if !legacy {
            for dir in self.queue.added() {
                if cache.contains_key(&dir) || !root.join(&dir).is_dir() {
                    continue;
                }
                let mut profile = Profile::at(root, &dir);
                self.queue.overlay(&mut profile);
                found.push(profile);
            }
        }
        found
    }

    // The Google account photo a profile wears. Chrome's list and the
    // profile's own settings can disagree while Chrome runs; an open window
    // goes by the profile's settings.
    pub fn google_photo(&self, profile: &Profile, info: &Obj) -> Option<PathBuf> {
        let file = jsn::text_at(info, "gaia_picture_file_name").filter(|f| !f.is_empty())?;
        if self.note(&profile.key()).has_picture() {
            return None;
        }
        let path = profile.folder().join(Path::new(&file).file_name()?);
        if !path.is_file() {
            return None;
        }
        if jsn::is_on(info, "use_gaia_picture") {
            return Some(path);
        }
        // The list is read often and this file can be large.
        let prefs = profile.folder().join("Preferences");
        let written = modified(&prefs)?;
        let known = self.photo_seen.borrow().get(&prefs).copied();
        let on = match known {
            Some((when, on)) if when == written => on,
            _ => {
                let read = jsn::read(&prefs).ok()?;
                let on = jsn::at(&read, &["profile"]).is_some_and(|p| jsn::is_on(p, "using_gaia_avatar"));
                self.photo_seen.borrow_mut().insert(prefs, (written, on));
                on
            }
        };
        on.then_some(path)
    }

    pub fn name_exists(&self, name: &str) -> bool {
        self.list_all().iter().any(|p| same_text(&p.name, name))
    }

    // name, or name (2), name (3)... until nobody wears it.
    pub fn free_name(&self, name: &str) -> String {
        let everyone = self.list_all();
        let taken = |n: &str| everyone.iter().any(|p| same_text(&p.name, n));
        if !taken(name) {
            return name.to_string();
        }
        (2..).map(|n| format!("{name} ({n})")).find(|n| !taken(n)).expect("numbers do not run out")
    }

    pub fn find(&self, key: &str) -> Option<Profile> {
        let key = key.to_lowercase();
        self.list_all().into_iter().find(|p| p.key() == key)
    }

    // A folder name is never used twice. Chrome keeps the names of profiles
    // deleted or parked while it ran, and wipes those folders at its next
    // start, also when a new profile has been put there since.
    pub fn next_dir(&self) -> Res<String> {
        let root = &self.paths.user_root;
        let counter = self.paths.file("last-folder.txt");
        let mut last = 1000;
        if let Some(noted) = fs::read_to_string(&counter).ok().and_then(|t| t.trim().parse::<i64>().ok()) {
            last = last.max(noted);
        }
        // Should that note be lost, everything still known by name counts.
        let mut known: BTreeSet<String> = self.queue.dirs().into_iter().collect();
        known.extend(fs::read_dir(root).into_iter().flatten().flatten().map(|e| file_name(&e.path())));
        if let Ok(state) = jsn::read(&Self::state_path(root)) {
            known.extend(jsn::at(&state, &["profile", "info_cache"]).into_iter().flat_map(|c| c.keys().cloned()));
            known.extend(deleted_by_chrome(&state));
        }
        known.extend(self.handled_dirs());
        for number in known.iter().filter_map(|dir| dir_number(dir)).filter(|n| *n < 1_000_000) {
            last = last.max(number);
        }
        last += 1;
        fs::create_dir_all(&self.paths.app_root).map_err(text)?;
        fs::write(&counter, last.to_string()).map_err(text)?;
        Ok(format!("Profile {last}"))
    }

    // Makes a complete, named profile without Chrome's help.
    pub fn create_profile(&mut self, name: &str, slot: i32, restore_session: bool) -> Res<Profile> {
        let root = self.paths.user_root.clone();
        fs::create_dir_all(&root).map_err(text)?;
        let state_path = Self::state_path(&root);
        back_up_once(&state_path)?;
        let dir = self.next_dir()?;
        let mut made = Profile::at(&root, &dir);
        made.name = name.into();
        made.avatar = slot;
        fs::create_dir_all(made.folder()).map_err(text)?;

        if self.main_running() {
            self.queue_add(&dir, name, slot);
        } else {
            let mut state = jsn::read(&state_path)?;
            let info = json!({
                "name": name, "avatar_icon": avatar::url(slot), "use_gaia_picture": false,
                "is_using_default_avatar": false, "is_using_default_name": false,
                "is_consented_primary_account": false, "background_apps": false, "shortcut_name": name,
            });
            jsn::child_at(&mut state, &["profile", "info_cache"]).insert(dir.clone(), info);
            let profile = jsn::child(&mut state, "profile");
            let mut order = jsn::list(profile, "profiles_order").to_vec();
            if !order.iter().any(|o| o.as_str() == Some(&dir)) {
                order.push(json!(dir));
            }
            profile.insert("profiles_order".into(), Value::Array(order));
            jsn::write(&state_path, &state)?;
        }

        // Chrome reads the name and picture from here when it takes in a
        // profile it was not told about. Without exit_type it shows the
        // "didn't shut down correctly" bar.
        let mut prefs = Obj::new();
        let profile = json!({
            "name": name, "avatar_index": slot, "using_default_name": false,
            "using_default_avatar": false, "exit_type": "Normal",
        });
        prefs.insert("profile".into(), profile);
        jsn::write(&made.folder().join("Preferences"), &prefs)?;
        if restore_session {
            self.set_restore_session(&made.folder())?;
        }
        Ok(made)
    }

    // True when this profile's Chrome runs, so edits to its list must wait.
    fn live_for(&self, profile: &Profile) -> bool {
        !profile.legacy && self.is_main_root(&profile.root) && self.main_running()
    }

    // Changes the profile's entry in Chrome's list, and its own settings.
    fn edit(&self, profile: &Profile, live: bool, info: &[(&str, Value)], own: &[(&str, Value)]) -> Res<()> {
        let put = |into: &mut Obj, values: &[(&str, Value)]| {
            for (key, value) in values {
                into.insert(key.to_string(), value.clone());
            }
        };
        if !live {
            let state_path = Self::state_path(&profile.root);
            back_up_once(&state_path)?;
            let mut state = jsn::read(&state_path)?;
            put(jsn::child_at(&mut state, &["profile", "info_cache", &profile.dir]), info);
            jsn::write(&state_path, &state)?;
        }
        let prefs_path = profile.folder().join("Preferences");
        if prefs_path.exists() {
            let mut prefs = jsn::read(&prefs_path)?;
            put(jsn::child(&mut prefs, "profile"), own);
            jsn::write(&prefs_path, &prefs)?;
        }
        Ok(())
    }

    pub fn set_avatar(&mut self, profile: &mut Profile, slot: i32) -> Res<()> {
        let live = self.live_for(profile);
        if live {
            self.queue_set(&profile.dir, None, slot);
        }
        let info = [
            ("avatar_icon", json!(avatar::url(slot))),
            ("use_gaia_picture", json!(false)),
            ("is_using_default_avatar", json!(false)),
        ];
        self.edit(profile, live, &info, &[("avatar_index", json!(slot)), ("using_default_avatar", json!(false))])?;
        profile.avatar = slot;
        Ok(())
    }

    pub fn rename(&mut self, profile: &mut Profile, name: &str) -> Res<()> {
        let live = self.live_for(profile);
        if live {
            self.queue_set(&profile.dir, Some(name), -1);
        }
        let info = [("name", json!(name)), ("shortcut_name", json!(name)), ("is_using_default_name", json!(false))];
        self.edit(profile, live, &info, &[("name", json!(name)), ("using_default_name", json!(false))])?;
        profile.name = name.into();
        Ok(())
    }

    // Takes the profile out of Chrome's records and leaves its folder alone.
    pub fn forget_profile(&mut self, profile: &Profile) -> Res<()> {
        if self.live_for(profile) {
            self.queue_remove(&profile.dir);
            return Ok(());
        }
        let state_path = Self::state_path(&profile.root);
        back_up_once(&state_path)?;
        let mut state = jsn::read(&state_path)?;
        jsn::child_at(&mut state, &["profile", "info_cache"]).remove(&profile.dir);
        let root = jsn::child(&mut state, "profile");
        if let Some(Value::Array(order)) = root.get_mut("profiles_order") {
            order.retain(|o| o.as_str() != Some(&profile.dir));
        }
        if jsn::text_at(root, "last_used").as_deref() == Some(&profile.dir) {
            root.remove("last_used");
        }
        jsn::write(&state_path, &state)
    }

    // ---------------------------------------------- the startup setting --
    // "Continue where you left off" is signed, so Chrome throws away a value
    // written without this PC's signature. False, with the file left alone,
    // when that could not be made.
    pub fn set_restore_session(&self, folder: &Path) -> Res<bool> {
        let Some(signature) = crate::signature::get(&self.paths.file("startup-signature.json"), &self.chrome()) else {
            return Ok(false);
        };
        let path = folder.join("Secure Preferences");
        back_up_once(&path)?;
        let mut prefs = jsn::read(&path)?;
        jsn::child(&mut prefs, "session").insert("restore_on_startup".into(), json!(1));
        let macs = jsn::child_at(&mut prefs, &["protection", "macs", "session"]);
        macs.insert("restore_on_startup".into(), json!(signature));
        // Bound to this profile; Chrome writes it again.
        macs.remove("restore_on_startup_encrypted_hash");
        jsn::write(&path, &prefs)?;
        Ok(true)
    }
}

pub fn has_restore_session(folder: &Path) -> bool {
    jsn::read(&folder.join("Secure Preferences"))
        .is_ok_and(|p| jsn::at(&p, &["session"]).is_some_and(|s| jsn::int(s, "restore_on_startup", 0) == 1))
}
