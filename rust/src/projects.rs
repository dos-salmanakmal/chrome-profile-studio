// A project: a named set of profiles that open, close and park together.
use crate::archive::Archived;
use crate::core::Core;
use crate::data::Profile;
use crate::jsn::{self, Obj};
use crate::util::*;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::sync::OnceLock;

pub const COMMA: &str = "tag-comma"; // Cleaning, Admin
pub const DASH: &str = "tag-dash"; // Cleaning - Admin
pub const BRACKET: &str = "name-bracket"; // Admin (Cleaning)
pub const PLAIN: &str = "plain"; // Admin
pub const FORMATS: [&str; 4] = [COMMA, DASH, BRACKET, PLAIN];

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub tag: String,
    pub created: String,
    pub format: String, // how its profiles are named in Chrome
}

impl Project {
    pub fn name_of(&self, base: &str) -> String {
        display_name(&self.tag, base, &self.format)
    }
}

pub fn format_label(format: &str) -> &'static str {
    match format {
        DASH => "Cleaning - Admin",
        BRACKET => "Admin (Cleaning)",
        PLAIN => "Admin   (no tag)",
        _ => "Cleaning, Admin",
    }
}

pub fn display_name(tag: &str, base: &str, format: &str) -> String {
    match format {
        _ if tag.is_empty() => base.to_string(),
        PLAIN => base.to_string(),
        DASH => format!("{tag} - {base}"),
        BRACKET => format!("{base} ({tag})"),
        _ => format!("{tag}, {base}"),
    }
}

pub fn base_or_name<'a>(base: &'a str, name: &'a str) -> &'a str {
    if base.is_empty() { name } else { base }
}

pub fn name_in(project: Option<&Project>, base: &str) -> String {
    project.map_or_else(|| base.to_string(), |p| p.name_of(base))
}

// Long names are cut off in Chrome's panel, so the tag is the first word.
pub fn suggest_tag(name: &str) -> String {
    let first = prefix_chars(name.split_whitespace().next().unwrap_or(""), 14);
    let mut letters = first.chars();
    letters.next().map(|c| c.to_uppercase().collect::<String>() + letters.as_str()).unwrap_or_default()
}

fn strip_start<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let head = text.get(..start.len())?;
    same_text(head, start).then(|| text[start.len()..].trim())
}

fn strip_end<'a>(text: &'a str, end: &str) -> Option<&'a str> {
    let at = text.len().checked_sub(end.len())?;
    same_text(text.get(at..)?, end).then(|| text[..at].trim())
}

// The plain name inside a shown one: "Admin (Cleaning) (Cleaning)" is "Admin".
// Also takes out drag text an earlier version could leave in a name.
pub fn clean_base(project: Option<&Project>, name: &str) -> String {
    static DRAGGED: OnceLock<Regex> = OnceLock::new();
    // One "p:c:\...|profile 2" with no other inside it; nested ones go round
    // by round. The original pattern looks ahead, which this engine does not
    // do, so the last start before each end is found by hand.
    let start = DRAGGED.get_or_init(|| Regex::new(r"(?i)p:[a-z]:\\").expect("a fixed pattern"));
    static ENDING: OnceLock<Regex> = OnceLock::new();
    let ending = ENDING.get_or_init(|| Regex::new(r"(?i)^[^|]*\|(?:default|profile [0-9]+)").expect("a fixed pattern"));

    let mut now = name.to_string();
    'again: loop {
        let starts: Vec<usize> = start.find_iter(&now).map(|m| m.start()).collect();
        for (i, from) in starts.iter().enumerate() {
            let Some(found) = ending.find(&now[*from..]) else { continue };
            let end = from + found.end();
            if starts.get(i + 1).is_some_and(|next| *next < end) {
                continue;
            }
            now.replace_range(*from..end, "");
            continue 'again;
        }
        break;
    }
    now = now.trim().to_string();
    if let Some(p) = project.filter(|p| !p.tag.is_empty() && p.format != PLAIN) {
        let (end, comma, dash) = (format!(" ({})", p.tag), format!("{}, ", p.tag), format!("{} - ", p.tag));
        loop {
            let before = now.clone();
            if let Some(rest) = strip_end(&now, &end) {
                now = rest.to_string();
            }
            for lead in [&comma, &dash] {
                if let Some(rest) = strip_start(&now, lead) {
                    now = rest.to_string();
                }
            }
            if now == before {
                break;
            }
        }
    }
    if now.is_empty() {
        name.to_string()
    } else {
        now
    }
}

pub fn load(root: &Obj) -> Vec<Project> {
    jsn::rows(root, "projects")
        .map(|v| Project {
            id: jsn::str_or(v, "id", ""),
            name: jsn::str_or(v, "name", ""),
            tag: jsn::str_or(v, "tag", ""),
            created: jsn::str_or(v, "created", ""),
            format: jsn::text_at(v, "format").filter(|f| !f.is_empty()).unwrap_or_else(|| COMMA.into()),
        })
        .filter(|p| !p.id.is_empty())
        .collect()
}

// Small letters and digits, anything else one dash.
pub fn slug(name: &str, lower: bool) -> String {
    let mut safe = String::new();
    for c in name.chars() {
        if c.is_alphanumeric() {
            if lower {
                safe.extend(c.to_lowercase());
            } else {
                safe.push(c);
            }
        } else if !safe.is_empty() && !safe.ends_with('-') {
            safe.push('-');
        }
    }
    safe.trim_matches('-').to_string()
}

// What bringing profiles back would cost, worked out before anything happens.
#[derive(Default, Debug)]
pub struct ReopenPlan {
    pub icons_needed: usize,
    pub slots_free: usize,
    pub without_picture: Vec<String>,
}

impl ReopenPlan {
    pub fn short(&self) -> bool {
        self.icons_needed > self.slots_free
    }
}

impl Core {
    pub fn all_projects(&self) -> &[Project] {
        &self.projects
    }

    pub fn save_projects(&self) {
        let items: Vec<Value> = self
            .projects
            .iter()
            .map(|p| json!({"id": p.id, "name": p.name, "tag": p.tag, "created": p.created, "format": p.format}))
            .collect();
        let mut root = Obj::new();
        root.insert("projects".into(), Value::Array(items));
        let saved = fs::create_dir_all(&self.paths.app_root)
            .map_err(text)
            .and_then(|_| jsn::write(&self.paths.file("projects.json"), &root));
        if let Err(error) = saved {
            self.host.status(&format!("The project list could not be saved: {error}"));
        }
    }

    pub fn project(&self, id: &str) -> Option<Project> {
        self.projects.iter().find(|p| !id.is_empty() && p.id.eq_ignore_ascii_case(id)).cloned()
    }

    pub fn create_project(&mut self, name: &str, tag: &str, format: &str) -> Project {
        let stem = Some(slug(name, true)).filter(|s| !s.is_empty()).unwrap_or_else(|| "project".into());
        let mut id = stem.clone();
        let mut suffix = 2;
        while self.project(&id).is_some() {
            id = format!("{stem}-{suffix}");
            suffix += 1;
        }
        let project = Project {
            id,
            name: name.into(),
            tag: if tag.is_empty() { suggest_tag(name) } else { tag.into() },
            created: now_sortable(),
            format: if format.is_empty() { COMMA.into() } else { format.into() },
        };
        self.projects.push(project.clone());
        self.save_projects();
        project
    }

    pub fn remove_project(&mut self, id: &str) {
        self.projects.retain(|p| p.id != id);
        self.save_projects();
    }

    // Puts right names damaged by earlier versions. A name that is already as
    // it should be is not touched.
    pub fn repair_names(&mut self) -> usize {
        let mut repaired = 0;
        for mut profile in self.list_all() {
            let key = profile.key();
            let project = self.project(&self.note(&key).project);
            let plain = clean_base(project.as_ref(), &profile.name);
            let full = name_in(project.as_ref(), &plain);
            if full != profile.name {
                if self.name_exists(&full) || self.rename(&mut profile, &full).is_err() {
                    continue;
                }
                repaired += 1;
            }
            if project.is_some() && self.note(&key).base_name != plain {
                self.note_mut(&key).base_name = plain;
                self.save_notes();
            }
        }
        repaired
    }

    // -------------------------------------------------------- membership --
    pub fn members(&self, project: &Project, everyone: &[Profile]) -> Vec<Profile> {
        let inside = |p: &&Profile| self.note(&p.key()).project.eq_ignore_ascii_case(&project.id);
        everyone.iter().filter(inside).cloned().collect()
    }

    pub fn base_name(&self, profile: &Profile) -> String {
        Some(self.note(&profile.key()).base_name).filter(|n| !n.is_empty()).unwrap_or_else(|| profile.name.clone())
    }

    pub fn join(&mut self, profile: &mut Profile, project: &Project) -> Res<()> {
        let note = self.note(&profile.key());
        // Outside a project the profile's own name is the true one; a base
        // kept from an earlier project may be out of date.
        let inside = !note.project.is_empty() && !note.base_name.is_empty();
        let base = clean_base(Some(project), if inside { &note.base_name } else { &profile.name });
        let full = project.name_of(&base);
        let own = self.note_mut(&profile.key());
        own.base_name = base;
        own.project = project.id.clone();
        self.save_notes();
        self.rename(profile, &full)
    }

    // Out of a project a profile gets its plain name back.
    pub fn leave(&mut self, profile: &mut Profile) -> Res<()> {
        let project = self.project(&self.note(&profile.key()).project);
        let plain = clean_base(project.as_ref(), &self.base_name(profile));
        let own = self.note_mut(&profile.key());
        own.base_name = plain.clone();
        own.project = String::new();
        self.save_notes();
        if profile.name == plain {
            return Ok(());
        }
        self.rename(profile, &plain)
    }

    // --------------------------------------------------------- reopening --
    pub fn plan(&self, chosen: &[Archived], everyone: &[Profile]) -> ReopenPlan {
        let mut plan = ReopenPlan { slots_free: self.writable_slots(everyone), ..Default::default() };
        // A picture already sitting on a slot costs nothing to use again.
        let on_slots: HashSet<String> = everyone
            .iter()
            .map(|p| self.note(&p.key()))
            .filter(|n| n.has_picture() && !n.source_sha.is_empty())
            .map(|n| n.source_sha.to_uppercase())
            .collect();
        let mut wanted = Vec::new();
        for entry in chosen {
            let Some(picture) = self.locate(&entry.picture, &entry.source_sha) else { continue };
            let known = if entry.source_sha.is_empty() { sha(&picture).unwrap_or_default() } else { entry.source_sha.clone() };
            let known = known.to_uppercase();
            if on_slots.contains(&known) {
                continue;
            }
            if !wanted.contains(&known) {
                wanted.push(known.clone());
            }
            if wanted.iter().position(|w| *w == known).is_some_and(|at| at >= plan.slots_free) {
                plan.without_picture.push(entry.name.clone());
            }
        }
        plan.icons_needed = wanted.len();
        plan
    }

    // Brings profiles back without a window; Open starts them. A running
    // Chrome takes one in when it is first opened. Only one that was picked in
    // Chrome's own menu, which is what into_dir means, opens straight away.
    pub fn reopen(&mut self, project: Option<&Project>, ids: &[String], into_dir: Option<&str>) -> Vec<String> {
        let mut said = Vec::new();
        let mut plain = Vec::new();
        let mut opened = Vec::new();
        let live = self.main_running();
        let exe = self.chrome();
        for id in ids {
            let Some(entry) = self.archived(id).cloned() else { continue };
            let base = base_or_name(&entry.base_name, &entry.name);
            let stem = name_in(project, &clean_base(project, base));
            // Two rows of one name in Chrome's panel cannot be told apart.
            let name = self.free_name(&stem);
            if name != stem {
                said.push(format!("A profile called \"{stem}\" was already open, so this one came back as \"{name}\"."));
            }
            let mut made = match self.bring(&entry, &name, into_dir) {
                Ok(made) => made,
                Err(error) => {
                    said.push(format!("Could not bring back {}: {error}", entry.name));
                    continue;
                }
            };
            if let Some(art) = self.locate(&entry.picture, &entry.source_sha) {
                let everyone = self.list_all();
                if self.apply_picture(&mut made, &art, &everyone).is_err() {
                    plain.push(name.clone());
                    self.remember_picture(&made, &art);
                }
            }
            if entry.had_shortcut && !exe.is_empty() {
                let _ = crate::shell::profile_shortcut(&self.paths.desktops, &exe, &made, "");
            }
            // The copy stays, hidden, until the app next sees the profile in
            // Chrome: see Archived::restored.
            self.keep_after_restore(&entry.id, &name, &made.key());
            opened.push(made);
        }
        if live && into_dir.is_some() {
            for made in &opened {
                self.launch(made);
            }
        }
        match opened.len() {
            0 => {}
            1 => said.push("1 profile is back.".into()),
            n => said.push(format!("{n} profiles are back.")),
        }
        if !plain.is_empty() {
            said.push(format!(
                "No picture slot was free for {} - the picture is remembered and can be put on later.",
                plain.join(", ")
            ));
        }
        said
    }
}
