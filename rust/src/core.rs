// Everything the app knows and does, apart from drawing. One Core lives on one
// worker thread; the window only sends it work and shows what comes back.
use crate::archive::Archived;
use crate::jsn;
use crate::live::{LiveState, Queue};
use crate::projects::Project;
use crate::record::{self, Note};
use crate::taskbar::Taskbar;
use crate::util::*;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_PublicDesktop};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Buttons {
    Ok,
    OkCancel,
    YesNo,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tone {
    Question,
    Info,
    Warning,
}

#[derive(Clone, Debug)]
pub struct PickRow {
    pub name: String,
    pub parked: bool,
    pub item: usize,
}

#[derive(Clone, Debug)]
pub struct PickGroup {
    pub name: String,
    pub rows: Vec<PickRow>,
    pub on: bool, // ticked to begin with
}

// The tick under the list of profiles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Extra {
    None,
    LeaveDocs,      // starts as it was last left
    Settings(bool), // starts as given
}

// What the core may need a person for. The window draws these.
#[derive(Clone, Debug)]
pub enum Ask {
    Message { title: String, body: String, buttons: Buttons, tone: Tone },
    Picture { title: String, start_in: Option<PathBuf> },
    ChooseProject { count: usize, projects: Vec<Project> },
    ProjectName { title: String, editing: Option<Project>, taken: Vec<String> },
    TypeName { name: String, size: String },
    ChooseProfiles { title: String, hint: String, groups: Vec<PickGroup>, ok: String, extra: Extra },
    SaveBackup { file_name: String },
    OpenBackup,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    No,
    Yes,
    Path(PathBuf),
    Project(String),
    NewProject,
    Named { name: String, tag: String, format: String },
    Picked { items: Vec<usize>, extra: bool },
}

// The way out to the window. Tests stand in for it.
pub trait Host: Send {
    fn ask(&self, ask: Ask) -> Receiver<Answer>;
    fn status(&self, line: &str);
    // A step of a long job, true to go on. None when it is over.
    fn progress(&self, step: Option<(&str, &str, u8)>) -> bool;
    fn changed(&self);
}

#[derive(Clone, Debug)]
pub struct Paths {
    pub user_root: PathBuf,   // Chrome's User Data
    pub app_root: PathBuf,    // this app's own folder
    pub desktops: Vec<PathBuf>, // new shortcuts go on the first
}

impl Paths {
    pub fn real() -> Paths {
        let local = local_app_data();
        let desktops = [FOLDERID_Desktop, FOLDERID_PublicDesktop].iter().filter_map(known_folder).collect();
        Paths { user_root: Self::chrome_default(), app_root: local.join("ChromeProfileStudio"), desktops }
    }

    pub fn chrome_default() -> PathBuf {
        local_app_data().join("Google").join("Chrome").join("User Data")
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.app_root.join(name)
    }
}

pub struct Core {
    pub paths: Paths,
    pub host: Box<dyn Host>,
    pub set_aside: Option<PathBuf>,
    pub(crate) chrome_exe: String,
    pub(crate) notes: BTreeMap<String, Note>,
    pub(crate) projects: Vec<Project>,
    pub(crate) index: Vec<Archived>,
    pub(crate) handled: Arc<Mutex<BTreeSet<String>>>,
    pub(crate) queue: Queue,
    pub(crate) live: LiveState,
    pub(crate) taskbar: Taskbar,
    pub(crate) photo_seen: RefCell<HashMap<PathBuf, (SystemTime, bool)>>,
    pub(crate) last_picture_folder: Option<PathBuf>,
    pub(crate) thumbs: crate::view::ThumbCache,
    pub(crate) copier: Option<std::thread::JoinHandle<()>>,
}

impl Core {
    // Every list is read here, once. A list that is only busy makes this fail
    // rather than start empty and be saved that way.
    pub fn open(paths: Paths, chrome_exe: &str, host: Box<dyn Host>) -> Res<Core> {
        let mut aside = None;
        let notes = record::load(&jsn::read_own(&paths.file("profiles.json"), &mut aside)?);
        let projects = crate::projects::load(&jsn::read_own(&paths.file("projects.json"), &mut aside)?);
        let mut handled = BTreeSet::new();
        let index = crate::archive::parse(
            &jsn::read_own(&paths.file("Archive").join("archive.json"), &mut aside)?,
            &mut handled,
        );
        let queue = Queue::load(&jsn::read_own(&paths.file("chrome-pending.json"), &mut aside)?);
        Ok(Core {
            paths,
            host,
            set_aside: aside,
            chrome_exe: chrome_exe.to_string(),
            notes,
            projects,
            index,
            handled: Arc::new(Mutex::new(handled)),
            queue,
            live: LiveState::default(),
            taskbar: Taskbar::default(),
            photo_seen: RefCell::default(),
            last_picture_folder: None,
            thumbs: Default::default(),
            copier: None,
        })
    }

    pub fn set_chrome(&mut self, exe: &str) {
        self.chrome_exe = exe.to_string();
    }

    // The chosen chrome.exe, or the installed one when that is not there.
    pub fn chrome(&self) -> String {
        if Path::new(&self.chrome_exe).is_file() {
            self.chrome_exe.clone()
        } else {
            crate::data::find_chrome()
        }
    }

    pub fn chrome_ready(&mut self) -> bool {
        if Path::new(&self.chrome()).is_file() {
            return true;
        }
        self.tell("Chrome not found", "Chrome was not found. Set the Chrome application in Settings first.", Tone::Warning);
        false
    }

    // Waits for the answer. The taskbar pictures are looked after meanwhile;
    // nothing else happens behind a question.
    pub fn ask(&mut self, ask: Ask) -> Answer {
        let answer = self.host.ask(ask);
        loop {
            match answer.recv_timeout(Duration::from_millis(200)) {
                Ok(given) => return given,
                Err(RecvTimeoutError::Disconnected) => return Answer::No,
                Err(RecvTimeoutError::Timeout) => self.taskbar_tick(),
            }
        }
    }

    pub fn confirm(&mut self, title: &str, body: &str, buttons: Buttons, tone: Tone) -> bool {
        self.ask(Ask::Message { title: title.into(), body: body.into(), buttons, tone }) == Answer::Yes
    }

    pub fn tell(&mut self, title: &str, body: &str, tone: Tone) {
        self.confirm(title, body, Buttons::Ok, tone);
    }
}
