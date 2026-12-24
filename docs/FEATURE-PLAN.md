# Chrome Profile Studio — agreed feature plan

Decisions agreed in the design interview of 9 December 2026, plus three facts
verified against a throwaway Chrome profile on this PC. Nothing here is a guess
unless it says so.

## What the app becomes

One app. The Python tool (`chrome_profile_icon_changer.py`) is retired but kept
on disk; the app takes over its backup folder so existing restore points survive.

Menu: **Create · Numbered · Profiles · Extensions · Settings**

## Creating profiles

- New profiles are real Chrome profiles in `%LOCALAPPDATA%\Google\Chrome\User Data`.
  They appear in Chrome's profile panel and startup chooser.
- Created from a **list of names**, one per line.
- One **website box** applies to every line; a line may override it with its own
  address (`Name | https://...`).
- The website is **opened once at creation** and **baked into the desktop shortcut**.
  It is not written into Chrome's startup-pages setting.
- Checkbox, **ticked by default**: give each new profile *Continue where you left off*.
  Existing profiles are left alone.
- Desktop shortcuts: still offered, but **off by default**.
- Pictures are **not** set during creation.

## Numbered mode (101, 102, …)

- Kept, but those profiles now also appear in Chrome's profile panel.
- Maximum lowered from **500 to 50**.

## The Profiles screen

One list of every profile, each row showing its picture, name and website, with:

- **Open** — launches it at its website. Tick several, open them all at once.
- **Change picture** — browse to a `.png` or `.ico` by hand. No auto-matching.
- **Restore** — puts Chrome's original picture back.
- **Delete** — one Yes/No confirmation, then removed from Chrome *and* its folder
  sent to the **Recycle Bin** (not permanently erased).

## Pictures

- The app silently assigns each profile its own free picture slot, so two profiles
  never collide. It stops at 29 and says so.
- The picture is also applied to the desktop shortcut and Windows taskbar icon.
- On startup the app quietly re-applies any picture Chrome has reset.

## Behaviour

- If Chrome is open, the app **asks** before closing it. Never silent.
- The app keeps its own record of each profile's website, editable later.

## Rejected, and why

- **Auto-matching pictures from the Icons folder** — user chose by hand.
- **Cloning a template profile** — copying a Chrome profile folder risks a corrupt
  profile and silently carries the template's logins into every copy.
- **Launch Chrome when Windows starts** — per-profile, so 14 profiles would mean
  14 windows at every boot.
- **Writing startup URLs into Preferences** — Chrome overwrites it and it fights
  with the user's own settings.

## Verified facts

### 1. Chrome does not overwrite replaced pictures

A marker PNG placed in `Avatars\` survived two full Chrome launches and clean
shutdowns, byte-identical. A fresh profile has **no `Avatars` folder at all** —
Chrome downloads a picture file only when a profile first uses that slot, which
explains the scattered file dates in the real folder. Not tested: whether a
Chrome **version update** re-downloads them. The re-apply-on-startup feature
covers that case.

### 2. Picture slot numbers

`Local State` → `profile.info_cache.<dir>.avatar_icon` = `chrome://theme/IDR_PROFILE_AVATAR_<N>`.

- **26** = blank placeholder, no file.
- **27–55** = the 29 pictures, in exactly the order of the `AVATARS` list already
  in `chrome_profile_icon_changer.py` (origami 11, illustration 10, abstract 8).

Confirmed on this PC: *Vendor Company* = 27 = `avatar_origami_cat.png`, the slot
that was replaced on 8 December. *maintaience* = 26, matching its grey placeholder.

### 3. A profile can be created with its name already set

With Chrome closed, write:

- `Local State` → `profile.info_cache.<dir>`: `name`, `avatar_icon`,
  `use_gaia_picture: false`, `is_using_default_avatar: false`,
  `is_using_default_name: false`
- `<dir>\Preferences` → `profile.name`, `profile.avatar_index`,
  and `profile.exit_type: "Normal"`

Both survived two launches. Without `exit_type: "Normal"` Chrome shows the
"didn't shut down correctly" bar.

### 4. "Continue where you left off" is tamper-protected

It is **not** in `Preferences`. It lives in `Default\Secure Preferences` as
`session.restore_on_startup = 1`, with a signature under
`protection.macs.session.restore_on_startup`. Writing the value without a valid
signature makes Chrome silently discard it — confirmed by test.

The signature is the same for every profile on one PC, but **different on every
PC**. An earlier version of this note said otherwise, and the app shipped one
fixed signature up to 1.7.20; on any other PC Chrome threw the setting away
(measured 24 Dec 2026, Chrome 159).

So `ChromeSignature.cs` has the installed Chrome make it: a hidden Chrome on an
empty temporary folder turns the setting on in its own settings page, and the
signature it saves is kept in `startup-signature.json` until the PC or the Chrome
version changes. Writing the value plus that signature, and deleting the stale
`restore_on_startup_encrypted_hash`, works: Chrome accepts it and re-signs it.

**Risk accepted by the user.** This steps around a protection Chrome added to stop
startup-page hijacking. Chrome may change the scheme in any update; if it does,
the app cannot make a signature, leaves the setting alone and says so in the
activity list, or Chrome drops the setting. Nothing else breaks. The rejected
alternative was a Chrome policy, which works but applies to every profile and
shows "Managed by your organisation".

### 5. Extension auto-install, rebuilt and measured

The old logic searched the windows of each new profile's **own Chrome process**.
With every profile in one shared Chrome that assumption no longer holds, so the
search now covers every Chrome window and handles one profile at a time
(`ChromeButtons.cs`).

Chrome must be launched with `--force-renderer-accessibility` or the buttons
inside a Chrome Web Store page are not exposed and can never be found. Measured
both ways against a throwaway Chrome, installing Browsec:

| Flag | "Add to Chrome" found | Extension installed |
| --- | --- | --- |
| on | yes, after 868 ms | yes, version 4.1.2 |
| off | no, gave up after 36 s | no |

This remains the most fragile part of the app: it depends on the button's
wording and on Chrome's accessibility tree, either of which Google can change.
Everything else here depends only on file formats.

---

# Round two: archive, projects and shared icon slots

Agreed 10 December 2026. Everything below was decided one question at a time;
the rejected option and the reason are kept so nobody re-opens a settled call.

## The shape of it

The Profiles window becomes one window with three tabs.

| Tab | Holds |
| --- | --- |
| **Profiles** | live profiles, plus a Group column and **Save as group** |
| **Projects** | testing sections, open and closed, plus the Icons-in-use panel |
| **Deleted** | individually deleted profiles, with the archive's total size |

Rejected: a separate window per tab. The user had already chosen "one screen"
earlier in the project, and all three lists are the same kind of thing.

## Deleting

**Delete archives, it does not destroy.** The profile moves to the archive with
its tabs, cookies, logins, bookmarks and history, and leaves Chrome. One plain
confirmation box, because the action is undoable.

**Permanently delete**, only in the Deleted tab, is the irreversible one. It
asks the user to **type the profile's name**.

Rejected: two Yes/No boxes on Delete. Confirming an undoable action twice
teaches the habit of clicking through boxes unread, which is what makes the
permanent one dangerous. The guard belongs where the risk is.

### Why the cache is dropped

Measured on the user's own machine, 9 December 2026:

| Profile | Total | Of which cache |
| --- | --- | --- |
| Michelle (Peak properties) | 1345 MB | 1062 MB (79%) |
| Cleaner | 186 MB | 147 MB (79%) |

All seven profiles total 5587 MB; without `Cache`, `Code Cache`, `GPUCache` and
`Service Worker` that is roughly 1.1 GB. Chrome rebuilds all of it by itself.

### Deletions made inside Chrome

**Chrome keeps no record of a profile it deleted** - verified against the user's
`Local State`: no folder, no cache entry, no marker, nothing. Data deleted in
Chrome is unrecoverable unless a copy already existed.

So the app keeps a **safety copy** of every profile's essentials - `Bookmarks`,
`History`, `Login Data`, `Web Data`, `Preferences`, `Secure Preferences`,
`Favicons`, `Top Sites`, `Shortcuts`, `Sessions`, `Sessions_Encrypted` and
`Network` - refreshed in the background at startup so the app still opens
instantly. Measured at **141 MB for all seven profiles**, against 36.8 GB free.

A profile rescued this way returns with tabs, cookies, logins, bookmarks and
history, but **without extensions or website local storage**. One deleted
through the app returns complete, because the app archives it properly at the
moment of deletion.

## Projects

Tick profiles, press **Save as group**, name it. **One project per profile** -
a profile in two projects would make closing either one unanswerable.

Each project carries a **short tag**, defaulting to the first word of its name.
Member profiles are renamed `tag, profile`: "Cleaning, Admin", "Phone, Admin".
Dropping a profile from a project restores its plain name.

Rejected: using the full project name. "Cleaning app testing, Admin" is 27
characters and Chrome's profile panel truncates near 20, cutting off the very
word that distinguishes Admin from Vendor.

**Closing** a project parks its profiles with everything intact, removes them
from Chrome, and removes the desktop shortcuts the app created. **Reopening**
shows the project's profiles with tickboxes and **Select all**, and rebuilds
only the ticked ones with their icons, websites and shortcuts.

Closed projects appear in the Projects tab only. They are never listed under
Deleted - parking is not deleting.

## Picture slots belong to icons, not profiles

**Verified, 10 December 2026.** Two profiles were given the same avatar index in
a throwaway Chrome, which was then launched, allowed to settle and closed:

```
--- before Chrome ran ---         --- after Chrome ran and closed ---
  Profile 1  index=30  Phone app, Admin      Profile 1  index=30  Phone app, Admin
  Profile 2  index=30  Cleaning app, Admin   Profile 2  index=30  Cleaning app, Admin
  Profile 3  index=31  Cleaning app, Vendor  Profile 3  index=31  Cleaning app, Vendor
```

Chrome changed nothing. **29 slots therefore means 29 different icons, not 29
profiles.** Admin costs one slot however many projects contain an Admin.

Two profiles count as the same role when they use **the same picture file**,
matched on the image's SHA. The Projects tab shows an **Icons in use** panel:
all 29 slots, which icon sits on each, and how many profiles use it.

Rejected: named roles the user defines and assigns. It is a second system to
set up before any profile can have a picture, and the `Icons` folder is already
one file per role. If roles are ever wanted, option A's data is what they would
be built from.

### A slot frees only when its last user goes

**This corrects an error caught by the user.** An earlier draft said closing a
project hands back its picture slots. With slots shared that is wrong: parking
the Phone project would strip the icon from Cleaning's Admin, or let the next
icon written to that slot silently change it. The app **counts the profiles on
each slot** and frees a slot only when none remain.

### Getting a picture back

A restored or reopened profile gets its old picture whenever that is free: the
icon is already on a slot, or a slot is spare. Otherwise it returns plain, the
app names which profiles, and the icon is remembered for later.

Rejected: never restoring the picture. That was agreed while slots looked
scarce; sharing made the picture free in the common case.

If reopening a project needs more distinct icons than there are free slots, the
app says so **before it starts** - how many are needed, how many are free - and
offers to go ahead or to free some up first. It never blocks and never
surprises.

### Restore puts back the original avatar

The old Restore returned the stock artwork for whichever slot the profile had
ended up on, not the avatar it began with, because the original index was never
recorded. The original index is now saved when a picture is first applied, and
Restore points the profile back at it.

## Housekeeping

The archive lives at `%LOCALAPPDATA%\ChromeProfileStudio\Archive`, deliberately
**outside OneDrive**. The app's folder is under `OneDrive\Desktop`, so an
archive beside it would upload roughly a gigabyte of browser data to the user's
cloud storage.

**Nothing ever deletes itself.** Past 5 GB the app reports the total and offers
to clear the oldest; the user always presses the button. Rejected: expiring
deleted profiles after 90 days - the point of this round was that data stops
disappearing unchosen, and a timer puts that back.

Chrome is still never closed silently; the app asks first.

## Smaller rules, settled without a question

- Deleting a profile that belongs to an open project moves it to Deleted and
  out of that project.
- Reopening a project when a profile of that name already exists is allowed
  with a warning, not blocked: Chrome permits duplicate profile names.
- Only shortcuts this app created are ever removed.

## What the build caught

Three real faults, each found by a test rather than by reading the code.

**A slot was held forever by a profile that had no picture on it.** The first
reference count asked "who else sits on this slot?" A profile wearing the stock
avatar that happens to be slot 27 answered yes, so the custom picture on that
slot could never be taken off again. The count now asks who else keeps a
*picture* there (`Pictures.PictureSharersOnSlot`).

**Two different numbers were wearing one name.** `FreeSlotCount` conflated the
slots carrying a custom icon with the slots a new icon could be written to.
They differ: a slot where a profile sits on the stock avatar carries no icon but
cannot be written to either, or that profile's appearance changes. Split into
`IconSlotsUsed` and `WritableSlotCount`; the reopen warning uses the second.

**Every project showed a Close button, including the closed ones.** The button
column had `UseColumnTextForButtonValue`, which makes every button display the
column's wording and ignore the row's. Turned off for that column.

## What is tested, and what is not

Two suites run against throwaway Chrome user-data folders: ten checks on slot
sharing and restoring (`SlotTest`), twenty-four on archiving, projects and the
rescue of Chrome-side deletions (`ArchTest`). All pass. The three tabs were
rendered off-screen and inspected.

Not covered: the wiring between a button click and the engine behind it. Each
engine path is tested and each button is a one-line call into it, but no test
presses the buttons.

## Round three: phantom deletions, and the pick popups go away

### The phantom

Reopening a section worked, but the same profiles then sat in Deleted marked
"Tabs and logins only", and restoring one produced a duplicate.

Cause: a race, not a logic error. Opening the Profiles window takes a snapshot
of the live profiles and copies their essentials on a background thread, which
runs for about ten seconds. Closing a section during that window parks each
profile and deletes its safety copy - and the still-running thread writes the
copy straight back. On the next open, that orphaned copy is indistinguishable
from a profile Chrome deleted, so the app "rescues" a profile that is alive.

Fix, in three layers:

1. **A handled list.** `Park` records the profile's key in a set stored beside
   the archive index. Chrome never reuses a profile folder name, so a key there
   is settled forever. `CollectChromeSideDeletions` skips any copy whose key is
   handled and clears the folder away.
2. **The background thread re-checks.** `RefreshSafety` skips a key that has
   been handled since the snapshot was taken, rather than writing it back.
3. **A name guard.** Even without a key, a copy whose name matches a profile
   that is live right now is stale rather than deleted, so it is discarded.

Rejected: dropping the background copy altogether. It is what makes a
Chrome-side deletion recoverable at all, and it costs 141 MB across seven
profiles.

### Restoring can no longer duplicate a name

Both paths now refuse to hand back a name that a live profile wears. The
Deleted tab asks first and offers "Name (2)"; reopening a section renames
silently and says so in the footer. Two identical rows in Chrome's own profile
panel are impossible to tell apart, which is what made the phantom so
confusing.

### The pick popups became a panel

Opening and reopening a section each used to raise a modal list. Both are gone.
The Projects tab now carries the chosen section's profiles on the right, with
tickboxes, Select all / Select none, and the action buttons underneath. The
button reads "Open ticked" for a live section and "Reopen ticked" for a closed
one; the list shows websites for live profiles and "(tabs and logins only)"
against any parked profile that was rescued rather than parked cleanly.

The Open and Close buttons left the grid with the popups, so a section row is
now Section, Tag, Names read, State, Rename, Ungroup, Delete.

A docking trap cost two rounds here: WinForms lays docked controls out from the
last added to the first, so a `Fill` control added before its neighbours eats
their space and they never appear. The `Fill` one goes in first.

## Round four: the blueprint look

Ten page mockups were drawn, each in a different visual direction, and the
blueprint one was chosen. It is now the app's look, in both windows.

**The idea.** The app is a drafting sheet, not a document: a deep blue ground
on a 20 px grid, cyan ink, thin rules, and every figure set in a monospace the
way a drawing sets its dimensions.

**Palette**, central in `Skin` so one edit moves the whole app:

| Token   | Value   | Used for                          |
|---------|---------|-----------------------------------|
| Page    | #0A2038 | the sheet                         |
| Card    | #071A2D | panels and grid rows              |
| Ink     | #E8F3F9 | primary text                      |
| Muted   | #9BBDD2 | secondary text                    |
| Dim     | #6B96B2 | monospace figures and labels      |
| Accent  | #6FD8EE | cyan: links, primary buttons, slot numbers |
| Line    | #2E5676 | rules                             |
| Tint    | #113352 | the selected row                  |
| Success | #8FD9A8 | open, kept, restored              |
| Danger  | #F0909A | delete                            |

Every pairing clears 4.5:1 against the ground it sits on; the lightest, Dim on
Card, is 5.4:1.

**Type.** Space Grotesk and Space Mono carried the mockup, and neither is on
this machine. Rather than ship a font or fall back silently, the app uses what
Windows 10 already has: **Bahnschrift** (condensed, technical) for headings,
buttons and labels, **Consolas** for figures, and Segoe UI for body text in the
grids, where legibility beats character.

**The grid paper** is drawn, not an image — `Skin.PaintGrid` strokes 20 px
lines in `#0E2740` on each page's `Paint`, so it stays crisp at any window size
and costs nothing to ship.

**Caught while restyling:**

- The section tick list rendered its text in the system's black on a near-black
  ground, because the control inherited `ForeColor` from its parent instead of
  taking `Ink`. Invisible until it was rendered.
- The same list clipped its fourth row; the button band was holding 8 px it
  did not need.
- `.modal-full` and `.modal-path input` in `ui.html` never declared a
  background, so they stayed browser-default white on a dark sheet. The
  main-window fields were fine because `.fld` set one.
- Both button columns in the grids sat on a near-white fill that no palette
  token covered.

Dark mode still means something: it reprints the same sheet at night, #04101C
instead of #0A2038, with the cyan unchanged.

## Round five: one window, and the workspace look

The second window is gone. The Profiles window - Profiles, Projects and
Deleted, opened as a dialog over the main one - is now three pages of the
main window, drawn by `ui.html` and driven by `ProfilePanel.cs`. Nothing
about what the app *does* changed: every confirmation, every safeguard and
every sentence it says was carried across line for line. What changed is
that you never leave the window you started in.

### Why the port rather than a smaller change

The old window was 1,433 lines, but almost all of it was presentation:
`DataGridView` columns, button cells, row tags, thumbnails. The work itself
already lived in `ChromeData`, `Projects`, `Archive`, `Pictures` and `Shell`.
So the new file is 600 lines that call exactly the same methods in exactly
the same order, and the old file is parked under `retired/` so the two can be
read side by side if something turns out to be missing.

`ProfilesForm.cs` was never committed to git, so it is kept on disk rather
than deleted.

### How the page and the app talk

One call, `profilesJson()`, returns everything the three pages need: the
profiles with their websites, sections and 44px thumbnails as data URIs; the
sections with their members and their parked members; the archive; the icon
slots. Every action is a second call that returns the one line to show in the
toast, or `""` when the user backed out of a confirmation. The page then
re-reads the payload and redraws. Nothing is pushed from C# into the page
while a script call is pending, so there is no re-entrancy to reason about.

Two traps found while wiring it:

- A profile's key is `userdatadir|profiledir`, a Windows path. Writing it into
  a generated `onclick="..."` puts `\u` and `\t` into a JavaScript string
  literal, which either throws or silently mangles the key. Every generated
  handler passes a row **index** instead, and the key is looked up in the
  array. Section and archive ids go the same way.
- `JSON.parse` is used where IE11 offers it, with `eval` only as the fallback.

### The look

ClickUp's workspace layout, because that is what the user asked for and it
fits an app whose whole job is a list of things in groups:

| Piece | Value |
| --- | --- |
| Rail | `#16161E`, 64px, icon over a 9px label |
| Sidebar | white, 238px, nav above a live list of sections with counts |
| Accent | `#7B68EE`, with `#FF3C78`, `#1BA85C`, `#FF8A3C` for group pills |
| Ink | `#2B2B40` on white; muted `#7C7C94` |
| Rules | `#EDEDF1`, one pixel, never a box |
| Radius | 7px on controls, 4px on pills, 9px on cards |

Type is Segoe UI throughout - no Google font is fetched, because the window
is Internet Explorer 11 and a web font that fails to load is a window that
renders twice. The same palette drives `Skin` in `ChromeDialogs.cs`, so the
native dialogs that remain (name a section, choose a section, type the name
to delete forever) are the same app.

Dark mode reprints it at `#15151C` / `#1B1B23`.

### Caught while building

- **The sections table did not fit.** Five columns plus a 306px side panel
  left the section name 109px, so names overlapped the tag column and a
  horizontal scrollbar appeared. The "Names read" column moved into the side
  panel, where it reads better as a sentence, and the panel came down to
  290px.
- **The status ring was white in dark mode**, which made it look like an eye.
  It is cut out of the row's own colour now.
- **The sidebar summary contradicted the Icons panel** - "1 of 29 picture
  slots carry an icon" beside "0 of 29 icons in use". `IconSlotsUsed` counts
  the live avatar index of any profile whose *note* remembers a picture;
  the panel counts only slots that actually hold one. Both lines now come
  from the panel's count, so there is one number on screen.
- **The probe harness.** The window is Internet Explorer 11 inside a
  `WebBrowser` control, not Chromium, so checking the page in a browser
  proves nothing. A small harness hosts the real control, feeds it either
  stand-in data or the real `ProfilePanel.Json()` output, and photographs
  each page. `document.documentMode` reports 11 and flexbox is available,
  which is what the CSS is written against.

## Round six: the four that the first sweep missed

The sweep added in round three compared an archive entry's name with the
names Chrome is showing. That misses exactly the profiles sections are made
of. A profile in a section wears its tag - `Admin (Cleaning)` - while the
entry left behind by the race records the plain name, `Admin`. The two never
match, so four phantoms sat in the Deleted page through the whole of round
three claiming to be deleted profiles.

The same hole existed one level down, in the safety-copy scan. The copies on
this machine were named `Cleaning-App, Admin` - the section's *previous*
naming format - because a copy's `about.json` keeps the name it had when the
copy was made and nothing rewrites it on a rename. Only the folder-name
check, which is keyed on the profile's folder and never on its name, kept
those from being rescued a second time.

`IsOfALiveProfile` now answers the question in one place, for both the index
sweep and the copy scan: the name matches a live profile, **or** the base
name matches the base name of a live profile that sits in a section. The
base name comes from the app's own note, so it survives a rename and a change
of naming format.

**What the sweep still will not do.** It only ever drops an entry marked
*incomplete* - a safety-copy rescue. A complete entry was archived by the app
on purpose, and two profiles may honestly share a base name (delete `Admin`,
then later make a new `Admin` and put it in a section), so sweeping those on
a name match could destroy the only copy of something real.

The four on this machine - three rescues and one complete - were cleared as a
one-off, with their folders **moved** to
`%LOCALAPPDATA%\ChromeProfileStudio\Cleared-20261210-214229` rather than
deleted. 14.9 MB, recoverable by hand.

### A third picture state

Checking this turned up a line the app was telling wrong. The Picture column
read from the note this app keeps, so it said "Picture" for the four section
members while Chrome had them back on the stock avatar - which is what
happens when a section reopens with no picture slot free. It now has three
states: **Picture** (Chrome is showing it), **Waiting** (remembered here,
not on the profile), and **Default**. "Waiting" is also a group on the List
page, so it is one click to see which profiles are owed a picture.

## Round seven: the pictures that were one index away

The four section members were not missing their pictures. Each picture was
still sitting in its Chrome slot - 37, 27, 28 and 30, images intact - while
the profile itself pointed at 26, the stock placeholder. That is what a
section reopening with no slot free leaves behind: the slot is given up, the
profile drops to the placeholder, and the note keeps the slot number.

`ReapplyChangedPictures`, which runs at every start to undo Chrome resetting
a picture, never caught it. It asked one question - *is the image in the slot
still the one we wrote?* - and the answer was yes, so it moved on. It never
asked whether the profile was still **wearing** that slot.

It now asks both, and the repair for this case writes no image at all:

| State | What happens |
| --- | --- |
| Image intact, profile on the slot | nothing |
| Image intact, profile moved off it | the profile is pointed back at its slot |
| Image gone or overwritten | the picture is written again from the source file |

Pointing a profile back disturbs nothing that shares the slot, and it works
even when the picture file the user originally chose has been moved or
deleted - which the old path could not do, because it bailed out on a missing
source file before it got as far as looking.

**Chrome has to be closed for it.** The avatar index lives in `Local State`,
which Chrome holds in memory and rewrites on exit, so a write made while it
is running is simply thrown away. Every picture path in the app already goes
through `ChromeControl.EnsureClosed` for this reason; the startup repair
relies on the app usually being opened before Chrome.

## Managing profiles with Chrome open: measurements (12 Dec 2026)

Measured on a throwaway `--user-data-dir`, Chrome stable on Windows 10.

1. **Live add works.** With Chrome running, a folder prepared with
   `Preferences` (`profile.name`, `profile.avatar_index`, `exit_type`) and
   opened with `--profile-directory` joins the running browser process within
   5 s. Chrome writes the Local State entry itself, taking the name and avatar
   from `Preferences`. (`is_using_default_avatar` came out true; it should be
   set false.)
2. **One profile can be freed alone.** Sending WM_CLOSE to just that profile's
   windows (found by their AppUserModelID, `Chrome.<dir>.<Profile N>`) unloads
   it: all 581 files unlocked and the folder could be moved within 1 s. The
   other profile's window stayed open. Not yet measured: extensions or
   background apps that keep a profile loaded, so the app must check the
   folder is actually free before moving it.
3. **A moved-away profile stays in Chrome's menu.** The Local State entry
   remains while Chrome runs and after a restart. Opening it (the menu, or a
   plain Chrome start when it is `last_used`) makes Chrome create a **blank
   profile with the same name and avatar** in the old folder.
4. **Local State cannot be edited while Chrome runs.** An edit made while Chrome
   was idle was overwritten after 1 s and 13 s; Chrome rewrites the file
   continually. Changes to it must wait until Chrome has exited.
5. **Tabs survive closing one profile.** With "Continue where you left off"
   written the way `SecurePrefs.SetRestoreLastSession` writes it, closing one
   profile's window and reopening that profile brought its tab back (twice).
   The same setting written without its MAC was silently dropped by Chrome.

Consequences for the design: create and reopen can be fully live; close,
park and delete can do their real work live but must queue the Local State
removal for Chrome's exit, set `last_used` to a profile that still exists, and
watch for a blank re-creation of a parked profile (then swap the real data
back in instead of leaving the blank one).
