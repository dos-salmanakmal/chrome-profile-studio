using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;

namespace ChromeProfileStudio
{
    // ---------------------------------------------------------------- JSON --
    // Chrome's state files are plain JSON. Verified on this machine: a full
    // read/serialize round-trip of the real Local State produced zero
    // semantic differences, so rewriting whole files is safe.
    internal static class Jsn
    {
        // Where a damaged list of the app's own was moved to, if one was found.
        public static string SetAside;

        private static JavaScriptSerializer Serializer()
        {
            var s = new JavaScriptSerializer();
            s.MaxJsonLength = Int32.MaxValue;
            s.RecursionLimit = 512;
            return s;
        }

        public static Dictionary<string, object> Read(string path)
        {
            if (!File.Exists(path)) return new Dictionary<string, object>();
            string text = File.ReadAllText(path, Encoding.UTF8);
            if (text.Length == 0) return new Dictionary<string, object>();
            var parsed = Serializer().DeserializeObject(text) as Dictionary<string, object>;
            return parsed ?? new Dictionary<string, object>();
        }

        // For the app's own lists. A damaged one is moved aside, never written
        // over; one that is only busy is waited for, and then throws, so it is
        // not mistaken for an empty list and saved that way.
        public static Dictionary<string, object> ReadOwn(string path)
        {
            for (int tries = 0; ; tries++)
            {
                try
                {
                    if (!File.Exists(path)) return new Dictionary<string, object>();
                    var parsed = Serializer().DeserializeObject(File.ReadAllText(path, Encoding.UTF8)) as Dictionary<string, object>;
                    if (parsed != null) return parsed;
                    break;
                }
                catch (ArgumentException) { break; }
                catch (InvalidOperationException) { break; }
                catch (IOException) { if (tries >= 10) throw; }
                Thread.Sleep(100);
            }
            string aside = path + ".damaged-" + DateTime.Now.ToString("yyyyMMdd-HHmmss-fff", CultureInfo.InvariantCulture);
            File.Move(path, aside);
            SetAside = aside;
            return new Dictionary<string, object>();
        }

        public static void Write(string path, Dictionary<string, object> data)
        {
            string text = Serializer().Serialize(data);
            string temp = path + ".cps-tmp";
            File.WriteAllText(temp, text, new UTF8Encoding(false));
            if (File.Exists(path)) File.Replace(temp, path, null);
            else File.Move(temp, path);
        }

        // Returns the child dictionary at key, creating it when absent.
        public static Dictionary<string, object> Child(Dictionary<string, object> parent, string key)
        {
            object existing;
            if (parent.TryGetValue(key, out existing))
            {
                var dict = existing as Dictionary<string, object>;
                if (dict != null) return dict;
            }
            var created = new Dictionary<string, object>();
            parent[key] = created;
            return created;
        }

        public static Dictionary<string, object> Path(Dictionary<string, object> root, params string[] keys)
        {
            Dictionary<string, object> node = root;
            foreach (string key in keys) node = Child(node, key);
            return node;
        }

        public static string Str(Dictionary<string, object> d, string key)
        {
            object value;
            if (d != null && d.TryGetValue(key, out value) && value != null) return Convert.ToString(value);
            return null;
        }

        public static int Int(Dictionary<string, object> d, string key, int fallback)
        {
            object value;
            if (d == null || !d.TryGetValue(key, out value) || value == null) return fallback;
            try { return Convert.ToInt32(value, CultureInfo.InvariantCulture); }
            catch { return fallback; }
        }
    }

    // ------------------------------------------------------- avatar catalog --
    // Index -> cached high-resolution file name, taken from Chromium's
    // kDefaultAvatarIconResourceInfo. 26 is the grey placeholder and has no
    // file; 27..55 are the 29 modern pictures. Confirmed against this PC:
    // index 27 is avatar_origami_cat.png and index 26 shows as the placeholder.
    internal static class AvatarCatalog
    {
        public const int PlaceholderIndex = 26;
        public const int FirstIndex = 27;

        public static readonly string[] Files = new[]
        {
            "avatar_origami_cat.png", "avatar_origami_corgi.png", "avatar_origami_dragon.png",
            "avatar_origami_elephant.png", "avatar_origami_fox.png", "avatar_origami_monkey.png",
            "avatar_origami_panda.png", "avatar_origami_penguin.png", "avatar_origami_pinkbutterfly.png",
            "avatar_origami_rabbit.png", "avatar_origami_unicorn.png",
            "avatar_illustration_basketball.png", "avatar_illustration_bike.png", "avatar_illustration_bird.png",
            "avatar_illustration_cheese.png", "avatar_illustration_football.png", "avatar_illustration_ramen.png",
            "avatar_illustration_sunglasses.png", "avatar_illustration_sushi.png",
            "avatar_illustration_tamagotchi.png", "avatar_illustration_vinyl.png",
            "avatar_abstract_avocado.png", "avatar_abstract_cappuccino.png", "avatar_abstract_icecream.png",
            "avatar_abstract_icewater.png", "avatar_abstract_melon.png", "avatar_abstract_onigiri.png",
            "avatar_abstract_pizza.png", "avatar_abstract_sandwich.png"
        };

        public static readonly string[] Labels = new[]
        {
            "Origami Cat", "Origami Corgi", "Origami Dragon", "Origami Elephant", "Origami Fox",
            "Origami Monkey", "Origami Panda", "Origami Penguin", "Origami Pink Butterfly",
            "Origami Rabbit", "Origami Unicorn", "Basketball", "Bike", "Bird", "Cheese", "Football",
            "Ramen", "Sunglasses", "Sushi", "Tamagotchi", "Vinyl", "Avocado", "Cappuccino",
            "Ice Cream", "Ice Water", "Melon", "Onigiri", "Pizza", "Sandwich"
        };

        public static int LastIndex { get { return FirstIndex + Files.Length - 1; } }
        public static int SlotCount { get { return Files.Length; } }

        public static bool IsPictureIndex(int index)
        {
            return index >= FirstIndex && index <= LastIndex;
        }

        public static string FileForIndex(int index)
        {
            if (!IsPictureIndex(index)) return null;
            return Files[index - FirstIndex];
        }

        public static string LabelForIndex(int index)
        {
            if (index == PlaceholderIndex) return "Chrome placeholder";
            if (!IsPictureIndex(index)) return "Unknown";
            return Labels[index - FirstIndex];
        }

        public static string IconUrl(int index)
        {
            return "chrome://theme/IDR_PROFILE_AVATAR_" + index.ToString(CultureInfo.InvariantCulture);
        }

        public static int IndexFromIconUrl(string url)
        {
            if (String.IsNullOrEmpty(url)) return PlaceholderIndex;
            int marker = url.LastIndexOf('_');
            int parsed;
            if (marker >= 0 && Int32.TryParse(url.Substring(marker + 1), out parsed)) return parsed;
            return PlaceholderIndex;
        }
    }

    // ------------------------------------------------------------- profiles --
    internal sealed class ProfileEntry
    {
        public string UserDataDir;    // the Chrome user-data root this profile lives in
        public string ProfileDir;     // folder name inside it, e.g. "Profile 63"
        public string Name;
        public int AvatarIndex;
        public string GooglePhoto;    // the account photo Chrome shows for it, or null
        public bool Legacy;           // isolated profile from the old numbered mode
        public string Website = "";   // remembered by this app, not by Chrome
        public string FolderPath { get { return Path.Combine(UserDataDir, ProfileDir); } }
        public string Key { get { return (UserDataDir + "|" + ProfileDir).ToLowerInvariant(); } }
        public override string ToString() { return Name; }
    }

    internal static class ChromeData
    {
        private static string userDataRootOverride;
        private static string studioRootOverride;

        // Settable so the engine can be pointed at a throwaway Chrome folder
        // during testing. The app itself never sets these.
        public static string UserDataRoot
        {
            get
            {
                if (userDataRootOverride != null) return userDataRootOverride;
                return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                    "Google", "Chrome", "User Data");
            }
            set { userDataRootOverride = value; }
        }

        public static string StudioRoot
        {
            get
            {
                if (studioRootOverride != null) return studioRootOverride;
                return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                    "ChromeProfileStudio", "Profiles");
            }
            set { studioRootOverride = value; }
        }

        private static string LocalStatePath(string userDataDir) { return Path.Combine(userDataDir, "Local State"); }

        // One timestamped copy per run of any Chrome state file we are about to
        // rewrite, so a bad write is always recoverable.
        public static void BackUpOnce(string path)
        {
            if (!File.Exists(path)) return;
            string folder = Path.Combine(Path.GetDirectoryName(path), "_ProfileStudioBackups");
            Directory.CreateDirectory(folder);
            string stamp = DateTime.Now.ToString("yyyyMMdd", CultureInfo.InvariantCulture);
            string target = Path.Combine(folder, Path.GetFileName(path) + ".before_" + stamp);
            if (!File.Exists(target)) File.Copy(path, target);
        }

        public static List<ProfileEntry> ListAll()
        {
            var list = new List<ProfileEntry>();
            list.AddRange(ReadFromUserData(UserDataRoot, false));

            // Isolated profiles made by older versions of the numbered mode.
            if (Directory.Exists(StudioRoot))
            {
                foreach (string dir in Directory.GetDirectories(StudioRoot, "Profile-*"))
                {
                    foreach (ProfileEntry entry in ReadFromUserData(dir, true))
                    {
                        entry.Name = Path.GetFileName(dir).Replace("Profile-", "Profile ") + " (separate)";
                        list.Add(entry);
                    }
                }
            }
            list.Sort(delegate(ProfileEntry a, ProfileEntry b)
            {
                if (a.Legacy != b.Legacy) return a.Legacy ? 1 : -1;
                return String.Compare(a.Name, b.Name, StringComparison.CurrentCultureIgnoreCase);
            });
            return list;
        }

        private static List<ProfileEntry> ReadFromUserData(string userDataDir, bool legacy)
        {
            var list = new List<ProfileEntry>();
            string statePath = LocalStatePath(userDataDir);
            if (!File.Exists(statePath)) return list;
            Dictionary<string, object> state;
            try { state = Jsn.Read(statePath); }
            catch { return list; }
            var cache = Jsn.Path(state, "profile", "info_cache");
            // Changes waiting for Chrome to exit are part of the app's view.
            bool main = !legacy && ChromeLive.IsMainRoot(userDataDir);
            foreach (var pair in cache)
            {
                var info = pair.Value as Dictionary<string, object>;
                if (info == null) continue;
                if (!Directory.Exists(Path.Combine(userDataDir, pair.Key))) continue;
                if (main && ChromeLive.IsRemoved(pair.Key)) continue;
                string name = Jsn.Str(info, "name");
                int avatar = AvatarCatalog.IndexFromIconUrl(Jsn.Str(info, "avatar_icon"));
                if (main) ChromeLive.Overlay(pair.Key, ref name, ref avatar);
                ProfileEntry listed = MakeEntry(userDataDir, pair.Key, name, avatar, legacy);
                listed.GooglePhoto = GooglePhotoOf(listed, info);
                list.Add(listed);
            }
            if (main)
            {
                foreach (string dir in ChromeLive.Added())
                {
                    if (cache.ContainsKey(dir) || !Directory.Exists(Path.Combine(userDataDir, dir))) continue;
                    string name = dir;
                    int avatar = -1;
                    ChromeLive.Overlay(dir, ref name, ref avatar);
                    list.Add(MakeEntry(userDataDir, dir, name, avatar, false));
                }
            }
            return list;
        }

        // A profile signed in to Google usually wears its account's photo. It
        // still has a picture slot underneath, which may hold a picture this
        // app once painted there for another profile. Chrome's list and the
        // profile's own settings can disagree about the photo while Chrome
        // runs; an open window goes by the profile's settings.
        internal static string GooglePhotoOf(ProfileEntry profile, Dictionary<string, object> info)
        {
            try
            {
                string file = Jsn.Str(info, "gaia_picture_file_name");
                if (String.IsNullOrEmpty(file) || AppRecord.For(profile.Key).HasPicture) return null;
                string path = Path.Combine(profile.FolderPath, Path.GetFileName(file));
                if (!File.Exists(path)) return null;
                if (IsOn(info, "use_gaia_picture")) return path;
                string prefs = Path.Combine(profile.FolderPath, "Preferences");
                if (!File.Exists(prefs)) return null;
                // The list is read often and this file can be large.
                DateTime written = File.GetLastWriteTimeUtc(prefs);
                KeyValuePair<DateTime, bool> seen;
                lock (photoSeen)
                    if (photoSeen.TryGetValue(prefs, out seen) && seen.Key == written) return seen.Value ? path : null;
                bool on = IsOn(Jsn.Path(Jsn.Read(prefs), "profile"), "using_gaia_avatar");
                lock (photoSeen) photoSeen[prefs] = new KeyValuePair<DateTime, bool>(written, on);
                return on ? path : null;
            }
            catch { return null; }
        }

        private static readonly Dictionary<string, KeyValuePair<DateTime, bool>> photoSeen =
            new Dictionary<string, KeyValuePair<DateTime, bool>>(StringComparer.OrdinalIgnoreCase);

        internal static bool IsOn(Dictionary<string, object> values, string key)
        {
            object value;
            return values.TryGetValue(key, out value) && value is bool && (bool)value;
        }

        private static ProfileEntry MakeEntry(string userDataDir, string dir, string name, int avatar, bool legacy)
        {
            var entry = new ProfileEntry();
            entry.UserDataDir = userDataDir;
            entry.ProfileDir = dir;
            entry.Name = String.IsNullOrEmpty(name) ? dir : name;
            entry.AvatarIndex = avatar;
            entry.Legacy = legacy;
            entry.Website = AppRecord.For(entry.Key).Website;
            return entry;
        }

        // A folder name is never used twice. Chrome keeps the names of profiles
        // that were deleted or parked while it ran, and wipes those folders the
        // next time it starts - also when a new profile has been put there
        // since (measured 16 Dec 2026, after it took a real profile). Chrome
        // counts its own folders up from 1, so these start well clear of them.
        public static string NextProfileDirName(string userDataDir)
        {
            int last = 1000;
            string counter = Path.Combine(Path.GetDirectoryName(AppRecord.FilePath), "last-folder.txt");
            try { if (File.Exists(counter)) last = Math.Max(last, Int32.Parse(File.ReadAllText(counter).Trim(), CultureInfo.InvariantCulture)); }
            catch { }

            // Should that note be lost, everything still known by name counts.
            var known = new List<string>(ChromeLive.QueuedDirs());
            try { foreach (string path in Directory.GetDirectories(userDataDir)) known.Add(Path.GetFileName(path)); } catch { }
            try
            {
                var state = Jsn.Read(LocalStatePath(userDataDir));
                known.AddRange(Jsn.Path(state, "profile", "info_cache").Keys);
                known.AddRange(DeletedByChrome(state));
            }
            catch { }
            known.AddRange(Archive.HandledDirs());
            foreach (string dir in known)
            {
                int number;
                if (dir.StartsWith("Profile ", StringComparison.OrdinalIgnoreCase) && Int32.TryParse(dir.Substring(8), out number) && number < 1000000)
                    last = Math.Max(last, number);
            }
            last++;
            Directory.CreateDirectory(Path.GetDirectoryName(counter));
            File.WriteAllText(counter, last.ToString(CultureInfo.InvariantCulture));
            return "Profile " + last.ToString(CultureInfo.InvariantCulture);
        }

        // The folder names Chrome will wipe at its next start.
        public static List<string> DeletedByChrome(Dictionary<string, object> state)
        {
            var names = new List<string>();
            object value;
            if (!Jsn.Path(state, "profiles").TryGetValue("profile_basenames_deleted", out value)) return names;
            var listed = value as System.Collections.IEnumerable;
            if (listed != null && !(value is string)) foreach (object name in listed) names.Add(Convert.ToString(name));
            return names;
        }

        public static bool NameExists(string name)
        {
            foreach (ProfileEntry entry in ListAll())
                if (String.Equals(entry.Name, name, StringComparison.CurrentCultureIgnoreCase)) return true;
            return false;
        }

        // Creates a complete, named Chrome profile without Chrome's help.
        // Verified on this machine: Chrome accepts a hand-built profile folder,
        // Local State entry, Preferences and Secure Preferences, keeps the name
        // and picture slot, and adopts the startup setting.
        public static ProfileEntry CreateProfile(string name, int avatarIndex, bool restoreSession)
        {
            string root = UserDataRoot;
            Directory.CreateDirectory(root);
            string statePath = LocalStatePath(root);
            BackUpOnce(statePath);

            string dirName = NextProfileDirName(root);
            string folder = Path.Combine(root, dirName);
            Directory.CreateDirectory(folder);
            bool live = ChromeLive.IsMainRoot(root) && ChromeLive.MainRunning();

            if (live) ChromeLive.QueueAdd(dirName, name, avatarIndex);
            else {
            var state = Jsn.Read(statePath);
            var cache = Jsn.Path(state, "profile", "info_cache");
            var info = new Dictionary<string, object>();
            info["name"] = name;
            info["avatar_icon"] = AvatarCatalog.IconUrl(avatarIndex);
            info["use_gaia_picture"] = false;
            info["is_using_default_avatar"] = false;
            info["is_using_default_name"] = false;
            info["is_consented_primary_account"] = false;
            info["background_apps"] = false;
            info["shortcut_name"] = name;
            cache[dirName] = info;

            var profileRoot = Jsn.Child(state, "profile");
            object orderValue;
            var order = new List<object>();
            if (profileRoot.TryGetValue("profiles_order", out orderValue))
            {
                var existing = orderValue as object[];
                if (existing != null) order.AddRange(existing);
                else { var asList = orderValue as List<object>; if (asList != null) order.AddRange(asList); }
            }
            if (!order.Contains(dirName)) order.Add(dirName);
            profileRoot["profiles_order"] = order.ToArray();
            Jsn.Write(statePath, state);
            }

            // Chrome reads the name and picture from here when it takes in a
            // profile it was not told about.
            var prefs = new Dictionary<string, object>();
            var prefProfile = Jsn.Child(prefs, "profile");
            prefProfile["name"] = name;
            prefProfile["avatar_index"] = avatarIndex;
            prefProfile["using_default_name"] = false;
            prefProfile["using_default_avatar"] = false;
            // Without this Chrome shows the "didn't shut down correctly" bar.
            prefProfile["exit_type"] = "Normal";
            Jsn.Write(Path.Combine(folder, "Preferences"), prefs);

            if (restoreSession) SecurePrefs.SetRestoreLastSession(folder);

            var entry = new ProfileEntry();
            entry.UserDataDir = root;
            entry.ProfileDir = dirName;
            entry.Name = name;
            entry.AvatarIndex = avatarIndex;
            return entry;
        }

        public static void SetAvatarIndex(ProfileEntry profile, int avatarIndex)
        {
            if (LiveFor(profile)) ChromeLive.QueueSet(profile.ProfileDir, null, avatarIndex);
            else
            {
                string statePath = LocalStatePath(profile.UserDataDir);
                BackUpOnce(statePath);
                var state = Jsn.Read(statePath);
                var info = Jsn.Path(state, "profile", "info_cache", profile.ProfileDir);
                info["avatar_icon"] = AvatarCatalog.IconUrl(avatarIndex);
                info["use_gaia_picture"] = false;
                info["is_using_default_avatar"] = false;
                Jsn.Write(statePath, state);
            }

            string prefPath = Path.Combine(profile.FolderPath, "Preferences");
            if (File.Exists(prefPath))
            {
                var prefs = Jsn.Read(prefPath);
                Jsn.Child(prefs, "profile")["avatar_index"] = avatarIndex;
                Jsn.Child(prefs, "profile")["using_default_avatar"] = false;
                Jsn.Write(prefPath, prefs);
            }
            profile.AvatarIndex = avatarIndex;
        }

        public static void Rename(ProfileEntry profile, string name)
        {
            if (LiveFor(profile)) ChromeLive.QueueSet(profile.ProfileDir, name, -1);
            else
            {
                string statePath = LocalStatePath(profile.UserDataDir);
                BackUpOnce(statePath);
                var state = Jsn.Read(statePath);
                var info = Jsn.Path(state, "profile", "info_cache", profile.ProfileDir);
                info["name"] = name;
                info["shortcut_name"] = name;
                info["is_using_default_name"] = false;
                Jsn.Write(statePath, state);
            }

            string prefPath = Path.Combine(profile.FolderPath, "Preferences");
            if (File.Exists(prefPath))
            {
                var prefs = Jsn.Read(prefPath);
                Jsn.Child(prefs, "profile")["name"] = name;
                Jsn.Child(prefs, "profile")["using_default_name"] = false;
                Jsn.Write(prefPath, prefs);
            }
            profile.Name = name;
        }

        // Removes the profile from Chrome's list and sends its folder to the
        // Recycle Bin, so a mistake stays recoverable.
        public static ProfileEntry Find(string key)
        {
            foreach (ProfileEntry entry in ListAll())
                if (String.Equals(entry.Key, key, StringComparison.OrdinalIgnoreCase)) return entry;
            return null;
        }

        // Takes the profile out of Chrome's records and leaves its folder alone.
        // Archiving copies the folder first, then calls this, then removes it.
        public static void Forget(ProfileEntry profile)
        {
            if (LiveFor(profile)) { ChromeLive.QueueRemove(profile.ProfileDir); return; }
            string statePath = LocalStatePath(profile.UserDataDir);
            BackUpOnce(statePath);
            var state = Jsn.Read(statePath);
            var cache = Jsn.Path(state, "profile", "info_cache");
            cache.Remove(profile.ProfileDir);

            var profileRoot = Jsn.Child(state, "profile");
            object orderValue;
            if (profileRoot.TryGetValue("profiles_order", out orderValue))
            {
                var kept = new List<object>();
                var existing = orderValue as object[];
                if (existing != null)
                    foreach (object item in existing)
                        if (!String.Equals(Convert.ToString(item), profile.ProfileDir, StringComparison.Ordinal)) kept.Add(item);
                profileRoot["profiles_order"] = kept.ToArray();
            }
            if (String.Equals(Jsn.Str(profileRoot, "last_used"), profile.ProfileDir, StringComparison.Ordinal))
                profileRoot.Remove("last_used");
            Jsn.Write(statePath, state);
        }

        // True when this profile's Chrome is running, so Local State edits
        // must wait in ChromeLive's queue until it exits.
        private static bool LiveFor(ProfileEntry profile)
        {
            return !profile.Legacy && ChromeLive.IsMainRoot(profile.UserDataDir) && ChromeLive.MainRunning();
        }

        public static void Delete(ProfileEntry profile)
        {
            Forget(profile);

            if (Directory.Exists(profile.FolderPath)) Recycle.Directory(profile.FolderPath);

            // A legacy isolated profile owns its whole user-data folder.
            if (profile.Legacy && Directory.Exists(profile.UserDataDir)) Recycle.Directory(profile.UserDataDir);
        }

        public static string FindChromeExe()
        {
            var candidates = new[]
            {
                Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "Google", "Chrome", "Application", "chrome.exe"),
                Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86), "Google", "Chrome", "Application", "chrome.exe"),
                Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Google", "Chrome", "Application", "chrome.exe")
            };
            return candidates.FirstOrDefault(File.Exists) ?? "";
        }

        // What was typed as a website, as a full address: "app.example.com"
        // gets its https://, and nothing in it can end Chrome's argument.
        public static string FullAddress(string typed)
        {
            string site = (typed ?? "").Trim().Replace("\"", "%22").Replace(" ", "%20").Replace("\\", "%5C");
            if (site.Length == 0) return "";
            if (site.IndexOf("://", StringComparison.Ordinal) > 0 ||
                site.StartsWith("about:", StringComparison.OrdinalIgnoreCase)) return site;
            bool local = site.StartsWith("localhost", StringComparison.OrdinalIgnoreCase) || site.StartsWith("127.0.0.1", StringComparison.Ordinal);
            return (local ? "http://" : "https://") + site;
        }

        // Why a typed address cannot be opened, or "" when it can.
        public static string WebsiteProblem(string typed)
        {
            if ((typed ?? "").Trim().Length == 0) return "Type or paste a website first.";
            Uri uri;
            bool fine = Uri.TryCreate(FullAddress(typed), UriKind.Absolute, out uri) &&
                (uri.Scheme == Uri.UriSchemeHttp || uri.Scheme == Uri.UriSchemeHttps) && uri.Host.Length > 0 &&
                uri.Host.IndexOf('%') < 0 && uri.Host.IndexOf("..", StringComparison.Ordinal) < 0 &&
                (uri.Host.IndexOf('.') > 0 || uri.Host.StartsWith("[", StringComparison.Ordinal) || uri.IsLoopback ||
                 typed.IndexOf("://", StringComparison.Ordinal) > 0);
            return fine ? "" : "That does not look like a website. Try something like example.com.";
        }

        // The websites a new profile opens the first time, and only then: the
        // one every new profile gets, and its own. Split by a space.
        public static string FirstWebsites(string shared, string own)
        {
            shared = FullAddress(shared);
            own = FullAddress(own);
            if (shared.Length == 0 || String.Equals(shared, own, StringComparison.OrdinalIgnoreCase)) return own;
            return own.Length == 0 ? shared : shared + " " + own;
        }

        // Websites as new tabs in the profile's open window.
        public static Process OpenTab(string chromeExe, ProfileEntry profile, string website)
        {
            var psi = new ProcessStartInfo(chromeExe,
                "--user-data-dir=\"" + profile.UserDataDir + "\" --profile-directory=\"" + profile.ProfileDir + "\" \"" + website.Replace(" ", "\" \"") + "\"");
            psi.UseShellExecute = false;
            return Process.Start(psi);
        }

        public static Process Launch(string chromeExe, ProfileEntry profile, string website)
        {
            return Launch(chromeExe, profile, website, false);
        }

        // exposeWebPage turns on renderer accessibility, without which the
        // buttons inside a Chrome Web Store page cannot be found or clicked.
        public static Process Launch(string chromeExe, ProfileEntry profile, string website, bool exposeWebPage)
        {
            var builder = new StringBuilder();
            builder.Append("--user-data-dir=\"").Append(profile.UserDataDir).Append("\" ");
            builder.Append("--profile-directory=\"").Append(profile.ProfileDir).Append("\" ");
            builder.Append("--no-first-run --no-default-browser-check ");
            if (exposeWebPage) builder.Append("--force-renderer-accessibility ");
            builder.Append("--new-window");
            if (!String.IsNullOrEmpty(website)) builder.Append(" \"").Append(website.Replace(" ", "\" \"")).Append("\"");
            var psi = new ProcessStartInfo(chromeExe, builder.ToString());
            psi.UseShellExecute = false;
            return Process.Start(psi);
        }
    }

    // -------------------------------------------------- the startup setting --
    // "Continue where you left off" lives in Secure Preferences and is signed,
    // so Chrome throws away a value written without a matching signature.
    // The signature is the same for every profile on one PC but different on
    // every PC, so StartupSignature has the installed Chrome make it. Chrome
    // accepts it and then re-signs the file itself.
    internal static class SecurePrefs
    {
        public const int RestoreLastSession = 1;

        // False, with the file left alone, when this PC's signature could not
        // be made: Chrome would throw an unsigned setting away.
        public static bool SetRestoreLastSession(string profileFolder)
        {
            string signature = StartupSignature.Get(ChromeLive.ChromeExe);
            if (signature == null) return false;
            string path = Path.Combine(profileFolder, "Secure Preferences");
            if (File.Exists(path)) ChromeData.BackUpOnce(path);
            var prefs = Jsn.Read(path);
            Jsn.Child(prefs, "session")["restore_on_startup"] = RestoreLastSession;
            var macs = Jsn.Path(prefs, "protection", "macs", "session");
            macs["restore_on_startup"] = signature;
            // Stale: it is bound to this profile and Chrome rewrites it.
            macs.Remove("restore_on_startup_encrypted_hash");
            Jsn.Write(path, prefs);
            return true;
        }

        public static bool HasRestoreLastSession(string profileFolder)
        {
            string path = Path.Combine(profileFolder, "Secure Preferences");
            if (!File.Exists(path)) return false;
            try
            {
                var prefs = Jsn.Read(path);
                object session;
                if (!prefs.TryGetValue("session", out session)) return false;
                var dict = session as Dictionary<string, object>;
                return dict != null && Jsn.Int(dict, "restore_on_startup", 0) == RestoreLastSession;
            }
            catch { return false; }
        }
    }

    // --------------------------------------------------------- recycle bin --
    // Deleting a profile throws away logins, history and cookies, so the folder
    // goes to the Recycle Bin and stays recoverable until the bin is emptied.
    internal static class Recycle
    {
        public static void Directory(string path)
        {
            Microsoft.VisualBasic.FileIO.FileSystem.DeleteDirectory(
                path,
                Microsoft.VisualBasic.FileIO.UIOption.OnlyErrorDialogs,
                Microsoft.VisualBasic.FileIO.RecycleOption.SendToRecycleBin,
                Microsoft.VisualBasic.FileIO.UICancelOption.ThrowException);
        }
    }

    // ------------------------------------------------------- icon building --
    // System.Drawing cannot save a usable multi-size .ico, so the file is
    // assembled by hand with a PNG frame per size. Windows Vista and later
    // read PNG frames at every size.
    internal static class IcoWriter
    {
        private static readonly int[] Sizes = new[] { 16, 24, 32, 48, 64, 128, 256 };

        public static void Save(Bitmap source, string path)
        {
            var frames = new List<byte[]>();
            foreach (int size in Sizes)
            {
                using (var frame = new Bitmap(size, size, PixelFormat.Format32bppArgb))
                {
                    using (Graphics g = Graphics.FromImage(frame))
                    {
                        g.InterpolationMode = InterpolationMode.HighQualityBicubic;
                        g.SmoothingMode = SmoothingMode.AntiAlias;
                        g.PixelOffsetMode = PixelOffsetMode.HighQuality;
                        g.Clear(Color.Transparent);
                        g.DrawImage(source, new Rectangle(0, 0, size, size));
                    }
                    using (var buffer = new MemoryStream())
                    {
                        frame.Save(buffer, ImageFormat.Png);
                        frames.Add(buffer.ToArray());
                    }
                }
            }

            string folder = Path.GetDirectoryName(path);
            if (!String.IsNullOrEmpty(folder)) System.IO.Directory.CreateDirectory(folder);
            string temp = path + ".cps-tmp";
            using (var file = new FileStream(temp, FileMode.Create, FileAccess.Write))
            using (var writer = new BinaryWriter(file))
            {
                writer.Write((short)0);                 // reserved
                writer.Write((short)1);                 // type: icon
                writer.Write((short)frames.Count);
                int offset = 6 + (16 * frames.Count);
                for (int i = 0; i < frames.Count; i++)
                {
                    int size = Sizes[i];
                    writer.Write((byte)(size >= 256 ? 0 : size));
                    writer.Write((byte)(size >= 256 ? 0 : size));
                    writer.Write((byte)0);              // palette count
                    writer.Write((byte)0);              // reserved
                    writer.Write((short)1);             // colour planes
                    writer.Write((short)32);            // bits per pixel
                    writer.Write(frames[i].Length);
                    writer.Write(offset);
                    offset += frames[i].Length;
                }
                foreach (byte[] frame in frames) writer.Write(frame);
            }
            if (File.Exists(path)) File.Replace(temp, path, null);
            else File.Move(temp, path);
        }
    }
}
