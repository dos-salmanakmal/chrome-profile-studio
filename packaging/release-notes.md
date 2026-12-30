## What's new since v1.7.24

- **Rewritten in Rust:** the same screens and features, drawn by the app itself. It no longer needs .NET.
- **One backup file for everything:** all profiles, all projects (empty ones too), pictures, desktop shortcuts and the app's settings. On a new PC, restore that one file from Settings.
- **Much smaller backups:** one real 339 MB backup became 79 MB. Pictures Google Docs saved for offline use can be left out; untick that in the backup window to keep them.
- **Safer backups:** each file is read back and checked before it is saved. Projects with the same name but different tags stay apart.
- **Renaming an open profile takes seconds.** With a large main profile it could take many minutes, with a Close button still showing for a closed profile. Changing pictures, parking and deleting are quicker the same way.
- **Add profiles** clears its form once the profiles are made, and its desktop shortcut tick is the same one as in Settings.

Backups from older versions still restore. **Older versions cannot open backups made with this one**, so update every PC you use.

Before you update, make a backup and choose **Quit** on the old app's icon by the clock.

On another PC, sign in to websites again: Chrome ties sign-ins to the PC they were made on, and may ask you to add extensions again. Keep backup files private, as they hold your browsing data.

## Download

| Your Windows | Download |
| --- | --- |
| **64-bit** (most PCs) | [**ChromeProfileStudio-win-x64.zip**](https://github.com/{{REPO}}/releases/download/{{TAG}}/ChromeProfileStudio-win-x64.zip) |
| 32-bit | [ChromeProfileStudio-win-x86.zip](https://github.com/{{REPO}}/releases/download/{{TAG}}/ChromeProfileStudio-win-x86.zip) |
| ARM64 (Surface Pro X, Snapdragon laptops) | [ChromeProfileStudio-win-arm64.zip](https://github.com/{{REPO}}/releases/download/{{TAG}}/ChromeProfileStudio-win-arm64.zip) |
| Just the 64-bit exe, no icons | [ChromeProfileStudio-win-x64.exe](https://github.com/{{REPO}}/releases/download/{{TAG}}/ChromeProfileStudio-win-x64.exe) |

Not sure? Take the **64-bit** zip. To check: **Settings > System > About > System type**.

## Install

1. Download the zip and unzip it anywhere (for example your Desktop).
2. Open the **Chrome Profile Studio** folder and double-click **Chrome Profile Studio.exe**.

Nothing to install. Needs Windows 10 or 11 with Google Chrome.

If Windows shows *"Windows protected your PC"*, the exe is simply not code-signed: click **More info**, then **Run anyway**.

`SHA256SUMS.txt` lists checksums for every file, to confirm a download is intact.
