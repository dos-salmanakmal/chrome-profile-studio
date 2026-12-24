using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Globalization;
using System.IO;
using System.Threading;
using System.Web.Script.Serialization;
using System.Windows.Forms;

namespace ChromeProfileStudio
{
    // The profile list, the sections and the archive used to live in a second
    // window of their own. They are now pages of the main window, drawn by
    // ui.html, so this class is what that page talks to: it reads the state
    // into one payload and performs the actions, keeping every confirmation
    // and every safeguard the old window had.
    internal sealed class ProfilePanel
    {
        private readonly Form owner;
        private readonly Func<string> chromePath;
        private List<ProfileEntry> rows = new List<ProfileEntry>();

        internal ProfilePanel(Form window, Func<string> chromeExePath)
        {
            owner = window;
            chromePath = chromeExePath;
        }

        private string ChromeExe
        {
            get
            {
                string path = chromePath == null ? null : chromePath();
                if (String.IsNullOrEmpty(path)) path = ChromeData.FindChromeExe();
                return path;
            }
        }

        private bool ChromeReady()
        {
            string path = ChromeExe;
            if (!String.IsNullOrEmpty(path) && File.Exists(path)) return true;
            MessageBox.Show(owner, "Chrome was not found. Set the Chrome application in Settings first.",
                "Chrome not found", MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return false;
        }

        private static string Fail(string what, Exception error)
        {
            return "Could not " + what + ": " + error.Message;
        }

        // ------------------------------------------------------- the payload --
        internal string Json()
        {
            var payload = new Dictionary<string, object>();
            try
            {
                rows = ChromeData.ListAll();
                string root = rows.Count > 0 ? rows[0].UserDataDir : "";

                var profiles = new List<object>();
                HashSet<string> openIds = Taskbar.OpenAppIds();
                foreach (ProfileEntry profile in rows)
                {
                    ProfileNote note = AppRecord.For(profile.Key);
                    Project project = Projects.ById(note.Project);
                    var one = new Dictionary<string, object>();
                    one["key"] = profile.Key;
                    one["name"] = profile.Name;
                    one["site"] = note.Website == null ? "" : note.Website;
                    one["sect"] = project == null ? "" : project.Name;
                    // Three states, because two are not enough: a profile can
                    // have a picture remembered by this app while Chrome has it
                    // back on a stock avatar, which is what happens when a
                    // section reopens with no picture slot free. Saying
                    // "Picture" then would contradict Chrome's own panel.
                    string picture = "none";
                    if (note.HasPicture)
                        picture = AvatarCatalog.IsPictureIndex(profile.AvatarIndex) ? "on" : "waiting";
                    one["pic"] = picture;
                    one["slot"] = profile.AvatarIndex;
                    one["folder"] = profile.FolderPath + "  -  " + AvatarCatalog.LabelForIndex(profile.AvatarIndex);
                    one["thumb"] = DataUri(Thumbnail(profile));
                    one["running"] = openIds.Contains(Taskbar.AppIdFor(profile));
                    profiles.Add(one);
                }
                payload["profiles"] = profiles;

                var sections = new List<object>();
                foreach (Project project in Projects.All())
                {
                    List<ProfileEntry> live = Projects.Members(project, rows);
                    List<ArchivedProfile> parked = Archive.InProject(project.Id);
                    bool closed = live.Count == 0 && parked.Count > 0;

                    var members = new List<object>();
                    foreach (ProfileEntry profile in live)
                    {
                        var m = new Dictionary<string, object>();
                        m["key"] = profile.Key;
                        m["name"] = profile.Name;
                        m["site"] = AppRecord.For(profile.Key).Website;
                        m["thumb"] = DataUri(Thumbnail(profile));
                        members.Add(m);
                    }
                    var sleeping = new List<object>();
                    foreach (ArchivedProfile entry in parked)
                    {
                        var m = new Dictionary<string, object>();
                        m["id"] = entry.Id;
                        m["name"] = entry.Name;
                        m["complete"] = entry.Complete;
                        m["size"] = Archive.Humanise(entry.Bytes);
                        m["thumb"] = DataUri(ArchivedThumbnail(entry));
                        sleeping.Add(m);
                    }

                    var s = new Dictionary<string, object>();
                    s["id"] = project.Id;
                    s["name"] = project.Name;
                    s["tag"] = project.Tag;
                    s["example"] = Projects.NameIn(project, "Admin");
                    s["live"] = live.Count;
                    s["parked"] = parked.Count;
                    s["closed"] = closed;
                    s["state"] = closed ? parked.Count + " parked"
                        : (live.Count == 0 ? "Empty"
                        : (parked.Count > 0 ? live.Count + " open, " + parked.Count + " parked" : live.Count + " open"));
                    s["members"] = members;
                    s["parkedList"] = sleeping;
                    sections.Add(s);
                }
                payload["sections"] = sections;

                // Single profiles parked out of Chrome: listed with the
                // singles, never on the Deleted page.
                var parkedSingles = new List<object>();
                foreach (ArchivedProfile entry in Archive.InProject(""))
                {
                    var m = new Dictionary<string, object>();
                    m["id"] = entry.Id;
                    m["name"] = entry.Name;
                    m["complete"] = entry.Complete;
                    m["size"] = Archive.Humanise(entry.Bytes);
                    m["thumb"] = DataUri(ArchivedThumbnail(entry));
                    parkedSingles.Add(m);
                }
                payload["parkedSingles"] = parkedSingles;

                var gone = new List<object>();
                foreach (ArchivedProfile entry in Archive.Deleted())
                {
                    // Back in Chrome, so not deleted. Its copy is cleared on
                    // the next look; only a restore Chrome dropped shows here.
                    if (Archive.RestoredIsLive(entry, rows)) continue;
                    var d = new Dictionary<string, object>();
                    d["id"] = entry.Id;
                    d["name"] = entry.Name;
                    d["when"] = entry.WhenLocal == DateTime.MinValue
                        ? "" : entry.WhenLocal.ToString("d MMM yyyy, HH:mm", CultureInfo.CurrentCulture);
                    d["size"] = Archive.Humanise(entry.Bytes);
                    d["complete"] = entry.Complete;
                    d["kept"] = entry.Restored;
                    d["keptAs"] = entry.RestoredAs ?? "";
                    // Not NameExists: a restored profile put back into a
                    // section wears the tag, so its plain name matches nothing
                    // and a kept copy would wrongly read as "now missing".
                    d["live"] = entry.Restored && !String.IsNullOrEmpty(entry.RestoredAs) &&
                        Archive.LooksLive(entry.RestoredAs, entry.BaseName, rows);
                    d["thumb"] = DataUri(ArchivedThumbnail(entry));
                    gone.Add(d);
                }
                payload["deleted"] = gone;

                var slots = new List<object>();
                string slotLine = "";
                int freeSlots = 0;
                if (rows.Count > 0)
                {
                    Dictionary<int, List<ProfileEntry>> map = Pictures.SlotMap(rows);
                    var numbers = new List<int>(map.Keys);
                    numbers.Sort();
                    foreach (int slot in numbers)
                    {
                        var wearers = new List<string>();
                        foreach (ProfileEntry p in map[slot])
                            if (AppRecord.For(p.Key).HasPicture) wearers.Add(p.Name);
                        if (wearers.Count == 0) continue;
                        var item = new Dictionary<string, object>();
                        item["slot"] = slot;
                        item["wearers"] = String.Join(", ", wearers.ToArray());
                        item["thumb"] = DataUri(SlotThumbnail(root, slot));
                        slots.Add(item);
                    }
                    freeSlots = Pictures.WritableSlotCount(rows, root);
                    slotLine = (AvatarCatalog.SlotCount - freeSlots) + " of " + AvatarCatalog.SlotCount + " icons in use  -  " + freeSlots + " free";
                }
                payload["slots"] = slots;
                payload["slotSummary"] = slotLine;

                // The Overview page carries four figures now, where the
                // sidebar used to carry them. They are counted here so the
                // cards can never disagree with the pages behind them.
                payload["slotsUsed"] = rows.Count == 0 ? 0 : AvatarCatalog.SlotCount - freeSlots;
                payload["slotsFree"] = freeSlots;
                payload["slotCount"] = AvatarCatalog.SlotCount;
                payload["keptTotal"] = Archive.Humanise(Archive.TotalBytes());

                // Counted the same way the Icons panel counts, so the two
                // never contradict each other on screen.
                payload["summary"] = String.Format(CultureInfo.CurrentCulture,
                    "{0} profiles. {1} of Chrome's {2} picture slots are in use. Archive holds {3}.",
                    rows.Count, payload["slotsUsed"], AvatarCatalog.SlotCount, Archive.Humanise(Archive.TotalBytes()));
                payload["ok"] = true;
            }
            catch (Exception error)
            {
                payload["ok"] = false;
                payload["summary"] = "Could not read your Chrome profiles: " + error.Message;
                if (!payload.ContainsKey("profiles")) payload["profiles"] = new List<object>();
                if (!payload.ContainsKey("sections")) payload["sections"] = new List<object>();
                if (!payload.ContainsKey("deleted")) payload["deleted"] = new List<object>();
                if (!payload.ContainsKey("slots")) payload["slots"] = new List<object>();
                if (!payload.ContainsKey("slotSummary")) payload["slotSummary"] = "";
                if (!payload.ContainsKey("slotsUsed")) payload["slotsUsed"] = 0;
                if (!payload.ContainsKey("slotsFree")) payload["slotsFree"] = 0;
                if (!payload.ContainsKey("slotCount")) payload["slotCount"] = AvatarCatalog.SlotCount;
                if (!payload.ContainsKey("keptTotal")) payload["keptTotal"] = "0 KB";
            }

            var writer = new JavaScriptSerializer();
            writer.MaxJsonLength = Int32.MaxValue;
            writer.RecursionLimit = 512;
            return writer.Serialize(payload);
        }

        // A profile deleted inside Chrome leaves nothing behind - no folder,
        // no cache entry, no marker - so the only way to notice is to compare
        // this app's own safety copies against what Chrome still lists. The
        // old second window did that every time it was opened. With one window
        // it has to happen whenever the page asks to look again, or a deletion
        // made while the app sits open would not show up until a restart.
        // The copier the last look started, if it has not finished.
        private Thread copier;

        internal string CatchUp()
        {
            try
            {
                // That copier may still be working from a list of profiles
                // taken before this look. Sweeping across it is how a copy
                // gets read while it is being written - and how a good copy
                // was deleted - so this waits for it, briefly, never for ever.
                if (copier != null && copier.IsAlive) { try { copier.Join(5000); } catch { } }

                rows = ChromeData.ListAll();
                Archive.RetireRestoredCopies(rows);
                List<ArchivedProfile> rescued = Archive.CollectChromeSideDeletions(rows);

                // Keep the copies current for next time, off this thread: it
                // walks every profile and the window has to stay answering.
                var snapshot = new List<ProfileEntry>(rows);
                var worker = new Thread(delegate ()
                {
                    try { Archive.RefreshSafety(snapshot); }
                    catch { }
                });
                worker.IsBackground = true;
                worker.Start();
                copier = worker;

                if (rescued.Count == 0) return "";
                var names = new List<string>();
                foreach (ArchivedProfile entry in rescued) names.Add(entry.Name);
                return (rescued.Count == 1 ? "1 profile was" : rescued.Count + " profiles were") +
                    " deleted in Chrome: " + String.Join(", ", names.ToArray()) +
                    ". Rescued onto the Deleted page, with tabs, cookies, logins, bookmarks and history.";
            }
            catch (Exception error)
            {
                return "Could not check for profiles deleted in Chrome: " + error.Message;
            }
        }

        // ---------------------------------------------------------- lookups --
        private ProfileEntry Find(string key)
        {
            foreach (ProfileEntry profile in rows)
                if (String.Equals(profile.Key, key, StringComparison.OrdinalIgnoreCase)) return profile;
            return ChromeData.Find(key);
        }

        private List<ProfileEntry> FindMany(string keys)
        {
            var picked = new List<ProfileEntry>();
            if (String.IsNullOrEmpty(keys)) return picked;
            foreach (string key in keys.Split('\u0001'))
            {
                if (key.Length == 0) continue;
                ProfileEntry profile = Find(key);
                if (profile != null) picked.Add(profile);
            }
            return picked;
        }

        private static List<ArchivedProfile> FindArchived(string ids)
        {
            var picked = new List<ArchivedProfile>();
            if (String.IsNullOrEmpty(ids)) return picked;
            foreach (string id in ids.Split('\u0001'))
            {
                if (id.Length == 0) continue;
                ArchivedProfile entry = Archive.ById(id);
                if (entry != null) picked.Add(entry);
            }
            return picked;
        }

        // --------------------------------------------------- profile actions --
        // A click on a profile: its windows come to the front, or it opens.
        internal string FocusProfile(string key)
        {
            ProfileEntry profile = Find(key);
            if (profile == null) return "That profile is no longer there.";
            List<IntPtr> windows = Taskbar.WindowsWithAppId(Taskbar.AppIdFor(profile));
            if (windows.Count == 0) return OpenProfile(key);
            foreach (IntPtr window in windows) Taskbar.BringToFront(window);
            return "";
        }

        internal string OpenProfile(string key)
        {
            ProfileEntry profile = Find(key);
            if (profile == null) return "That profile is no longer there.";
            if (!ChromeReady()) return "";
            try
            {
                ChromeLive.Launch(ChromeExe, profile);   // its website opened once, when it was made
                return "Opened " + profile.Name + ".";
            }
            catch (Exception error) { return Fail("open " + profile.Name, error); }
        }

        internal string OpenMany(string keys)
        {
            List<ProfileEntry> picked = FindMany(keys);
            if (picked.Count == 0) return "Tick the profiles you want to open first.";
            if (!ChromeReady()) return "";
            int opened = 0;
            foreach (ProfileEntry profile in picked)
            {
                try
                {
                    ChromeLive.Launch(ChromeExe, profile);   // its website opened once, when it was made
                    opened++;
                    Thread.Sleep(350);
                }
                catch { }
            }
            return opened + " of " + picked.Count + " profiles opened.";
        }

        // One website as a new tab in each of these profiles; ones without a
        // window open with it. sectionId is given for a whole project, so its
        // parked profiles, which are left alone, can be mentioned.
        internal string OpenWebsite(string keys, string sectionId, string website)
        {
            string wrong = ChromeData.WebsiteProblem(website);
            if (wrong.Length > 0) return wrong;
            List<ProfileEntry> picked = FindMany(keys);
            if (picked.Count == 0) return "Those profiles are no longer there.";
            if (!ChromeReady()) return "";
            if (picked.Count > ManyWindows && MessageBox.Show(owner,
                    "Open this website in " + picked.Count + " profiles?\r\n\r\n" + ChromeData.FullAddress(website),
                    "Open website", MessageBoxButtons.YesNo, MessageBoxIcon.Question) != DialogResult.Yes) return "";

            int opened = 0;
            foreach (ProfileEntry profile in picked)
            {
                try
                {
                    ChromeLive.OpenWebsite(ChromeExe, profile, ChromeData.FullAddress(website));
                    opened++;
                    Thread.Sleep(350);
                }
                catch { }
            }
            string said = "Opened in " + (opened == 1 ? "1 profile." : opened + " profiles.");
            if (opened < picked.Count) said += " " + (picked.Count - opened) + " could not be opened.";
            int parked = String.IsNullOrEmpty(sectionId) ? 0 : Archive.InProject(sectionId).Count;
            if (parked > 0) said += parked == 1 ? " 1 is parked, so it was skipped." : " " + parked + " are parked, so they were skipped.";
            return said;
        }

        private const int ManyWindows = 10;

        internal string Rename(string key, string name)
        {
            ProfileEntry profile = Find(key);
            if (profile == null) return "That profile is no longer there.";
            name = (name ?? "").Trim();
            if (name.Length == 0) return "A profile needs a name.";
            if (name == profile.Name) return "";
            // A profile in a section wears its tag, so the typed name is
            // taken as the base and the tag is put back in front of it.
            Project project = Projects.ById(AppRecord.For(profile.Key).Project);
            name = Projects.CleanBase(project, name);
            string full = project == null ? name : Projects.NameIn(project, name);
            if (String.Equals(full, profile.Name, StringComparison.CurrentCulture)) return "";
            if (ChromeData.NameExists(full))
                return "Chrome already has a profile called \"" + full + "\".";

            Change change = Begin(profile, "renaming \"" + profile.Name + "\"");
            if (change == null) return "";
            try
            {
                ChromeData.Rename(change.Profile, full);
                if (project != null)
                {
                    AppRecord.For(change.Profile.Key).BaseName = name;
                    AppRecord.Save();
                }
                return "Renamed to \"" + full + "\"." + Finish(change);
            }
            catch (Exception error) { Finish(change); return Fail("rename that profile", error); }
        }

        // ------------------------------------------ changing with Chrome open --
        // Chrome only shows a new name or picture for a profile folder it has
        // not met, so with the main Chrome open the profile is moved to a new
        // folder first (see ChromeLive.Relocate) and opened again afterwards.
        private sealed class Change
        {
            public ProfileEntry Profile;
            public bool Moved, Reopen;
            public List<string> Shortcuts = new List<string>();
        }

        private Change Begin(ProfileEntry profile, string because)
        {
            var change = new Change { Profile = profile };
            bool live = !profile.Legacy && ChromeLive.IsMainRoot(profile.UserDataDir) && ChromeLive.MainRunning();
            if (!live) return ChromeControl.EnsureClosed(owner, because) ? change : null;

            List<string> shortcuts = Shell.ShortcutsFor(profile);
            bool wasOpen;
            ProfileEntry moved = ChromeLive.Relocate(owner, profile, because, true, out wasOpen);
            if (moved == null) return null;
            foreach (string path in shortcuts) Shell.RemoveShortcut(path);
            change.Profile = moved;
            change.Moved = true;
            change.Reopen = wasOpen;
            change.Shortcuts = shortcuts;
            return change;
        }

        // Puts the desktop shortcut back for the new folder and reopens the
        // profile if its windows were closed for the change.
        private string Finish(Change change)
        {
            if (!change.Moved) return "";
            ProfileEntry profile = ChromeData.Find(change.Profile.Key) ?? change.Profile;
            if (change.Shortcuts.Count > 0)
            {
                try
                {
                    Shell.CreateShortcut("Chrome Profile " + profile.Name, ChromeExe, profile,
                        "", Path.Combine(profile.FolderPath, "Google Profile.ico"));
                }
                catch { }
            }
            if (change.Reopen) ChromeLive.Relaunch(ChromeExe, profile);
            return change.Reopen ? " It was reopened with its tabs." : "";
        }

        internal string SetWebsite(string key, string website)
        {
            ProfileEntry profile = Find(key);
            if (profile == null) return "That profile is no longer there.";
            try
            {
                AppRecord.For(profile.Key).Website = (website ?? "").Trim();
                AppRecord.Save();
                return "Website saved for " + profile.Name + ".";
            }
            catch (Exception error) { return Fail("save that website", error); }
        }

        private static string lastPictureFolder;

        private static string PictureFolder()
        {
            if (!String.IsNullOrEmpty(lastPictureFolder) && Directory.Exists(lastPictureFolder))
                return lastPictureFolder;
            try
            {
                string here = Path.GetDirectoryName(Application.ExecutablePath);
                for (int step = 0; step < 4 && here != null; step++)
                {
                    string icons = Path.Combine(here, "Icons");
                    if (Directory.Exists(icons)) return icons;
                    here = Path.GetDirectoryName(here);
                }
            }
            catch { }
            return Environment.GetFolderPath(Environment.SpecialFolder.MyPictures);
        }

        internal string ChangePicture(string key)
        {
            ProfileEntry profile = Find(key);
            if (profile == null) return "That profile is no longer there.";
            string startIn = PictureFolder();
            using (var dialog = new OpenFileDialog())
            {
                dialog.Title = "Choose a picture for " + profile.Name;
                dialog.Filter = "Pictures (*.png;*.ico;*.jpg;*.jpeg;*.bmp)|*.png;*.ico;*.jpg;*.jpeg;*.bmp";
                if (Directory.Exists(startIn)) dialog.InitialDirectory = startIn;
                if (dialog.ShowDialog(owner) != DialogResult.OK) return "";
                try { lastPictureFolder = Path.GetDirectoryName(dialog.FileName); }
                catch { }
                Change change = Begin(profile, "changing the picture of \"" + profile.Name + "\"");
                if (change == null) return "";
                try
                {
                    List<ProfileEntry> everyone = change.Moved ? ChromeData.ListAll() : rows;
                    if (change.Moved)
                    {
                        // The running Chrome keeps the image of every slot it
                        // has shown, so a new picture goes on a fresh slot
                        // rather than over the one it remembers.
                        ProfileNote note = AppRecord.For(change.Profile.Key);
                        if (note.OriginalAvatarIndex < 0 && !note.HasPicture)
                        {
                            note.OriginalAvatarIndex = change.Profile.AvatarIndex;
                            AppRecord.Save();
                        }
                        foreach (ProfileEntry one in everyone)
                            if (one.Key == change.Profile.Key) one.AvatarIndex = AvatarCatalog.PlaceholderIndex;
                        change.Profile.AvatarIndex = AvatarCatalog.PlaceholderIndex;
                    }
                    ProfileEntry twin = Pictures.SlotTwin(change.Profile, Pictures.Sha(dialog.FileName), everyone);
                    Pictures.ApplyPicture(change.Profile, dialog.FileName, ChromeExe, everyone);
                    return (twin == null
                        ? "Picture set for " + profile.Name + "."
                        : "Picture set for " + profile.Name + ", sharing the slot " + twin.Name + " already uses.") + Finish(change);
                }
                catch (Exception error) { Finish(change); return Fail("set that picture", error); }
            }
        }

        internal string RestorePicture(string key)
        {
            ProfileEntry profile = Find(key);
            if (profile == null) return "That profile is no longer there.";
            Change change = Begin(profile, "restoring the picture of \"" + profile.Name + "\"");
            if (change == null) return "";
            try
            {
                string outcome = Pictures.RestorePicture(change.Profile, change.Moved ? ChromeData.ListAll() : rows);
                return (String.IsNullOrEmpty(outcome) ? "Nothing to restore for " + profile.Name + "." : outcome) + Finish(change);
            }
            catch (Exception error) { Finish(change); return Fail("restore that picture", error); }
        }

        // Delete destroys nothing: the profile is archived, and the Deleted
        // page brings it back. So one plain confirmation, not two.
        internal string DeleteProfile(string key)
        {
            ProfileEntry profile = Find(key);
            if (profile == null) return "That profile is no longer there.";
            if (!ChromeControl.EnsureClosed(owner, "deleting a profile")) return "";
            DialogResult answer = MessageBox.Show(owner,
                "Delete \"" + profile.Name + "\"?\r\n\r\n" +
                "It leaves Chrome, but nothing is thrown away: its tabs, cookies, logins, bookmarks " +
                "and history are kept on the Deleted page, where you can put it back at any time.",
                "Delete profile", MessageBoxButtons.YesNo, MessageBoxIcon.Question);
            if (answer != DialogResult.Yes) return "";

            try
            {
                string wasIn = AppRecord.For(profile.Key).Project;
                List<string> shortcuts = Shell.ShortcutsFor(profile);
                foreach (string path in shortcuts) Shell.RemoveShortcut(path);
                Taskbar.Remove(profile);

                ArchivedProfile entry = Archive.Park(profile, ArchivedProfile.ReasonDeleted, "", shortcuts.Count > 0);
                return "\"" + entry.Name + "\" is on the Deleted page - " + Archive.Humanise(entry.Bytes) + " kept." +
                    (String.IsNullOrEmpty(wasIn) ? "" : " It also left its project.");
            }
            catch (Exception error) { return Fail("delete " + profile.Name, error); }
        }

        // --------------------------------------------------- section actions --
        internal string PutInSection(string keys)
        {
            List<ProfileEntry> picked = FindMany(keys);
            if (picked.Count == 0) return "Tick the profiles you want in the project first.";
            if (!ChromeControl.EnsureClosed(owner, "putting profiles into a project")) return "";

            Project project = null;
            using (var chooser = new ChooseSectionDialog(picked.Count, Projects.All()))
            {
                if (chooser.ShowDialog(owner) != DialogResult.OK) return "";
                if (!chooser.WantsNew) project = chooser.Chosen;
            }
            if (project == null)
            {
                using (var dialog = new ProjectNameDialog("New project", null))
                {
                    if (dialog.ShowDialog(owner) != DialogResult.OK) return "";
                    project = Projects.Create(dialog.ProjectName, dialog.ShortTag, dialog.Format);
                }
            }
            try
            {
                foreach (ProfileEntry profile in picked) Projects.Join(profile, project);
                return picked.Count + (picked.Count == 1 ? " profile is" : " profiles are") +
                    " now in \"" + project.Name + "\", named like " + Projects.NameIn(project, "Admin") + ".";
            }
            catch (Exception error) { return Fail("put the profiles in that project", error); }
        }

        // A profile dragged onto a project bar, or out to the top of the list
        // (projectId ""). Only the app's list and the profile's name change,
        // so Chrome stays open; its own menu shows the new name once Chrome
        // next closes. what is "p:<key>" for an open profile, "a:<id>" for a
        // closed one.
        internal string MoveToProject(string what, string projectId)
        {
            what = what ?? "";
            Project target = String.IsNullOrEmpty(projectId) ? null : Projects.ById(projectId);
            if (!String.IsNullOrEmpty(projectId) && target == null) return "That project is gone.";

            if (what.StartsWith("a:"))
            {
                ArchivedProfile entry = Archive.ById(what.Substring(2));
                if (entry == null) return "That profile is no longer there.";
                if (target == null)
                    return "\"" + entry.Name + "\" is closed. Open it first, then drag it out of its project.";
                if (String.Equals(entry.Project, target.Id, StringComparison.OrdinalIgnoreCase)) return "";
                entry.BaseName = Projects.CleanBase(target, String.IsNullOrEmpty(entry.BaseName) ? entry.Name : entry.BaseName);
                entry.Project = target.Id;
                entry.Name = Projects.NameIn(target, entry.BaseName);
                Archive.Save();
                return "\"" + entry.BaseName + "\" is now a closed profile of \"" + target.Name + "\".";
            }

            ProfileEntry profile = Find(what.StartsWith("p:") ? what.Substring(2) : what);
            if (profile == null) return "That profile is no longer there.";
            string current = AppRecord.For(profile.Key).Project ?? "";
            if (String.Equals(current, target == null ? "" : target.Id, StringComparison.OrdinalIgnoreCase)) return "";
            try
            {
                if (current.Length > 0) Projects.Leave(profile);
                if (target != null) Projects.Join(profile, target);
                string later = ChromeLive.MainRunning() ? " Chrome's own menu shows the new name once Chrome is next closed." : "";
                return target == null
                    ? "\"" + profile.Name + "\" is out of its project." + later
                    : "\"" + profile.Name + "\" is now in \"" + target.Name + "\"." + later;
            }
            catch (Exception error) { return Fail("move " + profile.Name, error); }
        }

        // The selection bar's Remove from project: the ticked profiles leave
        // their projects and get their plain names back. Chrome stays open.
        internal string RemoveFromProject(string keys)
        {
            int moved = 0;
            foreach (ProfileEntry profile in FindMany(keys))
            {
                if (String.IsNullOrEmpty(AppRecord.For(profile.Key).Project)) continue;
                try { Projects.Leave(profile); moved++; }
                catch { }
            }
            if (moved == 0) return "None of the ticked profiles is in a project.";
            return (moved == 1 ? "1 profile is out of its project." : moved + " profiles are out of their projects.") +
                (ChromeLive.MainRunning() ? " Chrome's own menu shows the plain name once Chrome is next closed." : "");
        }

        // A desktop shortcut that opens the whole project in one click.
        internal string ProjectShortcut(string projectId, string colour)
        {
            Project project = Projects.ById(projectId);
            if (project == null) return "That project is gone.";
            try
            {
                string path = Shell.CreateProjectShortcut(project, colour);
                return "\"" + Path.GetFileNameWithoutExtension(path) + "\" is on your desktop. Double-click it to open the project.";
            }
            catch (Exception error) { return Fail("make that shortcut", error); }
        }

        // What the project's desktop shortcut does: closed profiles come back,
        // and when none are closed its windows come to the front.
        internal string OpenProjectQuietly(string projectId)
        {
            Project project = Projects.ById(projectId);
            if (project == null) return "That project is gone.";
            List<ArchivedProfile> parked = Archive.InProject(project.Id);
            string said = null;
            if (parked.Count > 0)
            {
                var ids = new List<string>();
                foreach (ArchivedProfile entry in parked) ids.Add(entry.Id);
                said = ReopenMembers(project.Id, String.Join("\u0001", ids.ToArray()));
            }
            // Members without a window start; the others come to the front.
            rows = ChromeData.ListAll();
            List<ProfileEntry> members = Projects.Members(project, rows);
            int shown = 0;
            foreach (ProfileEntry profile in members)
            {
                List<IntPtr> windows = Taskbar.WindowsWithAppId(Taskbar.AppIdFor(profile));
                if (windows.Count == 0) { try { ChromeLive.Launch(ChromeExe, profile); } catch { } }
                foreach (IntPtr window in windows) Taskbar.BringToFront(window);
                shown++;
            }
            if (said != null) return said;
            return shown == 0 ? "\"" + project.Name + "\" has no profiles yet." : "\"" + project.Name + "\" is open.";
        }

        // Park: the profile leaves Chrome with everything it holds and waits,
        // in its project or with the single profiles, until Unpark.
        internal string ParkProfile(string key)
        {
            rows = ChromeData.ListAll();
            ProfileEntry profile = rows.Find(delegate (ProfileEntry p) { return p.Key == key; });
            if (profile == null) return "That profile is gone.";
            Project project = Projects.ById(AppRecord.For(profile.Key).Project);
            if (project != null) return CloseMember(project.Id, key);
            if (!ChromeLive.FreeProfiles(owner, new List<ProfileEntry> { profile }, "parking \"" + profile.Name + "\"", true)) return "";
            try
            {
                List<string> shortcuts = Shell.ShortcutsFor(profile);
                foreach (string path in shortcuts) Shell.RemoveShortcut(path);
                Taskbar.Remove(profile);
                Archive.Park(profile, ArchivedProfile.ReasonParked, "", shortcuts.Count > 0);
                return "\"" + profile.Name + "\" is parked, with tabs, cookies and logins kept. Unpark brings it back.";
            }
            catch (Exception error) { return Fail("park " + profile.Name, error); }
        }

        internal string UnparkSingle(string id)
        {
            List<ArchivedProfile> chosen = FindArchived(id);
            if (chosen.Count == 0) return "That parked profile is gone.";
            rows = ChromeData.ListAll();
            string root = rows.Count > 0 ? rows[0].UserDataDir : ChromeData.UserDataRoot;
            ReopenPlan plan = Projects.Plan(null, chosen, rows, root);
            if (plan.Short)
            {
                DialogResult answer = MessageBox.Show(owner,
                    "No picture slot is free, so \"" + chosen[0].Name + "\" would come back without its picture " +
                    "(it is remembered and can be put on later). Unpark anyway?",
                    "Not enough picture slots", MessageBoxButtons.YesNo, MessageBoxIcon.Warning);
                if (answer != DialogResult.Yes) return "";
            }
            try { return String.Join("  ", Projects.Reopen(null, chosen, ChromeExe).ToArray()); }
            catch (Exception error) { return Fail("unpark it", error); }
        }

        // A project's windows only: Close shuts them, Open starts the ones
        // that have none. Parking is separate.
        internal string CloseProjectWindows(string projectId)
        {
            Project project = Projects.ById(projectId);
            if (project == null) return "That project is gone.";
            int closed = 0;
            foreach (ProfileEntry profile in Projects.Members(project, ChromeData.ListAll()))
                foreach (IntPtr window in Taskbar.WindowsWithAppId(Taskbar.AppIdFor(profile))) { Taskbar.CloseWindow(window); closed++; }
            return closed == 0 ? "\"" + project.Name + "\" has no window open." : "\"" + project.Name + "\" is closed.";
        }

        internal string OpenProjectWindows(string projectId)
        {
            Project project = Projects.ById(projectId);
            if (project == null) return "That project is gone.";
            int started = 0;
            foreach (ProfileEntry profile in Projects.Members(project, ChromeData.ListAll()))
            {
                List<IntPtr> windows = Taskbar.WindowsWithAppId(Taskbar.AppIdFor(profile));
                if (windows.Count == 0) { try { ChromeLive.Launch(ChromeExe, profile); started++; } catch { } }
                foreach (IntPtr window in windows) Taskbar.BringToFront(window);
            }
            return "\"" + project.Name + "\" is open.";
        }

        // Closes a profile's Chrome windows and nothing else: it stays in
        // Chrome, ready to open again with its tabs.
        internal string CloseWindows(string key)
        {
            rows = ChromeData.ListAll();
            ProfileEntry profile = rows.Find(delegate (ProfileEntry p) { return p.Key == key; });
            if (profile == null) return "That profile is gone.";
            List<IntPtr> windows = Taskbar.WindowsWithAppId(Taskbar.AppIdFor(profile));
            if (windows.Count == 0) return "\"" + profile.Name + "\" has no window open.";
            foreach (IntPtr window in windows) Taskbar.CloseWindow(window);
            return "\"" + profile.Name + "\" is closed.";
        }

        internal string NewSection()
        {
            using (var dialog = new ProjectNameDialog("New project", null))
            {
                if (dialog.ShowDialog(owner) != DialogResult.OK) return "";
                Project project = Projects.Create(dialog.ProjectName, dialog.ShortTag, dialog.Format);
                return "\"" + project.Name + "\" is ready. Drag profiles onto its bar to fill it.";
            }
        }

        internal string OpenMembers(string sectionId, string keys)
        {
            Project project = Projects.ById(sectionId);
            if (project == null) return "That project is gone.";
            return OpenMany(keys);
        }

        internal string CloseSection(string sectionId)
        {
            Project project = Projects.ById(sectionId);
            if (project == null) return "That project is gone.";
            List<ProfileEntry> members = Projects.Members(project, rows);
            if (members.Count == 0)
                return "\"" + project.Name + "\" has no open profiles in it.";
            bool chromeOpen = ChromeLive.MainRunning();
            DialogResult answer = MessageBox.Show(owner,
                "Close \"" + project.Name + "\"?\r\n\r\n" +
                members.Count + " profiles leave Chrome and are parked with everything they hold - tabs, " +
                "cookies, logins, bookmarks and history. Their picture slots go back into the pool, and the " +
                "desktop shortcuts pointing at them are taken away.\r\n\r\n" +
                (chromeOpen ? "Chrome can stay open: only this project's windows close. " : "") +
                "Reopen the project whenever you want them back.",
                "Close project", MessageBoxButtons.YesNo, MessageBoxIcon.Question);
            if (answer != DialogResult.Yes) return "";
            if (!ChromeLive.FreeProfiles(owner, members, "closing \"" + project.Name + "\"", false)) return "";

            try
            {
                int parked = Projects.Close(project, rows);
                return "\"" + project.Name + "\" is closed. " + parked + " profiles parked.";
            }
            catch (Exception error) { return Fail("close the project", error); }
        }

        // Parks one profile of a section. Nothing is lost and it comes back
        // with Open, so there is no question to answer beyond closing Chrome.
        internal string CloseMember(string sectionId, string key)
        {
            Project project = Projects.ById(sectionId);
            if (project == null) return "That project is gone.";
            ProfileEntry profile = null;
            foreach (ProfileEntry member in Projects.Members(project, rows))
                if (String.Equals(member.Key, key, StringComparison.OrdinalIgnoreCase)) profile = member;
            if (profile == null) return "That profile is no longer open in this project.";
            if (!ChromeLive.FreeProfiles(owner, new List<ProfileEntry> { profile }, "closing \"" + profile.Name + "\"", true)) return "";
            try
            {
                Projects.CloseOne(project, profile);
                return "\"" + profile.Name + "\" is parked in \"" + project.Name + "\", with tabs, cookies and logins kept.";
            }
            catch (Exception error) { return Fail("close " + profile.Name, error); }
        }

        internal string ReopenMembers(string sectionId, string ids)
        {
            Project project = Projects.ById(sectionId);
            if (project == null) return "That project is gone.";
            List<ArchivedProfile> chosen = FindArchived(ids);
            if (chosen.Count == 0) return "Tick the profiles you want back first.";
            // Chrome can stay open. They come back without opening.

            string root = rows.Count > 0 ? rows[0].UserDataDir : ChromeData.UserDataRoot;
            ReopenPlan plan = Projects.Plan(project, chosen, rows, root);
            if (plan.Short)
            {
                DialogResult answer = MessageBox.Show(owner,
                    "This project needs " + plan.NewIconsNeeded + " picture slots, and only " +
                    plan.SlotsFree + " are free.\r\n\r\n" +
                    "Reopen anyway? " + String.Join(", ", plan.WithoutPicture.ToArray()) +
                    " will come back without a picture. Everything else - tabs, cookies and logins - comes back " +
                    "either way, and the picture is remembered so you can put it on once a slot frees up.\r\n\r\n" +
                    "Choose No to close another project first.",
                    "Not enough picture slots", MessageBoxButtons.YesNo, MessageBoxIcon.Warning);
                if (answer != DialogResult.Yes) return "";
            }
            try
            {
                List<string> said = Projects.Reopen(project, chosen, ChromeExe);
                return String.Join("  ", said.ToArray());
            }
            catch (Exception error) { return Fail("reopen the project", error); }
        }

        internal string RenameSection(string sectionId)
        {
            Project project = Projects.ById(sectionId);
            if (project == null) return "That project is gone.";
            using (var dialog = new ProjectNameDialog("Rename project", project))
            {
                if (dialog.ShowDialog(owner) != DialogResult.OK) return "";
                if (!ChromeControl.EnsureClosed(owner, "renaming a project")) return "";
                try
                {
                    project.Name = dialog.ProjectName;
                    project.Tag = dialog.ShortTag;
                    project.Format = dialog.Format;
                    Projects.Save();
                    // Every open member wears the tag, so they all need renaming.
                    foreach (ProfileEntry profile in Projects.Members(project, rows))
                        ChromeData.Rename(profile, Projects.NameIn(project, Projects.BaseNameOf(profile)));
                    return "Project is now \"" + project.Name + "\", with profiles named like " +
                        Projects.NameIn(project, "Admin") + ".";
                }
                catch (Exception error) { return Fail("rename the project", error); }
            }
        }

        internal string UngroupSection(string sectionId)
        {
            Project project = Projects.ById(sectionId);
            if (project == null) return "That project is gone.";
            List<ProfileEntry> members = Projects.Members(project, rows);
            List<ArchivedProfile> parked = Archive.InProject(project.Id);
            if (parked.Count > 0)
            {
                MessageBox.Show(owner,
                    "\"" + project.Name + "\" still has " + parked.Count + " parked profiles.\r\n\r\n" +
                    "Reopen the project first, so nothing is left stranded in the archive.",
                    "Project still has data", MessageBoxButtons.OK, MessageBoxIcon.Information);
                return "";
            }
            DialogResult answer = MessageBox.Show(owner,
                "Ungroup \"" + project.Name + "\"?\r\n\r\n" +
                (members.Count == 0
                    ? "It is empty, so nothing else changes."
                    : members.Count + " profiles stay exactly where they are. They just lose the \"" +
                      project.Tag + ", \" in front of their names."),
                "Ungroup project", MessageBoxButtons.YesNo, MessageBoxIcon.Question);
            if (answer != DialogResult.Yes) return "";

            if (members.Count > 0 && !ChromeControl.EnsureClosed(owner, "ungrouping a project")) return "";
            try
            {
                foreach (ProfileEntry profile in members) Projects.Leave(profile);
                Projects.Remove(project);
                return "\"" + project.Name + "\" is gone. Its profiles kept their data and their plain names.";
            }
            catch (Exception error) { return Fail("ungroup the project", error); }
        }

        // Clears a whole section out of Chrome so the next one can be tested,
        // putting every profile on the Deleted page rather than destroying them.
        internal string DeleteSection(string sectionId)
        {
            Project project = Projects.ById(sectionId);
            if (project == null) return "That project is gone.";
            List<ProfileEntry> members = Projects.Members(project, rows);
            List<ArchivedProfile> parked = Archive.InProject(project.Id);
            if (members.Count == 0 && parked.Count == 0) return UngroupSection(sectionId);
            if (members.Count == 0)
            {
                MessageBox.Show(owner,
                    "\"" + project.Name + "\" is closed: its " + parked.Count + " profiles are parked, not deleted.\r\n\r\n" +
                    "Parked profiles are protected, so Delete leaves them alone. To delete them, reopen the " +
                    "project first, then delete it.",
                    "Project is parked", MessageBoxButtons.OK, MessageBoxIcon.Information);
                return "";
            }
            if (!ChromeControl.EnsureClosed(owner, "deleting a project")) return "";

            DialogResult answer = MessageBox.Show(owner,
                "Delete the " + members.Count + " open profiles in \"" + project.Name + "\"?\r\n\r\n" +
                "They leave Chrome and land on the Deleted page with their tabs, cookies, logins, bookmarks " +
                "and history, ready to restore." +
                (parked.Count > 0
                    ? "\r\n\r\nIts " + parked.Count + " parked profiles are not touched: they stay in the project."
                    : " The project disappears with them."),
                "Delete project", MessageBoxButtons.YesNo, MessageBoxIcon.Question);
            if (answer != DialogResult.Yes) return "";

            try
            {
                string name = project.Name;
                int keptParked;
                int sent = Projects.DeleteWholeSection(project, rows, out keptParked);
                string said = sent + (sent == 1 ? " profile is" : " profiles are") + " waiting on the Deleted page.";
                return keptParked > 0
                    ? said + " \"" + name + "\" stays, holding its " + keptParked + " parked profiles."
                    : "\"" + name + "\" is gone. " + said;
            }
            catch (Exception error) { return Fail("delete the project", error); }
        }

        // --------------------------------------------------- archive actions --
        internal string RestoreDeleted(string id)
        {
            ArchivedProfile entry = Archive.ById(id);
            if (entry == null) return "That archived profile is gone.";
            if (!ChromeControl.EnsureClosed(owner, "restoring a profile")) return "";
            DialogResult answer = MessageBox.Show(owner,
                "Bring \"" + entry.Name + "\" back into Chrome?\r\n\r\n" +
                (entry.Complete
                    ? "Everything comes back: tabs, cookies, logins, bookmarks and history."
                    : "This one was deleted inside Chrome, so only the safety copy exists: tabs, cookies, " +
                      "logins, bookmarks and history come back, but not its extensions or the data websites " +
                      "kept on this computer."),
                "Restore profile", MessageBoxButtons.YesNo, MessageBoxIcon.Question);
            if (answer != DialogResult.Yes) return "";

            string name = entry.Name;
            if (ChromeData.NameExists(name))
            {
                string stem = name;
                int n = 2;
                while (ChromeData.NameExists(stem + " (" + n + ")")) n++;
                DialogResult twin = MessageBox.Show(owner,
                    "A profile called \"" + stem + "\" is already in Chrome.\r\n\r\n" +
                    "Restoring this copy would leave you with two profiles wearing the same name, " +
                    "which Chrome's panel gives you no way to tell apart.\r\n\r\n" +
                    "Bring it back as \"" + stem + " (" + n + ")\" instead?",
                    "That name is taken", MessageBoxButtons.YesNo, MessageBoxIcon.Warning);
                if (twin != DialogResult.Yes) return "";
                name = stem + " (" + n + ")";
            }

            try
            {
                ProfileEntry made = Archive.Bring(entry, name, null);
                string note = "";
                string art = Pictures.Locate(entry.PicturePath, entry.SourceSha);
                if (art != null)
                {
                    try
                    {
                        Pictures.ApplyPicture(made, art, ChromeExe, ChromeData.ListAll());
                        note = " Its picture is back on.";
                    }
                    catch
                    {
                        Pictures.Remember(made, art);
                        note = " No picture slot was free, so it came back plain - the picture is remembered.";
                    }
                }
                // The copy stays until the user says otherwise, so a profile
                // Chrome later refuses to keep is not lost with it.
                Archive.KeepAfterRestore(entry, name, made.Key);
                return "\"" + name + "\" is back in Chrome." + note;
            }
            catch (Exception error) { return Fail("restore " + entry.Name, error); }
        }

        // ------------------------------------------------- backup to a file --
        internal string BackupProfiles()
        {
            BackupFile all = BackupFile.OfThisPc();
            if (all.Items.Count == 0) return "There are no profiles to back up yet.";
            List<BackupItem> chosen;
            using (var pick = new ChooseProfilesDialog("Back up", "Choose what to back up",
                "Tabs, bookmarks, history, settings, extensions and pictures go into one file. Logins work again only on this " +
                "computer: Chrome locks them to it. Keep the file private, as it holds your browsing data.", all, "Back up..."))
            {
                if (pick.ShowDialog(owner) != DialogResult.OK) return "";
                chosen = pick.Chosen;
            }
            string path;
            using (var save = new SaveFileDialog { Title = "Save the backup",
                FileName = "Chrome profiles " + DateTime.Now.ToString("yyyy-MM-dd", System.Globalization.CultureInfo.InvariantCulture) + BackupFile.Extension,
                Filter = "Chrome Profile Studio backup (*" + BackupFile.Extension + ")|*" + BackupFile.Extension,
                AddExtension = true, OverwritePrompt = true })
            {
                if (save.ShowDialog(owner) != DialogResult.OK) return "";
                path = save.FileName;
            }
            // Chrome locks the cookies and history of each profile it has open.
            // Those profiles close for the backup and open again after it; the
            // rest of Chrome is left alone.
            ChromeLive.Recheck();
            var held = new List<ProfileEntry>();
            var reopen = new List<ProfileEntry>();
            if (ChromeLive.MainRunning())
                foreach (ProfileEntry profile in ChromeData.ListAll())
                {
                    if (!chosen.Exists(delegate(BackupItem i) { return !i.Parked && i.Source == profile.FolderPath; })) continue;
                    bool windows = Taskbar.WindowsWithAppId(Taskbar.AppIdFor(profile)).Count > 0;
                    if (windows) reopen.Add(profile);
                    if (windows || !ChromeLive.Readable(profile.FolderPath)) held.Add(profile);
                }
            if (!ChromeLive.FreeProfiles(owner, held, "the backup", true, ChromeLive.Readable)) return "";
            try { return SaveBackup(all, chosen, path); }
            finally
            {
                foreach (ProfileEntry profile in reopen) { ChromeLive.Launch(ChromeExe, profile); System.Threading.Thread.Sleep(400); }
            }
        }

        private string SaveBackup(BackupFile all, List<BackupItem> chosen, string path)
        {

            all.Items = chosen;
            all.Projects = all.Projects.FindAll(delegate(Project p) { return chosen.Exists(delegate(BackupItem i) { return i.ProjectId == p.Id; }); });
            var missed = new List<string>();
            try { if (!ProgressDialog.Run(owner, "Backing up", delegate(Action<string, int> say) { missed = all.Save(path, say); })) return "Backup stopped. No file was saved."; }
            catch (IOException error) { return Fail("save the backup", error); }

            string said = Count(chosen.Count) + " backed up to " + Path.GetFileName(path) + " (" + Archive.Humanise(new FileInfo(path).Length) + ").";
            if (missed.Count > 0)
            {
                MessageBox.Show(owner, said + "\r\n\r\n" + missed.Count + " file(s) could not be read and are not in it, for example:\r\n" + missed[0] +
                    "\r\n\r\nIf one of these profiles was opened during the backup, make the backup again.",
                    "Backup is incomplete", MessageBoxButtons.OK, MessageBoxIcon.Warning);
                said += " " + missed.Count + " file(s) were left out.";
            }
            return said;
        }

        internal string RestoreBackup()
        {
            if (!ChromeReady()) return "";
            string path;
            using (var drop = new DropBackupDialog())
            {
                if (drop.ShowDialog(owner) != DialogResult.OK) return "";
                path = drop.Picked;
            }
            BackupFile file;
            try { file = BackupFile.Read(path); }
            catch (Exception error)
            {
                MessageBox.Show(owner, error.Message, "Cannot restore this file", MessageBoxButtons.OK, MessageBoxIcon.Warning);
                return "";
            }
            if (file.Items.Count == 0) return "That backup holds no profiles.";
            bool sameKey = file.KeyId.Length > 0 && file.KeyId == BackupFile.CurrentKeyId();

            List<BackupItem> chosen;
            using (var pick = new ChooseProfilesDialog("Restore", "Choose what to restore",
                (sameKey ? "This backup was made on this computer, so logins come back too."
                    : "This backup is from another computer, so you will need to sign in to websites again: Chrome locks logins to the computer they were saved on.") +
                " Nothing you have now is replaced; a name already in use gets a number.", file, "Restore"))
            {
                if (pick.ShowDialog(owner) != DialogResult.OK) return "";
                chosen = pick.Chosen;
            }

            long needed = 0;
            foreach (BackupItem item in chosen) needed += item.Bytes;
            try
            {
                long free = new DriveInfo(Path.GetPathRoot(Path.GetFullPath(Archive.Root))).AvailableFreeSpace;
                if (free < needed + 200L * 1024 * 1024)
                    return "Not enough disk space: this needs about " + Archive.Humanise(needed) + ", and " + Archive.Humanise(free) + " is free.";
            }
            catch (ArgumentException) { }
            // Works with Chrome open too, the way unparking does.
            if (!ChromeControl.IsRunning()) ChromeLive.Apply();
            List<ArchivedProfile> made = null;
            try { if (!ProgressDialog.Run(owner, "Restoring", delegate(Action<string, int> say) { made = file.Unpack(chosen, say); })) return "Restore stopped. Nothing was changed."; }
            catch (IOException error) { return Fail("restore the backup", error); }

            List<string> said;
            Cursor.Current = Cursors.WaitCursor;
            try { said = file.PutBack(chosen, made, ChromeExe); }
            finally { Cursor.Current = Cursors.Default; }
            said.Insert(0, Count(chosen.Count) + " restored." + (ChromeLive.MainRunning() ? " Open them from the list; Chrome's own menu shows them all once Chrome is next closed." : ""));
            if (!sameKey) OfferExtensions(chosen, made);
            return String.Join("  ", said.ToArray());
        }

        // Chrome may not accept another computer's extension list. It has to
        // add them itself, so the most the app can do is open their pages.
        private void OfferExtensions(List<BackupItem> chosen, List<ArchivedProfile> made)
        {
            int profiles = 0, pages = 0;
            for (int i = 0; i < chosen.Count; i++)
                if (made[i].Restored && chosen[i].Extensions.Count > 0) { profiles++; pages += chosen[i].Extensions.Count; }
            if (pages == 0) return;
            DialogResult answer = MessageBox.Show(owner,
                "Chrome may remove extensions that came from another computer, and then they have to be added again.\r\n\r\n" +
                "Open their Chrome Web Store pages now? That is " + pages + " tab(s) in " + profiles + " profile(s).",
                "Extensions", MessageBoxButtons.YesNo, MessageBoxIcon.Question);
            if (answer != DialogResult.Yes) return;
            for (int i = 0; i < chosen.Count; i++)
            {
                if (!made[i].Restored || chosen[i].Extensions.Count == 0) continue;
                ProfileEntry profile = ChromeData.Find(made[i].RestoredKey);
                if (profile == null) continue;
                var sites = new List<string>();
                foreach (string id in chosen[i].Extensions) sites.Add("https://chromewebstore.google.com/detail/" + id);
                ChromeData.Launch(ChromeExe, profile, String.Join(" ", sites.ToArray()));
                System.Threading.Thread.Sleep(900);
            }
        }

        private static string Count(int profiles) { return profiles == 1 ? "1 profile" : profiles + " profiles"; }

        // The one thing here that cannot be undone, so it asks for the name.
        internal string ForgetDeleted(string id)
        {
            ArchivedProfile entry = Archive.ById(id);
            if (entry == null) return "That archived profile is gone.";
            using (var dialog = new TypeNameDialog(entry.Name, Archive.Humanise(entry.Bytes)))
            {
                if (dialog.ShowDialog(owner) != DialogResult.OK) return "";
            }
            try
            {
                string name = entry.Name;
                Archive.Forget(entry);
                return "\"" + name + "\" is gone for good.";
            }
            catch (Exception error) { return Fail("delete it", error); }
        }

        // -------------------------------------------------------- thumbnails --
        private static string DataUri(Image picture)
        {
            if (picture == null) return "";
            try
            {
                using (var memory = new MemoryStream())
                {
                    picture.Save(memory, System.Drawing.Imaging.ImageFormat.Png);
                    return "data:image/png;base64," + Convert.ToBase64String(memory.ToArray());
                }
            }
            catch { return ""; }
            finally { picture.Dispose(); }
        }

        private static Image Thumbnail(ProfileEntry profile)
        {
            if (profile.GooglePhoto != null)
                try
                {
                    using (var stream = new FileStream(profile.GooglePhoto, FileMode.Open, FileAccess.Read, FileShare.ReadWrite))
                    using (Image photo = Image.FromStream(stream))
                        return RoundThumb(photo, 44);
                }
                catch { }
            try
            {
                string file = AvatarCatalog.FileForIndex(profile.AvatarIndex);
                if (file != null)
                {
                    string path = Path.Combine(Pictures.AvatarsFolder(profile.UserDataDir), file);
                    if (File.Exists(path))
                    {
                        using (var stream = new FileStream(path, FileMode.Open, FileAccess.Read))
                        using (Image source = Image.FromStream(stream))
                            return RoundThumb(source, 44);
                    }
                }
            }
            catch { }
            // The profile's own name, not the display name: every member of a
            // section starts with the same tag, so the tag's letter tells you
            // nothing about which profile you are looking at.
            return PlaceholderThumb(Projects.BaseNameOf(profile), 44);
        }

        private static Image SlotThumbnail(string userDataDir, int slot)
        {
            try
            {
                string file = AvatarCatalog.FileForIndex(slot);
                if (file != null && !String.IsNullOrEmpty(userDataDir))
                {
                    string path = Path.Combine(Pictures.AvatarsFolder(userDataDir), file);
                    if (File.Exists(path))
                    {
                        using (var stream = new FileStream(path, FileMode.Open, FileAccess.Read))
                        using (Image source = Image.FromStream(stream))
                            return RoundThumb(source, 40);
                    }
                }
            }
            catch { }
            return PlaceholderThumb("?", 40);
        }

        private static Image ArchivedThumbnail(ArchivedProfile entry)
        {
            try
            {
                string art = Pictures.Locate(entry.PicturePath, entry.SourceSha);
                if (art != null)
                    using (Bitmap square = Pictures.LoadSquare(art, 88))
                        return RoundThumb(square, 44);
            }
            catch { }
            return PlaceholderThumb(String.IsNullOrEmpty(entry.BaseName) ? entry.Name : entry.BaseName, 44);
        }

        private static Image RoundThumb(Image source, int size)
        {
            var result = new Bitmap(size, size);
            using (Graphics g = Graphics.FromImage(result))
            using (var clip = new GraphicsPath())
            {
                g.SmoothingMode = SmoothingMode.AntiAlias;
                g.InterpolationMode = InterpolationMode.HighQualityBicubic;
                clip.AddEllipse(0, 0, size - 1, size - 1);
                g.SetClip(clip);
                g.DrawImage(source, new Rectangle(0, 0, size, size));
            }
            return result;
        }

        private static Image PlaceholderThumb(string name, int size)
        {
            var result = new Bitmap(size, size);
            using (Graphics g = Graphics.FromImage(result))
            {
                g.SmoothingMode = SmoothingMode.AntiAlias;
                using (var brush = new SolidBrush(Color.FromArgb(237, 235, 254)))
                    g.FillEllipse(brush, 0, 0, size - 1, size - 1);
                string letter = String.IsNullOrEmpty(name) ? "?" : name.Substring(0, 1).ToUpperInvariant();
                using (var font = new Font(Skin.Face, size * 0.44f, FontStyle.Bold, GraphicsUnit.Pixel))
                using (var brush = new SolidBrush(Color.FromArgb(91, 71, 214)))
                using (var format = new StringFormat())
                {
                    format.Alignment = StringAlignment.Center;
                    format.LineAlignment = StringAlignment.Center;
                    g.DrawString(letter, font, brush, new RectangleF(0, 0, size, size), format);
                }
            }
            return result;
        }
    }
}
