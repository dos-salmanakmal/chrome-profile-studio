# Chrome Profile Studio

Create, organise, picture, park and restore Chrome profiles from one Windows
desktop app. One `.exe`, nothing to install, no Python.

## Download

[![Download for Windows 64-bit](https://img.shields.io/badge/Download-Windows%2064--bit-0078D4?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/dos-salmanakmal/chrome-profile-studio/releases/latest/download/ChromeProfileStudio-win-x64.zip)

| Your Windows | One-click download |
| --- | --- |
| **64-bit** (most PCs) | [ChromeProfileStudio-win-x64.zip](https://github.com/dos-salmanakmal/chrome-profile-studio/releases/latest/download/ChromeProfileStudio-win-x64.zip) |
| 32-bit | [ChromeProfileStudio-win-x86.zip](https://github.com/dos-salmanakmal/chrome-profile-studio/releases/latest/download/ChromeProfileStudio-win-x86.zip) |
| ARM64 (Surface Pro X, Snapdragon laptops) | [ChromeProfileStudio-win-arm64.zip](https://github.com/dos-salmanakmal/chrome-profile-studio/releases/latest/download/ChromeProfileStudio-win-arm64.zip) |
| Just the 64-bit exe | [ChromeProfileStudio-win-x64.exe](https://github.com/dos-salmanakmal/chrome-profile-studio/releases/latest/download/ChromeProfileStudio-win-x64.exe) |

Unzip, open the **Chrome Profile Studio** folder, double-click the exe. All
versions are on the [Releases page](https://github.com/dos-salmanakmal/chrome-profile-studio/releases).
If Windows says *"Windows protected your PC"*, click **More info**, then
**Run anyway**: the exe is not code-signed.

![Sections: each section's profiles, with open and close buttons](docs/screenshots/sections.png)

## Using it

Download or build `Chrome Profile Studio.exe` and keep it in a folder with an
`Icons` folder beside it:

```
Chrome Profile Studio\
  Chrome Profile Studio.exe
  Icons\            role pictures (.ico, and PNG\); the picture chooser opens here
```

Double-click the exe. The left bar has three pages: **Home**, **Profiles** and
**Deleted**, plus **Settings**.

### Home: create profiles

![Home](docs/screenshots/home.png)

Type names, one per line, and one website for all of them. A line can have its
own address:

```
Super Admin
Admin | https://admin.example.com
Account Owner
```

They are created as real Chrome profiles and appear in Chrome's own profile
panel. Each gets *Continue where you left off* (on by default). Desktop
shortcuts are optional.

Also on Home:
- **Numbered profiles**: a run of numbers (101, 102, ...), up to 50 at a time.
- **Extensions setup**: a Chrome Web Store link to add an extension to new
  profiles automatically.

### Profiles

![Profiles](docs/screenshots/profiles.png)

One list. Profiles in no project come first as plain rows; each project
follows, with its profiles hanging under its bar on a line in the project's
colour. Click a project bar to fold it away. For each profile: open it at its
website, rename it, set its website, change or restore its picture, or delete
it. Tick several to open them together or put them in a project.

A project groups profiles for one piece of work, such as "STR Cleaning App" or
"STR Phone App". Its profiles carry the project's tag in their name. You choose
the style: `Admin (Cleaning)`, `Cleaning, Admin`, `Cleaning - Admin` or plain.

- **Open project** / **Close project**, next to the project's name, bring back
  or park the whole project. **Open** / **Close** beside a profile do the same
  for one profile.
- **Drag** a profile, open or closed, onto a project bar to move it there, or to
  the top of the list to take it out of its project.
- The **...** menu on a project: **Add desktop shortcut** (one click opens the
  whole project, without showing the app), **Rename**, **Ungroup**, **Delete**.

**Parking keeps everything.** A closed profile leaves Chrome with its tabs,
cookies, logins, bookmarks and history kept, and frees its picture slot. It
waits inside its project, never on the Deleted page. A project's **Delete**
only deletes its open profiles; closed ones are left alone.

The Home page shows how many profiles are open and closed, per project, and
which picture is on each of Chrome's slots.
### Deleted

Only profiles you deleted appear here: from this app, or inside Chrome itself.
Each keeps its tabs, cookies, logins, bookmarks and history and can be restored.
**Delete forever** is the only thing that destroys data, and it asks you to
type the profile's name.

Chrome keeps nothing when it deletes a profile, so the app keeps a small safety
copy of every profile in the background. A profile deleted in Chrome comes back
with its tabs and logins, though not its extensions.

## Pictures and the taskbar

- Any PNG, ICO, JPG or BMP can be a profile's picture. It shows in Chrome's
  profile menu and on desktop shortcuts.
- **Taskbar:** while the app is running, each open profile window's taskbar
  button shows its picture. Chrome still draws its own small badge in the
  corner, which no other program can change.
- **It keeps running:** the window's X hides the app to the notification area
  (by the clock), so the pictures keep working. Right-click its icon there and
  choose **Quit** to stop it. It also starts with Windows, hidden; switch that
  off in **Settings**.
- **Shared slots:** Chrome has 29 picture slots. Profiles using the same
  picture file share one slot, so 29 means 29 different pictures, not 29
  profiles.
- If Chrome resets a picture, the app puts it back the next time it starts.

## Things worth knowing

- **Chrome can stay open** for opening, closing, renaming, picturing and moving
  profiles between projects. Only the windows of the profile being changed
  close, after the app asks, and they reopen with their tabs. A renamed profile
  appears under its new name at once; its old entry stays in Chrome's own menu
  until Chrome is next closed, and opening it leads to the renamed profile.
- **Close Chrome** before creating, deleting, ungrouping or restoring. The app
  asks first and never closes Chrome behind your back.
- **Pinned taskbar shortcuts** can keep an old icon until you unpin and pin
  them again. That is Windows caching.

## Where things are kept

All of the app's own data is in `%LOCALAPPDATA%\ChromeProfileStudio`, outside
OneDrive:

| Folder / file | What it holds |
| --- | --- |
| `profiles.json` | Each profile's website, picture and section |
| `projects.json` | The sections |
| `Archive\` | Parked and deleted profiles, with their data |
| `Safety\` | The background safety copies |

Any Chrome file the app edits is backed up next to the original first.

## Building from source

Requirements: Windows 10 or later, Windows PowerShell 5.1 and .NET Framework
4.x (both come with Windows), and Google Chrome.

```powershell
.\scripts\build.ps1                      # builds dist\anycpu\Chrome Profile Studio.exe
.\scripts\build.ps1 -Platform x64        # or x86; -Version 1.2.3 sets the exe's version
.\scripts\build.ps1 -Publish             # also copies it to Desktop\Chrome Profile Icon Changer
.\scripts\package.ps1 -Version v1.2.3    # every flavour, zipped, in release\
```

**Releasing:** push a version tag and GitHub builds and publishes the release
by itself (`.github/workflows/release.yml`):

```powershell
git tag v1.2.3
git push origin v1.2.3
```

`ui\ui.html` is baked into the exe at build time, and `assets\app.ico` becomes
its icon. Build output (`dist\`, `release\`) is not committed.

### What is where

```
src\            the app's C# code
ui\             ui.html, the whole interface
assets\         app.ico and the role pictures (Icons\, shipped in every zip)
scripts\        build.ps1 and package.ps1
packaging\      the guide and release notes that go into each release
docs\           FEATURE-PLAN.md and the README screenshots
.github\        the workflow that publishes a release when a v* tag is pushed
```

| File in `src\` | What it holds |
| --- | --- |
| `Program.cs` | Main window, the bridge to the HTML interface, profile creation |
| `ProfilePanel.cs` | Profiles, Sections and Deleted pages: data and actions |
| `ChromeEngine.cs` | Reading and writing Chrome's own files, creating profiles, `.ico` writing |
| `ChromePictures.cs` | Picture slots, backups, desktop shortcuts, the app's own record |
| `ChromeTaskbar.cs` | Putting each profile's picture on its taskbar button |
| `ChromeProjects.cs` | Sections: members, naming, closing and reopening |
| `ChromeArchive.cs` | Parked and deleted profiles, safety copies, rescues |
| `ChromeDialogs.cs`, `ChromeButtons.cs` | Dialogs and buttons |

`ui.html` is rendered by Internet Explorer 11, so it uses no CSS grid or flex gap.
`docs\FEATURE-PLAN.md` records what was agreed and what was measured about
Chrome's behaviour.

## License

No license has been chosen yet.
