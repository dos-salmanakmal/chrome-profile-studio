using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

namespace ChromeProfileStudio
{
    // ------------------------------------------------------------- taskbar --
    // Chrome now also points each profile window's taskbar button at the
    // profile's Google Profile.ico (its relaunch icon), and Windows then draws
    // that file rather than the window's icon. Measured on this PC, Dec 2026:
    // an icon sent to the window no longer shows, but the picture written
    // into Google Profile.ico does, at once. So that file holds the plain
    // picture too, and is put back whenever Chrome rewrites it.
    //
    // Earlier: a running Chrome window's taskbar button showed the window's own icon,
    // which Chrome always sets to its logo; the profile shows only as Chrome's
    // small corner badge, drawn from Chrome's built-in art and never from the
    // picture this app put in the Avatars folder. Google Profile.ico is used
    // only once a window is pinned. Measured on this PC: a shortcut carrying
    // the profile's window ID changes nothing, but sending the window a new
    // icon from outside does. So while the app runs it watches for Chrome
    // windows and gives each profile window its picture.
    internal static class Taskbar
    {
        internal const string IconFile = "Profile Studio Taskbar.ico";

        // ------------------------------------------------- the picture file --
        // The plain picture, kept in the profile folder so it goes wherever
        // the profile goes and is gone when the profile is.
        public static void Apply(ProfileEntry profile, string picturePath, bool force)
        {
            if (String.IsNullOrEmpty(picturePath) || !File.Exists(picturePath)) return;
            if (!Directory.Exists(profile.FolderPath)) return;
            string iconPath = Path.Combine(profile.FolderPath, IconFile);
            if (!force && File.Exists(iconPath)) return;
            using (Bitmap square = Pictures.LoadSquare(picturePath, 256))
                IcoWriter.Save(square, iconPath);
            SyncChromeIcon(profile.FolderPath, iconPath);
            Badges.PicturesChanged();
            iconsStale = true;
            Forget();
        }

        // Windows has old icon pictures cached: true at the start, and after
        // any icon file changes. Cleared by the next look at the windows.
        private static bool iconsStale = true;

        // Google Profile.ico gets the same picture; Chrome rewrites it now and
        // then (with its logo and a small badge), so it is checked again on
        // every look at the windows and put back when it differs.
        private static readonly Dictionary<string, DateTime> chromeIconSeen =
            new Dictionary<string, DateTime>(StringComparer.OrdinalIgnoreCase);

        private static void SyncChromeIcon(string folder, string iconPath)
        {
            try
            {
                string chromeIco = Path.Combine(folder, "Google Profile.ico");
                DateTime ours = File.GetLastWriteTimeUtc(iconPath);
                DateTime theirs = File.Exists(chromeIco) ? File.GetLastWriteTimeUtc(chromeIco) : DateTime.MinValue;
                DateTime seen;
                if (chromeIconSeen.TryGetValue(chromeIco, out seen) && seen == theirs && theirs >= ours) return;
                bool same = theirs != DateTime.MinValue && SameBytes(iconPath, chromeIco);
                if (!same)
                {
                    File.Copy(iconPath, chromeIco, true);
                    Shell.NotifyIconChanged(chromeIco);
                    iconsStale = true;
                    theirs = File.GetLastWriteTimeUtc(chromeIco);
                }
                chromeIconSeen[chromeIco] = theirs;
            }
            catch { }
        }

        private static bool SameBytes(string a, string b)
        {
            var fa = new FileInfo(a); var fb = new FileInfo(b);
            if (fa.Length != fb.Length) return false;
            byte[] x = File.ReadAllBytes(a), y = File.ReadAllBytes(b);
            for (int i = 0; i < x.Length; i++) if (x[i] != y[i]) return false;
            return true;
        }

        public static bool HasPicture(string profileFolder) { return File.Exists(Path.Combine(profileFolder, IconFile)); }

        public static void Remove(ProfileEntry profile)
        {
            try
            {
                string iconPath = Path.Combine(profile.FolderPath, IconFile);
                if (File.Exists(iconPath)) File.Delete(iconPath);
            }
            catch { }
            Forget();
        }

        // Mirrors Chrome's GetProfileIdFromPath, checked against a real Chrome
        // window: "Chrome.UserData.Profile9". The default profile of the
        // default user-data folder is plain "Chrome"; any other is
        // "<user data folder>.<profile folder>" keeping only letters, digits,
        // '_' and '.'.
        public static string AppIdFor(ProfileEntry profile)
        {
            string browser = BrowserModelId();
            bool defaultRoot = String.Equals(
                Path.GetFullPath(profile.UserDataDir).TrimEnd('\\'),
                Path.GetFullPath(ChromeData.UserDataRoot).TrimEnd('\\'), StringComparison.OrdinalIgnoreCase);
            if (defaultRoot && String.Equals(profile.ProfileDir, "Default", StringComparison.OrdinalIgnoreCase))
                return browser;

            string joined = Path.GetFileName(profile.UserDataDir.TrimEnd('\\')) + "." + profile.ProfileDir;
            var id = new StringBuilder();
            foreach (char c in joined)
                if ((c < 128 && Char.IsLetterOrDigit(c)) || c == '_' || c == '.') id.Append(c);

            // Chrome caps the whole ID at 128 characters, split evenly.
            const int perPart = 128 / 2 - 1;
            if (browser.Length > perPart) browser = browser.Substring(0, perPart);
            string suffix = id.Length > perPart ? id.ToString().Substring(0, perPart) : id.ToString();
            return browser + "." + suffix;
        }

        private static string cachedBrowserId;

        // "Chrome" for a system-wide install, "Chrome.<code>" for a per-user
        // one. Read off Chrome's own Start Menu shortcut rather than guessed.
        private static string BrowserModelId()
        {
            if (cachedBrowserId != null) return cachedBrowserId;
            string found = null;
            foreach (Environment.SpecialFolder place in new[]
                { Environment.SpecialFolder.Programs, Environment.SpecialFolder.CommonPrograms })
            {
                string link = Path.Combine(Environment.GetFolderPath(place), "Google Chrome.lnk");
                if (!File.Exists(link)) continue;
                found = ReadAppId(link, IntPtr.Zero);
                if (!String.IsNullOrEmpty(found)) break;
            }
            cachedBrowserId = String.IsNullOrEmpty(found) ? "Chrome" : found;
            return cachedBrowserId;
        }

        // ------------------------------------------------------ the watcher --
        private sealed class Wearing
        {
            public string IconPath;
            public DateTime Written;
            public Icon Big, Small;
            public Badges.Face Face;
        }

        private static System.Windows.Forms.Timer timer;
        private static Dictionary<string, Wearing> byAppId;
        private static DateTime mapBuilt = DateTime.MinValue;
        private static readonly Dictionary<IntPtr, IntPtr> dressed = new Dictionary<IntPtr, IntPtr>();

        // Called once from the UI thread; the window-property calls need STA.
        public static void StartWatching()
        {
            if (timer != null) return;
            timer = new System.Windows.Forms.Timer();
            timer.Interval = 1500;
            timer.Tick += delegate { try { Sweep(); } catch { } };
            timer.Start();
            try { Sweep(); } catch { }
        }

        // Picture changed, removed, or a profile came and went: rebuild the
        // map on the next sweep, and re-dress every window.
        public static void Forget() { mapBuilt = DateTime.MinValue; }

        // Removing a badge calls into Windows, which may let another tick in.
        private static bool sweeping;
        private static void Sweep()
        {
            if (sweeping) return;
            sweeping = true;
            try { Look(); } finally { sweeping = false; }
        }

        private static void Look()
        {
            if (byAppId == null || (DateTime.Now - mapBuilt).TotalSeconds > 15) BuildMap();
            if (iconsStale) { iconsStale = false; Shell.RefreshAllIcons(); }
            // Windows are looked at even when no profile has a picture: one
            // that comes back with its picture must still be noticed.

            var seen = new HashSet<IntPtr>();
            var twice = new HashSet<IntPtr>();
            var open = new HashSet<string>(StringComparer.Ordinal);
            bool newcomer = false, redrawn = TaskbarRestarted();
            EnumWindows(delegate (IntPtr hwnd, IntPtr unused)
            {
                if (!IsWindowVisible(hwnd)) return true;
                var cls = new StringBuilder(64);
                GetClassName(hwnd, cls, cls.Capacity);
                if (cls.ToString() != "Chrome_WidgetWin_1") return true;
                if (GetWindow(hwnd, GW_OWNER) != IntPtr.Zero) return true;

                string appId = ReadAppId(null, hwnd);
                if (appId == null) return true;
                open.Add(appId);
                if (IsProfileWindow(appId) && settled.Add(appId)) redrawn = true;
                Wearing wear;
                if (!byAppId.TryGetValue(appId, out wear))
                {
                    // A profile window the map has not met yet: one just
                    // opened or brought back while Chrome runs. Look again
                    // soon rather than leave it in Chrome's logo for 15 s.
                    if (metWithout.Add(appId)) newcomer = true;
                    if (drawnTwice.Contains(appId)) { twice.Add(hwnd); if (cleared.Add(hwnd)) BadgeDue(hwnd); }
                    return true;
                }
                if (wear.Big == null) return true;
                seen.Add(hwnd);

                // Chrome may put its logo back (a theme change, a new window
                // reusing the handle); the icon it holds now says so.
                IntPtr current;
                SendMessageTimeout(hwnd, WM_GETICON, (IntPtr)ICON_BIG, IntPtr.Zero, SMTO_ABORTIFHUNG, 200, out current);
                IntPtr done;
                if (current == wear.Big.Handle && dressed.TryGetValue(hwnd, out done) && done == wear.Big.Handle) return true;

                // A window just opened: Chrome may have rewritten the icon
                // file its taskbar button reads, so check it at once.
                if (!dressed.ContainsKey(hwnd)) SyncChromeIcon(Path.GetDirectoryName(wear.IconPath), wear.IconPath);
                IntPtr ignored;
                SendMessageTimeout(hwnd, WM_SETICON, (IntPtr)ICON_BIG, wear.Big.Handle, SMTO_ABORTIFHUNG, 200, out ignored);
                SendMessageTimeout(hwnd, WM_SETICON, (IntPtr)ICON_SMALL, wear.Small.Handle, SMTO_ABORTIFHUNG, 200, out ignored);
                if (!dressed.TryGetValue(hwnd, out done) || done != wear.Big.Handle) BadgeDue(hwnd);
                dressed[hwnd] = wear.Big.Handle;
                return true;
            }, IntPtr.Zero);

            foreach (IntPtr gone in new List<IntPtr>(dressed.Keys))
                if (!seen.Contains(gone)) { dressed.Remove(gone); badgeDue.Remove(gone); buttonOrder.Remove(gone); suspects.Remove(gone); removals.Remove(gone); restUntil.Remove(gone); }
            foreach (IntPtr gone in new List<IntPtr>(cleared))
                if (!twice.Contains(gone)) { cleared.Remove(gone); if (!dressed.ContainsKey(gone)) { badgeDue.Remove(gone); buttonOrder.Remove(gone); } }
            if (redrawn || badgesBack)
            {
                foreach (IntPtr hwnd in dressed.Keys) BadgeDue(hwnd);
                foreach (IntPtr hwnd in cleared) BadgeDue(hwnd);
            }
            badgesBack = false;
            LookForBadges();
            RemoveBadges();

            // A profile window opened or closed: the page's Open and Close
            // buttons follow it.
            var ids = new List<string>(open); ids.Sort(StringComparer.Ordinal);
            string now = String.Join("|", ids.ToArray());
            if (now != openSeen)
            {
                bool first = openSeen == null;
                openSeen = now;
                Action handler = OpenChanged;
                if (!first && handler != null) { try { handler(); } catch { } }
            }

            // Rebuilt and swept again at once. A window ID found
            // without a picture is remembered, so a profile that has none
            // (the plain Chrome one) does not keep the map rebuilding.
            if (newcomer) { Forget(); Look(); }
        }

        // Chrome lays a small badge over the button, drawn from its built-in
        // art for the picture slot (a dog, a cat), so it never matches the
        // picture. Windows lets only Chrome set that badge, but it belongs to
        // the button: taking the button away and adding it again leaves it
        // off, with the picture read afresh. That also moves the button to
        // the end, so it is done only where a badge is seen on the button (see
        // Badges). Chrome draws one when a window opens, and on every window
        // when a profile is added or removed; after a restart of the PC it
        // came later than any fixed wait, so the buttons are also looked at
        // every few seconds. A button that cannot be found on screen is
        // done without looking in the first two cases.
        private static readonly Dictionary<IntPtr, DateTime> badgeDue = new Dictionary<IntPtr, DateTime>();

        // Oldest first, so buttons put back together keep their order.
        private static readonly List<IntPtr> buttonOrder = new List<IntPtr>();

        // Window IDs of the profiles Chrome already had, or has shown since. A
        // window with any other ID is a profile Chrome has only just met.
        private static readonly HashSet<string> settled = new HashSet<string>(StringComparer.Ordinal);
        private static HashSet<string> listedBefore = new HashSet<string>(StringComparer.Ordinal);
        private static bool badgesBack;

        // Profiles without a picture whose badge shows twice until Chrome is
        // next closed (see Badges.Prevent), and their windows already cleared.
        private static HashSet<string> drawnTwice = new HashSet<string>(StringComparer.Ordinal);
        private static readonly HashSet<IntPtr> cleared = new HashSet<IntPtr>();

        // Other apps built on Chrome have windows of the same kind.
        private static bool IsProfileWindow(string appId)
        {
            return appId.StartsWith(AppIdFor(new ProfileEntry
                { UserDataDir = ChromeData.UserDataRoot, ProfileDir = "Profile" }), StringComparison.Ordinal);
        }

        private static void BadgeDue(IntPtr hwnd)
        {
            if (!buttonOrder.Contains(hwnd)) buttonOrder.Add(hwnd);
            badgeDue[hwnd] = DateTime.Now.AddSeconds(3);
        }

        private static int ticksToLook;
        private static List<Badges.Strip> lastStrips;
        private static readonly HashSet<IntPtr> suspects = new HashSet<IntPtr>();
        // A badge that will not go: tried three times, then left for a while.
        private static readonly Dictionary<IntPtr, int> removals = new Dictionary<IntPtr, int>();
        private static readonly Dictionary<IntPtr, DateTime> restUntil = new Dictionary<IntPtr, DateTime>();

        private static void LookForBadges()
        {
            if (++ticksToLook < 2) return;
            ticksToLook = 0;
            if (dressed.Count == 0 || badgeDue.Count > 0 || renewing.Count > 0) { lastStrips = null; return; }

            List<Badges.Strip> strips = Badges.Strips();
            // Nothing moved since a look that found nothing to do.
            bool same = lastStrips != null && suspects.Count == 0 && lastStrips.Count == strips.Count;
            for (int i = 0; same && i < strips.Count; i++) same = strips[i].Same(lastStrips[i]);
            lastStrips = strips;
            if (same) return;

            var seenOn = new Dictionary<string, bool?>(StringComparer.Ordinal);
            foreach (IntPtr hwnd in new List<IntPtr>(dressed.Keys))
            {
                bool? badge = BadgeOn(hwnd, strips, seenOn);
                if (badge != true)
                {
                    suspects.Remove(hwnd);
                    if (badge == false) { removals.Remove(hwnd); restUntil.Remove(hwnd); }
                    continue;
                }
                DateTime rest;
                if (restUntil.TryGetValue(hwnd, out rest) && DateTime.Now < rest) { suspects.Remove(hwnd); continue; }
                // Seen twice running: a button sliding or fading is not it.
                if (suspects.Add(hwnd)) continue;
                suspects.Remove(hwnd);
                int tried;
                removals.TryGetValue(hwnd, out tried);
                if (tried >= 3) { removals.Remove(hwnd); restUntil[hwnd] = DateTime.Now.AddMinutes(5); continue; }
                removals[hwnd] = tried + 1;
                if (!buttonOrder.Contains(hwnd)) buttonOrder.Add(hwnd);
                badgeDue[hwnd] = DateTime.Now;
            }
        }

        private static bool? BadgeOn(IntPtr hwnd, List<Badges.Strip> strips, Dictionary<string, bool?> seenOn)
        {
            string appId = ReadAppId(null, hwnd);
            Wearing wear;
            if (appId == null || !byAppId.TryGetValue(appId, out wear)) return null;
            bool? badge;
            if (seenOn.TryGetValue(appId, out badge)) return badge;
            try
            {
                if (wear.Face == null) wear.Face = Badges.FaceOf(wear.IconPath);
                badge = Badges.Worn(strips, wear.Face);
            }
            catch { badge = null; }
            seenOn[appId] = badge;
            return badge;
        }

        // Never called while the windows are being listed: putting a button
        // back there cut the list short, and only the front window was done.
        private static void RemoveBadges()
        {
            if (badgeDue.Count == 0) return;
            foreach (DateTime due in badgeDue.Values) if (DateTime.Now < due) return;
            // A button seen to be clean stays where it is.
            List<Badges.Strip> strips = Badges.Strips();
            var seenOn = new Dictionary<string, bool?>(StringComparer.Ordinal);
            foreach (IntPtr hwnd in buttonOrder)
                if (badgeDue.ContainsKey(hwnd) && !renewing.Contains(hwnd) && BadgeOn(hwnd, strips, seenOn) != false) renewing.Enqueue(hwnd);
            badgeDue.Clear();
            if (renewTimer == null)
            {
                renewTimer = new System.Windows.Forms.Timer();
                renewTimer.Interval = 500;
                renewTimer.Tick += delegate
                {
                    if (renewing.Count > 0) RenewButton(renewing.Dequeue());
                    if (renewing.Count == 0) renewTimer.Stop();
                };
            }
            renewTimer.Start();
        }

        // One button at a time: Windows drops a second request that arrives
        // together with the first, and that window keeps its badge.
        private static readonly Queue<IntPtr> renewing = new Queue<IntPtr>();
        private static System.Windows.Forms.Timer renewTimer;

        // Explorer restarted: every button is new, and Chrome badges it again.
        private static IntPtr taskbarWindow;
        private static bool TaskbarRestarted()
        {
            IntPtr now = FindWindow("Shell_TrayWnd", null);
            if (now == IntPtr.Zero || now == taskbarWindow) return false;
            bool first = taskbarWindow == IntPtr.Zero;
            taskbarWindow = now;
            if (!first) taskbarList = null;
            return !first;
        }
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr FindWindow(string cls, string title);

        private static ITaskbarList taskbarList;

        private static void RenewButton(IntPtr hwnd)
        {
            // Closed while it waited its turn: adding it would leave a dead button.
            if (!IsWindowVisible(hwnd)) return;
            try
            {
                if (taskbarList == null) { taskbarList = (ITaskbarList)new TaskbarListObject(); taskbarList.HrInit(); }
                taskbarList.DeleteTab(hwnd);
                taskbarList.AddTab(hwnd);
            }
            catch { taskbarList = null; }
        }

        [ComImport, Guid("56FDF342-FD6D-11d0-958A-006097C9A090"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        private interface ITaskbarList
        {
            [PreserveSig] int HrInit();
            [PreserveSig] int AddTab(IntPtr hwnd);
            [PreserveSig] int DeleteTab(IntPtr hwnd);
        }
        [ComImport, Guid("56FDF344-FD6D-11d0-958A-006097C9A090")] private class TaskbarListObject { }

        private static readonly HashSet<string> metWithout = new HashSet<string>(StringComparer.Ordinal);
        private static string openSeen;

        // Raised on the UI thread when a profile window opens or closes.
        public static event Action OpenChanged;

        // The window IDs of every profile that has a Chrome window now.
        public static HashSet<string> OpenAppIds()
        {
            var found = new HashSet<string>(StringComparer.Ordinal);
            EnumWindows(delegate (IntPtr hwnd, IntPtr unused)
            {
                if (!IsWindowVisible(hwnd)) return true;
                var cls = new StringBuilder(64);
                GetClassName(hwnd, cls, cls.Capacity);
                if (cls.ToString() != "Chrome_WidgetWin_1") return true;
                if (GetWindow(hwnd, GW_OWNER) != IntPtr.Zero) return true;
                string appId = ReadAppId(null, hwnd);
                if (appId != null) found.Add(appId);
                return true;
            }, IntPtr.Zero);
            return found;
        }

        private static void BuildMap()
        {
            var old = byAppId ?? new Dictionary<string, Wearing>();
            var map = new Dictionary<string, Wearing>(StringComparer.Ordinal);
            var listed = new HashSet<string>(StringComparer.Ordinal);
            foreach (ProfileEntry profile in ChromeData.ListAll())
            {
                string appId = AppIdFor(profile);
                listed.Add(appId);
                string iconPath = Path.Combine(profile.FolderPath, IconFile);
                if (!File.Exists(iconPath)) continue;
                SyncChromeIcon(profile.FolderPath, iconPath);
                DateTime written = File.GetLastWriteTimeUtc(iconPath);

                Wearing wear;
                if (old.TryGetValue(appId, out wear) && wear.IconPath == iconPath && wear.Written == written)
                {
                    map[appId] = wear;
                    old.Remove(appId);
                    continue;
                }
                wear = new Wearing { IconPath = iconPath, Written = written };
                try
                {
                    // The icon handles must outlive this call: Chrome's window
                    // keeps pointing at them for as long as it wears them.
                    wear.Big = new Icon(iconPath, 32, 32);
                    wear.Small = new Icon(iconPath, 16, 16);
                }
                catch { wear.Big = wear.Small = null; }
                map[appId] = wear;
            }
            // Pictures that changed or went away. Their old handles are left
            // alive on purpose: a window may still be showing one until the
            // next sweep dresses it again, and destroying it would blank it.
            if (byAppId == null) settled.UnionWith(listed);
            else if (listed.Count > 0)
            {
                // Only what was listed before can have been removed: a profile
                // Chrome has just made is written to its records a little late.
                if (settled.RemoveWhere(delegate (string id) { return listedBefore.Contains(id) && !listed.Contains(id); }) > 0) badgesBack = true;
            }
            if (listed.Count > 0) listedBefore = listed;
            byAppId = map;
            drawnTwice = Badges.DrawnTwiceIds();
            mapBuilt = DateTime.Now;
            metWithout.RemoveWhere(map.ContainsKey);
        }

        // ------------------------------------------- one profile's windows --
        // The visible Chrome windows that belong to one profile, found by the
        // window ID Chrome gives each profile.
        public static List<IntPtr> WindowsWithAppId(string appId)
        {
            var found = new List<IntPtr>();
            EnumWindows(delegate (IntPtr hwnd, IntPtr unused)
            {
                if (!IsWindowVisible(hwnd)) return true;
                var cls = new StringBuilder(64);
                GetClassName(hwnd, cls, cls.Capacity);
                if (cls.ToString() != "Chrome_WidgetWin_1") return true;
                if (GetWindow(hwnd, GW_OWNER) != IntPtr.Zero) return true;
                if (String.Equals(ReadAppId(null, hwnd), appId, StringComparison.Ordinal)) found.Add(hwnd);
                return true;
            }, IntPtr.Zero);
            return found;
        }

        // Every Chrome window owned by these processes.
        public static List<IntPtr> WindowsOfProcesses(ICollection<int> pids)
        {
            var found = new List<IntPtr>();
            EnumWindows(delegate (IntPtr hwnd, IntPtr unused)
            {
                if (!IsWindowVisible(hwnd)) return true;
                var cls = new StringBuilder(64);
                GetClassName(hwnd, cls, cls.Capacity);
                if (cls.ToString() != "Chrome_WidgetWin_1") return true;
                if (GetWindow(hwnd, GW_OWNER) != IntPtr.Zero) return true;
                uint pid;
                GetWindowThreadProcessId(hwnd, out pid);
                if (pids.Contains((int)pid)) found.Add(hwnd);
                return true;
            }, IntPtr.Zero);
            return found;
        }
        [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);

        // The same as clicking the window's X: Chrome saves its tabs first.
        public static void CloseWindow(IntPtr hwnd) { PostMessage(hwnd, WM_CLOSE, IntPtr.Zero, IntPtr.Zero); }

        public static void HideWindow(IntPtr hwnd) { ShowWindow(hwnd, 0); }

        public static string TitleOf(IntPtr hwnd)
        {
            var text = new StringBuilder(256);
            GetWindowText(hwnd, text, text.Capacity);
            return text.ToString();
        }

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int max);

        // Chrome's list of profiles changed, so its badges are back on.
        public static void BadgesRedrawn() { badgesBack = true; }

        // Brings a window up from the taskbar, restoring it if minimised.
        public static void BringToFront(IntPtr hwnd)
        {
            if (IsIconic(hwnd)) ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
        }

        private const int SW_RESTORE = 9;
        [DllImport("user32.dll")] private static extern bool IsIconic(IntPtr hwnd);
        [DllImport("user32.dll")] private static extern bool ShowWindow(IntPtr hwnd, int command);
        [DllImport("user32.dll")] private static extern bool SetForegroundWindow(IntPtr hwnd);

        private const int WM_CLOSE = 0x0010;
        [DllImport("user32.dll")] private static extern bool PostMessage(IntPtr hwnd, int message, IntPtr wParam, IntPtr lParam);

        // ------------------------------------------------------ COM plumbing --
        // A window's ID when hwnd is given, otherwise a shortcut file's.
        private static string ReadAppId(string path, IntPtr hwnd)
        {
            IPropertyStore store = null;
            try
            {
                Guid iid = typeof(IPropertyStore).GUID;
                int hr = hwnd != IntPtr.Zero
                    ? SHGetPropertyStoreForWindow(hwnd, ref iid, out store)
                    : SHGetPropertyStoreFromParsingName(path, IntPtr.Zero, 0, ref iid, out store);
                if (hr != 0 || store == null) return null;
                var key = new PropertyKey(new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), 5);
                var value = new PropVariant();
                if (store.GetValue(ref key, value) != 0) return null;
                try { return value.AsString(); }
                finally { value.Clear(); }
            }
            catch { return null; }
            finally { if (store != null) Marshal.ReleaseComObject(store); }
        }

        private const int WM_GETICON = 0x007F, WM_SETICON = 0x0080, ICON_SMALL = 0, ICON_BIG = 1;
        private const int SMTO_ABORTIFHUNG = 0x0002;
        private const uint GW_OWNER = 4;

        private delegate bool EnumWindowsProc(IntPtr hwnd, IntPtr lParam);
        [DllImport("user32.dll")] private static extern bool EnumWindows(EnumWindowsProc callback, IntPtr lParam);
        [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hwnd);
        [DllImport("user32.dll")] private static extern IntPtr GetWindow(IntPtr hwnd, uint command);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern int GetClassName(IntPtr hwnd, StringBuilder name, int max);
        [DllImport("user32.dll")]
        private static extern IntPtr SendMessageTimeout(IntPtr hwnd, int message, IntPtr wParam, IntPtr lParam,
            int flags, int timeout, out IntPtr result);

        [DllImport("shell32.dll")]
        private static extern int SHGetPropertyStoreForWindow(IntPtr hwnd, ref Guid iid, out IPropertyStore store);
        [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
        private static extern int SHGetPropertyStoreFromParsingName(string path, IntPtr bindContext,
            int flags, ref Guid iid, out IPropertyStore store);

        [StructLayout(LayoutKind.Sequential, Pack = 4)]
        private struct PropertyKey
        {
            public Guid FormatId;
            public int PropertyId;
            public PropertyKey(Guid formatId, int propertyId) { FormatId = formatId; PropertyId = propertyId; }
        }

        [StructLayout(LayoutKind.Sequential)]
        private sealed class PropVariant
        {
#pragma warning disable 169, 414, 649
            public ushort Type;
            private ushort reserved1, reserved2, reserved3;
            public IntPtr Pointer;
            private IntPtr extra;
#pragma warning restore 169, 414, 649

            public string AsString() { return Type == 31 ? Marshal.PtrToStringUni(Pointer) : null; }
            public void Clear() { PropVariantClear(this); }

            [DllImport("ole32.dll")]
            private static extern int PropVariantClear([In, Out] PropVariant value);
        }

        [ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        private interface IPropertyStore
        {
            [PreserveSig] int GetCount(out uint count);
            [PreserveSig] int GetAt(uint index, out PropertyKey key);
            [PreserveSig] int GetValue(ref PropertyKey key, [Out] PropVariant value);
            [PreserveSig] int SetValue(ref PropertyKey key, [In] PropVariant value);
            [PreserveSig] int Commit();
        }
    }
}
