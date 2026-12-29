// Profiles that have left Chrome but whose data this app still holds: deleted
// by hand, or parked.
use crate::avatar;
use crate::core::Core;
use crate::data::Profile;
use crate::jsn::{self, Obj};
use crate::record::Note;
use crate::util::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const DELETED: &str = "deleted";
pub const PARKED: &str = "parked";
pub const TASKBAR_ICON: &str = "Profile Studio Taskbar.ico";

#[derive(Clone, Debug, PartialEq)]
pub struct Archived {
    pub id: String, // its folder in the archive
    pub name: String,
    pub base_name: String,
    pub website: String,
    pub picture: String,
    pub source_sha: String,
    pub original_avatar: i32,
    pub project: String,
    pub reason: String,
    pub when: String,
    pub bytes: u64,
    // False when the data is only the background safety copy, because Chrome
    // did the deleting.
    pub complete: bool,
    pub had_shortcut: bool,
    // Put back into Chrome. The copy is kept all the same until Chrome has
    // been seen to hold on to the profile: a Chrome that was already running
    // writes its own list back on exit and drops folders it does not know.
    pub restored: bool,
    pub restored_as: String,
    pub restored_key: String,
    // From a backup file, which is itself the copy to fall back on: the data
    // moves into Chrome instead of being copied. Not saved.
    pub move_in: bool,
}

impl Default for Archived {
    fn default() -> Archived {
        let none = String::new;
        Archived {
            id: none(),
            name: none(),
            base_name: none(),
            website: none(),
            picture: none(),
            source_sha: none(),
            original_avatar: -1,
            project: none(),
            reason: DELETED.into(),
            when: none(),
            bytes: 0,
            complete: true,
            had_shortcut: false,
            restored: false,
            restored_as: none(),
            restored_key: none(),
            move_in: false,
        }
    }
}

// Chrome rebuilds every one of these by itself, and together they are about
// four fifths of a profile's size.
const THROWAWAY: [&str; 14] = [
    "Cache",
    "Code Cache",
    "GPUCache",
    "Service Worker",
    "GrShaderCache",
    "ShaderCache",
    "GraphiteDawnCache",
    "DawnCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
    "Shared Dictionary",
    "component_crx_cache",
    "extensions_crx_cache",
    "optimization_guide_prediction_model_downloads",
];

// The small, valuable part: tabs, cookies, logins, bookmarks and history.
const ESSENTIAL_FILES: [&str; 11] = [
    "Bookmarks",
    "History",
    "Login Data",
    "Login Data For Account",
    "Web Data",
    "Preferences",
    "Secure Preferences",
    "Favicons",
    "Top Sites",
    "Shortcuts",
    "Affiliation Database",
];
const ESSENTIAL_FOLDERS: [&str; 3] = ["Sessions", "Sessions_Encrypted", "Network"];

pub fn is_throwaway(folder: &str) -> bool {
    THROWAWAY.iter().any(|name| name.eq_ignore_ascii_case(folder))
}

pub fn parse(root: &Obj, handled: &mut BTreeSet<String>) -> Vec<Archived> {
    handled.extend(jsn::texts(root, "handled").into_iter().filter(|k| !k.is_empty()).map(|k| k.to_lowercase()));
    jsn::rows(root, "profiles")
        .map(|v| Archived {
            id: jsn::str_or(v, "id", ""),
            name: jsn::str_or(v, "name", ""),
            base_name: jsn::str_or(v, "baseName", ""),
            website: jsn::str_or(v, "website", ""),
            picture: jsn::str_or(v, "picture", ""),
            source_sha: jsn::str_or(v, "sourceSha", ""),
            original_avatar: jsn::int(v, "originalAvatarIndex", -1) as i32,
            project: jsn::str_or(v, "project", ""),
            reason: jsn::str_or(v, "reason", DELETED),
            when: jsn::str_or(v, "when", ""),
            bytes: jsn::int(v, "kb", 0).max(0) as u64 * 1024,
            complete: jsn::int(v, "complete", 1) != 0,
            had_shortcut: jsn::int(v, "shortcut", 0) != 0,
            restored: jsn::int(v, "restored", 0) != 0,
            restored_as: jsn::str_or(v, "restoredAs", ""),
            restored_key: jsn::str_or(v, "restoredKey", ""),
            move_in: false,
        })
        .filter(|e| !e.id.is_empty())
        .collect()
}

// Copies a profile folder without what Chrome rebuilds. Returns the bytes
// written; missed gets what would not copy.
fn copy_keeping(source: &Path, target: &Path, missed: &mut Vec<String>) -> Res<u64> {
    let mut written = 0;
    fs::create_dir_all(target).map_err(text)?;
    for entry in fs::read_dir(source).map_err(text)? {
        let from = entry.map_err(text)?.path();
        let name = file_name(&from);
        let into = target.join(&name);
        if from.is_dir() {
            if !is_throwaway(&name) {
                written += copy_keeping(&from, &into, missed)?;
            }
            continue;
        }
        match fs::copy(&from, &into) {
            Ok(count) => written += count,
            // One that has gone since the folder was listed is not missed.
            Err(error) if from.exists() => missed.push(format!("{name}: {error}")),
            Err(_) => {}
        }
    }
    Ok(written)
}

// All of it or nothing: the original is deleted after this, so a copy that
// missed a file is removed again and the caller stops.
fn copy_whole(source: &Path, target: &Path) -> Res<u64> {
    let (source, target) = (long(source), long(target));
    let mut missed = Vec::new();
    let copied = copy_keeping(&source, &target, &mut missed).and_then(|written| match missed.first() {
        None => Ok(written),
        Some(first) => Err(format!(
            "{} could not be copied, so nothing was changed. The first was {first}",
            if missed.len() == 1 { "1 file".into() } else { format!("{} files", missed.len()) }
        )),
    });
    if copied.is_err() {
        let _ = fs::remove_dir_all(&target);
    }
    copied
}

fn safety_folder(safety_root: &Path, key: &str) -> PathBuf {
    let safe: Vec<char> = key.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
    safety_root.join(safe[safe.len().saturating_sub(80)..].iter().collect::<String>())
}

fn drop_folder(folder: &Path) {
    if folder.is_dir() {
        let _ = fs::remove_dir_all(long(folder));
    }
}

// Half-written, and not left behind by a run that was killed.
fn being_written(folder: &Path) -> bool {
    age(&folder.join("writing.lock")).is_some_and(|age| age < Duration::from_secs(30 * 60))
}

// Chrome keeps no record of a profile it deleted, so without a copy made
// beforehand there is nothing to bring back. This runs on a thread of its own,
// from a list taken before it started.
pub fn refresh_safety(safety_root: &Path, handled: &Arc<Mutex<BTreeSet<String>>>, everyone: &[(Profile, Note)]) {
    for (profile, note) in everyone {
        let key = profile.key();
        let folder = safety_folder(safety_root, &key);
        let was_handled = || handled.lock().is_ok_and(|h| h.contains(&key));
        // Parked since the list was taken: a copy now would be a phantom.
        if was_handled() {
            drop_folder(&folder);
            continue;
        }
        // Gone since the list was taken: the copy already here is the only
        // record of it, and stays as it is.
        if !profile.folder().is_dir() || fs::create_dir_all(&folder).is_err() {
            continue;
        }
        // Says "not finished yet" to the sweep for as long as this takes.
        let busy = folder.join("writing.lock");
        let _ = fs::write(&busy, now_sortable());
        let _ = copy_safety(profile, note, &folder);
        let _ = fs::remove_file(&busy);
        if was_handled() {
            drop_folder(&folder);
        }
    }
}

fn copy_safety(profile: &Profile, note: &Note, folder: &Path) -> Res<()> {
    let (source, data) = (long(&profile.folder()), long(&folder.join("data")));
    fs::create_dir_all(&data).map_err(text)?;
    for name in ESSENTIAL_FILES {
        let from = source.join(name);
        if from.is_file() {
            let _ = fs::copy(from, data.join(name));
        }
    }
    for name in ESSENTIAL_FOLDERS {
        let from = source.join(name);
        if from.is_dir() {
            copy_keeping(&from, &data.join(name), &mut Vec::new())?;
        }
    }
    let about = json!({
        "name": profile.name,
        "baseName": if note.base_name.is_empty() { &profile.name } else { &note.base_name },
        "website": note.website, "picture": note.picture, "sourceSha": note.source_sha,
        "originalAvatarIndex": note.original_avatar, "project": note.project,
        "userDataDir": profile.root.to_string_lossy(), "key": profile.key(),
    });
    jsn::write(&folder.join("about.json"), about.as_object().expect("made as an object"))
}

impl Core {
    pub fn archive_root(&self) -> PathBuf {
        self.paths.file("Archive")
    }

    pub fn safety_root(&self) -> PathBuf {
        self.paths.file("Safety")
    }

    pub fn archived_folder(&self, id: &str) -> PathBuf {
        self.archive_root().join(id)
    }

    pub fn kept(&self) -> &[Archived] {
        &self.index
    }

    pub fn archived(&self, id: &str) -> Option<&Archived> {
        self.index.iter().find(|e| e.id.eq_ignore_ascii_case(id))
    }

    pub(crate) fn archived_mut(&mut self, id: &str) -> Option<&mut Archived> {
        self.index.iter_mut().find(|e| e.id.eq_ignore_ascii_case(id))
    }

    pub fn deleted(&self) -> Vec<Archived> {
        let mut found: Vec<Archived> = self.index.iter().filter(|e| e.reason == DELETED).cloned().collect();
        found.sort_by(|a, b| b.when.cmp(&a.when));
        found
    }

    // The parked profiles of a project, or with "" those of none.
    pub fn parked_in(&self, project: &str) -> Vec<Archived> {
        let inside = |e: &&Archived| e.reason == PARKED && !e.restored && e.project.eq_ignore_ascii_case(project);
        let mut found: Vec<Archived> = self.index.iter().filter(inside).cloned().collect();
        found.sort_by(|a, b| compare(&a.name, &b.name));
        found
    }

    pub fn archive_bytes(&self) -> u64 {
        self.index.iter().map(|e| e.bytes).sum()
    }

    // ------------------------------------- profiles this app took out itself --
    pub fn was_handled(&self, key: &str) -> bool {
        self.handled.lock().is_ok_and(|h| h.contains(&key.to_lowercase()))
    }

    pub fn mark_handled(&self, key: &str) {
        if let (Ok(mut handled), false) = (self.handled.lock(), key.is_empty()) {
            handled.insert(key.to_lowercase());
        }
    }

    pub fn handled_dirs(&self) -> Vec<String> {
        let last = |key: &String| key.rsplit('|').next().unwrap_or("").to_string();
        self.handled.lock().map(|h| h.iter().map(last).collect()).unwrap_or_default()
    }

    // ---------------------------------------------------------- the index --
    pub fn save_archive(&mut self) {
        if let Err(error) = self.write_index() {
            self.host.status(&format!("The list of kept profiles could not be saved: {error}"));
        }
    }

    // Fails when the list cannot be written, for the callers that must not go
    // on to remove anything unless it was.
    pub(crate) fn write_index(&mut self) -> Res<()> {
        let root = self.archive_root();
        fs::create_dir_all(&root).map_err(text)?;
        let path = root.join("archive.json");
        // Two of our own processes can hold the list at once. Anything only
        // the file knows about is kept, as long as its copy is really there.
        let mut handled = BTreeSet::new();
        let on_disk = parse(&jsn::read_own(&path, &mut self.set_aside)?, &mut handled);
        for other in on_disk {
            if self.archived(&other.id).is_none() && self.archived_folder(&other.id).is_dir() {
                self.index.push(other);
            }
        }
        if let Ok(mut mine) = self.handled.lock() {
            mine.append(&mut handled);
            handled = mine.clone();
        }
        let flag = |on: bool| if on { 1 } else { 0 };
        let items: Vec<Value> = self
            .index
            .iter()
            .map(|e| {
                json!({
                    "id": e.id, "name": e.name, "baseName": e.base_name, "website": e.website,
                    "picture": e.picture, "sourceSha": e.source_sha, "originalAvatarIndex": e.original_avatar,
                    "project": e.project, "reason": e.reason, "when": e.when, "kb": e.bytes / 1024,
                    "complete": flag(e.complete), "restored": flag(e.restored), "restoredAs": e.restored_as,
                    "restoredKey": e.restored_key, "shortcut": flag(e.had_shortcut),
                })
            })
            .collect();
        let mut list = Obj::new();
        list.insert("profiles".into(), Value::Array(items));
        list.insert("handled".into(), json!(handled));
        jsn::write(&path, &list)
    }

    pub fn make_id(&self, name: &str) -> String {
        let stem = Some(slug_40(name)).filter(|s| !s.is_empty()).unwrap_or_else(|| "profile".into());
        let first = format!("{stem}-{}", now_stamp());
        let taken = |id: &str| self.archived(id).is_some() || self.archived_folder(id).exists();
        if !taken(&first) {
            return first;
        }
        (2..).map(|n| format!("{first}-{n}")).find(|id| !taken(id)).expect("numbers do not run out")
    }

    // ----------------------------------------------------------- archiving --
    // Takes a profile out of Chrome and keeps its data. The folder is copied
    // first, listed second, and only then removed.
    pub fn park(&mut self, profile: &Profile, reason: &str, project: &str) -> Res<Archived> {
        let key = profile.key();
        let note = self.note(&key);
        let shortcuts = crate::shell::shortcuts_for(&self.paths.desktops, profile);
        let id = self.make_id(&profile.name);
        let target = self.archived_folder(&id);
        let entry = Archived {
            id: id.clone(),
            name: profile.name.clone(),
            base_name: self.base_name(profile),
            website: note.website,
            picture: note.picture,
            source_sha: note.source_sha,
            original_avatar: note.original_avatar,
            project: project.into(),
            reason: reason.into(),
            when: now_sortable(),
            had_shortcut: !shortcuts.is_empty(),
            bytes: copy_whole(&profile.folder(), &target)?,
            ..Default::default()
        };
        let _ = fs::remove_file(target.join(TASKBAR_ICON));

        // Only once the copy exists and is listed does the profile leave
        // Chrome. With Chrome running that waits in the queue; the link lets
        // the watcher put this copy back if Chrome rebuilds the profile blank.
        self.index.push(entry.clone());
        if let Err(error) = self.write_index().and_then(|_| self.forget_profile(profile)) {
            self.forget_archived(&id);
            return Err(error);
        }
        for path in &shortcuts {
            crate::shell::remove_shortcut(path);
        }
        self.taskbar_remove(profile);
        self.link_archive(&profile.dir, &id);
        if profile.folder().is_dir() && fs::remove_dir_all(long(&profile.folder())).is_err() {
            recycle(&profile.folder())?;
        }
        if profile.legacy {
            drop_folder(&profile.root);
        }
        self.forget_note(&key);
        self.mark_handled(&key);
        self.drop_safety_copy(&key);

        // A copy kept from an earlier restore is older than this one.
        let older: Vec<String> = self
            .index
            .iter()
            .filter(|e| e.restored && is_copy_of(e, &key, &profile.name))
            .map(|e| e.id.clone())
            .collect();
        for id in older {
            self.forget_archived(&id);
        }
        self.save_archive();
        Ok(entry)
    }

    // Rebuilds an archived profile inside Chrome. into_dir puts it in a given,
    // empty folder: the one Chrome still lists it under.
    pub fn bring(&mut self, entry: &Archived, name: &str, into_dir: Option<&str>) -> Res<Profile> {
        let mut made = match into_dir {
            None => self.create_profile(name, avatar::PLACEHOLDER, true)?,
            Some(dir) => {
                let mut made = Profile::at(&self.paths.user_root, dir);
                made.name = name.into();
                made.avatar = avatar::PLACEHOLDER;
                fs::create_dir_all(made.folder()).map_err(text)?;
                made
            }
        };
        // The archived settings go in before the name and avatar are set again.
        let kept = self.archived_folder(&entry.id);
        let moved = if !kept.is_dir() {
            Ok(())
        } else if entry.move_in && into_dir.is_none() {
            // Only what create_profile just wrote is deleted here.
            fs::remove_dir_all(long(&made.folder())).and_then(|_| fs::rename(&kept, made.folder())).map_err(text)
        } else {
            copy_whole(&kept, &made.folder()).map(|_| ())
        };
        if let Err(error) = moved {
            // Not half a profile in Chrome: it leaves, and the copy stays.
            self.forget_profile(&made)?;
            self.link_archive(&made.dir, &entry.id);
            return Err(error);
        }
        self.rename(&mut made, name)?;
        let slot = if avatar::is_picture(entry.original_avatar) { entry.original_avatar } else { avatar::PLACEHOLDER };
        self.set_avatar(&mut made, slot)?;
        self.set_restore_session(&made.folder())?;
        let note = self.note_mut(&made.key());
        note.website = entry.website.clone();
        note.base_name = entry.base_name.clone();
        note.project = entry.project.clone();
        note.original_avatar = slot;
        self.save_notes();
        Ok(self.find(&made.key()).unwrap_or(made))
    }

    pub fn keep_after_restore(&mut self, id: &str, name: &str, key: &str) {
        if let Some(entry) = self.archived_mut(id) {
            entry.restored = true;
            entry.restored_as = name.into();
            entry.restored_key = key.into();
            self.save_archive();
        }
    }

    // A restored profile went to another folder; its kept copy follows it.
    pub fn archive_moved(&mut self, from: &str, to: &str) {
        for entry in self.index.iter_mut().filter(|e| e.restored_key.eq_ignore_ascii_case(from)) {
            entry.restored_key = to.into();
        }
    }

    pub fn restored_is_live(&self, entry: &Archived, everyone: &[Profile]) -> bool {
        if !entry.restored {
            return false;
        }
        if !entry.restored_key.is_empty() {
            let key = entry.restored_key.to_lowercase();
            return everyone.iter().any(|p| p.key() == key && p.folder().is_dir());
        }
        !entry.restored_as.is_empty() && self.looks_live(&entry.restored_as, &entry.base_name, everyone)
    }

    // Copies kept after a restore go once Chrome has the profile, or a newer
    // copy of it exists. Returns how many were cleared.
    pub fn retire_restored(&mut self, everyone: &[Profile]) -> usize {
        let mut done = Vec::new();
        for entry in self.index.iter().filter(|e| e.restored) {
            let superseded = self
                .index
                .iter()
                .any(|o| o.id != entry.id && !o.restored && o.when > entry.when && same_text(&o.name, &entry.restored_as));
            // Still in the queue: Chrome has not accepted it yet.
            let waiting = self.queue.has(entry.restored_key.rsplit('|').next().unwrap_or(""));
            if superseded || (!waiting && self.restored_is_live(entry, everyone)) {
                done.push(entry.id.clone());
            }
        }
        for id in &done {
            self.forget_archived(id);
        }
        done.len()
    }

    // A profile whose folder is gone although Chrome still lists it was lost,
    // not deleted. The copy from its last parking goes back as parked.
    pub fn bring_back_lost(&mut self, name: &str, note: Option<&Note>, everyone: &[Profile]) -> Option<Archived> {
        let mut best: Option<&Archived> = None;
        for entry in &self.index {
            let worn = if entry.restored && !entry.restored_as.is_empty() { &entry.restored_as } else { &entry.name };
            if !same_text(worn, name) {
                continue;
            }
            if !entry.restored {
                return None; // parked or deleted since: nothing was lost
            }
            let usable = entry.reason == PARKED && self.archived_folder(&entry.id).is_dir();
            if usable && best.is_none_or(|b| entry.when > b.when) {
                best = Some(entry);
            }
        }
        let best = best?.clone();
        if self.looks_live(name, name, everyone) || (!best.project.is_empty() && self.project(&best.project).is_none()) {
            return None;
        }
        let entry = self.archived_mut(&best.id)?;
        entry.restored = false;
        entry.restored_as.clear();
        entry.restored_key.clear();
        if let Some(note) = note.filter(|n| !n.picture.is_empty()) {
            entry.picture = note.picture.clone();
            entry.source_sha = note.source_sha.clone();
        }
        let found = entry.clone();
        self.save_archive();
        Some(found)
    }

    pub fn forget_archived(&mut self, id: &str) {
        if id.is_empty() {
            return; // never the archive's own folder
        }
        drop_folder(&self.archived_folder(id));
        self.index.retain(|e| !e.id.eq_ignore_ascii_case(id));
        self.save_archive();
    }

    // ---------------------------------------------------- the safety copy --
    pub fn drop_safety_copy(&self, key: &str) {
        drop_folder(&safety_folder(&self.safety_root(), key));
    }

    pub fn start_safety_copies(&mut self, everyone: &[Profile]) {
        let list: Vec<(Profile, Note)> = everyone.iter().map(|p| (p.clone(), self.note(&p.key()))).collect();
        let (root, handled) = (self.safety_root(), self.handled.clone());
        self.copier = Some(std::thread::spawn(move || refresh_safety(&root, &handled, &list)));
    }

    // A profile with a safety copy that is no longer in Chrome, and was not
    // parked or deleted here, was deleted inside Chrome.
    pub fn collect_chrome_deletions(&mut self, everyone: &[Profile]) -> Vec<Archived> {
        let mut rescued = Vec::new();
        let safety = self.safety_root();
        // Read from the disk, not the list: Chrome can list a profile whose
        // folder is gone, and that is no reason to throw its copy away.
        let here: Vec<&Profile> = everyone.iter().filter(|p| p.folder().is_dir()).collect();
        let live: BTreeSet<String> =
            here.iter().map(|p| file_name(&safety_folder(&safety, &p.key())).to_lowercase()).collect();
        // Not one normal profile means the list could not be read, not that
        // every profile was deleted.
        if !here.iter().any(|p| !p.legacy) {
            return rescued;
        }
        let folders: Vec<PathBuf> = fs::read_dir(&safety).into_iter().flatten().flatten().map(|e| e.path()).collect();
        for folder in folders {
            if !folder.is_dir() || live.contains(&file_name(&folder).to_lowercase()) {
                continue;
            }
            // One copy is written at a time, so this is a short wait.
            for _ in 0..30 {
                if !being_written(&folder) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            if being_written(&folder) {
                continue;
            }
            let data = folder.join("data");
            if !folder.join("about.json").is_file() || !data.is_dir() {
                drop_folder(&folder);
                continue;
            }
            let Ok(about) = jsn::read(&folder.join("about.json")) else { continue };
            let key = jsn::str_or(&about, "key", "");
            if self.was_handled(&key) {
                drop_folder(&folder);
                continue;
            }
            let name = jsn::str_or(&about, "name", "a profile");
            let id = self.make_id(&name);
            let Ok(bytes) = copy_whole(&data, &self.archived_folder(&id)) else { continue };
            let entry = Archived {
                id: id.clone(),
                base_name: jsn::str_or(&about, "baseName", &name),
                name,
                website: jsn::str_or(&about, "website", ""),
                picture: jsn::str_or(&about, "picture", ""),
                source_sha: jsn::str_or(&about, "sourceSha", ""),
                original_avatar: jsn::int(&about, "originalAvatarIndex", -1) as i32,
                when: now_sortable(),
                complete: false,
                bytes,
                ..Default::default()
            };
            self.index.push(entry.clone());
            // Without this the copier, working from an older list, could write
            // the copy back and the same profile would be rescued twice.
            self.mark_handled(&key);
            if self.write_index().is_err() {
                if let Ok(mut handled) = self.handled.lock() {
                    handled.remove(&key.to_lowercase());
                }
                self.forget_archived(&id);
                continue;
            }
            rescued.push(entry);
            drop_folder(&folder);
        }
        rescued
    }

    // Is this name worn by a profile in Chrome right now? A project's member
    // wears its tag, so its plain name is tried too.
    pub fn looks_live(&self, name: &str, base_name: &str, everyone: &[Profile]) -> bool {
        let stem = if base_name.is_empty() { name } else { base_name };
        everyone.iter().filter(|p| p.folder().is_dir()).any(|p| {
            let note = self.note(&p.key());
            (!name.is_empty() && same_text(&p.name, name))
                || (!stem.is_empty() && !note.project.is_empty() && same_text(&note.base_name, stem))
        })
    }
}

fn slug_40(name: &str) -> String {
    prefix_chars(&crate::projects::slug(name, false), 40)
}

fn is_copy_of(entry: &Archived, key: &str, name: &str) -> bool {
    if !entry.restored_key.is_empty() {
        return entry.restored_key.eq_ignore_ascii_case(key);
    }
    // Copies restored by an earlier build recorded only the name.
    !entry.restored_as.is_empty() && same_text(&entry.restored_as, name)
}
