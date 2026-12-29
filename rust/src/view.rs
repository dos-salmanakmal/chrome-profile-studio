// Everything the window shows, read in one go on the worker thread.
use crate::archive::Archived;
use crate::avatar;
use crate::core::Core;
use crate::data::Profile;
use crate::projects::base_or_name;
use crate::util::*;
use image::RgbaImage;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

pub const THUMB: u32 = 64;

// A round picture, or the first letter of the name when there is none.
#[derive(Clone)]
pub enum Thumb {
    Letter(String),
    Art(Arc<RgbaImage>),
}

pub type ThumbCache = HashMap<PathBuf, (SystemTime, Arc<RgbaImage>)>;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Picture {
    None,
    On,
    // Remembered here, while Chrome has the profile on a stock avatar because
    // no slot was free.
    Waiting,
}

#[derive(Clone)]
pub struct Row {
    pub key: String,
    pub name: String,
    pub site: String,
    pub project: Option<usize>,
    pub picture: Picture,
    pub about: String,
    pub thumb: Thumb,
    pub running: bool,
}

#[derive(Clone)]
pub struct Parked {
    pub id: String,
    pub name: String,
    pub about: String,
    pub thumb: Thumb,
}

#[derive(Clone)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub tag: String,
    pub example: String,
    pub members: Vec<usize>,
    pub parked: Vec<Parked>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kept {
    Everything,
    Essentials,
    BackInChrome,
    NowMissing,
}

#[derive(Clone)]
pub struct Gone {
    pub id: String,
    pub name: String,
    pub when: String,
    pub size: String,
    pub kept: Kept,
    pub thumb: Thumb,
}

#[derive(Clone)]
pub struct Slot {
    pub slot: i32,
    pub wearers: String,
    pub thumb: Thumb,
}

#[derive(Clone, Default)]
pub struct View {
    pub ready: bool,
    pub profiles: Vec<Row>,
    pub projects: Vec<Group>,
    pub parked: Vec<Parked>,
    pub deleted: Vec<Gone>,
    pub slots: Vec<Slot>,
    pub slots_used: usize,
    pub slots_free: usize,
    pub kept_total: String,
}

fn round(path: &Path) -> Option<RgbaImage> {
    let mut art = crate::icons::load_square(path, THUMB).ok()?;
    let middle = THUMB as f32 / 2.0;
    for (x, y, pixel) in art.enumerate_pixels_mut() {
        let far = (x as f32 + 0.5 - middle).hypot(y as f32 + 0.5 - middle);
        pixel[3] = (pixel[3] as f32 * (middle - far).clamp(0.0, 1.0)) as u8;
    }
    Some(art)
}

impl Core {
    pub fn view(&mut self) -> View {
        let everyone = self.list_all();
        let open: Vec<String> = crate::wins::chrome_windows().into_iter().filter_map(crate::wins::app_id_of).collect();
        let projects = self.all_projects().to_vec();
        let mut view = View { ready: true, ..View::default() };
        for profile in &everyone {
            let note = self.note(&profile.key());
            view.profiles.push(Row {
                key: profile.key(),
                name: profile.name.clone(),
                site: note.website.clone(),
                project: projects.iter().position(|p| p.id.eq_ignore_ascii_case(&note.project)),
                picture: match note.has_picture() {
                    false => Picture::None,
                    true if avatar::is_picture(profile.avatar) => Picture::On,
                    true => Picture::Waiting,
                },
                about: format!("{}  -  {}", profile.folder().display(), avatar::label(profile.avatar)),
                thumb: self.thumb_of(profile),
                running: open.contains(&self.app_id(profile)),
            });
        }
        for (i, project) in projects.iter().enumerate() {
            view.projects.push(Group {
                id: project.id.clone(),
                name: project.name.clone(),
                tag: project.tag.clone(),
                example: project.name_of("Admin"),
                members: (0..view.profiles.len()).filter(|at| view.profiles[*at].project == Some(i)).collect(),
                parked: self.parked_rows(&project.id),
            });
        }
        view.parked = self.parked_rows("");
        for entry in self.deleted() {
            // Back in Chrome, so not deleted; its copy is cleared on the next
            // look. Only a restore Chrome dropped shows here.
            if self.restored_is_live(&entry, &everyone) {
                continue;
            }
            let back = !entry.restored_as.is_empty() && self.looks_live(&entry.restored_as, &entry.base_name, &everyone);
            view.deleted.push(Gone {
                id: entry.id.clone(),
                name: entry.name.clone(),
                when: friendly_time(&entry.when),
                size: humanise(entry.bytes),
                kept: match (entry.restored, back, entry.complete) {
                    (true, true, _) => Kept::BackInChrome,
                    (true, false, _) => Kept::NowMissing,
                    (false, _, true) => Kept::Everything,
                    (false, _, false) => Kept::Essentials,
                },
                thumb: self.thumb_kept(&entry),
            });
        }
        if !everyone.is_empty() {
            for (slot, wearers) in self.slot_map(&everyone) {
                let names: Vec<String> =
                    wearers.iter().filter(|p| self.note(&p.key()).has_picture()).map(|p| p.name.clone()).collect();
                if !names.is_empty() {
                    let art = self.slot_image(slot).and_then(|path| self.art(&path));
                    let thumb = art.map(Thumb::Art).unwrap_or(Thumb::Letter("?".into()));
                    view.slots.push(Slot { slot, wearers: names.join(", "), thumb });
                }
            }
            view.slots_free = self.writable_slots(&everyone);
            view.slots_used = avatar::COUNT - view.slots_free;
        }
        view.kept_total = humanise(self.archive_bytes());
        view
    }

    fn parked_rows(&mut self, project: &str) -> Vec<Parked> {
        self.parked_in(project)
            .iter()
            .map(|entry| Parked {
                id: entry.id.clone(),
                name: entry.name.clone(),
                about: if entry.complete { humanise(entry.bytes) } else { "tabs and logins only".into() },
                thumb: self.thumb_kept(entry),
            })
            .collect()
    }

    fn art(&mut self, path: &Path) -> Option<Arc<RgbaImage>> {
        let at = modified(path)?;
        if let Some((seen, art)) = self.thumbs.get(path).filter(|(seen, _)| *seen == at) {
            let _ = seen;
            return Some(art.clone());
        }
        let art = Arc::new(round(path)?);
        self.thumbs.insert(path.to_path_buf(), (at, art.clone()));
        Some(art)
    }

    fn thumb_of(&mut self, profile: &Profile) -> Thumb {
        let photo = profile.google_photo.clone().and_then(|path| self.art(&path));
        let art = photo.or_else(|| self.slot_image(profile.avatar).and_then(|path| self.art(&path)));
        // The plain name: every member of a project starts with the same tag.
        art.map(Thumb::Art).unwrap_or_else(|| letter(&self.base_name(profile)))
    }

    fn thumb_kept(&mut self, entry: &Archived) -> Thumb {
        let art = self.locate(&entry.picture, &entry.source_sha).and_then(|path| self.art(&path));
        art.map(Thumb::Art).unwrap_or_else(|| letter(base_or_name(&entry.base_name, &entry.name)))
    }
}

fn letter(name: &str) -> Thumb {
    Thumb::Letter(name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or("?".into()))
}
