// The backup file: a zip holding a list (backup.json), the chosen profiles'
// folders without what Chrome rebuilds by itself, and their pictures.
// Restoring unpacks a profile as a parked copy and brings it back the way
// unparking does.
//
// Chrome locks cookies and saved passwords to one Windows account on one PC.
// The file carries them still locked and never the key, so they work again
// only where they were made; everything else works on any PC.
use crate::archive::{is_throwaway, Archived, PARKED};
use crate::core::Core;
use crate::data::{is_extension_id, website_problem};
use crate::jsn::{self, Obj};
use crate::projects::{Project, COMMA, FORMATS};
use crate::util::*;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub const EXTENSION: &str = ".cpsbackup";
const LIST: &str = "backup.json";
const KIND: &str = "chrome-profile-studio-backup";
const FORMAT: i64 = 1;
const BAD: &str = "This is not a Chrome Profile Studio backup, or it is damaged.";
const UNSAFE: &str = "This backup is damaged: it holds a file with an unsafe name.";

// What a job stopped with Cancel fails with.
pub const STOPPED: &str = "Stopped.";

// Google Docs Offline and Chrome's payments part come with Chrome.
const BUILT_IN: [&str; 2] = ["ghbmnnjooekpmoecnnnilnnbdlolhkhi", "nmmhkkegccagdldgiimedpiccmgmieda"];
const PICTURES: [&str; 7] = [".png", ".jpg", ".jpeg", ".bmp", ".gif", ".ico", ".webp"];

#[derive(Clone, Debug, Default)]
pub struct Item {
    pub folder: String,  // its folder inside the file
    pub source: PathBuf, // its folder on this PC, when backing up
    pub name: String,
    pub base_name: String,
    pub website: String,
    pub project: String,
    pub picture: String,
    pub source_sha: String,
    pub original_avatar: i32,
    pub parked: bool,
    pub had_shortcut: bool,
    pub extensions: Vec<String>,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Backup {
    pub path: PathBuf,
    pub created: String,
    pub key_id: String,
    pub projects: Vec<Project>,
    pub items: Vec<Item>,
}

fn is_picture_file(path: &str) -> bool {
    PICTURES.contains(&extension(Path::new(path)).as_str())
}

fn is_sha(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

fn extensions_in(folder: &Path) -> Vec<String> {
    let folders = fs::read_dir(folder.join("Extensions")).into_iter().flatten().flatten().filter(|e| e.path().is_dir());
    let ids = folders.map(|e| file_name(&e.path()));
    ids.filter(|id| is_extension_id(id) && !BUILT_IN.contains(&id.as_str())).collect()
}

// Extensions are thousands of tiny files, and Windows checks each one as it is
// opened or made. Most of that is waiting, so many are done at once.
const AT_ONCE: usize = 192;
const WORKERS: usize = 48;
const SMALL: u64 = 512 * 1024;

fn many<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let done = Mutex::new(Vec::with_capacity(items.len()));
    std::thread::scope(|scope| {
        for _ in 0..WORKERS.min(items.len()) {
            scope.spawn(|| loop {
                let at = next.fetch_add(1, Ordering::Relaxed);
                let Some(item) = items.get(at) else { break };
                let made = work(item);
                done.lock().expect("no worker panics while holding this").push((at, made));
            });
        }
    });
    let mut done = done.into_inner().expect("the workers are done");
    done.sort_by_key(|(at, _)| *at);
    done.into_iter().map(|(_, made)| made).collect()
}

fn collect(folder: &Path, into: &mut Vec<(PathBuf, u64)>, missed: &mut Vec<String>) {
    let mut look = || -> std::io::Result<()> {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                into.push((entry.path(), entry.metadata()?.len()));
            } else if !is_throwaway(&file_name(&entry.path())) {
                collect(&entry.path(), into, missed);
            }
        }
        Ok(())
    };
    if look().is_err() {
        missed.push(folder.to_string_lossy().into_owned());
    }
}

fn options(size: u64) -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(1))
        .large_file(size > 0xF000_0000)
}

// Ok(false) when the file cannot be read, and it is then not in the zip. A
// full disk must stop the backup, so failed writes are errors.
fn put(zip: &mut ZipWriter<fs::File>, inside: &str, file: &Path, size: u64) -> Res<bool> {
    let Ok(mut from) = fs::File::open(file) else { return Ok(false) };
    let mut buffer = vec![0u8; 1 << 17];
    let Ok(mut count) = from.read(&mut buffer) else { return Ok(false) };
    zip.start_file(inside, options(size)).map_err(text)?;
    while count > 0 {
        zip.write_all(&buffer[..count]).map_err(text)?;
        match from.read(&mut buffer) {
            Ok(more) => count = more,
            Err(_) => {
                zip.abort_file().map_err(text)?;
                return Ok(false);
            }
        }
    }
    Ok(true)
}

// One line, and no longer than a name can be.
fn plain(value: Option<String>, fallback: &str) -> String {
    let spaced: String = value.unwrap_or_default().chars().map(|c| if (c as u32) < 32 { ' ' } else { c }).collect();
    let cut = prefix_chars(spaced.trim(), 120).trim().to_string();
    if cut.is_empty() {
        fallback.into()
    } else {
        cut
    }
}

// "profiles/12/" at the start of a path inside the file.
fn profile_folder(inside: &str) -> Option<&str> {
    let rest = inside.strip_prefix("profiles/")?;
    let digits = rest.find('/').filter(|n| *n > 0 && rest[..*n].bytes().all(|b| b.is_ascii_digit()))?;
    Some(&inside[..9 + digits + 1])
}

// A path from the file may only ever lead inside the profile's folder.
fn inside(target: &Path, relative: &str) -> Res<PathBuf> {
    let bad = |c: char| (c as u32) < 32 || r#""<>|:*?\"#.contains(c);
    let mut path = target.to_path_buf();
    for step in relative.trim_end_matches('/').split('/') {
        if step.is_empty() || step == "." || step == ".." || step.contains(bad) {
            return Err(UNSAFE.into());
        }
        path.push(step);
    }
    Ok(path)
}

impl Backup {
    pub fn project_of(&self, item: &Item) -> Option<&Project> {
        self.projects.iter().find(|p| p.id == item.project)
    }

    fn list(&self) -> Value {
        let projects: Vec<Value> =
            self.projects.iter().map(|p| json!({"id": p.id, "name": p.name, "tag": p.tag, "format": p.format})).collect();
        let items: Vec<Value> = self
            .items
            .iter()
            .map(|i| {
                json!({
                    "folder": i.folder, "name": i.name, "baseName": i.base_name, "website": i.website,
                    "project": i.project, "picture": i.picture, "sourceSha": i.source_sha, "avatar": i.original_avatar,
                    "parked": i.parked as i32, "shortcut": i.had_shortcut as i32, "extensions": i.extensions,
                })
            })
            .collect();
        json!({
            "kind": KIND, "format": FORMAT, "created": now_sortable(), "keyId": self.key_id,
            "projects": projects, "profiles": items,
        })
    }

    // The error is a line fit to show, for anything that is not a whole backup
    // made by this app.
    pub fn read(path: &Path) -> Res<Backup> {
        let bad = |_| BAD.to_string();
        let mut zip = ZipArchive::new(fs::File::open(path).map_err(text)?).map_err(|_| BAD)?;
        let mut content = Vec::new();
        {
            let list = zip.by_name(LIST).map_err(|_| BAD)?;
            const MOST: u64 = 50 * 1024 * 1024;
            list.take(MOST + 1).read_to_end(&mut content).map_err(|_| BAD)?;
            if content.len() as u64 > MOST {
                return Err(BAD.into());
            }
        }
        let root = jsn::parse(&content).map_err(bad)?;
        if jsn::str_or(&root, "kind", "") != KIND {
            return Err(BAD.into());
        }
        if jsn::int(&root, "format", 0) > FORMAT {
            return Err("This backup was made by a newer Chrome Profile Studio. Update the app on this computer first.".into());
        }
        let mut file = Backup {
            path: path.into(),
            created: jsn::str_or(&root, "created", ""),
            key_id: jsn::str_or(&root, "keyId", ""),
            ..Default::default()
        };
        for v in jsn::rows(&root, "projects") {
            let format = jsn::str_or(v, "format", "");
            file.projects.push(Project {
                id: jsn::str_or(v, "id", ""),
                name: plain(jsn::text_at(v, "name"), "Project"),
                tag: plain(jsn::text_at(v, "tag"), ""),
                created: String::new(),
                format: if FORMATS.contains(&format.as_str()) { format } else { COMMA.into() },
            });
        }
        for v in jsn::rows(&root, "profiles") {
            file.items.push(read_item(v)?);
        }
        let at: HashMap<String, usize> = file.items.iter().enumerate().map(|(i, item)| (item.folder.clone(), i)).collect();
        for part in 0..zip.len() {
            let part = zip.by_index_raw(part).map_err(|_| BAD)?;
            if let Some(i) = profile_folder(&part.name().map_err(|_| BAD)?).and_then(|f| at.get(f)) {
                file.items[*i].bytes += part.size();
            }
        }
        Ok(file)
    }
}

fn read_item(v: &Obj) -> Res<Item> {
    let folder = jsn::str_or(v, "folder", "");
    if profile_folder(&folder) != Some(&folder) {
        return Err(BAD.into());
    }
    let name = plain(jsn::text_at(v, "name"), "Profile");
    let website = jsn::str_or(v, "website", "");
    let picture = jsn::str_or(v, "picture", "");
    let source_sha = jsn::str_or(v, "sourceSha", "");
    let fine = is_sha(&source_sha) && is_picture_file(&picture);
    Ok(Item {
        folder,
        source: PathBuf::new(),
        base_name: plain(jsn::text_at(v, "baseName"), &name),
        name,
        website: if website_problem(&website).is_empty() { website } else { String::new() },
        project: jsn::str_or(v, "project", ""),
        picture: if fine { picture } else { String::new() },
        source_sha,
        original_avatar: jsn::int(v, "avatar", -1) as i32,
        parked: jsn::int(v, "parked", 0) != 0,
        had_shortcut: jsn::int(v, "shortcut", 0) != 0,
        extensions: jsn::texts(v, "extensions").into_iter().filter(|id| is_extension_id(id)).collect(),
        bytes: 0,
    })
}

impl Core {
    // Recognises the PC and Windows account whose Chrome locked the logins,
    // without holding anything that could unlock them.
    pub fn key_id(&self) -> String {
        let Ok(state) = jsn::read(&Core::state_path(&self.paths.user_root)) else { return String::new() };
        let Some(keys) = jsn::at(&state, &["os_crypt"]) else { return String::new() };
        let locked = format!("{}|{}", jsn::str_or(keys, "encrypted_key", ""), jsn::str_or(keys, "app_bound_encrypted_key", ""));
        if locked.len() < 2 {
            return String::new();
        }
        sha_of(locked.as_bytes())
    }

    // Everything that could go in a backup made now.
    pub fn backup_of_this_pc(&self) -> Backup {
        let mut all = Backup { key_id: self.key_id(), projects: self.projects.clone(), ..Default::default() };
        for profile in self.list_all() {
            if !profile.folder().is_dir() {
                continue;
            }
            let note = self.note(&profile.key());
            let item = Item {
                source: profile.folder(),
                base_name: if note.base_name.is_empty() { profile.name.clone() } else { note.base_name.clone() },
                original_avatar: if note.has_picture() { note.original_avatar } else { profile.avatar },
                had_shortcut: !crate::shell::shortcuts_for(&self.paths.desktops, &profile).is_empty(),
                name: profile.name,
                website: note.website,
                project: note.project,
                ..Default::default()
            };
            self.add_item(&mut all, item, &note.picture, &note.source_sha);
        }
        for parked in self.index.iter().filter(|e| e.reason == PARKED && !e.restored) {
            let source = self.archived_folder(&parked.id);
            if !source.is_dir() {
                continue;
            }
            let item = Item {
                source,
                name: parked.name.clone(),
                base_name: parked.base_name.clone(),
                website: parked.website.clone(),
                project: parked.project.clone(),
                original_avatar: parked.original_avatar,
                had_shortcut: parked.had_shortcut,
                parked: true,
                ..Default::default()
            };
            self.add_item(&mut all, item, &parked.picture, &parked.source_sha);
        }
        all
    }

    fn add_item(&self, all: &mut Backup, mut item: Item, picture: &str, source_sha: &str) {
        if let Some(found) = self.locate(picture, source_sha).filter(|p| is_picture_file(&p.to_string_lossy())) {
            let known = if source_sha.is_empty() { sha(&found) } else { Ok(source_sha.to_string()) };
            if let Ok(known) = known {
                item.picture = found.to_string_lossy().into_owned();
                item.source_sha = known;
            }
        }
        if all.project_of(&item).is_none() {
            item.project.clear();
        }
        item.extensions = extensions_in(&item.source);
        all.items.push(item);
    }

    // One step of a long job; fails with STOPPED once Cancel was pressed.
    fn step(&mut self, title: &str, line: &str, done: u64, total: u64) -> Res<()> {
        self.taskbar_tick();
        let percent = (done * 100 / total.max(1)).min(100) as u8;
        if self.host.progress(Some((title, line, percent))) {
            Ok(())
        } else {
            Err(STOPPED.into())
        }
    }

    // Writes the chosen profiles. Returns the files that could not be read.
    pub fn save_backup(&mut self, backup: &mut Backup, path: &Path) -> Res<Vec<String>> {
        let half = PathBuf::from(format!("{}.part", path.display()));
        let saved = self.write_backup(backup, &half).and_then(|missed| swap_in(&half, path).map(|_| missed));
        self.host.progress(None);
        if saved.is_err() {
            let _ = fs::remove_file(&half);
        }
        saved
    }

    fn write_backup(&mut self, backup: &mut Backup, half: &Path) -> Res<Vec<String>> {
        const TITLE: &str = "Making the backup";
        let mut missed = Vec::new();
        let mut files = Vec::new();
        for item in &mut backup.items {
            self.step(TITLE, &format!("Looking through {}...", item.name), 0, 1)?;
            let mut list = Vec::new();
            collect(&long(&item.source), &mut list, &mut missed);
            item.bytes = list.iter().map(|(_, size)| size).sum();
            files.push(list);
        }
        let total: u64 = backup.items.iter().map(|i| i.bytes).sum::<u64>() + 1;
        let mut done = 0;
        let mut zip = ZipWriter::new(fs::File::create(half).map_err(text)?);
        let mut pictures = HashSet::new();
        for (i, list) in files.iter().enumerate() {
            let item = &mut backup.items[i];
            item.folder = format!("profiles/{}/", i + 1);
            let line = format!("Saving {}...", item.name);
            let root = long(&item.source);
            for some in list.chunks(AT_ONCE) {
                self.step(TITLE, &line, done, total)?;
                // Read many at once; written in turn. None when it is large or
                // cannot be read this way: put then tries, and says so.
                let read = many(some, |(file, size)| if *size > SMALL { None } else { fs::read(file).ok() });
                for ((file, size), content) in some.iter().zip(read) {
                    let relative = file.strip_prefix(&root).map_err(text)?.to_string_lossy().replace('\\', "/");
                    let inside = format!("{}{relative}", item.folder);
                    if let Some(content) = content {
                        zip.start_file(inside, options(0)).map_err(text)?;
                        zip.write_all(&content).map_err(text)?;
                    } else {
                        self.step(TITLE, &line, done, total)?;
                        if !put(&mut zip, &inside, file, *size)? {
                            missed.push(file.to_string_lossy().into_owned());
                        }
                    }
                    done += size;
                }
            }
            if !item.picture.is_empty() {
                let from = PathBuf::from(&item.picture);
                let inside = format!("pictures/{}{}", item.source_sha, extension(&from));
                if !pictures.contains(&inside) && !put(&mut zip, &inside, &from, 0)? {
                    missed.push(std::mem::take(&mut item.picture));
                } else {
                    pictures.insert(inside.clone());
                    item.picture = inside;
                }
            }
        }
        // Last, so a file cut short has no list and is refused.
        zip.start_file(LIST, options(0)).map_err(text)?;
        zip.write_all(&serde_json::to_vec(&backup.list()).map_err(text)?).map_err(text)?;
        let file = zip.finish().map_err(text)?;
        file.sync_all().map_err(text)?;
        Ok(missed)
    }

    // Unpacks the chosen profiles beside the parked ones. Nothing is in the
    // app's lists yet; if this is stopped halfway, what it made is removed.
    pub fn unpack_backup(&mut self, backup: &Backup, chosen: &[Item]) -> Res<Vec<Archived>> {
        let mut made = Vec::new();
        let done = self.unpack_into(backup, chosen, &mut made);
        self.host.progress(None);
        if let Err(error) = done {
            self.discard(&made);
            return Err(error);
        }
        Ok(made)
    }

    pub fn discard(&self, made: &[Archived]) {
        for entry in made.iter().filter(|e| !e.id.is_empty()) {
            let _ = fs::remove_dir_all(long(&self.archived_folder(&entry.id)));
        }
    }

    fn unpack_into(&mut self, backup: &Backup, chosen: &[Item], made: &mut Vec<Archived>) -> Res<()> {
        const TITLE: &str = "Restoring";
        let elsewhere = backup.key_id.is_empty() || backup.key_id != self.key_id();
        let total: u64 = chosen.iter().map(|i| i.bytes).sum::<u64>() + 1;
        let mut done = 0;
        let mut zip = ZipArchive::new(fs::File::open(&backup.path).map_err(text)?).map_err(|_| BAD)?;
        let names: Vec<String> = zip.file_names().map(|n| n.map(|n| n.into_owned())).collect::<Result<_, _>>().map_err(|_| BAD)?;
        for item in chosen {
            let entry = Archived {
                id: self.make_id(&item.name),
                name: item.name.clone(),
                base_name: item.base_name.clone(),
                website: item.website.clone(),
                original_avatar: item.original_avatar,
                had_shortcut: item.had_shortcut,
                reason: PARKED.into(),
                when: now_sortable(),
                bytes: item.bytes,
                ..Default::default()
            };
            let target = long(&self.archived_folder(&entry.id));
            made.push(entry);
            let at = made.len() - 1;
            fs::create_dir_all(&target).map_err(text)?;
            let line = format!("Restoring {}...", item.name);
            let mut folders: HashSet<PathBuf> = HashSet::new();
            let mut waiting: Vec<(PathBuf, Vec<u8>)> = Vec::new();
            let flush = |waiting: &mut Vec<(PathBuf, Vec<u8>)>| -> Res<()> {
                let written = many(waiting, |(path, content)| fs::write(path, content).map_err(text));
                waiting.clear();
                written.into_iter().collect()
            };
            for name in names.iter().filter(|n| n.starts_with(&item.folder) && n.len() > item.folder.len()) {
                let relative = &name[item.folder.len()..];
                // Chrome keeps tabs twice. The locked copy cannot be read on
                // another PC; without it the plain one is used.
                if elsewhere && relative.to_lowercase().starts_with("sessions_encrypted/") {
                    continue;
                }
                let path = inside(&target, relative)?;
                if relative.ends_with('/') {
                    fs::create_dir_all(&path).map_err(text)?;
                    continue;
                }
                if let Some(folder) = path.parent().filter(|f| !folders.contains(*f)) {
                    fs::create_dir_all(folder).map_err(text)?;
                    folders.insert(folder.to_path_buf());
                }
                let mut part = zip.by_name(name).map_err(|_| BAD)?;
                let size = part.size();
                if size > SMALL {
                    self.step(TITLE, &line, done, total)?;
                    let mut to = fs::File::create(&path).map_err(text)?;
                    std::io::copy(&mut part, &mut to).map_err(text)?;
                } else {
                    let mut content = Vec::with_capacity(size as usize);
                    part.read_to_end(&mut content).map_err(|_| BAD)?;
                    waiting.push((path, content));
                    if waiting.len() >= AT_ONCE {
                        self.step(TITLE, &line, done, total)?;
                        flush(&mut waiting)?;
                    }
                }
                done += size;
            }
            flush(&mut waiting)?;
            if item.picture.is_empty() {
                continue;
            }
            let Ok(mut picture) = zip.by_name(&item.picture) else { continue };
            let kept = self.library().join(format!("{}{}", item.source_sha, extension(Path::new(&item.picture))));
            if self.locate("", &item.source_sha).is_none() {
                fs::create_dir_all(self.library()).map_err(text)?;
                let mut content = Vec::new();
                picture.read_to_end(&mut content).map_err(|_| BAD)?;
                write_whole(&kept, &content)?;
            }
            made[at].source_sha = item.source_sha.clone();
            made[at].picture = kept.to_string_lossy().into_owned();
        }
        Ok(())
    }

    // Puts the unpacked profiles in place: into their project, made if this PC
    // has none of that name, and into Chrome unless they were parked.
    // Also returns the key each of them has in Chrome, "" for a parked one.
    pub fn put_back(&mut self, backup: &Backup, chosen: &[Item], made: Vec<Archived>) -> (Vec<String>, Vec<String>) {
        let ids: Vec<String> = made.iter().map(|e| e.id.clone()).collect();
        let mut keys: Vec<(String, String)> = Vec::new();
        let mut groups: Vec<(String, Vec<String>)> = Vec::new();
        for (item, mut entry) in chosen.iter().zip(made) {
            if let Some(wanted) = backup.project_of(item) {
                let here = self.projects.iter().find(|p| same_text(&p.name, &wanted.name)).map(|p| p.id.clone());
                entry.project = here.unwrap_or_else(|| self.create_project(&wanted.name, &wanted.tag, &wanted.format).id);
            }
            entry.move_in = !item.parked;
            if !item.parked {
                match groups.iter_mut().find(|(id, _)| *id == entry.project) {
                    Some((_, ids)) => ids.push(entry.id.clone()),
                    None => groups.push((entry.project.clone(), vec![entry.id.clone()])),
                }
            }
            self.index.push(entry);
        }
        self.save_archive();
        let mut said = Vec::new();
        for (id, ids) in &groups {
            let project = self.project(id);
            said.extend(self.reopen(project.as_ref(), ids, None).into_iter().filter(|line| !line.ends_with(" back.")));
            // Moved into Chrome, so there is no copy to list; the file has it.
            for id in ids {
                if !self.archived_folder(id).is_dir() {
                    keys.extend(self.archived(id).map(|e| (id.clone(), e.restored_key.clone())));
                    self.forget_archived(id);
                }
            }
        }
        let key_of = |id: &String| keys.iter().find(|(had, _)| had == id).map(|(_, key)| key.clone()).unwrap_or_default();
        (said, ids.iter().map(key_of).collect())
    }
}
