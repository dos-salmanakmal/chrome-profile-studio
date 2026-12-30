// New profiles: made, opened once at their websites, and given an extension
// if one was asked for.
use crate::core::{Core, Tone};
use crate::data::{self, extension_id, first_websites, full_address, has_extension, has_restore_session, Profile, QUIET};
use crate::panel::Said;
use crate::projects::{clean_base, name_in};
use std::path::Path;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Batch {
    pub names: String, // one per line, "Admin | https://admin.example.com" for its own website
    pub website: String,
    pub shortcuts: bool,
    pub restore: bool,
    pub extension: bool,
    pub store_url: String,
    pub project: String,
}

// The names to make, each with its own website or "".
fn wanted(names: &str, clean: impl Fn(&str) -> String) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in names.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (name, site) = match line.split_once('|') {
            Some((name, site)) if !name.trim().is_empty() => (name.trim(), site.trim()),
            _ => (line, ""),
        };
        let name = clean(name);
        if !name.is_empty() && !out.iter().any(|(had, _)| *had == name) {
            out.push((name, site.into()));
        }
    }
    out
}

impl Core {
    // `created` is called once every profile exists, before they are opened.
    pub fn create_batch(&mut self, batch: &Batch, created: impl FnOnce()) -> Said {
        if !self.chrome_ready() {
            return Ok(String::new());
        }
        let project = self.project(&batch.project);
        let mut names = wanted(&batch.names, |name| clean_base(project.as_ref(), name));
        if names.is_empty() {
            self.tell("No names given", "Type at least one profile name, one per line.", Tone::Info);
            return Ok(String::new());
        }
        let asked = names.len();
        names.retain(|(name, _)| !self.name_exists(&name_in(project.as_ref(), name)));
        let skipped = asked - names.len();
        if names.is_empty() {
            return Err("Every name in this batch already exists; nothing was created.".into());
        }
        let extension = if batch.extension { extension_id(&batch.store_url) } else { None };
        if batch.extension && extension.is_none() {
            let body = "Paste a valid Chrome Web Store extension URL, or turn off auto-install for this batch.";
            self.tell("Chrome Web Store URL needed", body, Tone::Warning);
            return Ok(String::new());
        }
        // A running Chrome takes a new profile in when it is first opened, and
        // its list is put right once it exits. Extension buttons are then
        // pressed only in the new profiles' own windows.
        self.recheck();
        let live = self.main_running();
        let _ = if live { Ok(false) } else { self.apply_queue() };

        let mut errors = Vec::new();
        let mut made: Vec<(Profile, Vec<String>)> = Vec::new();
        for (name, own) in &names {
            let shown = name_in(project.as_ref(), name);
            let profile = match self.create_profile(&shown, crate::avatar::PLACEHOLDER, batch.restore) {
                Ok(profile) => profile,
                Err(error) => {
                    errors.push(format!("{shown}: {error}"));
                    continue;
                }
            };
            let note = self.note_mut(&profile.key());
            note.website = full_address(if own.is_empty() { &batch.website } else { own });
            if let Some(project) = &project {
                note.base_name = name.clone();
                note.project = project.id.clone();
            }
            self.save_notes();
            self.host.status(&format!("{shown}   Created"));
            if batch.restore && !has_restore_session(&profile.folder()) {
                errors.push(format!("{shown}: turn on \"Continue where you left off\" in Chrome's settings yourself"));
            }
            if batch.shortcuts {
                let made = crate::shell::profile_shortcut(&self.paths.desktops, &self.chrome(), &profile, "");
                errors.extend(made.err().map(|error| format!("{shown}, shortcut: {error}")));
            }
            made.push((profile, first_websites(&batch.website, own)));
        }
        self.host.changed();
        if made.len() == names.len() {
            created();
        }

        // Each new profile opens once, at its websites, ready to sign in to.
        let store: Option<Vec<String>> =
            extension.as_ref().map(|id| vec![format!("https://chromewebstore.google.com/detail/{id}")]);
        for (profile, sites) in &made {
            self.open_new(profile, store.as_ref().unwrap_or(sites), Some(extension.is_some()), &mut errors);
            self.rest(900);
        }
        let mut installed = 0;
        if let Some(id) = &extension {
            for (profile, _) in &made {
                self.host.status(&format!(
                    "Approving the extension for {}...{}",
                    profile.name,
                    if live { " You can also click Add to Chrome in its window." } else { "" }
                ));
                if self.add_extension(profile, id, live) {
                    installed += 1;
                } else {
                    errors.push(format!("{}: extension not added yet, click Add to Chrome in its window", profile.name));
                }
            }
            // The Web Store page was what opened, so the websites come now.
            for (profile, sites) in made.iter().filter(|(_, sites)| !sites.is_empty()) {
                self.open_new(profile, sites, None, &mut errors);
                self.rest(400);
            }
        }
        let mut said = format!("{} created", made.len());
        if skipped > 0 {
            said += &format!(" - {skipped} already existed");
        }
        if extension.is_some() {
            said += &format!(" - {installed} extensions added");
        }
        if !errors.is_empty() {
            said += &format!(" - {} to look at: {}", errors.len(), errors.join("; "));
        }
        Ok(said + ".")
    }

    fn open_new(&mut self, profile: &Profile, sites: &[String], store: Option<bool>, errors: &mut Vec<String>) {
        self.prevent_badges();
        let flags = match store {
            None => String::new(), // a tab beside what is open
            Some(false) => format!("{QUIET} --new-window"),
            Some(true) => format!("{QUIET} --force-renderer-accessibility --new-window"),
        };
        if let Err(error) = data::start(&self.chrome(), profile, &flags, sites) {
            errors.push(format!("{} could not be opened: {error}", profile.name));
        }
        self.recheck();
    }

    fn add_extension(&mut self, profile: &Profile, id: &str, live: bool) -> bool {
        let app_id = if live { self.app_id(profile) } else { String::new() };
        if self.wait_and_click("Add to Chrome", 25, &app_id) {
            self.wait_and_click("Add extension", 20, &app_id);
        }
        let folder = profile.folder();
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until && !has_extension(Path::new(&folder), id) {
            self.rest(400);
        }
        has_extension(Path::new(&folder), id)
    }
}

#[cfg(test)]
mod tests {
    use super::wanted;

    #[test]
    fn reads_names_and_their_websites() {
        let read = wanted("Admin | https://a.b\r\n\n Boss \nAdmin\n| x", str::to_string);
        let pairs: Vec<_> = read.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        assert_eq!(pairs, [("Admin", "https://a.b"), ("Boss", ""), ("| x", "")]);
    }
}
