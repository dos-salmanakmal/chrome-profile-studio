// What each button does. Every command answers with the line to show, "" when
// the person backed out; an error is a line to show as well.
use crate::archive::{Archived, DELETED, PARKED};
use crate::avatar;
use crate::backup::{Backup, Item, EXTENSION, STOPPED};
use crate::core::{Answer, Ask, Buttons, Core, Extra, PickGroup, PickRow, Tone};
use crate::data::{self, full_address, website_problem, Profile, QUIET};
use crate::jsn::Obj;
use crate::live::{folder_free, readable};
use crate::projects::{base_or_name, clean_base, name_in, Project};
use crate::util::*;
use crate::wins;
use crate::{pictures, shell};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub type Said = Res<String>;

const GONE: &str = "That profile is no longer there.";
const PROJECT_GONE: &str = "That project is gone.";
const MANY_WINDOWS: usize = 10;

fn nothing() -> Said {
    Ok(String::new())
}

fn could<T>(result: Res<T>, what: &str) -> Res<T> {
    result.map_err(|error| format!("Could not {what}: {error}"))
}

fn count(profiles: usize) -> String {
    if profiles == 1 { "1 profile".into() } else { format!("{profiles} profiles") }
}

fn with_projects(profiles: usize, projects: usize) -> String {
    match projects {
        0 => count(profiles),
        1 => format!("{} and 1 project", count(profiles)),
        n => format!("{} and {n} projects", count(profiles)),
    }
}

// A profile being changed. With Chrome open it was moved to a new folder
// first, and is opened again afterwards if it had a window.
struct Change {
    profile: Profile,
    moved: bool,
    reopen: bool,
    shortcut: bool,
}

impl Core {
    fn the_profile(&self, key: &str) -> Res<Profile> {
        self.find(key).ok_or(GONE.into())
    }

    fn the_profiles(&self, keys: &[String]) -> Vec<Profile> {
        let everyone = self.list_all();
        keys.iter().filter_map(|key| everyone.iter().find(|p| p.key().eq_ignore_ascii_case(key)).cloned()).collect()
    }

    fn the_project(&self, id: &str) -> Res<Project> {
        self.project(id).ok_or(PROJECT_GONE.into())
    }

    fn project_of(&self, profile: &Profile) -> Option<Project> {
        self.project(&self.note(&profile.key()).project)
    }

    // Changes still waiting for Chrome to close go in now if it has.
    fn write_waiting(&mut self) {
        self.recheck();
        if !self.main_running() {
            let _ = self.apply_queue();
        }
    }

    fn later(&self, what: &str) -> String {
        if self.main_running() {
            format!(" Chrome's own menu shows the {what} once Chrome is next closed.")
        } else {
            String::new()
        }
    }

    // ------------------------------------------------------- looking again --
    // A profile deleted inside Chrome leaves nothing behind, so the only way
    // to notice is to compare the safety copies with what Chrome still lists.
    pub fn catch_up(&mut self) -> Said {
        // The last copier may still be writing; a sweep across it would read a
        // half-made copy. Waited for briefly, never for ever.
        for _ in 0..25 {
            if self.copier.as_ref().is_none_or(|c| c.is_finished()) {
                break;
            }
            self.rest(200);
        }
        let everyone = self.list_all();
        self.retire_restored(&everyone);
        let rescued = self.collect_chrome_deletions(&everyone);
        if self.copier.as_ref().is_none_or(|c| c.is_finished()) {
            self.start_safety_copies(&everyone);
        }
        if rescued.is_empty() {
            return nothing();
        }
        let names: Vec<_> = rescued.iter().map(|e| e.name.as_str()).collect();
        Ok(format!(
            "{} deleted in Chrome: {}. Rescued onto the Deleted page, with tabs, cookies, logins, bookmarks and history.",
            if names.len() == 1 { "1 profile was".into() } else { format!("{} profiles were", names.len()) },
            names.join(", ")
        ))
    }

    // ----------------------------------------------------- opening, closing --
    // A click on a profile: its windows come to the front, or it opens.
    pub fn focus_profile(&mut self, key: &str) -> Said {
        let windows = self.windows_of_profile(&self.the_profile(key)?);
        if windows.is_empty() {
            return self.open_profile(key);
        }
        windows.into_iter().for_each(wins::bring_to_front);
        nothing()
    }

    pub fn open_profile(&mut self, key: &str) -> Said {
        let profile = self.the_profile(key)?;
        if !self.chrome_ready() {
            return nothing();
        }
        self.launch(&profile);
        Ok(format!("Opened {}.", profile.name))
    }

    pub fn open_many(&mut self, keys: &[String]) -> Said {
        let picked = self.the_profiles(keys);
        if picked.is_empty() {
            return Err("Tick the profiles you want to open first.".into());
        }
        if !self.chrome_ready() {
            return nothing();
        }
        for profile in &picked {
            self.launch(profile);
            self.rest(350);
        }
        Ok(format!("{} opened.", count(picked.len())))
    }

    // One website as a new tab in each of these profiles. The project is given
    // for a whole one, so its parked profiles, left alone, can be mentioned.
    pub fn open_site_in(&mut self, keys: &[String], project: &str, website: &str) -> Said {
        let wrong = website_problem(website);
        if !wrong.is_empty() {
            return Err(wrong.into());
        }
        let address = full_address(website);
        let picked = self.the_profiles(keys);
        if picked.is_empty() {
            return Err("Those profiles are no longer there.".into());
        }
        if !self.chrome_ready() {
            return nothing();
        }
        if picked.len() > MANY_WINDOWS {
            let body = format!("Open this website in {} profiles?\n\n{address}", picked.len());
            if !self.confirm("Open website", &body, Buttons::YesNo, Tone::Question) {
                return nothing();
            }
        }
        for profile in &picked {
            self.open_website(profile, &address);
            self.rest(350);
        }
        let parked = if project.is_empty() { 0 } else { self.parked_in(project).len() };
        Ok(format!(
            "Opened in {}.{}",
            count(picked.len()),
            match parked {
                0 => String::new(),
                1 => " 1 is parked, so it was skipped.".into(),
                n => format!(" {n} are parked, so they were skipped."),
            }
        ))
    }

    // Closes a profile's windows and nothing else: it stays in Chrome, ready
    // to open again with its tabs.
    pub fn close_windows(&mut self, key: &str) -> Said {
        let profile = self.the_profile(key)?;
        let windows = self.windows_of_profile(&profile);
        if windows.is_empty() {
            return Ok(format!("\"{}\" has no window open.", profile.name));
        }
        windows.into_iter().for_each(wins::close);
        Ok(format!("\"{}\" is closed.", profile.name))
    }

    pub fn close_project_windows(&mut self, id: &str) -> Said {
        let project = self.the_project(id)?;
        let members = self.members(&project, &self.list_all());
        let windows: Vec<_> = members.iter().flat_map(|p| self.windows_of_profile(p)).collect();
        let said = if windows.is_empty() { "has no window open" } else { "is closed" };
        windows.into_iter().for_each(wins::close);
        Ok(format!("\"{}\" {said}.", project.name))
    }

    // Members without a window start; the others come to the front.
    pub fn open_project_windows(&mut self, id: &str) -> Said {
        let project = self.the_project(id)?;
        let members = self.members(&project, &self.list_all());
        for profile in &members {
            let windows = self.windows_of_profile(profile);
            if windows.is_empty() {
                self.launch(profile);
                self.rest(350);
            }
            windows.into_iter().for_each(wins::bring_to_front);
        }
        let said = if members.is_empty() { "has no profiles yet" } else { "is open" };
        Ok(format!("\"{}\" {said}.", project.name))
    }

    // What a project's desktop shortcut does: parked profiles come back too.
    pub fn open_project(&mut self, id: &str) -> Said {
        let project = self.the_project(id)?;
        let parked: Vec<String> = self.parked_in(&project.id).into_iter().map(|e| e.id).collect();
        let said = if parked.is_empty() { None } else { Some(self.reopen_members(id, &parked)?) };
        let opened = self.open_project_windows(id)?;
        Ok(said.unwrap_or(opened))
    }

    // ---------------------------------------------- changing with Chrome open --
    // Chrome only shows a new name or picture for a profile folder it has not
    // met, so with other profiles open this one moves to a new folder.
    fn begin(&mut self, profile: Profile, because: &str) -> Option<Change> {
        self.recheck();
        if profile.legacy || !self.is_main_root(&profile.root) || !self.main_running() {
            let ready = self.ensure_closed(because);
            return ready.then_some(Change { profile, moved: false, reopen: false, shortcut: false });
        }
        let reopen = !self.windows_of_profile(&profile).is_empty();
        if !self.free_profiles(std::slice::from_ref(&profile), because, true, folder_free) {
            return None;
        }
        // Without a window left Chrome ends too, and the change can go straight
        // into its files. One that stays on in the background does not.
        let deadline = Instant::now() + Duration::from_secs(5);
        self.recheck();
        while self.main_running() && wins::windows_of(&self.main_pids()).is_empty() && Instant::now() < deadline {
            self.rest(200);
            self.recheck();
        }
        let shortcuts = shell::shortcuts_for(&self.paths.desktops, &profile);
        let moved = self.main_running();
        let profile = if moved {
            self.relocate(&profile, reopen)?
        } else {
            if let Err(error) = self.apply_queue() {
                self.tell("Not changed", &format!("Chrome's profile list could not be written: {error}"), Tone::Info);
                return None;
            }
            if reopen {
                let _ = self.set_restore_session(&profile.folder()); // or it starts on a New Tab
            }
            profile
        };
        shortcuts.iter().for_each(|path| shell::remove_shortcut(path));
        Some(Change { profile, moved, reopen, shortcut: !shortcuts.is_empty() })
    }

    // Puts the desktop shortcut back for the new folder, and reopens the
    // profile if its windows were closed for the change.
    fn finish(&mut self, change: Change) -> &'static str {
        let profile = self.find(&change.profile.key()).unwrap_or(change.profile);
        if change.shortcut {
            let _ = shell::profile_shortcut(&self.paths.desktops, &self.chrome(), &profile, "");
        }
        if !change.reopen {
            return "";
        }
        self.launch(&profile);
        " It was reopened with its tabs."
    }

    pub fn rename_profile(&mut self, key: &str, name: &str) -> Said {
        let profile = self.the_profile(key)?;
        let name = name.trim();
        if name.is_empty() {
            return Err("A profile needs a name.".into());
        }
        if name == profile.name {
            return nothing();
        }
        // A profile in a project wears its tag, so what was typed is taken as
        // the plain name and the tag is put back.
        let project = self.project_of(&profile);
        let base = clean_base(project.as_ref(), name);
        let full = name_in(project.as_ref(), &base);
        if full == profile.name {
            return nothing();
        }
        if self.name_exists(&full) && !same_text(&full, &profile.name) {
            return Err(format!("Chrome already has a profile called \"{full}\"."));
        }
        let because = format!("renaming \"{}\"", profile.name);
        let Some(mut change) = self.begin(profile, &because) else { return nothing() };
        let done = self.rename(&mut change.profile, &full);
        if done.is_ok() && project.is_some() {
            self.note_mut(&change.profile.key()).base_name = base;
            self.save_notes();
        }
        let after = self.finish(change);
        could(done, "rename that profile")?;
        Ok(format!("Renamed to \"{full}\".{after}"))
    }

    // Where the picture window opens: where the last one came from, or the
    // Icons folder beside the app.
    fn picture_folder(&self) -> Option<PathBuf> {
        if let Some(last) = self.last_picture_folder.as_ref().filter(|f| f.is_dir()) {
            return Some(last.clone());
        }
        let exe = std::env::current_exe().ok()?;
        exe.ancestors().skip(1).take(4).map(|f| f.join("Icons")).find(|f| f.is_dir())
    }

    pub fn change_picture(&mut self, key: &str) -> Said {
        let profile = self.the_profile(key)?;
        let title = format!("Choose a picture for {}", profile.name);
        let Answer::Path(picture) = self.ask(Ask::Picture { title, start_in: self.picture_folder() }) else {
            return nothing();
        };
        self.last_picture_folder = picture.parent().map(Path::to_path_buf);
        self.wear(profile, &picture)
    }

    // Apart from the asking, so it can be tested.
    pub fn wear(&mut self, profile: Profile, picture: &Path) -> Said {
        // Before Chrome is touched, so a file that is no picture closes nothing.
        could(crate::icons::load_square(picture, 32).map(|_| ()), "set that picture")?;
        let name = profile.name.clone();
        let Some(mut change) = self.begin(profile, &format!("changing the picture of \"{name}\"")) else {
            return nothing();
        };
        let mut everyone = self.list_all();
        if change.moved {
            // The running Chrome keeps the image of every slot it has shown,
            // so a new picture goes on a fresh slot, not over the one it knows.
            let key = change.profile.key();
            let worn = change.profile.avatar;
            let note = self.note_mut(&key);
            if note.original_avatar < 0 && !note.has_picture() {
                note.original_avatar = worn;
                self.save_notes();
            }
            everyone.iter_mut().filter(|p| p.key() == key).for_each(|p| p.avatar = avatar::PLACEHOLDER);
            change.profile.avatar = avatar::PLACEHOLDER;
        }
        let twin = sha(picture).ok().and_then(|sha| self.slot_twin(&change.profile, &sha, &everyone));
        let done = self.apply_picture(&mut change.profile, picture, &everyone);
        let after = self.finish(change);
        could(done, "set that picture")?;
        let sharing = twin.map(|t| format!(", sharing the slot {t} already uses")).unwrap_or_default();
        Ok(format!("Picture set for {name}{sharing}.{after}"))
    }

    fn slot_twin(&self, profile: &Profile, source_sha: &str, everyone: &[Profile]) -> Option<String> {
        everyone
            .iter()
            .find(|other| {
                other.key() != profile.key()
                    && same_path(&other.root, &profile.root)
                    && avatar::is_picture(other.avatar)
                    && self.note(&other.key()).source_sha.eq_ignore_ascii_case(source_sha)
            })
            .map(|other| other.name.clone())
    }

    pub fn put_picture_back(&mut self, key: &str) -> Said {
        let profile = self.the_profile(key)?;
        let name = profile.name.clone();
        let Some(mut change) = self.begin(profile, &format!("restoring the picture of \"{name}\"")) else {
            return nothing();
        };
        let everyone = self.list_all();
        let done = self.restore_picture(&mut change.profile, &everyone);
        let after = self.finish(change);
        let outcome = could(done, "restore that picture")?;
        Ok(if outcome.is_empty() { format!("Nothing to restore for {name}.{after}") } else { format!("{outcome}{after}") })
    }

    // --------------------------------------------------- deleting, parking --
    // Delete destroys nothing: the profile is archived and the Deleted page
    // brings it back. So one plain question, not two.
    pub fn delete_profile(&mut self, key: &str) -> Said {
        let profile = self.the_profile(key)?;
        let body = format!(
            "Delete \"{}\"?\n\nIt leaves Chrome, but nothing is thrown away: its tabs, cookies, logins, bookmarks and \
             history are kept on the Deleted page, where you can put it back at any time.",
            profile.name
        );
        if !self.confirm("Delete profile", &body, Buttons::YesNo, Tone::Question) {
            return nothing();
        }
        self.write_waiting();
        let because = format!("deleting \"{}\"", profile.name);
        if !self.free_profiles(std::slice::from_ref(&profile), &because, true, folder_free) {
            return nothing();
        }
        let was_in = !self.note(&profile.key()).project.is_empty();
        let entry = could(self.park(&profile, DELETED, ""), &format!("delete {}", profile.name))?;
        Ok(format!(
            "\"{}\" is on the Deleted page - {} kept.{}",
            entry.name,
            humanise(entry.bytes),
            if was_in { " It also left its project." } else { "" }
        ))
    }

    // Parked: out of Chrome with everything it holds, waiting in its project
    // or with the single profiles until it is unparked.
    pub fn park_profile(&mut self, key: &str) -> Said {
        let profile = self.the_profile(key)?;
        let project = self.project_of(&profile);
        let because = format!("parking \"{}\"", profile.name);
        if !self.free_profiles(std::slice::from_ref(&profile), &because, true, folder_free) {
            return nothing();
        }
        let id = project.as_ref().map(|p| p.id.as_str()).unwrap_or("");
        could(self.park(&profile, PARKED, id), &format!("park {}", profile.name))?;
        Ok(match project {
            Some(project) => format!(
                "\"{}\" is parked in \"{}\", with tabs, cookies and logins kept.",
                profile.name, project.name
            ),
            None => {
                format!("\"{}\" is parked, with tabs, cookies and logins kept. Unpark brings it back.", profile.name)
            }
        })
    }

    pub fn unpark_single(&mut self, id: &str) -> Said {
        let entry = self.archived(id).cloned().ok_or("That parked profile is gone.")?;
        let plan = self.plan(std::slice::from_ref(&entry), &self.list_all());
        if plan.short() {
            let body = format!(
                "No picture slot is free, so \"{}\" would come back without its picture (it is remembered and can be \
                 put on later). Unpark anyway?",
                entry.name
            );
            if !self.confirm("Not enough picture slots", &body, Buttons::YesNo, Tone::Warning) {
                return nothing();
            }
        }
        Ok(self.reopen(None, &[entry.id], None).join("  "))
    }

    pub fn park_project(&mut self, id: &str) -> Said {
        let project = self.the_project(id)?;
        let members = self.members(&project, &self.list_all());
        if members.is_empty() {
            return Err(format!("\"{}\" has no open profiles in it.", project.name));
        }
        let body = format!(
            "Park \"{}\"?\n\n{} leave Chrome and are parked with everything they hold - tabs, cookies, logins, bookmarks \
             and history. Their picture slots go back into the pool, and the desktop shortcuts pointing at them are \
             taken away.\n\n{}Unpark the project whenever you want them back.",
            project.name,
            count(members.len()),
            if self.main_running() { "Chrome can stay open: only this project's windows close. " } else { "" }
        );
        if !self.confirm("Park project", &body, Buttons::YesNo, Tone::Question) {
            return nothing();
        }
        if !self.free_profiles(&members, &format!("parking \"{}\"", project.name), false, folder_free) {
            return nothing();
        }
        for profile in &members {
            could(self.park(profile, PARKED, &project.id), "park the project")?;
        }
        Ok(format!("\"{}\" is parked: {}.", project.name, count(members.len())))
    }

    pub fn reopen_members(&mut self, project: &str, ids: &[String]) -> Said {
        let project = self.the_project(project)?;
        let chosen: Vec<Archived> = ids.iter().filter_map(|id| self.archived(id).cloned()).collect();
        if chosen.is_empty() {
            return Err("Those parked profiles are gone.".into());
        }
        let plan = self.plan(&chosen, &self.list_all());
        if plan.short() {
            let body = format!(
                "This project needs {} picture slots, and only {} are free.\n\nUnpark anyway? {} will come back without a \
                 picture. Everything else - tabs, cookies and logins - comes back either way, and the picture is \
                 remembered so you can put it on once a slot frees up.\n\nChoose No to park another project first.",
                plan.icons_needed,
                plan.slots_free,
                plan.without_picture.join(", ")
            );
            if !self.confirm("Not enough picture slots", &body, Buttons::YesNo, Tone::Warning) {
                return nothing();
            }
        }
        let ids: Vec<String> = chosen.into_iter().map(|e| e.id).collect();
        Ok(self.reopen(Some(&project), &ids, None).join("  "))
    }

    // ------------------------------------------------------------ projects --
    fn name_project(&mut self, title: &str, editing: Option<Project>) -> Option<(String, String, String)> {
        let mine = editing.as_ref().map(|p| p.id.clone());
        let taken = self.all_projects().iter().filter(|p| Some(&p.id) != mine.as_ref()).map(|p| p.name.clone()).collect();
        match self.ask(Ask::ProjectName { title: title.into(), editing, taken }) {
            Answer::Named { name, tag, format } => Some((name, tag, format)),
            _ => None,
        }
    }

    // The new project's id, "" when the person backed out.
    pub fn new_project(&mut self) -> Res<Option<Project>> {
        Ok(self.name_project("New project", None).map(|(name, tag, format)| self.create_project(&name, &tag, &format)))
    }

    pub fn put_in_project(&mut self, keys: &[String]) -> Said {
        let picked = self.the_profiles(keys);
        if picked.is_empty() {
            return Err("Tick the profiles you want in the project first.".into());
        }
        self.write_waiting();
        let ask = Ask::ChooseProject { count: picked.len(), projects: self.all_projects().to_vec() };
        let project = match self.ask(ask) {
            Answer::Project(id) => self.the_project(&id)?,
            Answer::NewProject => match self.new_project()? {
                Some(project) => project,
                None => return nothing(),
            },
            _ => return nothing(),
        };
        let total = picked.len();
        for mut profile in picked {
            could(self.join(&mut profile, &project), "put the profiles in that project")?;
        }
        Ok(format!(
            "{} {} now in \"{}\", named like {}.{}",
            count(total),
            if total == 1 { "is" } else { "are" },
            project.name,
            project.name_of("Admin"),
            self.later("new names")
        ))
    }

    // A profile dragged onto a project's bar, or out of its project (None).
    // Only lists and the name change, so Chrome stays open.
    pub fn move_to_project(&mut self, key: &str, target: Option<&str>) -> Said {
        let target = target.map(|id| self.the_project(id)).transpose()?;
        let mut profile = self.the_profile(key)?;
        let current = self.note(key).project;
        if current.eq_ignore_ascii_case(target.as_ref().map(|t| t.id.as_str()).unwrap_or("")) {
            return nothing();
        }
        let mut done = if current.is_empty() { Ok(()) } else { self.leave(&mut profile) };
        if let (Ok(()), Some(target)) = (&done, &target) {
            done = self.join(&mut profile, target);
        }
        could(done, &format!("move {}", profile.name))?;
        let later = self.later("new name");
        Ok(match target {
            Some(target) => format!("\"{}\" is now in \"{}\".{later}", profile.name, target.name),
            None => format!("\"{}\" is out of its project.{later}", profile.name),
        })
    }

    // The same for a parked one, which stays parked.
    pub fn move_parked(&mut self, id: &str, target: Option<&str>) -> Said {
        let entry = self.archived(id).cloned().ok_or(GONE)?;
        let Some(target) = target.map(|id| self.the_project(id)).transpose()? else {
            return Err(format!("\"{}\" is parked. Unpark it first, then drag it out of its project.", entry.name));
        };
        if entry.project.eq_ignore_ascii_case(&target.id) {
            return nothing();
        }
        let base = clean_base(Some(&target), base_or_name(&entry.base_name, &entry.name));
        if let Some(kept) = self.index.iter_mut().find(|e| e.id == entry.id) {
            kept.name = target.name_of(&base);
            kept.base_name = base.clone();
            kept.project = target.id.clone();
        }
        self.save_archive();
        Ok(format!("\"{base}\" is now a parked profile of \"{}\".", target.name))
    }

    pub fn take_out_of_project(&mut self, keys: &[String]) -> Said {
        let mut moved = 0;
        for mut profile in self.the_profiles(keys) {
            if !self.note(&profile.key()).project.is_empty() {
                could(self.leave(&mut profile), &format!("take out {}", profile.name))?;
                moved += 1;
            }
        }
        Ok(match moved {
            0 => return Err("None of the ticked profiles is in a project.".into()),
            1 => "1 profile is out of its project.".into(),
            n => format!("{n} profiles are out of their projects."),
        } + &self.later("plain name"))
    }

    pub fn make_project_shortcut(&mut self, id: &str, colour: &str) -> Said {
        let project = self.the_project(id)?;
        let icons = self.paths.file("ProjectIcons");
        let link = could(shell::project_shortcut(&self.paths.desktops, &icons, &project, colour), "make that shortcut")?;
        let name = link.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        Ok(format!("\"{name}\" is on your desktop. Double-click it to open the project."))
    }

    pub fn rename_project(&mut self, id: &str) -> Said {
        let project = self.the_project(id)?;
        let Some((name, tag, format)) = self.name_project("Rename project", Some(project)) else { return nothing() };
        self.write_waiting();
        let Some(kept) = self.projects.iter_mut().find(|p| p.id == id) else { return Err(PROJECT_GONE.into()) };
        (kept.name, kept.tag, kept.format) = (name, tag, format);
        let project = kept.clone();
        self.save_projects();
        // Every member in Chrome wears the tag, so they all need renaming.
        for mut profile in self.members(&project, &self.list_all()) {
            let wanted = project.name_of(&self.base_name(&profile));
            could(self.rename(&mut profile, &wanted), "rename the project")?;
        }
        Ok(format!(
            "Project is now \"{}\", with profiles named like {}.{}",
            project.name,
            project.name_of("Admin"),
            self.later("new names")
        ))
    }

    pub fn ungroup_project(&mut self, id: &str) -> Said {
        let project = self.the_project(id)?;
        let members = self.members(&project, &self.list_all());
        let parked = self.parked_in(id).len();
        if parked > 0 {
            let body = format!(
                "\"{}\" still has {} parked.\n\nUnpark the project first, so nothing is left stranded in the archive.",
                project.name,
                count(parked)
            );
            self.tell("Project still has data", &body, Tone::Info);
            return nothing();
        }
        let body = format!(
            "Ungroup \"{}\"?\n\n{}",
            project.name,
            if members.is_empty() {
                "It is empty, so nothing else changes.".into()
            } else {
                format!(
                    "{} stay exactly where they are. They just lose the \"{}\" in their names.",
                    count(members.len()),
                    project.tag
                )
            }
        );
        if !self.confirm("Ungroup project", &body, Buttons::YesNo, Tone::Question) {
            return nothing();
        }
        self.write_waiting();
        let any = !members.is_empty();
        for mut profile in members {
            could(self.leave(&mut profile), "ungroup the project")?;
        }
        self.remove_project(id);
        Ok(format!(
            "\"{}\" is gone. Its profiles kept their data and their plain names.{}",
            project.name,
            if any { self.later("new names") } else { String::new() }
        ))
    }

    // Clears a whole project out of Chrome, onto the Deleted page.
    pub fn delete_project(&mut self, id: &str) -> Said {
        let project = self.the_project(id)?;
        let members = self.members(&project, &self.list_all());
        let parked = self.parked_in(id).len();
        if members.is_empty() && parked == 0 {
            return self.ungroup_project(id);
        }
        if members.is_empty() {
            let body = format!(
                "\"{}\" is parked, not deleted: it holds {}.\n\nParked profiles are protected, so Delete leaves them \
                 alone. To delete them, unpark the project first, then delete it.",
                project.name,
                count(parked)
            );
            self.tell("Project is parked", &body, Tone::Info);
            return nothing();
        }
        let body = format!(
            "Delete the {} in \"{}\" that are in Chrome?\n\nThey leave Chrome and land on the Deleted page with their \
             tabs, cookies, logins, bookmarks and history, ready to restore.{}",
            count(members.len()),
            project.name,
            if parked > 0 {
                format!("\n\nIts {} parked are not touched: they stay in the project.", count(parked))
            } else {
                " The project disappears with them.".into()
            }
        );
        if !self.confirm("Delete project", &body, Buttons::YesNo, Tone::Question) {
            return nothing();
        }
        self.write_waiting();
        if !self.free_profiles(&members, &format!("deleting \"{}\"", project.name), true, folder_free) {
            return nothing();
        }
        for profile in &members {
            could(self.park(profile, DELETED, ""), "delete the project")?;
        }
        let sent = format!(
            "{} {} waiting on the Deleted page.",
            count(members.len()),
            if members.len() == 1 { "is" } else { "are" }
        );
        if parked > 0 {
            return Ok(format!("{sent} \"{}\" stays, holding its {} parked.", project.name, count(parked)));
        }
        self.remove_project(id);
        Ok(format!("\"{}\" is gone. {sent}", project.name))
    }

    // -------------------------------------------------------- Deleted page --
    pub fn restore_deleted(&mut self, id: &str) -> Said {
        let entry = self.archived(id).cloned().ok_or("That archived profile is gone.")?;
        self.write_waiting();
        let body = format!(
            "Bring \"{}\" back into Chrome?\n\n{}",
            entry.name,
            if entry.complete {
                "Everything comes back: tabs, cookies, logins, bookmarks and history."
            } else {
                "This one was deleted inside Chrome, so only the safety copy exists: tabs, cookies, logins, bookmarks \
                 and history come back, but not its extensions or the data websites kept on this computer."
            }
        );
        if !self.confirm("Restore profile", &body, Buttons::YesNo, Tone::Question) {
            return nothing();
        }
        let name = self.free_name(&entry.name);
        if name != entry.name {
            let body = format!(
                "A profile called \"{}\" is already in Chrome.\n\nRestoring this copy would leave you with two profiles \
                 wearing the same name, which Chrome's panel gives you no way to tell apart.\n\nBring it back as \
                 \"{name}\" instead?",
                entry.name
            );
            if !self.confirm("That name is taken", &body, Buttons::YesNo, Tone::Warning) {
                return nothing();
            }
        }
        let mut made = could(self.bring(&entry, &name, None), &format!("restore {}", entry.name))?;
        let mut note = "";
        if let Some(art) = self.locate(&entry.picture, &entry.source_sha) {
            let everyone = self.list_all();
            note = if self.apply_picture(&mut made, &art, &everyone).is_ok() {
                " Its picture is back on."
            } else {
                self.remember_picture(&made, &art);
                " No picture slot was free, so it came back plain - the picture is remembered."
            };
        }
        // The copy stays until the person says otherwise, so a profile Chrome
        // later refuses to keep is not lost with it.
        self.keep_after_restore(&entry.id, &name, &made.key());
        Ok(format!("\"{name}\" is back in Chrome.{note}"))
    }

    // The one thing here that cannot be undone, so it asks for the name.
    pub fn forget_deleted(&mut self, id: &str) -> Said {
        let entry = self.archived(id).cloned().ok_or("That archived profile is gone.")?;
        if self.ask(Ask::TypeName { name: entry.name.clone(), size: humanise(entry.bytes) }) != Answer::Yes {
            return nothing();
        }
        self.forget_archived(id);
        Ok(format!("\"{}\" is gone for good.", entry.name))
    }

    // ----------------------------------------------------- backup to a file --
    fn choose_items(&mut self, title: &str, hint: &str, file: &Backup, ok: &str, extra: Extra) -> (Vec<Item>, bool) {
        let rows = |wanted: Option<&str>| -> Vec<PickRow> {
            let mine = |i: &Item| !i.deleted && file.project_of(i).map(|p| p.id.as_str()) == wanted;
            let picked = file.items.iter().enumerate().filter(|(_, i)| mine(i));
            picked.map(|(item, i)| PickRow { name: i.name.clone(), parked: i.parked, item }).collect()
        };
        let mut groups: Vec<PickGroup> =
            file.projects.iter().map(|p| PickGroup { name: p.name.clone(), rows: rows(Some(&p.id)), on: true }).collect();
        groups.push(PickGroup { name: "Profiles without a project".into(), rows: rows(None), on: true });
        let deleted = file.items.iter().enumerate().filter(|(_, i)| i.deleted);
        let deleted = deleted.map(|(item, i)| PickRow { name: i.name.clone(), parked: false, item }).collect();
        groups.push(PickGroup { name: "From the Deleted page".into(), rows: deleted, on: false });
        groups.retain(|g| !g.rows.is_empty());
        let ask = Ask::ChooseProfiles { title: title.into(), hint: hint.into(), groups, ok: ok.into(), extra };
        match self.ask(ask) {
            Answer::Picked { items, extra } => {
                (items.into_iter().filter_map(|i| file.items.get(i).cloned()).collect(), extra)
            }
            _ => Default::default(),
        }
    }

    pub fn backup_profiles(&mut self) -> Said {
        let mut all = self.backup_of_this_pc();
        if all.items.is_empty() {
            return Err("There are no profiles to back up yet.".into());
        }
        let (chosen, leave_docs) = self.choose_items(
            "Choose what to back up",
            "Every project and the app's settings go into the file with them. Logins work again only on \
             this computer: Chrome locks them to it. Keep the file private, as it holds your browsing data.",
            &all,
            "Back up...",
            Extra::LeaveDocs,
        );
        if chosen.is_empty() {
            return nothing();
        }
        let file_name = format!("Chrome Profile Studio backup {}{EXTENSION}", now_day());
        let Answer::Path(path) = self.ask(Ask::SaveBackup { file_name }) else { return nothing() };
        // With everything chosen, projects that are empty now go along too.
        if !all.is_whole(&chosen) {
            all.projects.retain(|p| chosen.iter().any(|i| i.project == p.id));
        }
        all.items = chosen;
        all.leave_docs = leave_docs;

        // Chrome locks the cookies and history of each profile it has open.
        // Those close for the backup and open again after it; the rest of
        // Chrome is left alone.
        self.recheck();
        let (mut held, mut reopen) = (Vec::new(), Vec::new());
        if self.main_running() {
            for profile in self.list_all() {
                if !all.items.iter().any(|i| !i.parked && i.source == profile.folder()) {
                    continue;
                }
                let windows = !self.windows_of_profile(&profile).is_empty();
                if windows {
                    reopen.push(profile.clone());
                }
                if windows || !readable(&profile.folder()) {
                    held.push(profile);
                }
            }
        }
        if !self.free_profiles(&held, "the backup", true, readable) {
            return nothing();
        }
        let said = self.finish_backup(&mut all, &path);
        for profile in &reopen {
            self.launch(profile);
            self.rest(400);
        }
        said
    }

    fn finish_backup(&mut self, backup: &mut Backup, path: &Path) -> Said {
        let missed = match self.save_backup(backup, path) {
            Err(error) if error == STOPPED => return Err("Backup stopped. No file was saved.".into()),
            other => could(other, "save the backup")?,
        };
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        let what = with_projects(backup.items.len(), backup.projects.len());
        let mut said = format!("{what} backed up to {} ({}).", file_name(path), humanise(size));
        if backup.docs_left_out > 1 << 20 {
            said += &format!(" Left out: {} of pictures Google Docs can download again.", humanise(backup.docs_left_out));
        }
        let Some(first) = missed.first() else { return Ok(said) };
        let body = format!(
            "{said}\n\n{} file(s) could not be read and are not in it, for example:\n{first}\n\nIf one of these profiles \
             was opened during the backup, make the backup again.",
            missed.len()
        );
        self.tell("Backup is incomplete", &body, Tone::Warning);
        Ok(format!("{said} {} file(s) were left out.", missed.len()))
    }

    // `settings` is given the app's settings from the file, if they are wanted.
    pub fn restore_backup(&mut self, settings: impl FnOnce(Obj)) -> Said {
        if !self.chrome_ready() {
            return nothing();
        }
        let Answer::Path(path) = self.ask(Ask::OpenBackup) else { return nothing() };
        let file = match Backup::read(&path) {
            Ok(file) => file,
            Err(error) => {
                self.tell("Cannot restore this file", &error, Tone::Warning);
                return nothing();
            }
        };
        if file.items.is_empty() {
            return Err("That backup holds no profiles.".into());
        }
        let same_pc = !file.key_id.is_empty() && file.key_id == self.key_id();
        let hint = format!(
            "{} Nothing you have now is replaced; a name already in use gets a number.",
            if same_pc {
                "This backup was made on this computer, so logins come back too."
            } else {
                "This backup is from another computer, so you will need to sign in to websites again: Chrome locks \
                 logins to the computer they were saved on."
            }
        );
        // Offered on a PC with no projects yet; elsewhere it is there to tick.
        let extra = if file.settings.is_empty() { Extra::None } else { Extra::Settings(self.projects.is_empty()) };
        let (chosen, wanted) = self.choose_items("Choose what to restore", &hint, &file, "Restore", extra);
        if chosen.is_empty() {
            return nothing();
        }
        let needed: u64 = chosen.iter().map(|i| i.bytes).sum();
        if let Some(free) = free_space(&self.archive_root()) {
            if free < needed + 200 * 1024 * 1024 {
                return Err(format!(
                    "Not enough disk space: this needs about {}, and {} is free.",
                    humanise(needed),
                    humanise(free)
                ));
            }
        }
        self.write_waiting();
        let made = match self.unpack_backup(&file, &chosen) {
            Err(error) if error == STOPPED => return Err("Restore stopped. Nothing was changed.".into()),
            other => could(other, "restore the backup")?,
        };
        let (said, keys) = self.put_back(&file, &chosen, made);
        let mut line = format!("{} restored.", with_projects(chosen.len(), file.wanted_projects(&chosen).len()));
        if wanted {
            settings(file.settings.clone());
        }
        if self.main_running() {
            line += " Open them from the list; Chrome's own menu shows them within a minute or so.";
        }
        if !same_pc {
            self.offer_extensions(&chosen, &keys);
        }
        Ok(std::iter::once(line).chain(said).collect::<Vec<_>>().join("  "))
    }

    // Chrome may not accept another computer's extension list. It has to add
    // them itself, so the most the app can do is open their pages.
    fn offer_extensions(&mut self, chosen: &[Item], keys: &[String]) {
        let wanted: Vec<(Profile, Vec<String>)> = chosen
            .iter()
            .zip(keys)
            .filter(|(item, _)| !item.extensions.is_empty())
            .filter_map(|(item, key)| Some((self.find(key)?, item.extensions.clone())))
            .collect();
        let pages: usize = wanted.iter().map(|(_, e)| e.len()).sum();
        if pages == 0 {
            return;
        }
        let body = format!(
            "Chrome may remove extensions that came from another computer, and then they have to be added again.\n\n\
             Open their Chrome Web Store pages now? That is {pages} tab(s) in {}.",
            count(wanted.len())
        );
        if !self.confirm("Extensions", &body, Buttons::YesNo, Tone::Question) {
            return;
        }
        for (profile, extensions) in wanted {
            let sites: Vec<String> =
                extensions.iter().map(|id| format!("https://chromewebstore.google.com/detail/{id}")).collect();
            let _ = data::start(&self.chrome(), &profile, &format!("{QUIET} --new-window"), &sites);
            self.rest(900);
        }
    }

    // ------------------------------------------------------------ start-up --
    pub fn start_up(&mut self) {
        let named = self.repair_names();
        if named > 0 {
            self.host.status(&format!("{named} profile name(s) were put right."));
        }
        let restored = self.reapply_pictures();
        if restored > 0 {
            self.host.status(&format!("{restored} profile picture(s) had been reset by Chrome and were put back."));
        }
        self.keep_all(&self.list_all());
        self.watch_taskbar();
        match self.catch_up() {
            Ok(said) if said.is_empty() => {}
            Ok(said) | Err(said) => self.host.status(&said),
        }
        if let Some(aside) = self.set_aside.take() {
            let body = format!(
                "One of this app's own lists was damaged, so it started a new one. Your Chrome profiles are untouched.\n\n\
                 The damaged file was kept here:\n{}",
                aside.display()
            );
            self.tell("A list was damaged", &body, Tone::Warning);
        }
    }

    // Where Chrome keeps the image of a slot.
    pub(crate) fn slot_image(&self, slot: i32) -> Option<PathBuf> {
        let path = pictures::avatars_folder(&self.paths.user_root).join(avatar::file(slot)?);
        path.is_file().then_some(path)
    }
}
