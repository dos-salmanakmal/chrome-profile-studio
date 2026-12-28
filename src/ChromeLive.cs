using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Management;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

namespace ChromeProfileStudio
{
    // -------------------------------------------------- Chrome left open --
    // Working on profiles while the rest of Chrome keeps running. Measured on
    // a throwaway Chrome (docs/FEATURE-PLAN.md, 12 Dec 2026):
    //   - closing just one profile's windows unloads it, and its folder is
    //     free within a second, while every other profile stays open;
    //   - a running Chrome takes in a prepared profile folder opened with
    //     --profile-directory, reading its name and picture from Preferences;
    //   - Chrome rewrites Local State every few seconds, so an edit made to it
    //     while Chrome runs is lost. Those edits wait here, in a queue, and
    //     are written the moment Chrome exits;
    //   - a profile moved out while Chrome runs stays in Chrome's menu, and
    //     opening it from there makes Chrome build a blank one in its place.
    //     The watcher spots that and puts the real profile back;
    //   - so the old entry is taken out of the menu by Chrome itself: a
    //     stand-in profile marked temporary is opened in the empty folder and
    //     closed, and Chrome deletes a temporary profile, entry and all, when
    //     its last window closes (measured 15 Dec 2026, see DropEntry).
    internal static class ChromeLive
    {
        // ---------------------------------------------- is the main Chrome on --
        // Only the Chrome that uses the normal User Data folder counts: a
        // Numbered-profile Chrome has its own Local State and is left alone.
        private static DateTime checkedAt = DateTime.MinValue;
        private static List<int> lastPids = new List<int>();

        public static List<int> MainChromePids()
        {
            if ((DateTime.UtcNow - checkedAt).TotalMilliseconds < 800) return new List<int>(lastPids);
            var pids = new List<int>();
            try
            {
                if (Process.GetProcessesByName("chrome").Length > 0)
                {
                    using (var query = new ManagementObjectSearcher(
                        "SELECT ProcessId, CommandLine FROM Win32_Process WHERE Name = 'chrome.exe'"))
                    {
                        foreach (ManagementObject process in query.Get())
                        {
                            string line = Convert.ToString(process["CommandLine"]) ?? "";
                            if (line.IndexOf("--type=", StringComparison.OrdinalIgnoreCase) >= 0) continue;
                            if (UsesMainFolder(line)) pids.Add(Convert.ToInt32(process["ProcessId"]));
                        }
                    }
                }
            }
            catch
            {
                // Without the process list, assume the worst: Chrome is open.
                foreach (Process process in Process.GetProcessesByName("chrome")) pids.Add(process.Id);
            }
            lastPids = pids;
            checkedAt = DateTime.UtcNow;
            return new List<int>(pids);
        }

        public static bool MainRunning() { return MainChromePids().Count > 0; }

        public static void Recheck() { checkedAt = DateTime.MinValue; }

        private static bool UsesMainFolder(string commandLine)
        {
            const string flag = "--user-data-dir=";
            int at = commandLine.IndexOf(flag, StringComparison.OrdinalIgnoreCase);
            if (at < 0) return IsMainRoot(DefaultRoot());
            string rest = commandLine.Substring(at + flag.Length).TrimStart();
            string dir;
            if (rest.StartsWith("\""))
            {
                int end = rest.IndexOf('"', 1);
                dir = end > 0 ? rest.Substring(1, end - 1) : rest.Substring(1);
            }
            else
            {
                int end = rest.IndexOf(" --", StringComparison.Ordinal);
                dir = end > 0 ? rest.Substring(0, end) : rest;
            }
            return IsMainRoot(dir.Trim());
        }

        private static string DefaultRoot()
        {
            return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                "Google", "Chrome", "User Data");
        }

        public static bool IsMainRoot(string userDataDir)
        {
            try
            {
                return String.Equals(Path.GetFullPath(userDataDir).TrimEnd('\\'),
                    Path.GetFullPath(ChromeData.UserDataRoot).TrimEnd('\\'), StringComparison.OrdinalIgnoreCase);
            }
            catch { return false; }
        }

        // ------------------------------------------------ freeing profiles --
        // Closes the Chrome windows of just these profiles and waits until
        // Chrome has let go of their folders. Everything else stays open.
        // ask=false when the caller has already said the windows will close.
        public static bool FreeProfiles(IWin32Window owner, List<ProfileEntry> profiles, string because, bool ask)
        {
            return FreeProfiles(owner, profiles, because, ask, FolderFree);
        }

        public static bool FreeProfiles(IWin32Window owner, List<ProfileEntry> profiles, string because, bool ask, Func<string, bool> isFree)
        {
            if (profiles.Count == 0 || !MainRunning()) return true;

            var windows = new List<IntPtr>();
            var named = new List<string>();
            foreach (ProfileEntry profile in profiles)
            {
                List<IntPtr> own = Taskbar.WindowsWithAppId(Taskbar.AppIdFor(profile));
                if (own.Count > 0) named.Add(profile.Name);
                windows.AddRange(own);
            }

            if (windows.Count > 0 && ask)
            {
                DialogResult answer = MessageBox.Show(owner,
                    "Chrome is open. For " + because + ", the Chrome " +
                    (windows.Count == 1 ? "window" : "windows") + " of " + Names(named) + " will close now.\r\n\r\n" +
                    "Every other profile stays open. Their tabs come back when they reopen, but anything " +
                    "half-typed into a page in those windows is lost.",
                    "Close those windows?", MessageBoxButtons.OKCancel, MessageBoxIcon.Question);
                if (answer != DialogResult.OK) return false;
            }
            foreach (IntPtr window in windows) Taskbar.CloseWindow(window);

            DateTime deadline = DateTime.UtcNow.AddSeconds(15);
            while (true)
            {
                bool done = true;
                foreach (ProfileEntry profile in profiles)
                    if (Taskbar.WindowsWithAppId(Taskbar.AppIdFor(profile)).Count > 0 || !isFree(profile.FolderPath))
                    { done = false; break; }
                if (done) return true;
                if (DateTime.UtcNow > deadline) break;
                Application.DoEvents();
                Thread.Sleep(250);
            }

            var held = new List<string>();
            foreach (ProfileEntry profile in profiles)
                if (!isFree(profile.FolderPath)) held.Add(profile.Name);
            MessageBox.Show(owner,
                "Chrome is still holding " + Names(held.Count > 0 ? held : named) + " even with " +
                (held.Count == 1 ? "its" : "their") + " windows closed. Usually an extension or app that keeps " +
                "running in the background does that.\r\n\r\nNothing was changed. Close Chrome completely and try again.",
                "Chrome still has it open", MessageBoxButtons.OK, MessageBoxIcon.Information);
            return false;
        }

        // Can everything in it be read? Quicker than FolderFree, which tries
        // thousands of extension files: Chrome opens these for itself alone
        // for as long as it has the profile loaded.
        public static bool Readable(string folder)
        {
            foreach (string name in new[] { "History", "Web Data", "Login Data", @"Network\Cookies", "Cookies" })
            {
                try { using (new FileStream(Path.Combine(folder, name), FileMode.Open, FileAccess.Read, FileShare.None)) { } }
                catch (FileNotFoundException) { }
                catch (DirectoryNotFoundException) { }
                catch (IOException) { return false; }
                catch (UnauthorizedAccessException) { return false; }
            }
            return true;
        }

        // Free means Chrome holds none of its files. A loaded profile keeps
        // well over a hundred of them locked.
        public static bool FolderFree(string folder)
        {
            if (!Directory.Exists(folder)) return true;
            try
            {
                foreach (string file in Directory.GetFiles(folder, "*", SearchOption.AllDirectories))
                {
                    try { using (new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.None)) { } }
                    catch (FileNotFoundException) { }
                    catch (DirectoryNotFoundException) { }
                    catch (IOException) { return false; }
                    catch (UnauthorizedAccessException) { }
                }
                return true;
            }
            catch { return false; }
        }

        private static string Names(List<string> names)
        {
            if (names.Count == 0) return "those profiles";
            var quoted = new List<string>();
            foreach (string name in names) quoted.Add("\"" + name + "\"");
            if (quoted.Count == 1) return quoted[0];
            return String.Join(", ", quoted.GetRange(0, quoted.Count - 1).ToArray()) + " and " + quoted[quoted.Count - 1];
        }

        // Opens a profile so its last session comes back, the way clicking it
        // in Chrome's menu would. No --new-window: that skips the restore.
        public static void Launch(string chromeExe, ProfileEntry profile) { OpenWebsite(chromeExe, profile, ""); }

        // Opens the profile, with a website as a new tab unless it is "".
        public static void OpenWebsite(string chromeExe, ProfileEntry profile, string website)
        {
            if (String.IsNullOrEmpty(chromeExe) || !File.Exists(chromeExe)) return;
            string args = "--user-data-dir=\"" + profile.UserDataDir + "\" --profile-directory=\"" + profile.ProfileDir +
                          "\" --no-first-run --no-default-browser-check" + (website.Length == 0 ? "" : " \"" + website + "\"");
            Badges.Prevent();      // the last moment it can be set, if Chrome is closed
            var psi = new ProcessStartInfo(chromeExe, args);
            psi.UseShellExecute = false;
            try { Process.Start(psi); } catch { }
            Taskbar.Forget();   // so its window gets its picture straight away
        }

        // ------------------------------------------------------- the queue --
        // What Chrome's list still has to be told, by profile folder. Kept on
        // disk, so a change made before the app closes is still written when
        // Chrome next exits and the app is running.
        private sealed class Pending
        {
            public bool Remove;
            public bool Add;
            public string Name;
            public int Avatar = -1;
            public string ArchiveId = "";
            // Set when the profile was moved to a new folder while Chrome
            // ran (rename or new picture): Chrome's old menu entry leads here.
            public string MovedTo = "";
            // Chrome has taken the entry out of its menu. Kept until Chrome
            // exits all the same: until then Chrome will not open a new
            // profile in this folder name, so it must not be handed out.
            public bool Dropped;
            // A stand-in has gone into the folder. Until this is settled, what
            // is there is the stand-in, whole or half deleted by Chrome, and
            // never a profile someone opened: the real data must not go in.
            public bool StandIn;
        }

        private static string pathOverride;
        private static Dictionary<string, Pending> queue;

        public static string FilePath
        {
            get
            {
                if (pathOverride != null) return pathOverride;
                return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                    "ChromeProfileStudio", "chrome-pending.json");
            }
            set { pathOverride = value; queue = null; }
        }

        private static Dictionary<string, Pending> Queue()
        {
            if (queue != null) return queue;
            var found = new Dictionary<string, Pending>(StringComparer.OrdinalIgnoreCase);
            foreach (var pair in Jsn.Child(Jsn.ReadOwn(FilePath), "profiles"))
            {
                var values = pair.Value as Dictionary<string, object>;
                if (values == null) continue;
                var item = new Pending();
                item.Remove = Jsn.Int(values, "remove", 0) == 1;
                item.Add = Jsn.Int(values, "add", 0) == 1;
                item.Name = values.ContainsKey("name") ? Jsn.Str(values, "name") : null;
                item.Avatar = Jsn.Int(values, "avatar", -1);
                item.ArchiveId = Jsn.Str(values, "archive") ?? "";
                item.MovedTo = Jsn.Str(values, "moved") ?? "";
                item.Dropped = Jsn.Int(values, "dropped", 0) == 1;
                item.StandIn = Jsn.Int(values, "standin", 0) == 1;
                found[pair.Key] = item;
            }
            queue = found;
            return queue;
        }

        private static void SaveQueue()
        {
            try
            {
                var profiles = new Dictionary<string, object>();
                foreach (var pair in Queue())
                {
                    var values = new Dictionary<string, object>();
                    values["remove"] = pair.Value.Remove ? 1 : 0;
                    values["add"] = pair.Value.Add ? 1 : 0;
                    if (pair.Value.Name != null) values["name"] = pair.Value.Name;
                    values["avatar"] = pair.Value.Avatar;
                    values["archive"] = pair.Value.ArchiveId ?? "";
                    if (!String.IsNullOrEmpty(pair.Value.MovedTo)) values["moved"] = pair.Value.MovedTo;
                    if (pair.Value.Dropped) values["dropped"] = 1;
                    if (pair.Value.StandIn) values["standin"] = 1;
                    profiles[pair.Key] = values;
                }
                var root = new Dictionary<string, object>();
                root["profiles"] = profiles;
                Directory.CreateDirectory(Path.GetDirectoryName(FilePath));
                if (profiles.Count == 0) { if (File.Exists(FilePath)) File.Delete(FilePath); }
                else Jsn.Write(FilePath, root);
            }
            catch { }
        }

        private static Pending Slot(string dir)
        {
            Pending item;
            if (!Queue().TryGetValue(dir, out item)) { item = new Pending(); Queue()[dir] = item; }
            return item;
        }

        public static int PendingCount { get { return Queue().Count; } }

        public static void QueueRemove(string dir)
        {
            Pending item = Slot(dir);
            item.Remove = true; item.Add = false; item.Name = null; item.Avatar = -1; item.MovedTo = ""; item.Dropped = false; item.StandIn = false;
            dropTries.Remove(dir);
            SaveQueue();
        }

        // Ties a removal to the archived copy, so a blank re-creation by
        // Chrome can be swapped for the real profile.
        public static void LinkArchive(string dir, string archiveId)
        {
            Pending item;
            if (!Queue().TryGetValue(dir, out item) || !item.Remove) return;
            item.ArchiveId = archiveId ?? "";
            SaveQueue();
        }

        public static void QueueAdd(string dir, string name, int avatar)
        {
            Pending item = Slot(dir);
            item.Remove = false; item.Add = true; item.Name = name; item.Avatar = avatar; item.ArchiveId = ""; item.MovedTo = ""; item.Dropped = false; item.StandIn = false;
            unmet.Remove(dir);
            introTries.Remove(dir);
            SaveQueue();
        }

        public static void QueueSet(string dir, string name, int avatar)
        {
            Pending item = Slot(dir);
            item.Remove = false; item.Dropped = false; item.StandIn = false;
            if (name != null) item.Name = name;
            if (avatar >= 0) item.Avatar = avatar;
            unmet.Remove(dir);
            SaveQueue();
        }

        public static bool IsRemoved(string dir)
        {
            Pending item;
            return Queue().TryGetValue(dir, out item) && item.Remove && !item.Dropped;
        }

        public static bool IsQueued(string dir) { return Queue().ContainsKey(dir); }

        public static List<string> QueuedDirs() { return new List<string>(Queue().Keys); }

        // The app's own view: what Chrome's list will say once the queue is in.
        public static void Overlay(string dir, ref string name, ref int avatar)
        {
            Pending item;
            if (!Queue().TryGetValue(dir, out item) || item.Remove) return;
            if (item.Name != null) name = item.Name;
            if (item.Avatar >= 0) avatar = item.Avatar;
        }

        public static List<string> Added()
        {
            var list = new List<string>();
            foreach (var pair in Queue()) if (pair.Value.Add) list.Add(pair.Key);
            return list;
        }

        // Writes the queue into Local State. Only ever with the main Chrome
        // shut: a running Chrome would throw the edit away within seconds.
        public static bool Apply()
        {
            if (Queue().Count == 0) return false;
            Recheck();
            if (MainRunning()) return false;

            string root = ChromeData.UserDataRoot;
            string statePath = Path.Combine(root, "Local State");
            if (!File.Exists(statePath)) { Queue().Clear(); SaveQueue(); return true; }
            ChromeData.BackUpOnce(statePath);
            var state = Jsn.Read(statePath);
            var profileRoot = Jsn.Child(state, "profile");
            var cache = Jsn.Child(profileRoot, "info_cache");
            var order = new List<object>();
            object orderValue;
            if (profileRoot.TryGetValue("profiles_order", out orderValue))
            {
                var existing = orderValue as object[];
                if (existing != null) order.AddRange(existing);
                else { var asList = orderValue as System.Collections.ArrayList; if (asList != null) foreach (object o in asList) order.Add(o); }
            }

            foreach (var pair in Queue())
            {
                string dir = pair.Key;
                Pending item = pair.Value;
                string folder = Path.Combine(root, dir);
                if (item.Dropped)
                {
                    // Chrome did this one itself; only the stand-in may be left.
                    if (item.StandIn && Directory.Exists(folder))
                        try { Directory.Delete(folder, true); } catch { }
                    if (Directory.Exists(folder)) continue;
                    cache.Remove(dir);
                    order.RemoveAll(delegate(object o) { return String.Equals(Convert.ToString(o), dir, StringComparison.OrdinalIgnoreCase); });
                    continue;
                }
                if (item.Remove)
                {
                    cache.Remove(dir);
                    order.RemoveAll(delegate(object o) { return String.Equals(Convert.ToString(o), dir, StringComparison.OrdinalIgnoreCase); });
                    // A blank profile Chrome built in the old folder and the
                    // watcher could not swap back: recycled, never deleted.
                    if (Directory.Exists(folder)) { try { Recycle.Directory(folder); } catch { } }
                    continue;
                }
                if (!Directory.Exists(folder)) continue;
                var info = Jsn.Child(cache, dir);
                if (item.Name != null)
                {
                    info["name"] = item.Name;
                    info["shortcut_name"] = item.Name;
                    info["is_using_default_name"] = false;
                }
                if (item.Avatar >= 0)
                {
                    info["avatar_icon"] = AvatarCatalog.IconUrl(item.Avatar);
                    info["use_gaia_picture"] = false;
                    info["is_using_default_avatar"] = false;
                }
                if (item.Add)
                {
                    if (!info.ContainsKey("background_apps")) info["background_apps"] = false;
                    bool listed = false;
                    foreach (object o in order) if (String.Equals(Convert.ToString(o), dir, StringComparison.OrdinalIgnoreCase)) listed = true;
                    if (!listed) order.Add(dir);
                }
            }
            profileRoot["profiles_order"] = order.ToArray();

            // Chrome starts in the last profile used. If that one is gone it
            // would rebuild it blank, so point it at one that still exists.
            string lastUsed = Jsn.Str(profileRoot, "last_used");
            if (!String.IsNullOrEmpty(lastUsed) && (!cache.ContainsKey(lastUsed) || !Directory.Exists(Path.Combine(root, lastUsed))))
            {
                profileRoot.Remove("last_used");
                foreach (object o in order)
                {
                    string dir = Convert.ToString(o);
                    if (cache.ContainsKey(dir) && Directory.Exists(Path.Combine(root, dir))) { profileRoot["last_used"] = dir; break; }
                }
            }
            object activeValue;
            if (profileRoot.TryGetValue("last_active_profiles", out activeValue))
            {
                var kept = new List<object>();
                var active = activeValue as object[];
                if (active != null)
                    foreach (object o in active)
                        if (cache.ContainsKey(Convert.ToString(o))) kept.Add(o);
                profileRoot["last_active_profiles"] = kept.ToArray();
            }

            Jsn.Write(statePath, state);
            Queue().Clear();
            SaveQueue();
            return true;
        }

        // ----------------------------------------------------- the watcher --
        // Raised on the UI thread with a line for the status bar.
        public static event Action<string> Changed;

        private static System.Windows.Forms.Timer timer;
        private static string chromeExe;
        private static readonly Dictionary<string, DateTime> lastTry = new Dictionary<string, DateTime>(StringComparer.OrdinalIgnoreCase);
        private static bool busy;
        // Set while profiles are being created: their windows are busy then.
        public static bool Hold;
        private static readonly Dictionary<string, DateTime> unmet = new Dictionary<string, DateTime>(StringComparer.OrdinalIgnoreCase);
        private static readonly Dictionary<string, int> introTries = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);

        public static void StartWatching(string exe)
        {
            chromeExe = exe;
            if (timer != null) return;
            timer = new System.Windows.Forms.Timer();
            timer.Interval = 2000;
            timer.Tick += delegate { Tick(); };
            timer.Start();
            Tick();
        }

        public static void SetChromeExe(string exe) { chromeExe = exe; }

        // The chosen chrome.exe, or the installed one when none is chosen yet.
        public static string ChromeExe
        {
            get { return !String.IsNullOrEmpty(chromeExe) && File.Exists(chromeExe) ? chromeExe : ChromeData.FindChromeExe(); }
        }

        // ----------------------------------------------- moving a profile --
        // Chrome keeps its own copy of every profile's name and picture and
        // ignores a new one in Preferences when the profile restarts
        // (measured 14 Dec 2026). A folder it has never seen is read fresh,
        // though, so a rename or new picture with Chrome open moves the
        // profile to a new folder. Its old entry stays in Chrome's menu until
        // Chrome exits; opening it from there is sent on to the new folder.
        // Returns the profile in its new folder, or null if it stayed put.
        public static ProfileEntry Relocate(IWin32Window owner, ProfileEntry profile, string because, bool ask, out bool wasOpen)
        {
            wasOpen = Taskbar.WindowsWithAppId(Taskbar.AppIdFor(profile)).Count > 0;
            if (!FreeProfiles(owner, new List<ProfileEntry> { profile }, because, ask)) return null;

            string newDir = ChromeData.NextProfileDirName(profile.UserDataDir);
            var moved = new ProfileEntry();
            moved.UserDataDir = profile.UserDataDir;
            moved.ProfileDir = newDir;
            moved.Name = profile.Name;
            moved.AvatarIndex = profile.AvatarIndex;
            try { Directory.Move(profile.FolderPath, moved.FolderPath); }
            catch (Exception error)
            {
                MessageBox.Show(owner, "Could not move \"" + profile.Name + "\" to its new folder: " + error.Message +
                    "\r\n\r\nNothing was changed." + (wasOpen ? " Open it again from the list." : ""),
                    "Not changed", MessageBoxButtons.OK, MessageBoxIcon.Information);
                return null;
            }

            // Chrome treats the moved folder as a profile it has not opened
            // before and starts it on a New Tab unless it is set to continue
            // where it left off (the same setting a reopened project gets).
            try { SecurePrefs.SetRestoreLastSession(moved.FolderPath); } catch { }

            QueueAdd(newDir, profile.Name, profile.AvatarIndex);
            Pending old = Slot(profile.ProfileDir);
            old.Remove = true; old.Add = false; old.Name = null; old.Avatar = -1; old.ArchiveId = ""; old.MovedTo = newDir; old.Dropped = false; old.StandIn = false;
            SaveQueue();

            // Everything the app knows about it follows it to the new folder,
            // and the old folder is not mistaken for a deletion in Chrome.
            AppRecord.Move(profile.Key, moved.Key);
            Archive.Moved(profile.Key, moved.Key);
            Archive.MarkHandled(profile.Key);
            Archive.Save();
            Archive.DropSafetyCopy(profile.Key);
            Taskbar.Forget();
            return moved;
        }

        // Opens a moved profile again; its tabs come back (see Relocate).
        public static void Relaunch(string chromeExe, ProfileEntry profile) { Launch(chromeExe, profile); }

        // Chrome's old entry for a moved profile was opened, and Chrome built
        // a blank profile in the old folder. Close it and open the real one.
        private static string Redirect(string dir, string movedTo)
        {
            var blank = new ProfileEntry();
            blank.UserDataDir = ChromeData.UserDataRoot;
            blank.ProfileDir = dir;
            foreach (IntPtr window in Taskbar.WindowsWithAppId(Taskbar.AppIdFor(blank))) Taskbar.CloseWindow(window);
            DateTime deadline = DateTime.UtcNow.AddSeconds(10);
            while (!FolderFree(blank.FolderPath))
            {
                if (DateTime.UtcNow > deadline) return null;
                Application.DoEvents();
                Thread.Sleep(250);
            }
            try { Directory.Delete(blank.FolderPath, true); }
            catch { return null; }

            // Moved more than once: follow it to where it is now.
            for (int hop = 0; hop < 10; hop++)
            {
                Pending next;
                if (!Queue().TryGetValue(movedTo, out next) || String.IsNullOrEmpty(next.MovedTo)) break;
                movedTo = next.MovedTo;
            }
            var real = new ProfileEntry();
            real.UserDataDir = ChromeData.UserDataRoot;
            real.ProfileDir = movedTo;
            if (!Directory.Exists(real.FolderPath)) return null;
            ProfileEntry found = ChromeData.Find(real.Key);
            if (found != null) real = found;
            List<IntPtr> open = Taskbar.WindowsWithAppId(Taskbar.AppIdFor(real));
            if (open.Count > 0) foreach (IntPtr window in open) Taskbar.BringToFront(window);
            else Launch(chromeExe, real);
            return "Chrome's old menu entry was opened, so \"" + (real.Name ?? movedTo) + "\" was opened instead.";
        }

        private static void Tick()
        {
            if (busy) return;
            busy = true;
            try
            {
                ClearGhosts();
                if (Queue().Count == 0) { Badges.Prevent(); return; }
                Recheck();
                if (!MainRunning())
                {
                    if (Apply()) Raise("Chrome closed, so its profile list was brought up to date.");
                    Badges.Prevent();
                    return;
                }
                foreach (var pair in new List<KeyValuePair<string, Pending>>(Queue()))
                {
                    if (!pair.Value.Remove || pair.Value.Dropped) continue;
                    string folder = Path.Combine(ChromeData.UserDataRoot, pair.Key);
                    if (pair.Value.StandIn)
                    {
                        // Off the list: Chrome has dealt with it.
                        if (!ChromeLists(pair.Key)) { MarkDropped(pair.Key); continue; }
                        // Still listed a good while later: Chrome never took it
                        // up. Clear what is left and start over.
                        DateTime made;
                        if (!standInMade.TryGetValue(pair.Key, out made)) { standInMade[pair.Key] = DateTime.UtcNow; continue; }
                        if ((DateTime.UtcNow - made).TotalSeconds < 60) continue;
                        if (Directory.Exists(folder))
                        {
                            if (!IsStandIn(folder) || !FolderFree(folder)) continue;
                            try { Directory.Delete(folder, true); } catch { continue; }
                        }
                        pair.Value.StandIn = false;
                        SaveQueue();
                    }
                    if (!Directory.Exists(folder)) { DropEntry(pair.Key); continue; }
                    DateTime last;
                    if (lastTry.TryGetValue(pair.Key, out last) && (DateTime.UtcNow - last).TotalSeconds < 10) continue;
                    lastTry[pair.Key] = DateTime.UtcNow;
                    string said = String.IsNullOrEmpty(pair.Value.MovedTo)
                        ? Reclaim(pair.Key, pair.Value.ArchiveId)
                        : Redirect(pair.Key, pair.Value.MovedTo);
                    if (!String.IsNullOrEmpty(said)) Raise(said);
                }
                IntroduceNext();
            }
            catch { }
            finally { busy = false; }
        }

        // ------------------------------------- profiles Chrome has not met --
        // A running Chrome lists a new profile only once it has been opened. So
        // each one is opened for a moment, hidden, one at a time, and Chrome's
        // own menu shows it without waiting for Chrome to close.
        private static void IntroduceNext()
        {
            if (Hold || DialogOpen() || String.IsNullOrEmpty(chromeExe) || !File.Exists(chromeExe)) return;
            if (Taskbar.WindowsOfProcesses(MainChromePids()).Count == 0) return;
            foreach (string dir in Added())
            {
                var profile = new ProfileEntry();
                profile.UserDataDir = ChromeData.UserDataRoot;
                profile.ProfileDir = dir;
                string preferences = Path.Combine(profile.FolderPath, "Preferences");
                if (!File.Exists(preferences) || ChromeLists(dir) || Taskbar.WindowsWithAppId(Taskbar.AppIdFor(profile)).Count > 0)
                { unmet.Remove(dir); continue; }
                DateTime since;
                if (!unmet.TryGetValue(dir, out since)) { unmet[dir] = DateTime.UtcNow; continue; }
                // Chrome's list on disk runs behind, and the app may still be
                // writing the profile's name or picture.
                if ((DateTime.UtcNow - since).TotalSeconds < 10 ||
                    (DateTime.UtcNow - File.GetLastWriteTimeUtc(preferences)).TotalSeconds < 10) continue;
                int tries;
                introTries.TryGetValue(dir, out tries);
                if (tries >= 3) continue;
                introTries[dir] = tries + 1;
                Introduce(profile);
                unmet[dir] = DateTime.UtcNow.AddSeconds(20);
                return;
            }
        }

        private static void Introduce(ProfileEntry profile)
        {
            string appId = Taskbar.AppIdFor(profile);
            IntPtr before = GetForegroundWindow();
            // A title of its own, so only this window is hidden and closed.
            string mark = "ProfileStudio-" + profile.ProfileDir.Replace(' ', '-') + "-" + Guid.NewGuid().ToString("N");
            var psi = new ProcessStartInfo(chromeExe, "--user-data-dir=\"" + profile.UserDataDir + "\" --profile-directory=\"" + profile.ProfileDir +
                "\" --no-first-run --no-default-browser-check --window-size=200,120 --app=\"data:text/html,<title>" + mark + "</title>\"");
            psi.UseShellExecute = false;
            try { Process.Start(psi); } catch { return; }

            IntPtr window = IntPtr.Zero;
            DateTime asked = DateTime.MinValue;
            DateTime deadline = DateTime.UtcNow.AddSeconds(15);
            while (DateTime.UtcNow < deadline)
            {
                if (window == IntPtr.Zero)
                    foreach (IntPtr one in Taskbar.WindowsOfProcesses(MainChromePids()))
                        if (Taskbar.TitleOf(one).IndexOf(mark, StringComparison.Ordinal) >= 0) { window = one; Taskbar.HideWindow(one); break; }
                if (window != IntPtr.Zero)
                {
                    if (!IsWindow(window)) break;
                    if ((DateTime.UtcNow - asked).TotalMilliseconds >= 500) { asked = DateTime.UtcNow; Taskbar.CloseWindow(window); }
                }
                Application.DoEvents();
                Thread.Sleep(10);
            }
            if (window == IntPtr.Zero) return;
            if (before != IntPtr.Zero && GetForegroundWindow() != before) SetForegroundWindow(before);

            // Until Chrome lets go of it, or it was opened for real meanwhile.
            deadline = DateTime.UtcNow.AddSeconds(8);
            while (DateTime.UtcNow < deadline && Taskbar.WindowsWithAppId(appId).Count == 0 && !Readable(profile.FolderPath))
            {
                Application.DoEvents();
                Thread.Sleep(100);
            }
            Taskbar.BadgesRedrawn();
        }

        // A question is on screen; nothing may happen behind it.
        private static bool DialogOpen()
        {
            foreach (Form form in Application.OpenForms)
                if (form.Modal || (form.IsHandleCreated && !IsWindowEnabled(form.Handle))) return true;
            return false;
        }

        [DllImport("user32.dll")]
        private static extern bool IsWindowEnabled(IntPtr hwnd);

        [DllImport("user32.dll")]
        private static extern bool IsWindow(IntPtr hwnd);

        [DllImport("user32.dll")]
        private static extern IntPtr GetForegroundWindow();

        [DllImport("user32.dll")]
        private static extern bool SetForegroundWindow(IntPtr hwnd);

        // ------------------------------------------- entries without a folder --
        // Chrome goes on listing a profile whose folder is gone, and opening it
        // there would build a blank one. Such an entry is taken off the list:
        // through the queue while Chrome runs, directly while it is closed.
        private static readonly Dictionary<string, DateTime> ghostSeen = new Dictionary<string, DateTime>(StringComparer.OrdinalIgnoreCase);
        private static readonly Dictionary<string, DateTime> standInMade = new Dictionary<string, DateTime>(StringComparer.OrdinalIgnoreCase);
        private static DateTime nextGhostLook = DateTime.MinValue;

        private static void ClearGhosts()
        {
            if (DateTime.UtcNow < nextGhostLook) return;
            nextGhostLook = DateTime.UtcNow.AddSeconds(10);
            try
            {
                string root = ChromeData.UserDataRoot;
                string statePath = Path.Combine(root, "Local State");
                if (!File.Exists(statePath)) return;
                var ghosts = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
                bool waiting = false;
                foreach (var pair in Jsn.Path(Jsn.Read(statePath), "profile", "info_cache"))
                {
                    var info = pair.Value as Dictionary<string, object>;
                    if (info == null || !pair.Key.StartsWith("Profile ", StringComparison.OrdinalIgnoreCase)) continue;
                    if (IsQueued(pair.Key) || Directory.Exists(Path.Combine(root, pair.Key))) { ghostSeen.Remove(pair.Key); continue; }
                    // Chrome lists a profile it is making a moment before its
                    // folder is there, so it has to stay this way for a while.
                    DateTime first;
                    if (!ghostSeen.TryGetValue(pair.Key, out first)) { ghostSeen[pair.Key] = DateTime.UtcNow; waiting = true; continue; }
                    if ((DateTime.UtcNow - first).TotalSeconds < 30) { waiting = true; continue; }
                    ghosts[pair.Key] = Jsn.Str(info, "name") ?? "";
                }
                // All of them together: two entries can be the same profile.
                if (waiting || ghosts.Count == 0) return;

                List<ProfileEntry> everyone = ChromeData.ListAll();
                var back = new List<string>();
                foreach (var ghost in ghosts)
                {
                    // Of several entries with this name, one knows the picture.
                    ProfileNote note = null;
                    foreach (var same in ghosts)
                    {
                        if (same.Value != ghost.Value) continue;
                        ProfileNote one = AppRecord.For(KeyOf(same.Key));
                        if (note == null || one.HasPicture) note = one;
                    }
                    ArchivedProfile found = ghost.Value.Length == 0 ? null : Archive.BringBackLost(ghost.Value, note, everyone);
                    if (found != null) back.Add(found.Name);
                }
                foreach (string dir in ghosts.Keys)
                {
                    AppRecord.Forget(KeyOf(dir));
                    ghostSeen.Remove(dir);
                    QueueRemove(dir);       // Apply or DropEntry does the rest
                }
                Raise(back.Count > 0
                    ? "\"" + String.Join("\", \"", back.ToArray()) + "\" had lost its folder, so its saved copy is back, parked."
                    : "Old entries were taken out of Chrome's profile list.");
            }
            catch { }
        }

        private static string KeyOf(string dir)
        {
            return new ProfileEntry { UserDataDir = ChromeData.UserDataRoot, ProfileDir = dir }.Key;
        }

        // Takes a parked or moved profile out of Chrome's menu while Chrome
        // runs. The profile's own data has already left this folder: what is
        // opened here is an empty stand-in, and Chrome deletes only that.
        private const string StandInMark = "Profile Studio stand-in.txt";
        private static readonly Dictionary<string, DateTime> unlisted = new Dictionary<string, DateTime>(StringComparer.OrdinalIgnoreCase);
        private static readonly Dictionary<string, int> dropTries = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase);

        private static bool IsStandIn(string folder) { return File.Exists(Path.Combine(folder, StandInMark)); }

        // Chrome's own list as last written to disk, a few seconds behind.
        private static bool ChromeLists(string dir)
        {
            try { return Jsn.Path(Jsn.Read(Path.Combine(ChromeData.UserDataRoot, "Local State")), "profile", "info_cache").ContainsKey(dir); }
            catch { return true; }
        }

        private static void MarkDropped(string dir)
        {
            Pending item;
            if (!Queue().TryGetValue(dir, out item) || !item.Remove) return;
            item.Dropped = true;
            SaveQueue();
            Taskbar.BadgesRedrawn();
        }

        private static void DropEntry(string dir)
        {
            if (String.IsNullOrEmpty(chromeExe) || !File.Exists(chromeExe)) return;
            // Chrome on its way out is left alone; Apply does the rest then.
            if (Taskbar.WindowsOfProcesses(MainChromePids()).Count == 0) return;
            // Unparked and parked again without ever being opened: Chrome does
            // not know it. Its list on disk runs a little behind, hence the wait.
            if (!ChromeLists(dir))
            {
                DateTime first;
                if (!unlisted.TryGetValue(dir, out first)) { unlisted[dir] = DateTime.UtcNow; return; }
                if ((DateTime.UtcNow - first).TotalSeconds >= 15) { unlisted.Remove(dir); MarkDropped(dir); }
                return;
            }
            unlisted.Remove(dir);
            int tries;
            dropTries.TryGetValue(dir, out tries);
            if (tries >= 3) return;
            dropTries[dir] = tries + 1;

            var standIn = new ProfileEntry();
            standIn.UserDataDir = ChromeData.UserDataRoot;
            standIn.ProfileDir = dir;
            string folder = standIn.FolderPath;
            string appId = Taskbar.AppIdFor(standIn);

            Pending item;
            if (!Queue().TryGetValue(dir, out item) || !item.Remove) return;
            item.StandIn = true;
            SaveQueue();
            standInMade[dir] = DateTime.UtcNow;
            Directory.CreateDirectory(folder);
            File.WriteAllText(Path.Combine(folder, StandInMark), "Made by Chrome Profile Studio to clear an old entry from Chrome's menu.");
            var profile = new Dictionary<string, object>();
            profile["ephemeral_mode"] = true;
            var root = new Dictionary<string, object>();
            root["profile"] = profile;
            Jsn.Write(Path.Combine(folder, "Preferences"), root);

            var psi = new ProcessStartInfo(chromeExe, "--user-data-dir=\"" + standIn.UserDataDir + "\" --profile-directory=\"" + dir +
                "\" --no-first-run --no-default-browser-check about:blank");
            psi.UseShellExecute = false;
            try { Process.Start(psi); } catch { }

            // Its window is hidden and closed the moment it shows.
            var closed = new HashSet<IntPtr>();
            DateTime deadline = DateTime.UtcNow.AddSeconds(20);
            DateTime nextLook = DateTime.MinValue;
            while (Directory.Exists(folder) && DateTime.UtcNow < deadline)
            {
                // An extension Chrome is still adding can keep the stand-in's
                // folder busy until Chrome exits. Off the list is what counts;
                // the folder is cleared away then.
                if (closed.Count > 0 && DateTime.UtcNow >= nextLook)
                {
                    if (!ChromeLists(dir)) break;
                    nextLook = DateTime.UtcNow.AddSeconds(1);
                }
                foreach (IntPtr window in Taskbar.WindowsWithAppId(appId))
                    if (closed.Add(window)) { Taskbar.HideWindow(window); Taskbar.CloseWindow(window); }
                Application.DoEvents();
                Thread.Sleep(closed.Count == 0 ? 15 : 100);
            }
            if (ChromeLists(dir)) return;      // looked at again on later ticks
            MarkDropped(dir);
        }

        private static void Raise(string line)
        {
            Action<string> handler = Changed;
            if (handler != null) { try { handler(line); } catch { } }
        }

        // Chrome rebuilt a closed profile as a blank one, because someone
        // opened it from Chrome's menu. Swap the real one back in: close the
        // blank window, put the parked data in its place and open it again.
        private static string Reclaim(string dir, string archiveId)
        {
            ArchivedProfile entry = Archive.ById(archiveId);
            // Already back, in another folder: send the old entry there.
            if (entry != null && entry.Restored && !String.IsNullOrEmpty(entry.RestoredKey))
            {
                ProfileEntry back = ChromeData.Find(entry.RestoredKey);
                return back == null ? null : Redirect(dir, back.ProfileDir);
            }
            if (entry == null || entry.Restored || !Directory.Exists(entry.FolderPath)) return null;
            // A parked single profile has no project; it comes back plain.
            Project project = Projects.ById(entry.Project);
            if (project == null && !String.IsNullOrEmpty(entry.Project)) return null;

            var blank = new ProfileEntry();
            blank.UserDataDir = ChromeData.UserDataRoot;
            blank.ProfileDir = dir;
            blank.Name = entry.Name;
            foreach (IntPtr window in Taskbar.WindowsWithAppId(Taskbar.AppIdFor(blank))) Taskbar.CloseWindow(window);

            DateTime deadline = DateTime.UtcNow.AddSeconds(10);
            while (!FolderFree(blank.FolderPath))
            {
                if (DateTime.UtcNow > deadline) return null;      // try again on a later tick
                Application.DoEvents();
                Thread.Sleep(250);
            }
            try { Directory.Delete(blank.FolderPath, true); }
            catch { return null; }

            Queue().Remove(dir);
            SaveQueue();
            List<string> said = Projects.Reopen(project, new List<ArchivedProfile> { entry }, chromeExe, dir);
            Taskbar.Forget();
            if (!entry.Restored) return said[0];       // it could not be brought back; this says why
            return "\"" + entry.Name + "\" was opened from Chrome's menu, so it was brought back" +
                   (project == null ? "" : " from \"" + project.Name + "\"") + " with its tabs and logins." + (said.Count > 1 ? "  " + said[0] : "");
        }
    }
}
