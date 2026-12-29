// This app's own notes. Chrome does not remember which website or which
// picture file belongs to a profile.
use crate::avatar;
use crate::core::Core;
use crate::jsn::{self, Obj};
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub website: String,
    pub picture: String,
    pub picture_sha: String, // of the slot image as written, to spot Chrome changing it
    pub source_sha: String,  // of the picture chosen: the same one shares a slot
    pub avatar: i32,
    pub original_avatar: i32, // what it wore before this app gave it a picture
    pub project: String,
    pub base_name: String, // its name without the project's tag
}

impl Default for Note {
    fn default() -> Note {
        let none = String::new;
        Note {
            website: none(),
            picture: none(),
            picture_sha: none(),
            source_sha: none(),
            avatar: -1,
            original_avatar: -1,
            project: none(),
            base_name: none(),
        }
    }
}

impl Note {
    pub fn has_picture(&self) -> bool {
        !self.picture.is_empty() && avatar::is_picture(self.avatar)
    }
}

pub fn load(root: &Obj) -> BTreeMap<String, Note> {
    let mut found = BTreeMap::new();
    for (key, value) in jsn::at(root, &["entries"]).into_iter().flatten() {
        let Some(v) = value.as_object() else { continue };
        let note = Note {
            website: jsn::str_or(v, "website", ""),
            picture: jsn::str_or(v, "picture", ""),
            picture_sha: jsn::str_or(v, "sha", ""),
            source_sha: jsn::str_or(v, "sourceSha", ""),
            avatar: jsn::int(v, "avatarIndex", -1) as i32,
            original_avatar: jsn::int(v, "originalAvatarIndex", -1) as i32,
            project: jsn::str_or(v, "project", ""),
            base_name: jsn::str_or(v, "baseName", ""),
        };
        found.insert(key.to_lowercase(), note);
    }
    found
}

impl Core {
    pub fn note(&self, key: &str) -> Note {
        self.notes.get(&key.to_lowercase()).cloned().unwrap_or_default()
    }

    pub fn note_mut(&mut self, key: &str) -> &mut Note {
        self.notes.entry(key.to_lowercase()).or_default()
    }

    pub fn forget_note(&mut self, key: &str) {
        self.notes.remove(&key.to_lowercase());
        self.save_notes();
    }

    // The profile moved to another folder: its note goes with it.
    pub fn move_note(&mut self, from: &str, to: &str) {
        if let Some(note) = self.notes.remove(&from.to_lowercase()) {
            self.notes.insert(to.to_lowercase(), note);
            self.save_notes();
        }
    }

    pub fn save_notes(&self) {
        let mut root = Obj::new();
        let entries = jsn::child(&mut root, "entries");
        for (key, n) in &self.notes {
            let values = json!({
                "website": n.website, "picture": n.picture, "sha": n.picture_sha, "sourceSha": n.source_sha,
                "avatarIndex": n.avatar, "originalAvatarIndex": n.original_avatar,
                "project": n.project, "baseName": n.base_name,
            });
            entries.insert(key.clone(), values);
        }
        let saved = fs::create_dir_all(&self.paths.app_root)
            .map_err(crate::util::text)
            .and_then(|_| jsn::write(&self.paths.file("profiles.json"), &root));
        if let Err(error) = saved {
            self.host.status(&format!("This app's notes could not be saved: {error}"));
        }
    }
}
