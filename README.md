# Chrome Profile Studio

Create, group, picture, park and restore Chrome profiles from one Windows app.
One `.exe`, nothing to install.

## Download

[![Download for Windows 64-bit](https://img.shields.io/badge/Download-Windows%2064--bit-0078D4?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/dos-salmanakmal/chrome-profile-studio/releases/latest/download/ChromeProfileStudio-win-x64.zip)

Also: [32-bit](https://github.com/dos-salmanakmal/chrome-profile-studio/releases/latest/download/ChromeProfileStudio-win-x86.zip) ·
[ARM64](https://github.com/dos-salmanakmal/chrome-profile-studio/releases/latest/download/ChromeProfileStudio-win-arm64.zip) ·
[exe only](https://github.com/dos-salmanakmal/chrome-profile-studio/releases/latest/download/ChromeProfileStudio-win-x64.exe) ·
[all releases](https://github.com/dos-salmanakmal/chrome-profile-studio/releases)

Unzip and run **Chrome Profile Studio.exe**. If Windows says *"Windows
protected your PC"*, click **More info**, then **Run anyway** (the exe is not
code-signed).

## Home

![Home: the Chrome map and the profile list](docs/screenshots/home.png)

- **Chrome map:** your projects and their profiles. Click a profile to open it
  or bring its window to the front. Zoom with − / +, hold Space and drag to move.
- **Projects** group profiles for one piece of work, such as "STR Cleaning App".
  Drag a profile onto a project bar to move it there.

![The profile list](docs/screenshots/list.png)

Point at a row for its buttons: **Open / Close**, picture, delete, and **Park**
for profiles in a project. A project bar has **Open / Close project** and
**Park project**. Dots show each profile: open, no window, or parked.

**Parking** takes a profile out of Chrome but keeps its tabs, cookies and logins;
**Unpark** brings it back, ready to open. Chrome can stay open for all of this.

**Open website** opens one address in many profiles at once: tick them, or use
**···** on a project bar. Parked profiles are skipped.

## Add profiles

![Add profiles](docs/screenshots/add.png)

Type names, one per line, and one website for all of them (`Admin | https://…`
adds one just for that profile). They open once, the first time. Pick a project to create them straight into it, and
optionally add an extension and desktop shortcuts.

## Good to know

- **Taskbar pictures:** each profile window's taskbar button shows its picture
  while the app runs. ✕ hides the app by the clock; right-click its icon there
  and choose **Quit** to stop it. It starts with Windows (switch off in Settings).
- **Deleted page:** profiles deleted here or in Chrome can be restored with their
  data. **Delete forever** is the only thing that destroys data.
- **Backup** (Settings): every profile, project and setting in one file. Restore it
  here or on a new PC. Chrome locks logins to the PC they were saved on, so
  on another PC you sign in to websites again.
- **Data** lives in `%LOCALAPPDATA%\ChromeProfileStudio`. Any Chrome file the app
  edits is backed up first.

## Build

Windows 10+, Chrome, [Rust](https://rustup.rs) and Visual Studio's C++ build tools.

```powershell
cd rust; cargo build --release          # rust\target\release\chrome-profile-studio.exe
.\scripts\package.ps1 -Version v2.1.1   # every flavour, zipped, in release\
```

Push a `v*` tag and GitHub builds and publishes the release.
The version is in `rust\Cargo.toml` and must match the tag. The app before 2.0, in
C#, is in `src\` and `ui\`, built by `scripts\build.ps1`.

## License

No license has been chosen yet.
