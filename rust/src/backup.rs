// The backup file: a zip holding a list (backup.json), the chosen profiles'
// folders without what Chrome rebuilds by itself, and their pictures. The
// list also has the projects, the Deleted page and the app's settings, so this
// one file is enough on a new PC. A
// profile's files are packed as one stream, like files together: extensions
// are thousands of small ones, and repeat each other. Format 1 had every file
// in the zip by itself, and is still read.
// Restoring unpacks a profile as a parked copy and brings it back the way
// unparking does.
//
// Chrome locks cookies and saved passwords to one Windows account on one PC.
// The file carries them still locked and never the key, so they work again
// only where they were made; everything else works on any PC.
use crate::archive::{is_throwaway, Archived, DELETED, PARKED};
use crate::core::Core;
use crate::data::{is_extension_id, website_problem};
use crate::icons::PROJECT_COLOURS;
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
const FORMAT: i64 = 2;
const STREAM: &str = "files.zst"; // in the profile's folder, since format 2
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
    pub deleted: bool,  // from the Deleted page, and goes back there
    pub when: String,   // it was deleted
    pub complete: bool, // and all of it was kept
    pub had_shortcut: bool,
    pub extensions: Vec<String>,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Backup {
    pub path: PathBuf,
    pub format: i64,
    pub leave_docs: bool,   // leave those pictures out
    pub docs_left_out: u64, // bytes of Google Docs' offline pictures
    pub created: String,
    pub key_id: String,
    pub projects: Vec<Project>,
    pub with_shortcut: Vec<String>, // the projects with a shortcut on the desktop
    pub settings: Obj,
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

fn options() -> SimpleFileOptions {
    SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).compression_level(Some(1))
}

// Packed already, and may pass 4 GB.
fn stored() -> SimpleFileOptions {
    SimpleFileOptions::default().compression_method(CompressionMethod::Stored).large_file(true)
}

// Ok(false) when the file cannot be read, and it is then not in the zip. A
// full disk must stop the backup, so failed writes are errors.
fn put(zip: &mut ZipWriter<fs::File>, inside: &str, file: &Path) -> Res<bool> {
    let Ok(content) = fs::read(file) else { return Ok(false) };
    zip.start_file(inside, options()).map_err(text)?;
    zip.write_all(&content).map_err(text)?;
    Ok(true)
}

// How far back a repeat is looked for, 64 MB; reading it back needs as much.
const WINDOW: u32 = 26;

fn packer<W: Write>(to: W) -> std::io::Result<zstd::Encoder<'static, W>> {
    let mut packer = zstd::Encoder::new(to, 9)?;
    packer.window_log(WINDOW)?;
    packer.long_distance_matching(true)?;
    packer.include_checksum(true)?;
    packer.multithread(std::thread::available_parallelism().map_or(1, |n| n.get() as u32 / 2).clamp(1, 6))?;
    Ok(packer)
}

// In the stream a file is its name, its content in pieces, and an end mark,
// each length in four bytes. An empty name ends the stream. BROKEN in place of
// the end mark says the rest could not be read, and the file is to be dropped.
const PIECE: usize = 1 << 17;
const BROKEN: u32 = u32::MAX;

// Ok(false) when the file could not be read to its end.
fn pack(to: &mut impl Write, name: &str, mut from: impl Read) -> std::io::Result<bool> {
    to.write_all(&(name.len() as u32).to_le_bytes())?;
    to.write_all(name.as_bytes())?;
    let mut piece = vec![0u8; PIECE];
    loop {
        let count = match from.read(&mut piece) {
            Ok(count) => count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return to.write_all(&BROKEN.to_le_bytes()).map(|()| false),
        };
        to.write_all(&(count as u32).to_le_bytes())?;
        if count == 0 {
            return Ok(true);
        }
        to.write_all(&piece[..count])?;
    }
}

fn length(from: &mut impl Read) -> Res<u32> {
    let mut four = [0u8; 4];
    from.read_exact(&mut four).map_err(|_| BAD)?;
    Ok(u32::from_le_bytes(four))
}

fn piece(from: &mut impl Read, size: u32) -> Res<Vec<u8>> {
    if size as usize > PIECE {
        return Err(BAD.into());
    }
    let mut piece = vec![0u8; size as usize];
    from.read_exact(&mut piece).map_err(|_| BAD)?;
    Ok(piece)
}

// Where one profile is being unpacked to. Small files wait and are written
// many at once.
struct Unpacker<'a> {
    target: &'a Path,
    elsewhere: bool,
    folders: HashSet<PathBuf>,
    waiting: Vec<(PathBuf, Vec<u8>)>,
}

impl Unpacker<'_> {
    // None for a file this PC has no use for.
    fn place(&mut self, relative: &str) -> Res<Option<PathBuf>> {
        // Chrome keeps tabs twice. The locked copy cannot be read on another
        // PC; without it the plain one is used.
        if self.elsewhere && relative.to_lowercase().starts_with("sessions_encrypted/") {
            return Ok(None);
        }
        let path = inside(self.target, relative)?;
        if let Some(folder) = path.parent().filter(|f| !self.folders.contains(*f)) {
            fs::create_dir_all(folder).map_err(text)?;
            self.folders.insert(folder.to_path_buf());
        }
        Ok(Some(path))
    }

    fn flush(&mut self) -> Res<()> {
        let written = many(&self.waiting, |(path, content)| fs::write(path, content).map_err(text));
        self.waiting.clear();
        written.into_iter().collect()
    }

    // The next file of a stream: its size, or None at the end.
    fn next(&mut self, from: &mut impl Read) -> Res<Option<u64>> {
        let name = match length(from)? {
            0 => return Ok(None),
            size => String::from_utf8(piece(from, size)?).map_err(|_| BAD)?,
        };
        let path = self.place(&name)?;
        let (mut size, mut content, mut large) = (0, Vec::new(), None);
        let whole = loop {
            match length(from)? {
                0 => break true,
                BROKEN => break false,
                count => {
                    size += u64::from(count);
                    content.extend(piece(from, count)?);
                }
            }
            if content.len() as u64 > SMALL {
                if let (Some(path), None) = (&path, &large) {
                    large = Some(fs::File::create(path).map_err(text)?);
                }
                if let Some(to) = &mut large {
                    to.write_all(&content).map_err(text)?;
                }
                content.clear();
            }
        };
        match (path, large) {
            (Some(path), Some(to)) if !whole => {
                drop(to);
                fs::remove_file(path).map_err(text)?;
            }
            (_, Some(mut to)) => to.write_all(&content).map_err(text)?,
            (Some(path), None) if whole => self.waiting.push((path, content)),
            _ => {}
        }
        Ok(Some(size))
    }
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

    // Whether these are all there is, not counting the Deleted page.
    pub fn is_whole(&self, chosen: &[Item]) -> bool {
        let kept = |items: &[Item]| items.iter().filter(|i| !i.deleted).count();
        kept(chosen) == kept(&self.items)
    }

    // Also the empty ones, when everything is restored.
    pub fn wanted_projects(&self, chosen: &[Item]) -> Vec<&Project> {
        let whole = self.is_whole(chosen);
        self.projects.iter().filter(|p| whole || chosen.iter().any(|i| i.project == p.id)).collect()
    }

    fn list(&self) -> Value {
        let projects: Vec<Value> = self
            .projects
            .iter()
            .map(|p| {
                let shortcut = self.with_shortcut.contains(&p.id) as i32;
                json!({"id": p.id, "name": p.name, "tag": p.tag, "format": p.format, "shortcut": shortcut})
            })
            .collect();
        let items: Vec<Value> = self
            .items
            .iter()
            .map(|i| {
                json!({
                    "folder": i.folder, "name": i.name, "baseName": i.base_name, "website": i.website,
                    "project": i.project, "picture": i.picture, "sourceSha": i.source_sha, "avatar": i.original_avatar,
                    // 2.0.2 does not know deleted ones, and parks them instead.
                    "parked": (i.parked || i.deleted) as i32, "deleted": i.deleted as i32, "when": i.when,
                    "complete": i.complete as i32, "shortcut": i.had_shortcut as i32, "extensions": i.extensions, "bytes": i.bytes,
                })
            })
            .collect();
        json!({
            "kind": KIND, "format": FORMAT, "created": now_sortable(), "keyId": self.key_id,
            "projects": projects, "profiles": items, "settings": self.settings,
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
        let format = jsn::int(&root, "format", 0);
        if format > FORMAT {
            return Err("This backup was made by a newer Chrome Profile Studio. Update the app on this computer first.".into());
        }
        let mut file = Backup {
            path: path.into(),
            format,
            created: jsn::str_or(&root, "created", ""),
            key_id: jsn::str_or(&root, "keyId", ""),
            settings: root.get("settings").and_then(Value::as_object).cloned().unwrap_or_default(),
            ..Default::default()
        };
        for v in jsn::rows(&root, "projects") {
            if jsn::int(v, "shortcut", 0) != 0 {
                file.with_shortcut.push(jsn::str_or(v, "id", ""));
            }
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
        if format > 1 {
            return Ok(file); // the list has the sizes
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
        parked: jsn::int(v, "parked", 0) != 0 && jsn::int(v, "deleted", 0) == 0,
        deleted: jsn::int(v, "deleted", 0) != 0,
        when: plain(jsn::text_at(v, "when"), ""),
        complete: jsn::int(v, "complete", 0) != 0,
        had_shortcut: jsn::int(v, "shortcut", 0) != 0,
        extensions: jsn::texts(v, "extensions").into_iter().filter(|id| is_extension_id(id)).collect(),
        bytes: jsn::int(v, "bytes", 0).max(0) as u64,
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
        let shortcut = |p: &&Project| crate::shell::has_project_shortcut(&self.paths.desktops, p);
        all.with_shortcut = self.projects.iter().filter(shortcut).map(|p| p.id.clone()).collect();
        let settings = crate::settings::Settings::load(&self.paths.file("settings.ini"));
        all.settings = settings.to_carry().as_object().cloned().unwrap_or_default();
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
        for parked in self.index.iter().filter(|e| !e.restored) {
            let deleted = parked.reason != PARKED;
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
                parked: !deleted,
                deleted,
                when: parked.when.clone(),
                complete: parked.complete,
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
        let saved = self.write_backup(backup, &half).and_then(|missed| self.check_backup(&half).map(|()| missed)).and_then(|missed| swap_in(&half, path).map(|_| missed));
        self.host.progress(None);
        if saved.is_err() {
            let _ = fs::remove_file(&half);
        }
        saved
    }

    // Reads a finished file back, before it is given its name: a disk that
    // lost some of it is found out now, not on the day it is needed.
    fn check_backup(&mut self, path: &Path) -> Res<()> {
        let file = Backup::read(path)?;
        let mut zip = ZipArchive::new(fs::File::open(path).map_err(text)?).map_err(|_| BAD)?;
        for (i, item) in file.items.iter().enumerate() {
            self.step("Making the backup", "Checking the file...", i as u64, file.items.len() as u64)?;
            let packed = zip.by_name(&format!("{}{STREAM}", item.folder)).map_err(|_| BAD)?;
            let mut from = zstd::Decoder::new(packed).map_err(|_| BAD)?;
            from.window_log_max(WINDOW).map_err(text)?;
            std::io::copy(&mut from, &mut std::io::sink()).map_err(|_| BAD)?;
        }
        Ok(())
    }

    fn write_backup(&mut self, backup: &mut Backup, half: &Path) -> Res<Vec<String>> {
        const TITLE: &str = "Making the backup";
        let mut missed = Vec::new();
        let mut files = Vec::new();
        for item in &mut backup.items {
            self.step(TITLE, &format!("Looking through {}...", item.name), 0, 1)?;
            let mut list = Vec::new();
            let root = long(&item.source);
            collect(&root, &mut list, &mut missed);
            let docs = if backup.leave_docs { crate::docs::folders(&root) } else { HashSet::new() };
            let docs: Vec<PathBuf> = docs.iter().map(|f| root.join("File System").join(f)).collect();
            list.retain(|(file, size)| {
                let out = docs.iter().any(|f| file.starts_with(f)) && crate::docs::is_picture(file);
                backup.docs_left_out += if out { *size } else { 0 };
                !out
            });
            // Like beside like packs smaller.
            list.sort_by_cached_key(|(file, _)| (extension(file), file.clone()));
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
            zip.start_file(format!("{}{STREAM}", item.folder), stored()).map_err(text)?;
            let mut out = packer(&mut zip).map_err(text)?;
            for some in list.chunks(AT_ONCE) {
                self.step(TITLE, &line, done, total)?;
                // Read many at once; written in turn. None when it is large or
                // cannot be read this way: put then tries, and says so.
                let read = many(some, |(file, size)| if *size > SMALL { None } else { fs::read(file).ok() });
                for ((file, size), content) in some.iter().zip(read) {
                    let relative = file.strip_prefix(&root).map_err(text)?.to_string_lossy().replace('\\', "/");
                    if let Some(content) = content {
                        pack(&mut out, &relative, &content[..]).map_err(text)?;
                    } else {
                        self.step(TITLE, &line, done, total)?;
                        let packed = match fs::File::open(file) {
                            Ok(from) => pack(&mut out, &relative, from).map_err(text)?,
                            Err(_) => false,
                        };
                        if !packed {
                            missed.push(file.to_string_lossy().into_owned());
                        }
                    }
                    done += size;
                }
            }
            out.write_all(&[0; 4]).and_then(|()| out.finish().map(|_| ())).map_err(text)?;
            if !item.picture.is_empty() {
                let from = PathBuf::from(&item.picture);
                let inside = format!("pictures/{}{}", item.source_sha, extension(&from));
                if !pictures.contains(&inside) && !put(&mut zip, &inside, &from)? {
                    missed.push(std::mem::take(&mut item.picture));
                } else {
                    pictures.insert(inside.clone());
                    item.picture = inside;
                }
            }
        }
        // Last, so a file cut short has no list and is refused.
        zip.start_file(LIST, options()).map_err(text)?;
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
            let mut to = Unpacker { target: &target, elsewhere, folders: HashSet::new(), waiting: Vec::new() };
            if backup.format > 1 {
                let packed = zip.by_name(&format!("{}{STREAM}", item.folder)).map_err(|_| BAD)?;
                let mut from = zstd::Decoder::new(packed).map_err(|_| BAD)?;
                from.window_log_max(WINDOW).map_err(text)?;
                let mut shown = 0;
                while let Some(size) = to.next(&mut from)? {
                    done += size;
                    shown += size;
                    if to.waiting.len() >= AT_ONCE || shown > 8 << 20 {
                        shown = 0;
                        self.step(TITLE, &line, done, total)?;
                        to.flush()?;
                    }
                }
                // Reading on to the end checks the stream's checksum.
                if from.read(&mut [0]).map_err(|_| BAD)? != 0 {
                    return Err(BAD.into());
                }
            } else {
                for name in names.iter().filter(|n| n.starts_with(&item.folder) && n.len() > item.folder.len()) {
                    let relative = &name[item.folder.len()..];
                    let Some(path) = to.place(relative)? else { continue };
                    if relative.ends_with('/') {
                        fs::create_dir_all(&path).map_err(text)?;
                        continue;
                    }
                    let mut part = zip.by_name(name).map_err(|_| BAD)?;
                    let size = part.size();
                    if size > SMALL {
                        self.step(TITLE, &line, done, total)?;
                        let mut file = fs::File::create(&path).map_err(text)?;
                        std::io::copy(&mut part, &mut file).map_err(text)?;
                    } else {
                        let mut content = Vec::with_capacity(size as usize);
                        part.read_to_end(&mut content).map_err(|_| BAD)?;
                        to.waiting.push((path, content));
                        if to.waiting.len() >= AT_ONCE {
                            self.step(TITLE, &line, done, total)?;
                            to.flush()?;
                        }
                    }
                    done += size;
                }
            }
            to.flush()?;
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

    // The project here that one from a file belongs to. Two may share a name
    // and differ in their tag, so the name alone decides only when it can.
    fn project_like(&self, backup: &Backup, wanted: &Project) -> Option<String> {
        let mut here = self.projects.iter().filter(|p| same_text(&p.name, &wanted.name));
        let only = backup.projects.iter().filter(|p| same_text(&p.name, &wanted.name)).count() == 1;
        here.clone().find(|p| p.tag == wanted.tag).or_else(|| here.next().filter(|_| only)).map(|p| p.id.clone())
    }

    // Puts the unpacked profiles in place: into their project, made if this PC
    // has none like it, and into Chrome unless they were parked or deleted.
    // Also returns the key each of them has in Chrome, "" for a parked one.
    pub fn put_back(&mut self, backup: &Backup, chosen: &[Item], made: Vec<Archived>) -> (Vec<String>, Vec<String>) {
        let ids: Vec<String> = made.iter().map(|e| e.id.clone()).collect();
        let mut keys: Vec<(String, String)> = Vec::new();
        let mut groups: Vec<(String, Vec<String>)> = Vec::new();
        let mut said = Vec::new();
        let mut places: HashMap<&str, String> = HashMap::new();
        for wanted in backup.wanted_projects(chosen) {
            let id = self.project_like(backup, wanted).unwrap_or_else(|| {
                let project = self.create_project(&wanted.name, &wanted.tag, &wanted.format);
                if backup.with_shortcut.contains(&wanted.id) {
                    let colour = PROJECT_COLOURS[(self.projects.len() - 1) % PROJECT_COLOURS.len()];
                    said.extend(self.make_project_shortcut(&project.id, colour).err());
                }
                project.id
            });
            places.insert(&wanted.id, id);
        }
        for (item, mut entry) in chosen.iter().zip(made) {
            if item.deleted {
                (entry.reason, entry.complete) = (DELETED.into(), item.complete);
                if !item.when.is_empty() {
                    entry.when = item.when.clone();
                }
                self.index.push(entry);
                continue;
            }
            entry.project = places.get(item.project.as_str()).cloned().unwrap_or_default();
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

#[cfg(test)]
mod tests {
    use super::*;

    struct Fails;
    impl Read for Fails {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::PermissionDenied.into())
        }
    }

    fn unpack(packed: &[u8], target: &Path, elsewhere: bool) -> Res<()> {
        let mut to = Unpacker { target, elsewhere, folders: HashSet::new(), waiting: Vec::new() };
        let mut from = zstd::Decoder::new(packed).map_err(text)?;
        from.window_log_max(WINDOW).map_err(text)?;
        while to.next(&mut from)?.is_some() {}
        to.flush()
    }

    #[test]
    fn a_packed_profile_comes_back_whole() {
        let root = std::env::temp_dir().join(format!("cps-{}", unique()));
        let large: Vec<u8> = (0..3_000_000u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect();
        let mut packed = Vec::new();
        let mut out = packer(&mut packed).unwrap();
        assert!(pack(&mut out, "Preferences", &b"{}"[..]).unwrap());
        assert!(pack(&mut out, "empty", &b""[..]).unwrap());
        assert!(pack(&mut out, "a/b/large", &large[..]).unwrap());
        assert!(!pack(&mut out, "lost", (&large[..]).chain(Fails)).unwrap());
        assert!(pack(&mut out, "Sessions_Encrypted/x", &b"tabs"[..]).unwrap());
        out.write_all(&[0; 4]).unwrap();
        out.finish().unwrap();

        unpack(&packed, &root.join("1"), false).unwrap();
        assert_eq!(fs::read(root.join("1/Preferences")).unwrap(), b"{}");
        assert_eq!(fs::read(root.join("1/empty")).unwrap(), b"");
        assert!(fs::read(root.join("1/a/b/large")).unwrap() == large);
        assert!(!root.join("1/lost").exists());
        assert_eq!(fs::read(root.join("1/Sessions_Encrypted/x")).unwrap(), b"tabs");
        unpack(&packed, &root.join("2"), true).unwrap();
        assert!(!root.join("2/Sessions_Encrypted").exists());

        assert!(unpack(&packed[..packed.len() / 2], &root.join("3"), false).is_err());
        let mut escaping = Vec::new();
        let mut out = packer(&mut escaping).unwrap();
        pack(&mut out, "../out", &b"x"[..]).unwrap();
        out.finish().unwrap();
        assert_eq!(unpack(&escaping, &root.join("4"), false), Err(UNSAFE.into()));
        fs::remove_dir_all(&root).unwrap();
    }
}
