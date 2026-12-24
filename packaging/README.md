# Chrome Profile Studio

One program, nothing to install, no Python. Double-click
**Chrome Profile Studio.exe**.

Keep the `Icons` folder beside the exe: the picture chooser opens there.

## What it does

- **Home:** every profile on a map and in a list. Open, close, rename, change the picture, or delete.
- **Add profiles:** create profiles in bulk from a list of names. Websites you set open once, the first time.
- **Projects:** group profiles, then open, close or park a whole project, or one profile at a time. Parking keeps a profile's tabs, cookies and logins.
- **Deleted:** profiles you deleted, from the app or in Chrome itself, ready to restore.
- **Backup (Settings):** save chosen profiles and projects to one file, and drop it in to restore them here or on another PC. On another PC you sign in to websites again, as Chrome locks logins to the PC.
- **Pictures:** show in Chrome's profile menu, on desktop shortcuts, and on the taskbar button while the app is running.

## Notes

- Needs Windows 10 or 11 with Google Chrome. .NET Framework 4.8 comes with Windows.
- Chrome can stay open. Close all its windows once after setting pictures: that stops Chrome drawing its small badge on the taskbar buttons.
- The app starts with Windows, by the clock. Switch that off in Settings.
- The app's own data lives in `%LOCALAPPDATA%\ChromeProfileStudio`, not in this folder.
- Windows may show "Windows protected your PC" the first time, because the exe is not code-signed. Click **More info**, then **Run anyway**.

Source and new versions: https://github.com/dos-salmanakmal/chrome-profile-studio
