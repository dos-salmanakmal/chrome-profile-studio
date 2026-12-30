// Everything on one made-up PC goes into one file, and that file alone brings
// it back on a PC where neither Chrome nor this app was ever used.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use studio::archive::{DELETED, PARKED};
use studio::core::{Answer, Ask, Core, Host, Paths};
use studio::projects::BRACKET;
use studio::settings::Settings;

// Presses the main button of every pop-up, changing nothing in it.
struct JustOk {
    file: PathBuf,
    told: Arc<Mutex<Vec<String>>>,
}

impl Host for JustOk {
    fn ask(&self, ask: Ask) -> Receiver<Answer> {
        let answer = match ask {
            Ask::ChooseProfiles { groups, extra, .. } => Answer::Picked {
                items: groups.iter().filter(|g| g.on).flat_map(|g| g.rows.iter().map(|r| r.item)).collect(),
                extra: extra == studio::core::Extra::Settings(true),
            },
            Ask::SaveBackup { .. } | Ask::OpenBackup => Answer::Path(self.file.clone()),
            other => {
                self.told.lock().unwrap().push(format!("{other:?}"));
                Answer::No
            }
        };
        let (to, from) = channel();
        to.send(answer).unwrap();
        from
    }
    fn status(&self, _: &str) {}
    fn progress(&self, _: Option<(&str, &str, u8)>) -> bool {
        true
    }
    fn changed(&self) {}
}

fn pc(root: &Path, file: &Path) -> (Core, Arc<Mutex<Vec<String>>>) {
    fs::create_dir_all(root.join("Desktop")).unwrap();
    let paths = Paths { user_root: root.join("User Data"), app_root: root.join("App"), desktops: vec![root.join("Desktop")] };
    let told = Arc::new(Mutex::new(Vec::new()));
    let host = JustOk { file: file.into(), told: told.clone() };
    // There, but not a program: the app does try to start it.
    let chrome = root.join("chrome.exe");
    fs::write(&chrome, "").unwrap();
    (Core::open(paths, &chrome.to_string_lossy(), Box::new(host)).unwrap(), told)
}

// Each profile with its project and what is in it.
fn all(core: &Core) -> Vec<String> {
    let project = |id: &str| core.project(id).map_or("-".into(), |p| format!("{}/{}/{}", p.name, p.tag, p.format));
    let read = |folder: PathBuf| fs::read_to_string(folder.join("Bookmarks")).unwrap();
    let mut all: Vec<String> = core
        .list_all()
        .iter()
        .map(|p| {
            let note = core.note(&p.key());
            format!("open {} | {} | {} | {}", p.name, project(&note.project), note.website, read(p.folder()))
        })
        .collect();
    all.extend(core.kept().iter().filter(|e| e.reason == PARKED || e.reason == DELETED).map(|e| {
        format!("{} {} | {} | {}", e.reason, e.name, project(&e.project), read(core.archived_folder(&e.id)))
    }));
    all.sort();
    all
}

#[test]
fn one_file_brings_everything_to_a_new_pc() {
    let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
    let root = std::env::temp_dir().join(format!("cps-pc-{}", studio::util::unique()));
    let file = root.join("all.cpsbackup");
    let (mut old, _) = pc(&root.join("old"), &file);
    let first = old.create_project("Cleaning", "Cl", "");
    let twin = old.create_project("Cleaning", "CX", BRACKET);
    let empty = old.create_project("Nothing yet", "", "");
    for (name, project) in [("Admin", Some(&first)), ("Client", Some(&twin)), ("Away", Some(&twin)), ("Alone", None), ("Gone", None)] {
        let mut made = old.create_profile(name, 26, true).unwrap();
        fs::write(made.folder().join("Bookmarks"), format!("bookmarks of {name}")).unwrap();
        old.note_mut(&made.key()).website = format!("https://{name}.example.com");
        if let Some(project) = project {
            old.join(&mut made, project).unwrap();
        }
    }
    old.save_notes();
    let find = |core: &Core, part: &str| core.list_all().into_iter().find(|p| p.name.contains(part)).unwrap();
    old.park(&find(&old, "Away"), PARKED, &twin.id).unwrap();
    old.park(&find(&old, "Gone"), DELETED, "").unwrap();
    old.make_project_shortcut(&first.id, "#7C8CF8").unwrap();
    let mut settings = Settings::load(&root.join("old/App/settings.ini"));
    (settings.shortcuts, settings.store_url) = (false, "https://chromewebstore.google.com/detail/x".into());
    settings.save(&root.join("old/App/settings.ini")).unwrap();
    let before = all(&old);
    let said = old.backup_profiles().unwrap();
    assert!(said.starts_with("4 profiles and 3 projects backed up"), "{said}");

    let (mut new, told) = pc(&root.join("new"), &file);
    let mut carried = None;
    let said = new.restore_backup(|settings| carried = Some(settings)).unwrap();
    assert!(said.starts_with("4 profiles and 3 projects restored."), "{said}");
    // The Deleted page is there to tick, but not brought back unasked.
    let wanted: Vec<String> = before.iter().filter(|line| !line.starts_with(DELETED)).cloned().collect();
    assert_eq!(all(&new), wanted);
    let named = |core: &Core| core.all_projects().iter().map(|p| (p.name.clone(), p.tag.clone(), p.format.clone())).collect::<Vec<_>>();
    assert_eq!(named(&new), named(&old));
    assert!(new.project(&empty.id).is_some());
    assert!(root.join("new/Desktop/Cleaning.lnk").is_file() && !root.join("new/Desktop/Nothing yet.lnk").exists());
    let mut here = Settings::load(&root.join("new/App/settings.ini"));
    here.take_over(&carried.unwrap());
    assert!(!here.shortcuts && here.store_url == settings.store_url);
    assert!(told.lock().unwrap().is_empty(), "{told:?}");
    drop(new);
    assert_eq!(all(&pc(&root.join("new"), &file).0), wanted); // and it is all still there next time

    // Ticked, a deleted profile goes back to the Deleted page.
    let backup = studio::backup::Backup::read(&file).unwrap();
    assert!(backup.items.iter().all(|i| !i.deleted));
    let mut whole = old.backup_of_this_pc();
    old.save_backup(&mut whole, &file).unwrap();
    let (mut third, _) = pc(&root.join("third"), &file);
    let backup = studio::backup::Backup::read(&file).unwrap();
    let made = third.unpack_backup(&backup, &backup.items).unwrap();
    third.put_back(&backup, &backup.items, made);
    assert_eq!(all(&third), before);

    // Again on the PC it came from: the same projects, no doubles of them.
    old.restore_backup(|_| panic!("its own settings stay")).unwrap();
    assert_eq!(old.all_projects().len(), 3);
    fs::remove_dir_all(&root).unwrap();
}
