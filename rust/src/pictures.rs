// Pictures: Chrome's 29 slots, what sits on each, and the app's own copies.
use crate::avatar;
use crate::core::{Buttons, Core, Tone};
use crate::data::Profile;
use crate::jsn;
use crate::util::*;
use crate::wins;
use serde_json::json;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const AVATAR_PIXELS: u32 = 256;

pub fn avatars_folder(root: &Path) -> PathBuf {
    root.join("Avatars")
}

// Shared with a retired tool, so restore points it made still work.
fn backup_folder(root: &Path) -> PathBuf {
    avatars_folder(root).join("_Chrome_Avatar_Manager_Backups")
}

// Where one slot's picture lives, its saved original, and the note that says
// whether there was one.
struct Slot {
    path: PathBuf,
    original: PathBuf,
    manifest: PathBuf,
}

fn slot_files(root: &Path, slot: i32) -> Option<Slot> {
    let file = avatar::file(slot)?;
    let kept = backup_folder(root);
    Some(Slot {
        path: avatars_folder(root).join(&file),
        original: kept.join(format!("original_{file}")),
        manifest: kept.join(format!("{file}.manifest.json")),
    })
}

struct IconFiles {
    icon: PathBuf,
    backup: PathBuf,
    no_original: PathBuf,
}

fn icon_files(profile: &Profile) -> IconFiles {
    let kept = backup_folder(&profile.root);
    IconFiles {
        icon: profile.folder().join("Google Profile.ico"),
        backup: kept.join(format!("taskbar_{}_Google Profile.ico", profile.dir)),
        no_original: kept.join(format!("taskbar_{}_Google Profile.no_original", profile.dir)),
    }
}

fn delete(path: &Path) -> Res<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(text(error)),
        _ => Ok(()),
    }
}

fn copy(from: &Path, to: &Path) -> Res<()> {
    fs::copy(from, to).map(|_| ()).map_err(text)
}

fn same_chrome(a: &Profile, b: &Profile) -> bool {
    same_path(&a.root, &b.root)
}

fn sha_is(path: &Path, wanted: &str) -> bool {
    !wanted.is_empty() && path.is_file() && sha(path).is_ok_and(|s| s.eq_ignore_ascii_case(wanted))
}

impl Core {
    fn others<'a>(&self, profile: &'a Profile, everyone: &'a [Profile]) -> impl Iterator<Item = &'a Profile> {
        let key = profile.key();
        everyone.iter().filter(move |o| o.key() != key && same_chrome(o, profile))
    }

    // Which picture slot is worn by whom. The Icons in use panel shows this.
    pub fn slot_map(&self, everyone: &[Profile]) -> BTreeMap<i32, Vec<Profile>> {
        let mut map: BTreeMap<i32, Vec<Profile>> = BTreeMap::new();
        for profile in everyone.iter().filter(|p| avatar::is_picture(p.avatar)) {
            map.entry(profile.avatar).or_default().push(profile.clone());
        }
        map
    }

    fn slots_where(&self, everyone: &[Profile], wanted: impl Fn(&Profile) -> bool) -> usize {
        let root = &self.paths.user_root;
        let used = everyone.iter().filter(|p| same_path(&p.root, root) && wanted(p)).map(|p| p.avatar);
        used.collect::<HashSet<i32>>().len()
    }

    // How many of the 29 slots carry a picture this app put there.
    pub fn icon_slots_used(&self, everyone: &[Profile]) -> usize {
        self.slots_where(everyone, |p| self.note(&p.key()).has_picture())
    }

    // How many slots a new picture could be written to. A slot where a profile
    // wears Chrome's own art is not one, or that profile would change.
    pub fn writable_slots(&self, everyone: &[Profile]) -> usize {
        avatar::COUNT - self.slots_where(everyone, |p| avatar::is_picture(p.avatar))
    }

    // The slot already carrying this exact picture. Nothing stops two profiles
    // pointing at one slot, so the same picture costs one however many wear it.
    fn twin_slot(&self, profile: &Profile, source_sha: &str, everyone: &[Profile]) -> Option<i32> {
        self.others(profile, everyone)
            .filter(|o| avatar::is_picture(o.avatar))
            .find(|o| !source_sha.is_empty() && self.note(&o.key()).source_sha.eq_ignore_ascii_case(source_sha))
            .map(|o| o.avatar)
    }

    // The slot already carrying the picture, else the profile's own if nobody
    // shares it, else the first nothing is using.
    pub fn slot_for(&self, profile: &Profile, source_sha: &str, everyone: &[Profile]) -> Option<i32> {
        let free = |slot: i32| !self.others(profile, everyone).any(|o| o.avatar == slot);
        self.twin_slot(profile, source_sha, everyone)
            .or_else(|| Some(profile.avatar).filter(|own| avatar::is_picture(*own) && free(*own)))
            .or_else(|| {
                let taken = |slot: i32| everyone.iter().any(|o| same_chrome(o, profile) && o.avatar == slot);
                (avatar::FIRST..=avatar::LAST).find(|slot| !taken(*slot))
            })
    }

    // ------------------------------------------------ the app's own copies --
    // Every picture in use is also kept, named by the hash of the file it came
    // from: the file itself may be moved or replaced.
    pub fn library(&self) -> PathBuf {
        self.paths.file("Pictures")
    }

    fn kept_copy(&self, source_sha: &str) -> Option<PathBuf> {
        if source_sha.is_empty() {
            return None;
        }
        let files = fs::read_dir(self.library()).ok()?.flatten().map(|e| e.path());
        let ours = |p: &PathBuf| p.file_stem().is_some_and(|s| s.eq_ignore_ascii_case(source_sha)) && extension(p) != ".new";
        files.into_iter().find(ours)
    }

    // A kept copy answers with its name, as it may have been saved from the
    // slot rather than the original file.
    fn source_sha(&self, picture: &Path) -> Res<String> {
        let kept = picture.parent().is_some_and(|folder| same_path(folder, &self.library()));
        match picture.file_stem() {
            Some(stem) if kept => Ok(stem.to_string_lossy().into_owned()),
            _ => sha(picture),
        }
    }

    fn keep(&self, file: &Path, source_sha: &str) -> Res<()> {
        if source_sha.is_empty() || self.kept_copy(source_sha).is_some() {
            return Ok(());
        }
        fs::create_dir_all(self.library()).map_err(text)?;
        let target = self.library().join(format!("{source_sha}{}", extension(file)));
        let new = PathBuf::from(format!("{}.new", target.display()));
        copy(file, &new)?;
        fs::rename(&new, &target).map_err(text)
    }

    // Where a remembered picture can be read from now. The kept copy comes
    // first: the file at the old path may hold other art by now.
    pub fn locate(&self, picture: &str, source_sha: &str) -> Option<PathBuf> {
        self.kept_copy(source_sha).or_else(|| Some(PathBuf::from(picture)).filter(|p| p.is_file()))
    }

    // For a profile that came back with no slot free: it goes plain, but the
    // picture stays with it for the next time.
    pub fn remember_picture(&mut self, profile: &Profile, picture: &Path) {
        let note = self.note_mut(&profile.key());
        if !note.has_picture() {
            note.picture = picture.to_string_lossy().into_owned();
            self.save_notes();
        }
    }

    // For pictures given before copies were kept. When the original file is
    // gone or changed, the picture is taken from the profile itself.
    pub fn keep_all(&self, everyone: &[Profile]) {
        for profile in everyone {
            let note = self.note(&profile.key());
            if note.source_sha.is_empty() || self.kept_copy(&note.source_sha).is_some() {
                continue;
            }
            let slot = slot_files(&profile.root, note.avatar).map(|s| s.path);
            if sha_is(Path::new(&note.picture), &note.source_sha) {
                let _ = self.keep(Path::new(&note.picture), &note.source_sha);
            } else if let Some(slot) = slot.filter(|s| sha_is(s, &note.picture_sha)) {
                let _ = self.keep(&slot, &note.source_sha);
            }
        }
        for entry in &self.index {
            if self.kept_copy(&entry.source_sha).is_none() && sha_is(Path::new(&entry.picture), &entry.source_sha) {
                let _ = self.keep(Path::new(&entry.picture), &entry.source_sha);
            }
        }
    }

    // ------------------------------------------------- giving and taking --
    pub fn apply_picture(&mut self, profile: &mut Profile, picture: &Path, everyone: &[Profile]) -> Res<()> {
        if ![".png", ".ico", ".jpg", ".jpeg", ".bmp"].contains(&extension(picture).as_str()) {
            return Err("Choose a PNG, ICO, JPG or BMP image.".into());
        }
        if !picture.is_file() {
            return Err("That picture file is gone.".into());
        }
        let source_sha = self.source_sha(picture)?;
        let twin = self.twin_slot(profile, &source_sha, everyone);
        let Some(slot) = self.slot_for(profile, &source_sha, everyone) else {
            return Err(format!(
                "All {} of Chrome's picture slots are already carrying a different picture. Pick a picture one of \
                 your profiles already uses, or restore a picture on a profile you no longer need.",
                avatar::COUNT
            ));
        };
        let files = slot_files(&profile.root, slot).ok_or("That picture slot does not exist.")?;
        fs::create_dir_all(backup_folder(&profile.root)).map_err(text)?;
        let before = profile.avatar;

        // The untouched state is kept once, so there is always a way back.
        if !files.manifest.exists() {
            let existed = files.path.exists();
            if existed {
                copy(&files.path, &files.original)?;
            }
            let about = json!({
                "filename": file_name(&files.path), "original_file_existed": existed, "created_at": now_sortable(),
            });
            jsn::write(&files.manifest, about.as_object().expect("made as an object"))?;
        }
        // When a twin lends its slot the image is already right; writing it
        // again would only risk disturbing the others.
        if twin != Some(slot) || !files.path.exists() {
            let square = crate::icons::load_square(picture, AVATAR_PIXELS)?;
            write_whole(&files.path, &crate::icons::png(&square)?)?;
        }
        if profile.avatar != slot {
            self.set_avatar(profile, slot)?;
        }
        let own = icon_files(profile);
        if !own.backup.exists() && !own.no_original.exists() {
            if own.icon.exists() {
                copy(&own.icon, &own.backup)?;
            } else {
                fs::write(&own.no_original, "").map_err(text)?;
            }
        }
        let _ = self.taskbar_apply(profile, picture, true);

        let picture_sha = sha(&files.path)?;
        let note = self.note_mut(&profile.key());
        if note.original_avatar < 0 && !note.has_picture() {
            note.original_avatar = before;
        }
        note.picture = picture.to_string_lossy().into_owned();
        note.picture_sha = picture_sha;
        note.source_sha = source_sha.clone();
        note.avatar = slot;
        self.save_notes();
        let _ = self.keep(picture, &source_sha);
        Ok(())
    }

    // Chrome's own picture goes back on a slot, or the slot is emptied and
    // Chrome fetches it again. True when there was an original to put back.
    fn restore_slot(files: &Slot) -> Res<bool> {
        let manifest = jsn::read(&files.manifest)?;
        let existed = jsn::is_on(&manifest, "original_file_existed") && files.original.exists();
        if existed {
            copy(&files.original, &files.path)?;
        } else {
            delete(&files.path)?;
        }
        delete(&files.manifest)?;
        delete(&files.original)?;
        Ok(existed)
    }

    // A slot keeps the picture painted on it after the last profile using it
    // is gone. When a profile this app gave no picture sits there, Chrome
    // would show it that old icon. Only with Chrome closed.
    pub fn clear_leftovers(&self, everyone: &[Profile]) {
        for profile in everyone {
            if profile.legacy || !avatar::is_picture(profile.avatar) || self.note(&profile.key()).has_picture() {
                continue;
            }
            let slot = profile.avatar;
            let in_use = everyone.iter().filter(|o| same_chrome(o, profile)).any(|o| {
                let note = self.note(&o.key());
                note.has_picture() && (note.avatar == slot || o.avatar == slot)
            });
            if let Some(files) = slot_files(&profile.root, slot).filter(|f| !in_use && f.manifest.exists()) {
                let _ = Self::restore_slot(&files);
            }
        }
    }

    pub fn restore_picture(&mut self, profile: &mut Profile, everyone: &[Profile]) -> Res<String> {
        let mut said: Vec<String> = Vec::new();
        let note = self.note(&profile.key());
        let slot = if avatar::is_picture(note.avatar) { note.avatar } else { profile.avatar };

        // Back to the avatar it wore before, unless that slot has since been
        // painted over for somebody else.
        let wears = |o: &Profile, slot: i32| o.avatar == slot && self.note(&o.key()).has_picture();
        let mut original = note.original_avatar;
        let painted = original != slot && self.others(profile, everyone).any(|o| wears(o, original));
        if !avatar::is_picture(original) || painted {
            original = avatar::PLACEHOLDER;
        }
        // Anyone else still keeping a picture here holds the slot's image. One
        // merely wearing Chrome's own art of that number does not count.
        let sharers = self.others(profile, everyone).filter(|o| wears(o, slot)).count();

        if profile.avatar != original {
            self.set_avatar(profile, original)?;
            said.push("The profile is back on its original avatar.".into());
        }
        if sharers > 0 {
            let who = if sharers == 1 { "One other profile still uses".into() } else { format!("{sharers} other profiles still use") };
            said.push(format!("{who} that picture, so the picture itself was left alone."));
        } else if let Some(files) = slot_files(&profile.root, slot) {
            said.push(
                if !files.manifest.exists() {
                    "No saved original was found for this picture slot."
                } else if Self::restore_slot(&files)? {
                    "Chrome's own picture is back."
                } else {
                    "The replacement was removed; Chrome will fetch its own picture again."
                }
                .into(),
            );
        }
        let own = icon_files(profile);
        if own.backup.exists() {
            copy(&own.backup, &own.icon)?;
            delete(&own.backup)?;
            crate::shell::icon_changed(&own.icon);
            said.push("The original taskbar icon is back.".into());
        } else if own.no_original.exists() {
            delete(&own.icon)?;
            delete(&own.no_original)?;
            crate::shell::icon_changed(&own.icon);
            said.push("The taskbar icon this app made was removed.".into());
        }
        self.taskbar_remove(profile);

        let note = self.note_mut(&profile.key());
        note.picture.clear();
        note.picture_sha.clear();
        note.source_sha.clear();
        note.avatar = -1;
        note.original_avatar = -1;
        self.save_notes();
        Ok(said.join(" "))
    }

    // A Chrome update could overwrite these files. Anything that no longer
    // matches what the app wrote is put back.
    pub fn reapply_pictures(&mut self) -> usize {
        let everyone = self.list_all();
        let mut mended = 0;
        for profile in &everyone {
            let mut profile = profile.clone();
            let note = self.note(&profile.key());
            if note.picture_sha.is_empty() || note.picture.is_empty() {
                continue;
            }
            let own_slot = avatar::is_picture(note.avatar);
            let slot = if own_slot { note.avatar } else { profile.avatar };
            let Some(files) = slot_files(&profile.root, slot) else { continue };
            let intact = sha_is(&files.path, &note.picture_sha);
            if intact {
                // Profiles given a picture before the taskbar icon existed.
                let _ = self.taskbar_apply(&profile, &files.path, false);
                if own_slot && profile.avatar == note.avatar {
                    continue;
                }
                // Still in its slot, and only the profile moved off it.
                if own_slot {
                    mended += self.set_avatar(&mut profile, note.avatar).is_ok() as usize;
                    continue;
                }
            }
            if let Some(picture) = self.locate(&note.picture, &note.source_sha) {
                mended += self.apply_picture(&mut profile, &picture, &everyone).is_ok() as usize;
            }
        }
        mended
    }

    // ------------------------------------------------------ closing Chrome --
    // For the few things that need all of Chrome shut. Never without asking.
    pub fn ensure_closed(&mut self, because: &str) -> bool {
        self.recheck();
        if self.main_running() {
            let body = format!(
                "Chrome is open, and {because} only works while it is closed.\n\nClose Chrome now and continue?\n\n\
                 Your tabs come back when Chrome reopens, but anything half-typed into a page will be lost."
            );
            if !self.confirm("Chrome needs to close", &body, Buttons::YesNo, Tone::Question) || !self.close_chrome() {
                return false;
            }
        }
        // Anything still waiting for Chrome to exit goes in before the caller
        // makes its own change.
        self.apply_queue().is_ok()
    }

    pub fn close_chrome(&mut self) -> bool {
        for win in wins::windows_of(&self.main_pids()) {
            wins::close(win);
        }
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.main_running() && Instant::now() < deadline {
            self.rest(300);
            self.recheck();
        }
        if self.main_running() {
            self.main_pids().into_iter().for_each(wins::kill);
            self.rest(1500);
        }
        // Chrome lets go of its files a moment after the last process ends.
        self.rest(1200);
        self.recheck();
        !self.main_running()
    }
}
