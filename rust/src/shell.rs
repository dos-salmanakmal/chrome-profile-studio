// Desktop shortcuts, and telling Windows that an icon changed.
use crate::data::Profile;
use crate::projects::Project;
use crate::util::*;
use std::fs;
use std::path::{Path, PathBuf};
use windows::core::{Interface, HSTRING};
use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
use windows::Win32::UI::Shell::*;

// Windows drops every cached icon. Telling it about one file is not enough
// for the taskbar, which went on drawing the old picture.
pub fn refresh_all_icons() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST | SHCNF_FLUSH, None, None) };
}

pub fn icon_changed(path: &Path) {
    let name = wide(&path.to_string_lossy());
    unsafe { SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(name.as_ptr().cast()), None) };
}

fn link_arguments(link: &Path) -> windows::core::Result<String> {
    unsafe {
        let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        shortcut.cast::<IPersistFile>()?.Load(&HSTRING::from(link.as_os_str()), STGM_READ)?;
        let mut arguments = vec![0u16; 32768];
        shortcut.GetArguments(&mut arguments)?;
        let end = arguments.iter().position(|c| *c == 0).unwrap_or(0);
        Ok(String::from_utf16_lossy(&arguments[..end]))
    }
}

// Desktop shortcuts that open this exact profile. Matched on what they run
// rather than their name, so a renamed one is found and nothing else is.
pub fn shortcuts_for(desktops: &[PathBuf], profile: &Profile) -> Vec<PathBuf> {
    let marker = format!("--profile-directory=\"{}\"", profile.dir).to_lowercase();
    let root = format!("--user-data-dir=\"{}\"", profile.root.display()).to_lowercase();
    let ours = |link: &PathBuf| {
        extension(link) == ".lnk"
            && link_arguments(link).is_ok_and(|a| {
                let a = a.to_lowercase();
                a.contains(&marker) && a.contains(&root)
            })
    };
    let files = desktops.iter().filter_map(|d| fs::read_dir(d).ok()).flatten().flatten().map(|e| e.path());
    files.filter(ours).collect()
}

pub fn remove_shortcut(path: &Path) {
    let _ = fs::remove_file(path);
    icon_changed(path);
}

fn make(link: &Path, target: &str, arguments: &str, icon: &Path, about: &str) -> Res<()> {
    let run = || -> windows::core::Result<()> {
        unsafe {
            let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            shortcut.SetPath(&HSTRING::from(target))?;
            shortcut.SetArguments(&HSTRING::from(arguments))?;
            if let Some(folder) = Path::new(target).parent() {
                shortcut.SetWorkingDirectory(&HSTRING::from(folder.as_os_str()))?;
            }
            shortcut.SetIconLocation(&HSTRING::from(icon.as_os_str()), 0)?;
            shortcut.SetDescription(&HSTRING::from(about))?;
            shortcut.cast::<IPersistFile>()?.Save(&HSTRING::from(link.as_os_str()), true)
        }
    };
    run().map_err(|e| format!("The shortcut could not be made: {}", e.message()))?;
    icon_changed(link);
    Ok(())
}

pub fn profile_shortcut(desktops: &[PathBuf], exe: &str, profile: &Profile, website: &str) -> Res<PathBuf> {
    let desktop = desktops.first().ok_or("The desktop folder was not found.")?;
    let link = desktop.join(format!("{}.lnk", safe_file_name(&format!("Chrome Profile {}", profile.name))));
    let mut arguments =
        format!("--user-data-dir=\"{}\" --profile-directory=\"{}\" --new-window", profile.root.display(), profile.dir);
    if !website.is_empty() {
        arguments = format!("{arguments} \"{website}\"");
    }
    let own = profile.folder().join("Google Profile.ico");
    let icon = if own.is_file() { own } else { PathBuf::from(exe) };
    make(&link, exe, &arguments, &icon, &format!("Open the {} Chrome profile.", profile.name))?;
    Ok(link)
}

pub fn has_project_shortcut(desktops: &[PathBuf], project: &Project) -> bool {
    desktops.iter().any(|d| d.join(format!("{}.lnk", safe_file_name(&project.name))).is_file())
}

// Runs this app to open a whole project.
pub fn project_shortcut(desktops: &[PathBuf], icons: &Path, project: &Project, colour: &str) -> Res<PathBuf> {
    let desktop = desktops.first().ok_or("The desktop folder was not found.")?;
    let icon = icons.join(format!("{}.ico", project.id));
    let from = if project.tag.is_empty() { &project.name } else { &project.tag };
    let letter = prefix_chars(from, 1).to_uppercase();
    let fill = crate::icons::colour(colour).unwrap_or([108, 92, 231]);
    crate::icons::save_ico(&crate::icons::letter_tile(&letter, fill), &icon)?;
    let link = desktop.join(format!("{}.lnk", safe_file_name(&project.name)));
    let this = std::env::current_exe().map_err(text)?;
    let arguments = format!("--open-project \"{}\"", project.id);
    make(&link, &this.to_string_lossy(), &arguments, &icon, &format!("Open every profile of {}.", project.name))?;
    Ok(link)
}
