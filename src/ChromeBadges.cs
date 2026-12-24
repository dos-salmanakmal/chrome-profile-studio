using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

namespace ChromeProfileStudio
{
    // ------------------------------------------------- seeing the badge --
    // Windows does not say whether a taskbar button carries a badge, and the
    // moments Chrome draws one cannot all be guessed: after a restart it can
    // be long after the window opened. So the taskbar is looked at. A button
    // is found by the part of the profile's picture a badge never covers; if
    // the bottom right corner is then not the picture's own, a badge is on it.
    // The look is at the taskbar strip only, kept in memory and dropped.
    internal static class Badges
    {
        // ------------------------------------------------ never drawn at all --
        // Chrome draws no badge for a profile set to wear its Google account's
        // photo while there is no photo; its menu and toolbar then show the
        // ordinary picture, which is the one this app put there. Measured on
        // Chrome 158, 16 Dec 2026: no badge on opening, after a restart, or
        // when profiles come and go, with this app running or not.
        //
        // The setting is in Chrome's Local State, so it can only be written
        // while Chrome is closed. Until then, for a picture given or a profile
        // made while Chrome is open, badges are cleared by sight (below).
        //
        // A profile signed in to Google has a real photo, which would take the
        // place of the app's picture: that one keeps the setting off.
        private static DateTime checkedState = DateTime.MinValue;
        private static bool picturesChanged = true;

        public static void PicturesChanged() { picturesChanged = true; }

        // Called often: does nothing unless Chrome is closed and something
        // has changed since last time.
        public static void Prevent()
        {
            try
            {
                string root = ChromeData.UserDataRoot;
                string statePath = Path.Combine(root, "Local State");
                if (!File.Exists(statePath) || InUse(root)) return;
                DateTime written = File.GetLastWriteTimeUtc(statePath);
                if (!picturesChanged && written == checkedState) return;

                var state = Jsn.Read(statePath);
                bool change = false;
                var freed = new List<ProfileEntry>();
                foreach (var pair in Jsn.Path(state, "profile", "info_cache"))
                {
                    var info = pair.Value as Dictionary<string, object>;
                    if (info == null) continue;
                    if (!Taskbar.HasPicture(Path.Combine(root, pair.Key)))
                    {
                        // Chrome's list lost the Google photo although the
                        // profile is still set to wear it: its toolbar, its
                        // taskbar badge and this app then all differ.
                        var own = new ProfileEntry { UserDataDir = root, ProfileDir = pair.Key };
                        if (ChromeData.GooglePhotoOf(own, info) == null)
                        {
                            // No picture at all: Chrome has drawn its badge into
                            // the profile's icon file, so the one it lays over
                            // the button is a second. Same cure.
                            if (DrawnTwice(own, info)) { info["use_gaia_picture"] = true; change = true; }
                            continue;
                        }
                        if (!ChromeData.IsOn(info, "use_gaia_picture")) { info["use_gaia_picture"] = true; change = true; }
                        if (HidesSlot(own, info))
                        {
                            // The slot under the photo is never seen: let it go.
                            // With Chrome's grey default there, Chrome also
                            // prefers the photo whatever else is set.
                            info["avatar_icon"] = AvatarCatalog.IconUrl(AvatarCatalog.PlaceholderIndex);
                            info["is_using_default_avatar"] = true;
                            freed.Add(own);
                            change = true;
                        }
                        continue;
                    }
                    bool signedIn = !String.IsNullOrEmpty(Jsn.Str(info, "gaia_id")) ||
                                    !String.IsNullOrEmpty(Jsn.Str(info, "gaia_picture_file_name"));
                    object now;
                    bool on = info.TryGetValue("use_gaia_picture", out now) && now is bool && (bool)now;
                    if (on == !signedIn) continue;
                    info["use_gaia_picture"] = !signedIn;
                    change = true;
                }
                if (SpareReused(root, state)) change = true;
                if (change)
                {
                    ChromeData.BackUpOnce(statePath);
                    ChromeLive.Recheck();
                    if (ChromeLive.MainRunning() || InUse(root)) return;
                    foreach (ProfileEntry own in freed)
                    {
                        string prefPath = Path.Combine(own.FolderPath, "Preferences");
                        var prefs = Jsn.Read(prefPath);
                        Jsn.Child(prefs, "profile")["avatar_index"] = AvatarCatalog.PlaceholderIndex;
                        Jsn.Child(prefs, "profile")["using_default_avatar"] = true;
                        Jsn.Write(prefPath, prefs);
                    }
                    Jsn.Write(statePath, state);
                    written = File.GetLastWriteTimeUtc(statePath);
                }
                Pictures.ClearLeftovers(ChromeData.ListAll());
                checkedState = written;
                picturesChanged = false;
            }
            catch { }       // tried again on the next look
        }

        // A profile without a picture or a Google account, whose badge is in its
        // icon file (Chrome gives the Default profile a plain one) and is laid
        // over its taskbar button as well.
        public static bool DrawnTwice(ProfileEntry profile, Dictionary<string, object> info)
        {
            return !String.Equals(profile.ProfileDir, "Default", StringComparison.OrdinalIgnoreCase) &&
                !Taskbar.HasPicture(profile.FolderPath) &&
                File.Exists(Path.Combine(profile.FolderPath, "Google Profile.ico")) &&
                String.IsNullOrEmpty(Jsn.Str(info, "gaia_id")) &&
                String.IsNullOrEmpty(Jsn.Str(info, "gaia_picture_file_name")) &&
                !ChromeData.IsOn(info, "use_gaia_picture");
        }

        // The window IDs of those profiles, from Chrome's list on disk.
        public static HashSet<string> DrawnTwiceIds()
        {
            var found = new HashSet<string>(StringComparer.Ordinal);
            try
            {
                string root = ChromeData.UserDataRoot;
                foreach (var pair in Jsn.Path(Jsn.Read(Path.Combine(root, "Local State")), "profile", "info_cache"))
                {
                    var info = pair.Value as Dictionary<string, object>;
                    var own = new ProfileEntry { UserDataDir = root, ProfileDir = pair.Key };
                    if (info != null && DrawnTwice(own, info)) found.Add(Taskbar.AppIdFor(own));
                }
            }
            catch { }
            return found;
        }

        // A picture slot held by a profile whose own settings say it wears its
        // Google photo.
        private static bool HidesSlot(ProfileEntry profile, Dictionary<string, object> info)
        {
            if (!AvatarCatalog.IsPictureIndex(AvatarCatalog.IndexFromIconUrl(Jsn.Str(info, "avatar_icon")))) return false;
            string prefs = Path.Combine(profile.FolderPath, "Preferences");
            return File.Exists(prefs) && ChromeData.IsOn(Jsn.Path(Jsn.Read(prefs), "profile"), "using_gaia_avatar");
        }

        // Earlier versions could put a profile in a folder Chrome had marked for
        // wiping (see ChromeData.NextProfileDirName). Chrome takes a profile off
        // its list when it marks the folder, so one that is on both is in use.
        private static bool SpareReused(string root, Dictionary<string, object> state)
        {
            List<string> marked = ChromeData.DeletedByChrome(state);
            var listed = Jsn.Path(state, "profile", "info_cache");
            int spared = marked.RemoveAll(delegate(string dir)
            {
                return listed.ContainsKey(dir) && !ChromeLive.IsRemoved(dir) && Directory.Exists(Path.Combine(root, dir));
            });
            if (spared == 0) return false;
            Jsn.Child(state, "profiles")["profile_basenames_deleted"] = marked.ToArray();
            return true;
        }

        // The app is not DPI aware, so Windows hands it the taskbar as if at
        // 100%, where a button's picture is 24 pixels.
        private const int Side = 24;

        // Chrome holds "lockfile" open for exactly as long as it runs. A power
        // cut can leave one behind that nobody holds.
        private static bool InUse(string root)
        {
            string path = Path.Combine(root, "lockfile");
            if (!File.Exists(path)) return false;
            try { using (new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete)) { } }
            catch (FileNotFoundException) { return false; }
            catch { return true; }
            return ChromeLive.MainRunning();
        }

        internal sealed class Face
        {
            public int[] Rgb = new int[Side * Side * 3];
            public List<int> Keep = new List<int>();     // points a badge never covers
            public List<int> Corner = new List<int>();   // points it always does
        }

        public static Face FaceOf(string iconPath)
        {
            // Drawn over black and over white: where the two agree the picture
            // is solid. (.NET garbles icons stored as PNG when it draws them.)
            using (var icon = new Icon(iconPath, Side, Side))
            using (Bitmap dark = Drawn(icon, Color.Black))
            using (Bitmap light = Drawn(icon, Color.White))
            {
                var face = new Face();
                for (int y = 0; y < Side; y++)
                    for (int x = 0; x < Side; x++)
                    {
                        Color c = dark.GetPixel(x, y), over = light.GetPixel(x, y);
                        int at = y * Side + x;
                        face.Rgb[at * 3] = c.R; face.Rgb[at * 3 + 1] = c.G; face.Rgb[at * 3 + 2] = c.B;
                        if (over.R - c.R > 12 || over.G - c.G > 12 || over.B - c.B > 12) continue;   // the taskbar shows through
                        if (x < 10 || y < 8) face.Keep.Add(at);
                        else if (x >= 13 && y >= 13 && x < 22 && y < 22) face.Corner.Add(at);
                    }
                Scatter(face.Keep);
                return face;
            }
        }

        // A wrong place is given up sooner when the points compared first are
        // spread over the picture.
        private static void Scatter(List<int> points)
        {
            var dice = new Random(7);
            for (int i = points.Count - 1; i > 0; i--)
            {
                int other = dice.Next(i + 1), held = points[i];
                points[i] = points[other]; points[other] = held;
            }
        }

        private static Bitmap Drawn(Icon icon, Color ground)
        {
            var made = new Bitmap(Side, Side, PixelFormat.Format32bppArgb);
            using (Graphics g = Graphics.FromImage(made)) 
            {
                g.Clear(ground);
                IntPtr dc = g.GetHdc();
                try { DrawIconEx(dc, 0, 0, icon.Handle, Side, Side, 0, IntPtr.Zero, 3); }
                finally { g.ReleaseHdc(dc); }
            }
            return made;
        }

        // True: on a button there, with a badge. False: there without one.
        // Null: not found, as when the taskbar is hidden or covered.
        public static bool? Worn(List<Strip> strips, Face face)
        {
            bool? found = null;
            foreach (Strip strip in strips)
            {
                bool? here = Worn(strip, face);
                if (here == true) return true;
                if (here == false) found = false;
            }
            return found;
        }

        private static bool? Worn(Strip strip, Face face)
        {
            if (face.Keep.Count < 60 || face.Corner.Count < 30) return null;
            int width = strip.Width, height = strip.Height;
            byte[] px = strip.Pixels;
            int stride = width * 4;

            // On a one-row taskbar the pictures sit in the middle.
            int top = 0, bottom = height - Side;
            if (height < 2 * 40) { int middle = (height - Side) / 2; top = Math.Max(0, middle - 3); bottom = Math.Min(height - Side, middle + 3); }

            // A profile with several windows can have several buttons: each is
            // looked at, and one with a badge is enough.
            var past = new List<Point>();
            while (past.Count < 12)
            {
                int best = face.Keep.Count * 3 * MatchWithin, bx = -1, by = -1;
                for (int y = top; y <= bottom; y++)
                    for (int x = 0; x <= width - Side; x++)
                    {
                        bool done = false;
                        foreach (Point p in past) if (Math.Abs(p.X - x) < Side && Math.Abs(p.Y - y) < Side) { done = true; break; }
                        if (done) continue;
                        int sum = Differ(px, stride, x, y, face, face.Keep, best);
                        if (sum < best) { best = sum; bx = x; by = y; }
                    }
                if (bx < 0) break;
                if (Differ(px, stride, bx, by, face, face.Corner, Int32.MaxValue) / (face.Corner.Count * 3) > BadgeFrom) return true;
                past.Add(new Point(bx, by));
            }
            return past.Count > 0 ? (bool?)false : null;
        }

        // Average difference per colour. Measured on this PC: the right button
        // is 6 to 10 off; its corner 9 to 13 when plain, 85 to 96 with a badge.
        private const int MatchWithin = 24, BadgeFrom = 40;

        private static int Differ(byte[] px, int stride, int x, int y, Face face, List<int> points, int stopAt)
        {
            int sum = 0;
            foreach (int at in points)
            {
                int p = (y + at / Side) * stride + (x + at % Side) * 4;
                sum += Math.Abs(px[p + 2] - face.Rgb[at * 3]) + Math.Abs(px[p + 1] - face.Rgb[at * 3 + 1]) + Math.Abs(px[p] - face.Rgb[at * 3 + 2]);
                if (sum >= stopAt) return sum;
            }
            return sum;
        }

        internal sealed class Strip
        {
            public int Width, Height;
            public byte[] Pixels;

            public Strip(Bitmap from)
            {
                Width = from.Width; Height = from.Height;
                BitmapData data = from.LockBits(new Rectangle(0, 0, Width, Height), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
                try { Pixels = new byte[Width * 4 * Height]; Marshal.Copy(data.Scan0, Pixels, 0, Pixels.Length); }
                finally { from.UnlockBits(data); }
            }

            public bool Same(Strip other)
            {
                if (other == null || other.Width != Width || other.Height != Height) return false;
                for (int i = 0; i < Pixels.Length; i++) if (Pixels[i] != other.Pixels[i]) return false;
                return true;
            }
        }

        // The running-apps part of every taskbar on screen.
        public static List<Strip> Strips()
        {
            var found = new List<Strip>();
            EnumWindows(delegate (IntPtr top, IntPtr unused)
            {
                var cls = new StringBuilder(64);
                GetClassName(top, cls, cls.Capacity);
                if (cls.ToString() != "Shell_TrayWnd" && cls.ToString() != "Shell_SecondaryTrayWnd") return true;
                EnumChildWindows(top, delegate (IntPtr child, IntPtr unused2)
                {
                    GetClassName(child, cls, cls.Capacity);
                    Rect r;
                    if (cls.ToString() != "MSTaskListWClass" || !GetWindowRect(child, out r)) return true;
                    int w = r.Right - r.Left, h = r.Bottom - r.Top;
                    if (w < Side || h < Side || w > 8000 || h > 8000) return true;
                    try
                    {
                        using (var shot = new Bitmap(w, h, PixelFormat.Format32bppArgb))
                        {
                            using (Graphics g = Graphics.FromImage(shot)) g.CopyFromScreen(r.Left, r.Top, 0, 0, shot.Size);
                            found.Add(new Strip(shot));
                        }
                    }
                    catch { }      // the lock screen, for one
                    return true;
                }, IntPtr.Zero);
                return true;
            }, IntPtr.Zero);
            return found;
        }

        [StructLayout(LayoutKind.Sequential)] private struct Rect { public int Left, Top, Right, Bottom; }
        private delegate bool EnumProc(IntPtr hwnd, IntPtr lParam);
        [DllImport("user32.dll")] private static extern bool EnumWindows(EnumProc callback, IntPtr lParam);
        [DllImport("user32.dll")] private static extern bool EnumChildWindows(IntPtr parent, EnumProc callback, IntPtr lParam);
        [DllImport("user32.dll")]
        private static extern bool DrawIconEx(IntPtr dc, int x, int y, IntPtr icon, int width, int height, int step, IntPtr brush, int flags);
        [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassName(IntPtr hwnd, StringBuilder name, int max);
    }
}
