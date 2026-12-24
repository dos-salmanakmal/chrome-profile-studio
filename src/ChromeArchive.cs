using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;

namespace ChromeProfileStudio
{
    // ------------------------------------------------------ what is stored --
    // A profile that has left Chrome but whose data the app still holds: either
    // deleted by hand, or parked because its project was closed.
    internal sealed class ArchivedProfile
    {
        public const string ReasonDeleted = "deleted";
        public const string ReasonParked = "parked";

        public string Id = "";                  // folder name inside the archive
        public string Name = "";                // the name Chrome showed
        public string BaseName = "";            // the name without a project tag
        public string Website = "";
        public string PicturePath = "";         // the picture file the user chose
        public string SourceSha = "";
        public int OriginalAvatarIndex = -1;
        public string Project = "";             // empty for an ordinary deletion
        public string Reason = ReasonDeleted;
        public string When = "";
        public long Bytes;
        // False when the data came from the background safety copy rather than
        // a proper archive, which happens when Chrome did the deleting.
        public bool Complete = true;
        public bool HadShortcut;
        // Set when the profile has been put back into Chrome. The copy is kept
        // all the same: a profile this app writes into Chrome's list is not
        // safe until Chrome has started, seen it and shut down again, because
        // a Chrome that was already running writes its own list back on exit
        // and takes the folders it does not recognise with it. Throwing the
        // copy away at the moment of restoring is how the only copy of a
        // profile can be lost to a shutdown hours later.
        public bool Restored;
        public string RestoredAs = "";
        // The Chrome key of the profile it was restored into, so a later
        // delete or close of that profile can retire this older copy.
        public string RestoredKey = "";
        // From a backup file, which is itself the copy to fall back on: the
        // data moves into Chrome instead of being copied. Not saved.
        public bool MoveIn;

        public string FolderPath { get { return Path.Combine(Archive.Root, Id); } }

        public DateTime WhenLocal
        {
            get
            {
                DateTime parsed;
                if (DateTime.TryParse(When, CultureInfo.InvariantCulture, DateTimeStyles.None, out parsed)) return parsed;
                return DateTime.MinValue;
            }
        }
    }

    // Extension files can sit deeper than the 260 characters Windows allows by
    // default, and were left behind or stopped a copy. Paths written this way
    // have no such limit, once Allow has run.
    internal static class LongPath
    {
        // Before anything else touches a path: .NET decides only once.
        public static void Allow()
        {
            AppContext.SetSwitch("Switch.System.IO.UseLegacyPathHandling", false);
            AppContext.SetSwitch("Switch.System.IO.BlockLongPaths", false);
        }

        public static string Of(string path)
        {
            if (path.StartsWith(@"\\?\")) return path;
            path = Path.GetFullPath(path);
            return path.StartsWith(@"\\") ? @"\\?\UNC\" + path.Substring(2) : @"\\?\" + path;
        }
    }

    internal static class Archive
    {
        // Chrome rebuilds every one of these by itself, and together they are
        // about four fifths of a profile's size.
        private static readonly string[] ThrowawayFolders =
        {
            "Cache", "Code Cache", "GPUCache", "Service Worker", "GrShaderCache",
            "ShaderCache", "GraphiteDawnCache", "DawnCache", "DawnGraphiteCache",
            "DawnWebGPUCache", "Shared Dictionary", "component_crx_cache",
            "extensions_crx_cache", "optimization_guide_prediction_model_downloads"
        };

        // The small, valuable part of a profile: tabs, cookies, logins,
        // bookmarks and history. Measured at 141 MB across seven profiles.
        private static readonly string[] EssentialFiles =
        {
            "Bookmarks", "History", "Login Data", "Login Data For Account", "Web Data",
            "Preferences", "Secure Preferences", "Favicons", "Top Sites", "Shortcuts",
            "Affiliation Database"
        };

        private static readonly string[] EssentialFolders =
        {
            "Sessions", "Sessions_Encrypted", "Network"
        };

        private static string rootOverride;

        // Deliberately under LocalAppData and not beside the app: the app lives
        // in the user's OneDrive Desktop folder, so an archive there would
        // upload a gigabyte of browser data to their cloud storage.
        public static string Root
        {
            get
            {
                if (rootOverride != null) return rootOverride;
                return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                    "ChromeProfileStudio", "Archive");
            }
            set { rootOverride = value; index = null; }
        }

        public static string SafetyRoot
        {
            get { return Path.Combine(Path.GetDirectoryName(Root.TrimEnd('\\')), "Safety"); }
        }

        private static string IndexPath { get { return Path.Combine(Root, "archive.json"); } }

        private static List<ArchivedProfile> index;
        // Profiles this app parked or deleted itself. Chrome never reuses a
        // profile folder name, so a key here is settled forever. Without this
        // the background safety copy can write a copy back moments after
        // parking removed it, and that orphan then looks exactly like a
        // profile Chrome deleted - producing a phantom that duplicates a live
        // profile when restored.
        private static HashSet<string> handled;

        // ------------------------------------------------------- the index --
        public static List<ArchivedProfile> All()
        {
            if (index != null) return index;
            if (handled == null) handled = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            index = Parse(handled);
            return index;
        }

        // Reads the file as it stands now, without disturbing what is already
        // in memory, so a save can tell its own changes from another run's.
        private static List<ArchivedProfile> Parse(HashSet<string> handledInto)
        {
            var found = new List<ArchivedProfile>();
            try
            {
                var root = Jsn.Read(IndexPath);
                object handledValue;
                if (root.TryGetValue("handled", out handledValue))
                {
                    var keys = handledValue as object[];
                    if (keys != null)
                        foreach (object key in keys)
                        {
                            string text = Convert.ToString(key);
                            if (!String.IsNullOrEmpty(text)) handledInto.Add(text);
                        }
                }
                object listValue;
                if (!root.TryGetValue("profiles", out listValue)) return found;
                var items = listValue as object[];
                if (items == null) return found;
                foreach (object item in items)
                {
                    var values = item as Dictionary<string, object>;
                    if (values == null) continue;
                    var entry = new ArchivedProfile();
                    entry.Id = Jsn.Str(values, "id") ?? "";
                    entry.Name = Jsn.Str(values, "name") ?? "";
                    entry.BaseName = Jsn.Str(values, "baseName") ?? "";
                    entry.Website = Jsn.Str(values, "website") ?? "";
                    entry.PicturePath = Jsn.Str(values, "picture") ?? "";
                    entry.SourceSha = Jsn.Str(values, "sourceSha") ?? "";
                    entry.OriginalAvatarIndex = Jsn.Int(values, "originalAvatarIndex", -1);
                    entry.Project = Jsn.Str(values, "project") ?? "";
                    entry.Reason = Jsn.Str(values, "reason") ?? ArchivedProfile.ReasonDeleted;
                    entry.When = Jsn.Str(values, "when") ?? "";
                    entry.Bytes = Convert.ToInt64(Jsn.Int(values, "kb", 0)) * 1024L;
                    entry.Complete = Jsn.Int(values, "complete", 1) != 0;
                    entry.Restored = Jsn.Int(values, "restored", 0) != 0;
                    entry.RestoredAs = Jsn.Str(values, "restoredAs") ?? "";
                    entry.RestoredKey = Jsn.Str(values, "restoredKey") ?? "";
                    entry.HadShortcut = Jsn.Int(values, "shortcut", 0) != 0;
                    if (entry.Id.Length > 0) found.Add(entry);
                }
            }
            catch { }
            return found;
        }

        public static HashSet<string> Handled()
        {
            if (handled != null) return handled;
            handled = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            All();      // loads the index, which carries the list
            return handled;
        }

        public static List<string> HandledDirs()
        {
            All();
            var dirs = new List<string>();
            foreach (string key in handled) dirs.Add(key.Substring(key.LastIndexOf('|') + 1));
            return dirs;
        }

        public static bool WasHandled(string key)
        {
            return !String.IsNullOrEmpty(key) && Handled().Contains(key);
        }

        public static void MarkHandled(string key)
        {
            if (String.IsNullOrEmpty(key)) return;
            Handled().Add(key);
        }

        public static void Save()
        {
            try
            {
                Directory.CreateDirectory(Root);

                // Two of our own processes can hold the index at once - the
                // window and a one-off run - and whoever saved last used to
                // erase what the other had written. A park loses its entry
                // that way while its folder stays on disk, and a closed
                // section's data becomes unreachable: it happened here on
                // 10 December. So the file is re-read and anything only it
                // knows about is kept, as long as the copy it names is really
                // there. An entry whose folder has gone was deliberately
                // forgotten, and stays forgotten.
                List<ArchivedProfile> mine = All();
                foreach (ArchivedProfile other in Parse(Handled()))
                {
                    if (ById(other.Id) != null) continue;
                    if (!Directory.Exists(other.FolderPath)) continue;
                    mine.Add(other);
                }

                var items = new List<object>();
                foreach (ArchivedProfile entry in All())
                {
                    var values = new Dictionary<string, object>();
                    values["id"] = entry.Id;
                    values["name"] = entry.Name;
                    values["baseName"] = entry.BaseName;
                    values["website"] = entry.Website;
                    values["picture"] = entry.PicturePath;
                    values["sourceSha"] = entry.SourceSha;
                    values["originalAvatarIndex"] = entry.OriginalAvatarIndex;
                    values["project"] = entry.Project;
                    values["reason"] = entry.Reason;
                    values["when"] = entry.When;
                    values["kb"] = (int)(entry.Bytes / 1024L);
                    values["complete"] = entry.Complete ? 1 : 0;
                    values["restored"] = entry.Restored ? 1 : 0;
                    values["restoredAs"] = entry.RestoredAs ?? "";
                    values["restoredKey"] = entry.RestoredKey ?? "";
                    values["shortcut"] = entry.HadShortcut ? 1 : 0;
                    items.Add(values);
                }
                var root = new Dictionary<string, object>();
                root["profiles"] = items.ToArray();
                var keys = new List<object>();
                foreach (string key in Handled()) keys.Add(key);
                root["handled"] = keys.ToArray();
                Jsn.Write(IndexPath, root);
            }
            catch { }
        }

        public static ArchivedProfile ById(string id)
        {
            foreach (ArchivedProfile entry in All())
                if (String.Equals(entry.Id, id, StringComparison.OrdinalIgnoreCase)) return entry;
            return null;
        }

        public static List<ArchivedProfile> Deleted()
        {
            var found = new List<ArchivedProfile>();
            foreach (ArchivedProfile entry in All())
                if (entry.Reason == ArchivedProfile.ReasonDeleted) found.Add(entry);
            found.Sort(delegate(ArchivedProfile a, ArchivedProfile b) { return b.When.CompareTo(a.When); });
            return found;
        }

        public static List<ArchivedProfile> InProject(string project)
        {
            var found = new List<ArchivedProfile>();
            foreach (ArchivedProfile entry in All())
                if (entry.Reason == ArchivedProfile.ReasonParked && !entry.Restored
                    && String.Equals(entry.Project, project, StringComparison.OrdinalIgnoreCase)) found.Add(entry);
            found.Sort(delegate(ArchivedProfile a, ArchivedProfile b) { return String.Compare(a.Name, b.Name, StringComparison.CurrentCultureIgnoreCase); });
            return found;
        }

        public static long TotalBytes()
        {
            long total = 0;
            foreach (ArchivedProfile entry in All()) total += entry.Bytes;
            return total;
        }

        public static string Humanise(long bytes)
        {
            if (bytes >= 1024L * 1024L * 1024L)
                return (bytes / (1024.0 * 1024.0 * 1024.0)).ToString("0.0", CultureInfo.CurrentCulture) + " GB";
            if (bytes >= 1024L * 1024L)
                return (bytes / (1024.0 * 1024.0)).ToString("0", CultureInfo.CurrentCulture) + " MB";
            return Math.Max(1L, bytes / 1024L) + " KB";
        }

        // ------------------------------------------------------- archiving --
        internal static string MakeId(string name)
        {
            var safe = new StringBuilder();
            foreach (char c in name)
            {
                if (Char.IsLetterOrDigit(c)) safe.Append(c);
                else if (safe.Length > 0 && safe[safe.Length - 1] != '-') safe.Append('-');
            }
            string stem = safe.ToString().Trim('-');
            if (stem.Length == 0) stem = "profile";
            if (stem.Length > 40) stem = stem.Substring(0, 40);
            string candidate = stem + "-" + DateTime.Now.ToString("yyyyMMdd-HHmmss", CultureInfo.InvariantCulture);
            int suffix = 2;
            while (ById(candidate) != null || Directory.Exists(Path.Combine(Root, candidate)))
            {
                candidate = stem + "-" + DateTime.Now.ToString("yyyyMMdd-HHmmss", CultureInfo.InvariantCulture) + "-" + suffix;
                suffix++;
            }
            return candidate;
        }

        internal static bool IsThrowaway(string folderName)
        {
            foreach (string name in ThrowawayFolders)
                if (String.Equals(name, folderName, StringComparison.OrdinalIgnoreCase)) return true;
            return false;
        }

        // Copies a profile folder, leaving out what Chrome rebuilds by itself.
        // Returns the number of bytes written.
        public static long CopyKeeping(string source, string target)
        {
            long written = 0;
            source = LongPath.Of(source);
            target = LongPath.Of(target);
            Directory.CreateDirectory(target);
            foreach (string file in Directory.GetFiles(source))
            {
                try
                {
                    string into = Path.Combine(target, Path.GetFileName(file));
                    File.Copy(file, into, true);
                    written += new FileInfo(into).Length;
                }
                catch { }   // a file Chrome still holds open is not worth failing over
            }
            foreach (string folder in Directory.GetDirectories(source))
            {
                string name = Path.GetFileName(folder);
                if (IsThrowaway(name)) continue;
                written += CopyKeeping(folder, Path.Combine(target, name));
            }
            return written;
        }

        private static long CopyNamed(string source, string target, IEnumerable<string> files, IEnumerable<string> folders)
        {
            long written = 0;
            Directory.CreateDirectory(target);
            foreach (string name in files)
            {
                string from = Path.Combine(source, name);
                if (!File.Exists(from)) continue;
                try
                {
                    string into = Path.Combine(target, name);
                    File.Copy(from, into, true);
                    written += new FileInfo(into).Length;
                }
                catch { }
            }
            foreach (string name in folders)
            {
                string from = Path.Combine(source, name);
                if (!Directory.Exists(from)) continue;
                written += CopyKeeping(from, Path.Combine(target, name));
            }
            return written;
        }

        // Takes a profile out of Chrome and keeps its data. Nothing is
        // destroyed: the folder is copied first and only then removed.
        public static ArchivedProfile Park(ProfileEntry profile, string reason, string project, bool hadShortcut)
        {
            ProfileNote note = AppRecord.For(profile.Key);
            var entry = new ArchivedProfile();
            entry.Id = MakeId(profile.Name);
            entry.Name = profile.Name;
            entry.BaseName = String.IsNullOrEmpty(note.BaseName) ? profile.Name : note.BaseName;
            entry.Website = note.Website ?? "";
            entry.PicturePath = note.PicturePath ?? "";
            entry.SourceSha = note.SourceSha ?? "";
            entry.OriginalAvatarIndex = note.OriginalAvatarIndex;
            entry.Project = project ?? "";
            entry.Reason = reason;
            entry.When = DateTime.Now.ToString("s", CultureInfo.InvariantCulture);
            entry.Complete = true;
            entry.HadShortcut = hadShortcut;

            string target = Path.Combine(Root, entry.Id);
            entry.Bytes = CopyKeeping(profile.FolderPath, target);

            // Only once the copy exists does the profile leave Chrome. With
            // Chrome running, leaving its list waits for Chrome to exit; the
            // link lets the watcher put this copy back if Chrome rebuilds the
            // profile blank in the meantime.
            ChromeData.Forget(profile);
            ChromeLive.LinkArchive(profile.ProfileDir, entry.Id);
            if (Directory.Exists(profile.FolderPath))
            {
                try { Directory.Delete(LongPath.Of(profile.FolderPath), true); }
                catch { Recycle.Directory(profile.FolderPath); }
            }
            if (profile.Legacy && Directory.Exists(profile.UserDataDir))
            {
                try { Directory.Delete(profile.UserDataDir, true); }
                catch { }
            }
            AppRecord.Forget(profile.Key);
            MarkHandled(profile.Key);
            DropSafetyCopy(profile.Key);

            // The copy made when this profile was last restored is older than
            // the one just taken, which holds everything it did and more.
            // Keeping both is what put the same profile on the Deleted page
            // twice: once as "restored, now missing", once as a deletion.
            foreach (ArchivedProfile older in new List<ArchivedProfile>(All()))
                if (older.Restored && IsCopyOf(older, profile.Key, profile.Name)) Forget(older);

            All().Add(entry);
            Save();
            return entry;
        }

        // Rebuilds an archived profile inside Chrome, data and all.
        public static ProfileEntry Bring(ArchivedProfile entry, string name, string userDataDir)
        {
            return Bring(entry, name, userDataDir, null);
        }

        // intoDir puts it back in a given, empty profile folder instead of a
        // new one: the folder Chrome still lists it under.
        public static ProfileEntry Bring(ArchivedProfile entry, string name, string userDataDir, string intoDir)
        {
            ProfileEntry made;
            if (String.IsNullOrEmpty(intoDir))
                made = ChromeData.CreateProfile(name, AvatarCatalog.PlaceholderIndex, true);
            else
            {
                made = new ProfileEntry();
                made.UserDataDir = ChromeData.UserDataRoot;
                made.ProfileDir = intoDir;
                made.Name = name;
                made.AvatarIndex = AvatarCatalog.PlaceholderIndex;
                Directory.CreateDirectory(made.FolderPath);
            }

            // The archived Preferences and Secure Preferences carry the real
            // settings, so they go in before the name and avatar are set again.
            if (entry.MoveIn && String.IsNullOrEmpty(intoDir) && Directory.Exists(entry.FolderPath))
            {
                Directory.Delete(LongPath.Of(made.FolderPath), true);    // only what CreateProfile just wrote
                Directory.Move(entry.FolderPath, made.FolderPath);
            }
            else if (Directory.Exists(entry.FolderPath)) CopyKeeping(entry.FolderPath, made.FolderPath);

            ChromeData.Rename(made, name);
            int avatar = AvatarCatalog.IsPictureIndex(entry.OriginalAvatarIndex)
                ? entry.OriginalAvatarIndex : AvatarCatalog.PlaceholderIndex;
            ChromeData.SetAvatarIndex(made, avatar);
            SecurePrefs.SetRestoreLastSession(made.FolderPath);

            ProfileNote note = AppRecord.For(made.Key);
            note.Website = entry.Website ?? "";
            note.BaseName = entry.BaseName ?? name;
            note.Project = entry.Project ?? "";
            note.OriginalAvatarIndex = avatar;
            AppRecord.Save();

            return ChromeData.Find(made.Key) ?? made;
        }

        // Marks a copy as restored instead of deleting it. The user clears it
        // from the Deleted page once they have seen the profile survive a
        // Chrome restart - which is the only proof that it really took.
        public static void KeepAfterRestore(ArchivedProfile entry, string name, string key)
        {
            if (entry == null) return;
            entry.Restored = true;
            entry.RestoredAs = name ?? "";
            entry.RestoredKey = key ?? "";
            Save();
        }

        private static bool IsCopyOf(ArchivedProfile entry, string key, string name)
        {
            if (!String.IsNullOrEmpty(entry.RestoredKey))
                return String.Equals(entry.RestoredKey, key, StringComparison.OrdinalIgnoreCase);
            // Copies restored by an earlier build recorded only the name.
            return !String.IsNullOrEmpty(entry.RestoredAs) &&
                String.Equals(entry.RestoredAs, name, StringComparison.CurrentCultureIgnoreCase);
        }

        // Is the profile this copy was restored into in Chrome right now?
        public static bool RestoredIsLive(ArchivedProfile entry, List<ProfileEntry> everyone)
        {
            if (!entry.Restored) return false;
            if (!String.IsNullOrEmpty(entry.RestoredKey))
            {
                foreach (ProfileEntry profile in everyone)
                    if (String.Equals(profile.Key, entry.RestoredKey, StringComparison.OrdinalIgnoreCase))
                        return Directory.Exists(profile.FolderPath);
                return false;
            }
            return !String.IsNullOrEmpty(entry.RestoredAs) && LooksLive(entry.RestoredAs, entry.BaseName, everyone);
        }

        // Copies kept after a restore are retired once they are not needed:
        //  - the profile is back in Chrome. Restoring only ever happens with
        //    Chrome shut, so a profile still listed now has been accepted;
        //    if Chrome had dropped it, it would be missing and the copy stays;
        //  - a newer copy of the same profile exists (it was deleted or its
        //    section closed again after the restore).
        // Returns how many were cleared.
        public static int RetireRestoredCopies(List<ProfileEntry> everyone)
        {
            int cleared = 0;
            foreach (ArchivedProfile entry in new List<ArchivedProfile>(All()))
            {
                if (!entry.Restored) continue;
                bool superseded = false;
                foreach (ArchivedProfile other in All())
                {
                    if (other == entry || other.Restored) continue;
                    if (String.CompareOrdinal(other.When, entry.When) <= 0) continue;
                    if (String.Equals(other.Name, entry.RestoredAs, StringComparison.CurrentCultureIgnoreCase))
                    { superseded = true; break; }
                }
                if (superseded || RestoredIsLive(entry, everyone)) { Forget(entry); cleared++; }
            }
            return cleared;
        }

        // A profile whose folder is gone although Chrome still lists it was
        // lost, not deleted. If the copy from its last parking is here, it goes
        // back to its project as parked, wearing the picture it had last.
        public static ArchivedProfile BringBackLost(string name, ProfileNote note, List<ProfileEntry> everyone)
        {
            ArchivedProfile best = null;
            foreach (ArchivedProfile entry in All())
            {
                if (!String.Equals(entry.Restored && !String.IsNullOrEmpty(entry.RestoredAs) ? entry.RestoredAs : entry.Name,
                        name, StringComparison.CurrentCultureIgnoreCase)) continue;
                if (!entry.Restored) return null;       // parked or deleted since: nothing was lost
                if (entry.Reason != ArchivedProfile.ReasonParked || !Directory.Exists(entry.FolderPath)) continue;
                if (best == null || String.CompareOrdinal(entry.When, best.When) > 0) best = entry;
            }
            if (best == null || LooksLive(name, best.BaseName, everyone)) return null;
            if (!String.IsNullOrEmpty(best.Project) && Projects.ById(best.Project) == null) return null;
            best.Restored = false;
            best.RestoredAs = "";
            best.RestoredKey = "";
            if (note != null && !String.IsNullOrEmpty(note.PicturePath))
            {
                best.PicturePath = note.PicturePath;
                best.SourceSha = note.SourceSha;
            }
            Save();
            return best;
        }

        public static void Forget(ArchivedProfile entry)
        {
            if (entry == null) return;
            try { if (Directory.Exists(entry.FolderPath)) Directory.Delete(LongPath.Of(entry.FolderPath), true); }
            catch { }
            All().Remove(entry);
            Save();
        }

        // --------------------------------------------- the safety copy ------
        // Chrome keeps no record of a profile it deleted - verified against a
        // real Local State - so without a copy made beforehand there is nothing
        // to bring back. This keeps the small valuable part of every profile.
        private static string SafetyFolder(string key)
        {
            var safe = new StringBuilder();
            foreach (char c in key)
                safe.Append(Char.IsLetterOrDigit(c) ? c : '_');
            string name = safe.ToString();
            if (name.Length > 80) name = name.Substring(name.Length - 80);
            return Path.Combine(SafetyRoot, name);
        }

        public static void DropSafetyCopy(string key)
        {
            try
            {
                string folder = SafetyFolder(key);
                if (Directory.Exists(folder)) Directory.Delete(folder, true);
            }
            catch { }
        }

        public static void RefreshSafety(List<ProfileEntry> everyone)
        {
            foreach (ProfileEntry profile in everyone)
            {
                try
                {
                    // The list was a snapshot. If the profile has been parked
                    // since, writing its copy back would create a phantom.
                    if (WasHandled(profile.Key)) { DropSafetyCopy(profile.Key); continue; }

                    // Gone from disk since the snapshot was taken. There is
                    // nothing to copy, and the copy already on disk is the
                    // only record of it - the sweep needs that untouched.
                    if (!Directory.Exists(profile.FolderPath)) continue;

                    string folder = SafetyFolder(profile.Key);
                    Directory.CreateDirectory(folder);

                    // A copy has no about.json until its data is copied, and
                    // the sweep deletes a copy that has none. Run the two at
                    // once - which is what happens every time the Deleted page
                    // is opened while this thread works - and a good copy is
                    // destroyed halfway through being made. This says "not
                    // finished yet" for as long as that lasts.
                    string busy = Path.Combine(folder, "writing.lock");
                    try { File.WriteAllText(busy, DateTime.UtcNow.ToString("s", CultureInfo.InvariantCulture)); }
                    catch { }

                    try
                    {

                    CopyNamed(profile.FolderPath, Path.Combine(folder, "data"), EssentialFiles, EssentialFolders);

                    ProfileNote note = AppRecord.For(profile.Key);
                    var about = new Dictionary<string, object>();
                    about["name"] = profile.Name;
                    about["baseName"] = String.IsNullOrEmpty(note.BaseName) ? profile.Name : note.BaseName;
                    about["website"] = note.Website ?? "";
                    about["picture"] = note.PicturePath ?? "";
                    about["sourceSha"] = note.SourceSha ?? "";
                    about["originalAvatarIndex"] = note.OriginalAvatarIndex;
                    about["project"] = note.Project ?? "";
                    about["userDataDir"] = profile.UserDataDir;
                    about["key"] = profile.Key;
                    // Written beside the real file and swapped in, because a
                    // copy is only rescuable while its about.json parses. The
                    // sweep reads these files at the same time as this thread
                    // writes them, and a half-written one makes the copy
                    // invisible - the profile it belongs to looks like it was
                    // never backed up at all.
                    string note2 = Path.Combine(folder, "about.json");
                    string half = note2 + ".writing";
                    Jsn.Write(half, about);
                    if (File.Exists(note2)) File.Delete(note2);
                    File.Move(half, note2);

                    }
                    finally
                    {
                        // Always, even when the copy failed halfway - most
                        // often because the profile was deleted while this
                        // ran. A lock left behind would hide the copy from
                        // the sweep, which is the opposite of the point.
                        try { if (File.Exists(busy)) File.Delete(busy); } catch { }
                    }
                }
                catch { }
            }
        }

        // Half-written, and how long ago. A lock left behind by a run that was
        // killed must not freeze a copy out of the sweep for good.
        private static bool StillBeingWritten(string folder)
        {
            string busy = Path.Combine(folder, "writing.lock");
            try
            {
                if (!File.Exists(busy)) return false;
                return (DateTime.UtcNow - File.GetLastWriteTimeUtc(busy)).TotalMinutes < 30;
            }
            catch { return false; }
        }

        // One copy is written at a time, so this is a short wait. Walking past
        // instead would leave a profile deleted in Chrome unnoticed until the
        // next look, and reading it mid-write is how a good copy got deleted.
        private static void WaitForTheCopier(string folder)
        {
            for (int tries = 0; tries < 30 && StillBeingWritten(folder); tries++)
                System.Threading.Thread.Sleep(100);
        }

        // A profile that has a safety copy but is no longer in Chrome, and was
        // not parked or deleted through the app, was deleted inside Chrome.
        public static List<ArchivedProfile> CollectChromeSideDeletions(List<ProfileEntry> everyone)
        {
            var rescued = new List<ArchivedProfile>();

            var live = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var liveNames = new HashSet<string>(StringComparer.CurrentCultureIgnoreCase);
            // A profile in a section wears its tag, so its Chrome name never
            // equals the plain name an archive entry or a safety copy recorded
            // before it joined - or before the section was renamed. Matching on
            // the name alone therefore misses exactly the profiles sections are
            // made of, which is how four phantoms survived the first sweep.
            var liveSectionBases = new HashSet<string>(StringComparer.CurrentCultureIgnoreCase);
            foreach (ProfileEntry profile in everyone)
            {
                // Chrome's Local State can list a profile whose folder is not
                // there - a dangling entry Chrome itself drops the next time it
                // shuts down. Such a profile holds nothing, so it is no reason
                // to throw away a copy of the data it used to have. Counting
                // one as live is how a real archive gets mistaken for a
                // phantom, so liveness is read from the disk, not the list.
                if (!Directory.Exists(profile.FolderPath)) continue;
                live.Add(SafetyFolder(profile.Key));
                liveNames.Add(profile.Name);
                ProfileNote note = AppRecord.For(profile.Key);
                if (!String.IsNullOrEmpty(note.Project) && !String.IsNullOrEmpty(note.BaseName))
                    liveSectionBases.Add(note.BaseName);
            }

            // Phantoms an earlier build already wrote into the index: a rescued
            // entry whose profile is in Chrome right now was never deleted.
            // Restoring one would hand back a second copy of a live profile.
            // This runs before the folder scan below, and whether or not any
            // safety copies exist, because the bad entries are in the index.
            // Only a rescued copy is swept. A complete entry was archived by
            // the app on purpose, and two profiles may honestly share a base
            // name, so throwing one of those away on a name match could
            // destroy the only copy of something real.
            var stale = new List<ArchivedProfile>();
            foreach (ArchivedProfile old in Deleted())
            {
                // A copy kept after a restore is deliberate - its profile being
                // live is the whole point - so it is never swept.
                if (old.Restored) continue;
                if (!old.Complete && IsOfALiveProfile(old.Name, old.BaseName, liveNames, liveSectionBases))
                    stale.Add(old);
            }
            foreach (ArchivedProfile old in stale) Forget(old);

            if (!Directory.Exists(SafetyRoot)) return rescued;

            foreach (string folder in Directory.GetDirectories(SafetyRoot))
            {
                if (live.Contains(folder)) continue;
                WaitForTheCopier(folder);
                string aboutPath = Path.Combine(folder, "about.json");
                string dataPath = Path.Combine(folder, "data");
                if (!File.Exists(aboutPath) || !Directory.Exists(dataPath)) { TryDelete(folder); continue; }

                try
                {
                    var about = Jsn.Read(aboutPath);

                    // Parked or deleted by the app: not a Chrome-side deletion.
                    string key = Jsn.Str(about, "key");
                    if (WasHandled(key)) { TryDelete(folder); continue; }

                    var entry = new ArchivedProfile();
                    entry.Name = Jsn.Str(about, "name") ?? "a profile";

                    // The profile this copy belongs to is open in Chrome right
                    // now, so the copy is stale rather than a deletion.
                    // Rescuing it would offer a restore that duplicates a live
                    // profile. The folder name is checked above and is the
                    // reliable test; this catches a copy whose folder was
                    // reused after a section was closed and reopened.
                    string copyBase = Jsn.Str(about, "baseName") ?? entry.Name;
                    if (IsOfALiveProfile(entry.Name, copyBase, liveNames, liveSectionBases))
                    { TryDelete(folder); continue; }
                    entry.Id = MakeId(entry.Name);
                    entry.BaseName = copyBase;
                    entry.Website = Jsn.Str(about, "website") ?? "";
                    entry.PicturePath = Jsn.Str(about, "picture") ?? "";
                    entry.SourceSha = Jsn.Str(about, "sourceSha") ?? "";
                    entry.OriginalAvatarIndex = Jsn.Int(about, "originalAvatarIndex", -1);
                    entry.Project = "";
                    entry.Reason = ArchivedProfile.ReasonDeleted;
                    entry.When = DateTime.Now.ToString("s", CultureInfo.InvariantCulture);
                    // Rescued from the safety copy, so extensions and the data
                    // websites keep locally are not in it.
                    entry.Complete = false;

                    entry.Bytes = CopyKeeping(dataPath, Path.Combine(Root, entry.Id));
                    All().Add(entry);
                    rescued.Add(entry);

                    // The profile is gone from Chrome and its data is on the
                    // Deleted page now. The background copier works from a
                    // snapshot taken before all this, so it can write the copy
                    // straight back; without this the same profile is rescued
                    // twice and the page shows it twice.
                    MarkHandled(key);
                    TryDelete(folder);
                }
                catch { }
            }
            if (rescued.Count > 0) Save();
            return rescued;
        }

        // True when the name recorded on an archive entry or a safety copy
        // belongs to a profile Chrome is showing right now.
        // Is an archived profile's name worn by a profile that is in Chrome
        // right now? A section member wears its tag - "Admin (Cleaning)" - so
        // the plain name an archive records never matches outright, and the
        // base name has to be tried too. The Deleted page asks this to say
        // whether a copy it kept has a profile behind it.
        public static bool LooksLive(string name, string baseName, List<ProfileEntry> everyone)
        {
            var liveNames = new HashSet<string>(StringComparer.CurrentCultureIgnoreCase);
            var liveSectionBases = new HashSet<string>(StringComparer.CurrentCultureIgnoreCase);
            foreach (ProfileEntry profile in everyone)
            {
                if (!Directory.Exists(profile.FolderPath)) continue;
                liveNames.Add(profile.Name);
                ProfileNote note = AppRecord.For(profile.Key);
                if (!String.IsNullOrEmpty(note.Project) && !String.IsNullOrEmpty(note.BaseName))
                    liveSectionBases.Add(note.BaseName);
            }
            return IsOfALiveProfile(name, baseName, liveNames, liveSectionBases);
        }

        private static bool IsOfALiveProfile(string name, string baseName,
            HashSet<string> liveNames, HashSet<string> liveSectionBases)
        {
            if (!String.IsNullOrEmpty(name) && liveNames.Contains(name)) return true;
            string stem = String.IsNullOrEmpty(baseName) ? name : baseName;
            return !String.IsNullOrEmpty(stem) && liveSectionBases.Contains(stem);
        }

        private static void TryDelete(string folder)
        {
            try { if (Directory.Exists(folder)) Directory.Delete(folder, true); }
            catch { }
        }
    }
}
