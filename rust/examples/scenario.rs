// The Rust side of the comparison with the C# app, the folder both start from,
// and the comparing itself. See compare/compare.ps1.
//   scenario make <root> <art>        a throwaway Chrome folder
//   scenario run <root> <chrome> <art>
//   scenario compare <one> <other>    what differs, but for times
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use studio::archive::{refresh_safety, Archived, DELETED, PARKED};
use studio::backup::Backup;
use studio::core::{Answer, Ask, Core, Host, Paths};
use studio::data::{full_address, has_restore_session, website_problem, Profile};
use studio::projects::{clean_base, display_name, suggest_tag, Project, BRACKET, COMMA, FORMATS};

struct Yes;
impl Host for Yes {
    fn ask(&self, ask: Ask) -> Receiver<Answer> {
        eprintln!("asked {ask:?}");
        let (to, from) = channel();
        let _ = to.send(Answer::Yes);
        from
    }
    fn status(&self, line: &str) {
        eprintln!("status {line}");
    }
    fn progress(&self, _: Option<(&str, &str, u8)>) -> bool {
        true
    }
    fn changed(&self) {}
}

fn truth(on: bool) -> &'static str {
    if on { "True" } else { "False" }
}

fn p(core: &Core, name: &str) -> Profile {
    core.list_all().into_iter().find(|p| p.name == name).unwrap_or_else(|| panic!("no profile {name}"))
}

fn show(core: &Core, title: &str, index: &[Archived]) {
    println!("== {title}");
    let all = core.list_all();
    for p in &all {
        let photo = p.google_photo.as_ref().map_or("-".into(), |g| g.display().to_string());
        println!("{} | {} | {} | {photo} | {}", p.dir, p.name, p.avatar, core.app_id(p));
    }
    println!("slots {} free {}", core.icon_slots_used(&all), core.writable_slots(&all));
    for a in index {
        let (back, whole) = (truth(a.restored), truth(a.complete));
        println!("kept {} | {} | {} | {} | {back} | {whole} | {}", a.name, a.base_name, a.reason, a.project, a.bytes / 1024);
    }
}

fn run(root: &Path, exe: &str, art: &Path) -> Result<(), String> {
    let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
    let app = root.join("App");
    let user_root = root.join("User Data");
    let paths = Paths { user_root: user_root.clone(), app_root: app.clone(), desktops: vec![root.join("Desktop")] };
    let mut core = Core::open(paths, exe, Box::new(Yes))?;
    macro_rules! show { ($title:expr) => { show(&core, $title, core.kept()) }; }

    println!("running {}", truth(core.main_running()));
    for site in fs::read_to_string(art.join("sites.txt")).unwrap().lines() {
        println!("{site} -> {} | {}", full_address(site), website_problem(site));
    }
    let tagged = Project { id: "x".into(), name: "x".into(), tag: "Cleaning".into(), format: COMMA.into(), created: String::new() };
    for name in fs::read_to_string(art.join("names.txt")).unwrap().lines() {
        let mut line = format!("{name} -> {} | {} | {}", suggest_tag(name), clean_base(None, name), clean_base(Some(&tagged), name));
        FORMATS.iter().for_each(|f| line += &format!(" | {}", display_name("Cleaning", name, f)));
        println!("{line}");
    }
    show!("start");

    let made = core.create_profile("Zoë Test", 26, true)?;
    println!("made {} restore {}", made.dir, truth(has_restore_session(&made.folder())));
    let project = core.create_project("Cleaning app testing", "", "");
    let second = core.create_project("Cleaning app testing", "CX", BRACKET);
    println!("{} {} {}", project.id, project.tag, second.id);
    core.join(&mut p(&core, "Admin"), &project)?;
    core.join(&mut p(&core, "Client"), &project)?;
    core.join(&mut p(&core, "Zoë Test"), &second)?;
    show!("joined");

    let (red, blue) = (art.join("red.png"), art.join("blue.png"));
    for (name, picture) in [("Cleaning, Admin", &red), ("Cleaning, Client", &red), ("Worker", &blue), ("Person 1", &blue)] {
        let everyone = core.list_all();
        core.apply_picture(&mut p(&core, name), picture, &everyone)?;
    }
    show!("pictures");
    core.prevent_badges();
    for name in ["Worker", "Person 1"] {
        let everyone = core.list_all();
        println!("{}", core.restore_picture(&mut p(&core, name), &everyone)?);
    }
    core.rename(&mut p(&core, "Worker"), "Worker Two")?;
    core.leave(&mut p(&core, "Zoë Test (CX)"))?;
    show!("restored");

    let key = p(&core, "Worker Two").key();
    core.note_mut(&key).website = "https://example.com/a b".into();
    core.save_notes();
    let everyone: Vec<_> = core.list_all().into_iter().map(|p| (p.clone(), core.note(&p.key()))).collect();
    refresh_safety(&core.safety_root(), &Default::default(), &everyone);
    let parked = core.park(&p(&core, "Cleaning, Client"), PARKED, &project.id)?;
    core.park(&p(&core, "Zoë Test"), DELETED, "")?;
    show!("parked");
    println!("{}", core.reopen(Some(&project), &[parked.id], None).join(" / "));
    show!("reopened");
    println!("retired {}", core.retire_restored(&core.list_all()));

    let gone = p(&core, "Worker Two");
    core.forget_profile(&gone)?;
    fs::remove_dir_all(gone.folder()).unwrap();
    for a in core.collect_chrome_deletions(&core.list_all()) {
        println!("rescued {} {}", a.name, a.website);
    }
    show!("rescued");

    core.park(&p(&core, "Cleaning, Admin"), PARKED, &project.id)?;
    let mut backup = core.backup_of_this_pc();
    backup.items.retain(|i| !i.deleted); // the C# app leaves these out
    let file = root.join("one.cpsbackup");
    println!("missed {}", core.save_backup(&mut backup, &file)?.len());
    for path in [file.clone(), art.join("other.cpsbackup")] {
        if !path.exists() {
            continue;
        }
        let read = Backup::read(&path)?;
        for i in &read.items {
            println!(
                "item {} | {} | {} | {} | {} | {} | {} | {}",
                i.name, i.base_name, i.website, i.project, truth(i.parked), i.original_avatar, i.bytes, i.extensions.join(",")
            );
        }
        let unpacked = core.unpack_backup(&read, &read.items)?;
        println!("{}", core.put_back(&read, &read.items, unpacked).0.join(" / "));
        show!("put back");
        if path == file {
            fs::copy(&file, root.join("made.cpsbackup")).unwrap();
        }
    }

    core.queue_set("Default", Some("Queued name"), 30);
    core.queue_remove("Profile 1");
    core.link_archive("Profile 1", "some-id");
    fs::create_dir_all(user_root.join("Profile 2000")).unwrap();
    core.queue_add("Profile 2000", "Added", 31);
    fs::copy(app.join("chrome-pending.json"), app.join("queue-seen.json")).unwrap();
    show!("queued");
    println!("applied {}", truth(core.apply_queue()?));
    show!("applied");
    core.prevent_badges();
    println!("reapplied {}", core.reapply_pictures());
    core.keep_all(&core.list_all());
    println!("repaired {}", core.repair_names());
    show!("end");
    Ok(())
}

// ------------------------------------------------------------- the fixture --
fn put(path: PathBuf, content: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn make(root: &Path, art: &Path) {
    let user = root.join("User Data");
    let people = [("Default", "Person 1", 26), ("Profile 1", "Admin", 27), ("Profile 2", "Client", 40), ("Profile 7", "Worker", 33)];
    let mut cache = serde_json::Map::new();
    for (dir, name, slot) in people {
        let icon = format!("chrome://theme/IDR_PROFILE_AVATAR_{slot}");
        cache.insert(dir.into(), json!({"name": name, "avatar_icon": icon, "shortcut_name": name, "big": 13312345678901234567u64, "ratio": 1.50, "active_time": 1766500000.123456}));
        let folder = user.join(dir);
        let prefs = json!({"profile": {"name": name, "avatar_index": slot, "exit_type": "Crashed"}, "text": "é \u{2028} <a> & 'b' \u{1F600}", "n": [1, 2.5, null, true]});
        put(folder.join("Preferences"), prefs.to_string());
        put(folder.join("Secure Preferences"), json!({"protection": {"macs": {"session": {"restore_on_startup_encrypted_hash": "x"}, "homepage": "AB"}}, "extensions": {}}).to_string());
        put(folder.join("History"), format!("history of {name}").repeat(3000));
        put(folder.join("Login Data"), format!("logins of {name}"));
        put(folder.join("Sessions").join("Session_1"), "tabs");
        put(folder.join("Sessions_Encrypted").join("Session_1"), "locked tabs");
        put(folder.join("Network").join("Cookies"), "cookies");
        put(folder.join("Cache").join("junk"), "junk");
        put(folder.join("Extensions").join("cfhdojbkjhnklbpkdaibdccddilifddb").join("1.0").join("big.js"), "x".repeat(700_000));
        put(folder.join("Extensions").join("ghbmnnjooekpmoecnnnilnnbdlolhkhi").join("1").join("m.json"), "{}");
        put(folder.join("Google Profile.ico"), "chrome's own icon");
    }
    cache["Profile 7"]["gaia_picture_file_name"] = json!("Google Profile Picture.png");
    cache["Profile 7"]["gaia_id"] = json!("1");
    cache["Profile 7"]["use_gaia_picture"] = json!(true);
    put(user.join("Profile 7").join("Google Profile Picture.png"), "photo");
    let state = json!({
        "os_crypt": {"encrypted_key": "KEY", "app_bound_encrypted_key": "BOUND"},
        "profile": {"info_cache": cache, "last_used": "Profile 1", "last_active_profiles": ["Profile 1", "Default"], "profiles_order": ["Default", "Profile 1", "Profile 2", "Profile 7"]},
        "profiles": {"profile_basenames_deleted": ["Profile 1200", "Profile 2"]},
    });
    put(user.join("Local State"), state.to_string());
    put(user.join("Avatars").join("avatar_origami_cat.png"), "chrome's cat");
    fs::create_dir_all(root.join("Desktop")).unwrap();

    fs::create_dir_all(art).unwrap();
    let paint = |name: &str, colour: [u8; 3]| {
        let shade = |x: u32, y: u32| image::Rgba([colour[0], (x / 2) as u8, colour[2], if x + y < 60 { 0 } else { 255 }]);
        image::RgbaImage::from_fn(400, 300, shade).save(art.join(name)).unwrap();
    };
    paint("red.png", [220, 0, 30]);
    paint("blue.png", [20, 0, 220]);
    let sites = ["example.com", "  https://a.b/c d ", "localhost:3000/x", "127.0.0.1", "http://intranet", "nonsense", "a..b", "ftp://x.y", "\"evil\" --flag.com", "[::1]", "about:blank", "", "sub.example.co.uk/path?q=1#x", "mailto:x@y.z", "http://", "exa mple.com"];
    put(art.join("sites.txt"), sites.join("\n"));
    let names = ["Admin", "Cleaning, Admin", "Admin (Cleaning) (Cleaning)", "CLEANING - Boss", "p:c:\\users\\x\\user data|profile 2Admin", "Cleaning, p:c:\\a p:d:\\b|default|profile 12 Tail", "élan vital", "averyveryverylongfirstword second", "Cleaning, ", "  spaced  out "];
    put(art.join("names.txt"), names.join("\n"));
}

// ----------------------------------------------------------- the comparing --
fn plain(text: &str) -> String {
    let time = regex::Regex::new(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d|\d{8}-\d{6}(-\d{3})?").unwrap();
    time.replace_all(text, "TIME").into_owned()
}

fn even(value: &mut Value, key: &str) {
    match value {
        Value::Object(map) => {
            map.sort_keys();
            for (key, inner) in map.iter_mut() {
                even(inner, key);
            }
        }
        Value::Array(list) => {
            if key == "handled" {
                list.sort_by_key(|v| v.to_string());
            }
            list.iter_mut().for_each(|v| even(v, ""));
        }
        // The slot image's own hash: the two draw it a hair apart.
        Value::String(text) if key == "sha" => *text = (!text.is_empty()).to_string(),
        // Kilobytes on disk: the two pack pictures a little differently.
        Value::Number(_) if key == "kb" => *value = Value::Null,
        Value::Number(n) => *value = json!(n.as_f64()),
        _ => {}
    }
}

// Every place where two lists part ways.
fn gap_in(a: &Value, b: &Value, at: String, into: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for key in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                gap_in(x.get(key).unwrap_or(&Value::Null), y.get(key).unwrap_or(&Value::Null), format!("{at}/{key}"), into);
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            x.iter().zip(y).enumerate().for_each(|(i, (p, q))| gap_in(p, q, format!("{at}/{i}"), into));
        }
        _ if a != b => into.push(format!("{at}: {a} / {b}")),
        _ => {}
    }
}

fn gather(folder: &Path, at: &str, into: &mut BTreeMap<String, Vec<u8>>) {
    for entry in fs::read_dir(folder).unwrap().flatten() {
        let name = format!("{at}/{}", plain(&entry.file_name().to_string_lossy()));
        if entry.path().is_dir() {
            into.insert(format!("{name}/"), Vec::new());
            gather(&entry.path(), &name, into);
        } else if name.ends_with(".cpsbackup") {
            let mut zip = zip::ZipArchive::new(fs::File::open(entry.path()).unwrap()).unwrap();
            for i in 0..zip.len() {
                let mut part = zip.by_index(i).unwrap();
                let mut content = Vec::new();
                std::io::Read::read_to_end(&mut part, &mut content).unwrap();
                into.insert(format!("{name}!{}", part.name().unwrap()), content);
            }
        } else {
            into.insert(name, fs::read(entry.path()).unwrap());
        }
    }
}

fn compare(one: &Path, other: &Path) -> usize {
    let (mut a, mut b) = (BTreeMap::new(), BTreeMap::new());
    gather(one, "", &mut a);
    gather(other, "", &mut b);
    let mut wrong = 0;
    let mut say = |line: String| {
        println!("{line}");
        wrong += 1;
    };
    a.keys().filter(|k| !b.contains_key(*k)).for_each(|k| say(format!("only in the first: {k}")));
    b.keys().filter(|k| !a.contains_key(*k)).for_each(|k| say(format!("only in the second: {k}")));
    let mut same = 0;
    for (name, x) in &a {
        let Some(y) = b.get(name) else { continue };
        let json = |v: &[u8]| serde_json::from_slice::<Value>(v).ok().filter(Value::is_object);
        let art = |v: &[u8]| image::load_from_memory(v).ok().map(|i| i.to_rgba8());
        if x == y {
            same += 1;
        } else if let (Some(mut p), Some(mut q)) = (json(x), json(y)) {
            even(&mut p, "");
            even(&mut q, "");
            let (p, q) = (plain(&p.to_string()), plain(&q.to_string()));
            if p == q {
                same += 1;
            } else {
                let (p, q): (Value, Value) = (serde_json::from_str(&p).unwrap(), serde_json::from_str(&q).unwrap());
                let mut gaps = Vec::new();
                gap_in(&p, &q, String::new(), &mut gaps);
                say(format!("{name}\n   {}", gaps.join("\n   ")));
            }
        } else if let (Some(p), Some(q)) = (art(x), art(y)) {
            let gap: u64 = p.iter().zip(q.iter()).map(|(m, n)| m.abs_diff(*n) as u64).sum();
            let mean = gap as f64 / p.len() as f64;
            if p.dimensions() == q.dimensions() && mean < 1.0 {
                same += 1;
            } else {
                say(format!("{name}: pictures {:?} {:?}, {mean:.2} apart", p.dimensions(), q.dimensions()));
            }
        } else if plain(&String::from_utf8_lossy(x)).replace('\r', "") == plain(&String::from_utf8_lossy(y)).replace('\r', "") {
            same += 1;
        } else {
            say(format!("{name}: {} and {} bytes differ", x.len(), y.len()));
        }
    }
    println!("{same} the same, {wrong} different");
    wrong
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = |i: usize| PathBuf::from(&args[i]);
    match args[0].as_str() {
        "make" => make(&path(1), &path(2)),
        "run" => run(&path(1), &args[2], &path(3)).unwrap(),
        _ => std::process::exit(compare(&path(1), &path(2)).min(1) as i32),
    }
}
