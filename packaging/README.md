# Chrome Profile Studio

One program, nothing to install, no Python. Double-click
**Chrome Profile Studio.exe**.

Keep the `Icons` folder beside the exe: the picture chooser opens there.

## What it does

- **Home:** create Chrome profiles in bulk from a list of names, each with its own website.
- **Profiles > All profiles:** open, rename, set the website, change or restore the picture, delete.
- **Profiles > Sections:** group profiles, then open or close a whole section, or one profile at a time. Closing parks a profile with its tabs, cookies and logins kept.
- **Deleted:** profiles you deleted, from the app or in Chrome itself, ready to restore.
- **Pictures:** show in Chrome's profile menu, on desktop shortcuts, and on the taskbar button while the app is running.

## Notes

- Needs Windows 10 or 11 with Google Chrome. .NET Framework 4.8 comes with Windows.
- Close Chrome before changing pictures or sections, or deleting. The app asks before closing it for you.
- The app's own data lives in `%LOCALAPPDATA%\ChromeProfileStudio`, not in this folder.
- Windows may show "Windows protected your PC" the first time, because the exe is not code-signed. Click **More info**, then **Run anyway**.

Source and new versions: https://github.com/dos-salmanakmal/chrome-profile-studio
