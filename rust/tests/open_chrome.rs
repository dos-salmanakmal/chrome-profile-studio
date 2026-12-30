// Renaming a profile that is open, with the real Chrome on a made-up folder.
// Does nothing where Chrome is not installed.
use std::fs;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
use studio::core::{Answer, Ask, Core, Host, Paths};
use studio::data::Profile;

struct Yes;

impl Host for Yes {
    fn ask(&self, ask: Ask) -> Receiver<Answer> {
        println!("asked: {ask:?}");
        let (to, from) = channel();
        to.send(Answer::Yes).unwrap();
        from
    }
    fn status(&self, line: &str) {
        println!("status: {line}");
    }
    fn progress(&self, _: Option<(&str, &str, u8)>) -> bool {
        true
    }
    fn changed(&self) {}
}

fn wait(what: &str, core: &mut Core, done: impl Fn(&Core) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done(core) {
        assert!(Instant::now() < deadline, "never: {what}");
        core.rest(200);
        core.recheck();
    }
}

#[test]
fn an_open_profile_is_renamed_quickly() {
    let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
    let chrome = r"C:\Program Files\Google\Chrome\Application\chrome.exe";
    if !std::path::Path::new(chrome).is_file() {
        return;
    }
    // TEMP can be a short name (L03DEV~1), which Chrome does not go by.
    let root = std::path::Path::new(&std::env::var("LOCALAPPDATA").unwrap()).join("Temp").join(format!("cpsopen{}", std::process::id()));
    // Chrome's windows go by this folder's name. A name of its own keeps the
    // windows of the Chrome in use on this PC out of it. Short: Chrome cuts long ones.
    let paths = Paths { user_root: root.join(root.file_name().unwrap()), app_root: root.join("App"), desktops: vec![root.join("Desktop")] };
    fs::create_dir_all(paths.user_root.join("Default")).unwrap();
    fs::create_dir_all(root.join("Desktop")).unwrap();
    let mut core = Core::open(paths.clone(), chrome, Box::new(Yes)).unwrap();
    let main = Profile::at(&paths.user_root, "Default");
    core.launch(&main);
    let open = |core: &Core, name: &str| {
        core.list_all().iter().find(|p| p.name == name).is_some_and(|p| !core.windows_of_profile(p).is_empty())
    };
    wait("Chrome opens", &mut core, |c| !c.windows_of_profile(&main).is_empty() && c.list_all().len() == 1);
    let ours = |core: &Core| {
        core.recheck();
        let mine = studio::wins::windows_of(&core.main_pids());
        assert!(core.list_all().iter().flat_map(|p| core.windows_of_profile(p)).all(|w| mine.contains(&w)), "not ours to close");
    };
    ours(&core);
    // As many files as a main profile that has been used for a while.
    for i in 0..250 {
        let folder = main.folder().join(format!("Many/{i}"));
        fs::create_dir_all(&folder).unwrap();
        (0..100).for_each(|j| fs::write(folder.join(format!("{j}.js")), "x").unwrap());
    }

    // The only profile open: it keeps its folder and Chrome starts again.
    let began = Instant::now();
    let said = core.rename_profile(&main.key(), "Mine").unwrap();
    println!("alone: {:?} {said}", began.elapsed());
    assert!(said.starts_with("Renamed to \"Mine\"."), "{said}");
    assert!(began.elapsed() < Duration::from_secs(15));
    assert!(main.folder().is_dir());
    wait("it reopens", &mut core, |c| open(c, "Mine"));

    // Another one open too: that one stays, and this one is moved.
    let other = core.create_profile("Other", 26, true).unwrap();
    core.launch(&other);
    wait("the other opens", &mut core, |c| !c.windows_of_profile(&other).is_empty());
    ours(&core);
    let kept = core.windows_of_profile(&other);
    let began = Instant::now();
    let said = core.rename_profile(&main.key(), "Still mine").unwrap();
    println!("beside another: {:?} {said}", began.elapsed());
    assert!(said.starts_with("Renamed to \"Still mine\"."), "{said}");
    assert!(began.elapsed() < Duration::from_secs(15));
    assert_eq!(core.windows_of_profile(&other), kept);
    wait("it reopens too", &mut core, |c| open(c, "Still mine"));

    // Closed by hand: the list says so, and Chrome's own list has the names.
    ours(&core);
    core.close_chrome();
    core.live_tick();
    assert!(core.view().profiles.iter().all(|p| !p.running));
    let state = fs::read_to_string(paths.user_root.join("Local State")).unwrap();
    assert!(state.contains("Still mine") && !state.contains("\"Mine\""), "{state}");
    core.rest(1000);
    fs::remove_dir_all(&root).unwrap();
}
