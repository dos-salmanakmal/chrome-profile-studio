using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Windows.Forms;

namespace ChromeProfileStudio
{
    // ------------------------------------------------- this app's own notes --
    // Chrome does not remember which website belongs to a profile, nor which
    // picture file was used, so the app keeps its own small record.
    internal sealed class ProfileNote
    {
        public string Website = "";
        public string PicturePath = "";
        // Hash of the written slot image, used to spot Chrome overwriting it.
        public string PictureSha = "";
        // Hash of the picture file the user chose. Two profiles with the same
        // source picture are the same role, and share one of Chrome's slots.
        public string SourceSha = "";
        public int AvatarIndex = -1;
        // The avatar the profile wore before this app first gave it a picture,
        // so Restore can put back the right one rather than a stand-in.
        public int OriginalAvatarIndex = -1;
        // Project membership, and the profile's name without the project tag.
        public string Project = "";
        public string BaseName = "";

        public bool HasPicture
        {
            get { return !String.IsNullOrEmpty(PicturePath) && AvatarCatalog.IsPictureIndex(AvatarIndex); }
        }
    }

    internal static class AppRecord
    {
        private static Dictionary<string, ProfileNote> cache;

        private static string pathOverride;

        // Settable for testing, as with ChromeData's roots.
        public static string FilePath
        {
            get
            {
                if (pathOverride != null) return pathOverride;
                return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                    "ChromeProfileStudio", "profiles.json");
            }
            set { pathOverride = value; cache = null; }
        }

        private static Dictionary<string, ProfileNote> All()
        {
            if (cache != null) return cache;
            cache = new Dictionary<string, ProfileNote>(StringComparer.OrdinalIgnoreCase);
            try
            {
                var root = Jsn.Read(FilePath);
                var entries = Jsn.Child(root, "entries");
                foreach (var pair in entries)
                {
                    var values = pair.Value as Dictionary<string, object>;
                    if (values == null) continue;
                    var note = new ProfileNote();
                    note.Website = Jsn.Str(values, "website") ?? "";
                    note.PicturePath = Jsn.Str(values, "picture") ?? "";
                    note.PictureSha = Jsn.Str(values, "sha") ?? "";
                    note.SourceSha = Jsn.Str(values, "sourceSha") ?? "";
                    note.AvatarIndex = Jsn.Int(values, "avatarIndex", -1);
                    note.OriginalAvatarIndex = Jsn.Int(values, "originalAvatarIndex", -1);
                    note.Project = Jsn.Str(values, "project") ?? "";
                    note.BaseName = Jsn.Str(values, "baseName") ?? "";
                    cache[pair.Key] = note;
                }
            }
            catch { }
            return cache;
        }

        public static ProfileNote For(string key)
        {
            ProfileNote note;
            if (All().TryGetValue(key, out note)) return note;
            note = new ProfileNote();
            All()[key] = note;
            return note;
        }

        public static List<string> Keys()
        {
            return new List<string>(All().Keys);
        }

        public static void Forget(string key)
        {
            All().Remove(key);
            Save();
        }

        // The profile moved to another folder: its note goes with it.
        public static void Move(string fromKey, string toKey)
        {
            ProfileNote note;
            if (!All().TryGetValue(fromKey, out note)) return;
            All().Remove(fromKey);
            All()[toKey] = note;
            Save();
        }

        public static void Save()
        {
            try
            {
                var root = new Dictionary<string, object>();
                var entries = Jsn.Child(root, "entries");
                foreach (var pair in All())
                {
                    var values = new Dictionary<string, object>();
                    values["website"] = pair.Value.Website ?? "";
                    values["picture"] = pair.Value.PicturePath ?? "";
                    values["sha"] = pair.Value.PictureSha ?? "";
                    values["sourceSha"] = pair.Value.SourceSha ?? "";
                    values["avatarIndex"] = pair.Value.AvatarIndex;
                    values["originalAvatarIndex"] = pair.Value.OriginalAvatarIndex;
                    values["project"] = pair.Value.Project ?? "";
                    values["baseName"] = pair.Value.BaseName ?? "";
                    entries[pair.Key] = values;
                }
                Directory.CreateDirectory(Path.GetDirectoryName(FilePath));
                Jsn.Write(FilePath, root);
            }
            catch { }
        }
    }

    // ------------------------------------------------------ Chrome running --
    internal static class ChromeControl
    {
        public static bool IsRunning()
        {
            // Only the Chrome on the normal User Data folder: a Numbered-profile
            // Chrome keeps its own list and never needs closing for these.
            ChromeLive.Recheck();
            return ChromeLive.MainRunning();
        }

        // Chrome rewrites its state files when it closes, so every change the
        // app makes has to happen with Chrome shut. Never closes it silently.
        public static bool EnsureClosed(IWin32Window owner, string because)
        {
            if (!IsRunning()) { ChromeLive.Apply(); return true; }
            DialogResult answer = MessageBox.Show(owner,
                "Chrome is open, and " + because + " only works while it is closed.\r\n\r\n" +
                "Close Chrome now and continue?\r\n\r\n" +
                "Your tabs come back when Chrome reopens, but anything half-typed into a page will be lost.",
                "Chrome needs to close", MessageBoxButtons.YesNo, MessageBoxIcon.Question);
            if (answer != DialogResult.Yes) return false;
            if (!CloseChrome()) return false;
            // Anything still waiting for Chrome to exit goes in before the
            // caller makes its own change.
            ChromeLive.Apply();
            return true;
        }

        public static bool CloseChrome()
        {
            try
            {
                // Every window of the main Chrome, as if each X were clicked.
                foreach (IntPtr window in Taskbar.WindowsOfProcesses(ChromeLive.MainChromePids()))
                    Taskbar.CloseWindow(window);
                DateTime deadline = DateTime.UtcNow.AddSeconds(20);
                while (DateTime.UtcNow < deadline && IsRunning())
                {
                    Application.DoEvents();
                    Thread.Sleep(300);
                }
                if (IsRunning())
                {
                    foreach (int pid in ChromeLive.MainChromePids())
                    {
                        try { Process.GetProcessById(pid).Kill(); } catch { }
                    }
                    Thread.Sleep(1500);
                }
                // Chrome releases its file locks a moment after the last process goes.
                Thread.Sleep(1200);
                return !IsRunning();
            }
            catch { return false; }
        }
    }

    // ------------------------------------------------------------ pictures --
    internal static class Pictures
    {
        private const int AvatarPixels = 256;

        public static string AvatarsFolder(string userDataDir) { return Path.Combine(userDataDir, "Avatars"); }

        // Shared with the retired Python tool, so restore points it created
        // still work.
        public static string BackupFolder(string userDataDir)
        {
            return Path.Combine(AvatarsFolder(userDataDir), "_Chrome_Avatar_Manager_Backups");
        }

        public static string Sha(string path)
        {
            using (var hasher = SHA256.Create())
            using (var stream = File.OpenRead(path))
                return BitConverter.ToString(hasher.ComputeHash(stream)).Replace("-", "");
        }

        private static bool SameChrome(ProfileEntry a, ProfileEntry b)
        {
            return String.Equals(a.UserDataDir, b.UserDataDir, StringComparison.OrdinalIgnoreCase);
        }

        // Everyone sharing a picture slot, not counting the profile asking.
        public static List<ProfileEntry> OthersOnSlot(ProfileEntry profile, int slot, List<ProfileEntry> everyone)
        {
            var found = new List<ProfileEntry>();
            foreach (ProfileEntry other in everyone)
            {
                if (other.Key == profile.Key) continue;
                if (!SameChrome(other, profile)) continue;
                if (other.AvatarIndex == slot) found.Add(other);
            }
            return found;
        }

        // Everyone still keeping a custom picture on this slot. A profile merely
        // wearing the stock avatar of the same number does not count: it is on
        // that slot by accident, and holding the slot for it would mean the
        // custom picture could never be taken off again.
        public static List<ProfileEntry> PictureSharersOnSlot(ProfileEntry profile, int slot, List<ProfileEntry> everyone)
        {
            var found = new List<ProfileEntry>();
            foreach (ProfileEntry other in OthersOnSlot(profile, slot, everyone))
                if (AppRecord.For(other.Key).HasPicture) found.Add(other);
            return found;
        }

        // Which picture sits on each of Chrome's slots, and who is using it.
        // This is what the Icons in use panel shows.
        public static Dictionary<int, List<ProfileEntry>> SlotMap(List<ProfileEntry> everyone)
        {
            var map = new Dictionary<int, List<ProfileEntry>>();
            foreach (ProfileEntry p in everyone)
            {
                if (!AvatarCatalog.IsPictureIndex(p.AvatarIndex)) continue;
                if (!map.ContainsKey(p.AvatarIndex)) map[p.AvatarIndex] = new List<ProfileEntry>();
                map[p.AvatarIndex].Add(p);
            }
            return map;
        }

        // How many of the 29 slots carry a picture this app put there. This is
        // the "29 different icons" number the Icons in use panel reports.
        public static int IconSlotsUsed(List<ProfileEntry> everyone, string userDataDir)
        {
            var used = new HashSet<int>();
            foreach (ProfileEntry p in everyone)
            {
                if (!String.Equals(p.UserDataDir, userDataDir, StringComparison.OrdinalIgnoreCase)) continue;
                if (AppRecord.For(p.Key).HasPicture) used.Add(p.AvatarIndex);
            }
            return used.Count;
        }

        // How many slots a new picture could be written to. Smaller than the
        // number above: a slot where a profile sits on the stock avatar cannot
        // be written to either, or that profile's appearance would change.
        public static int WritableSlotCount(List<ProfileEntry> everyone, string userDataDir)
        {
            var occupied = new HashSet<int>();
            foreach (ProfileEntry p in everyone)
            {
                if (!String.Equals(p.UserDataDir, userDataDir, StringComparison.OrdinalIgnoreCase)) continue;
                if (AvatarCatalog.IsPictureIndex(p.AvatarIndex)) occupied.Add(p.AvatarIndex);
            }
            return AvatarCatalog.SlotCount - occupied.Count;
        }

        // Finds the profile already wearing this exact picture. Chrome has only
        // 29 picture slots, but nothing stops two profiles pointing at the same
        // one - proven against a real Chrome - so the same role icon costs one
        // slot however many profiles wear it.
        public static ProfileEntry SlotTwin(ProfileEntry profile, string sourceSha, List<ProfileEntry> everyone)
        {
            if (String.IsNullOrEmpty(sourceSha)) return null;
            foreach (ProfileEntry other in everyone)
            {
                if (other.Key == profile.Key) continue;
                if (!SameChrome(other, profile)) continue;
                if (!AvatarCatalog.IsPictureIndex(other.AvatarIndex)) continue;
                ProfileNote note = AppRecord.For(other.Key);
                if (String.Equals(note.SourceSha, sourceSha, StringComparison.OrdinalIgnoreCase))
                    return other;
            }
            return null;
        }

        // The slot this profile should sit on for the given picture: a slot
        // already carrying that picture, else its own if nobody shares it,
        // else the first slot nothing is using. -1 when all 29 are spoken for.
        public static int SlotFor(ProfileEntry profile, string sourceSha, List<ProfileEntry> everyone)
        {
            ProfileEntry twin = SlotTwin(profile, sourceSha, everyone);
            if (twin != null) return twin.AvatarIndex;

            // Keeping its own slot avoids needless churn, but only when the
            // profile is alone on it - overwriting a shared slot would change
            // the picture of every other profile sitting there.
            if (AvatarCatalog.IsPictureIndex(profile.AvatarIndex) &&
                OthersOnSlot(profile, profile.AvatarIndex, everyone).Count == 0)
                return profile.AvatarIndex;

            var taken = new HashSet<int>();
            foreach (ProfileEntry other in everyone)
                if (SameChrome(other, profile)) taken.Add(other.AvatarIndex);
            for (int index = AvatarCatalog.FirstIndex; index <= AvatarCatalog.LastIndex; index++)
                if (!taken.Contains(index)) return index;
            return -1;
        }

        public static Bitmap LoadSquare(string imagePath, int pixels)
        {
            using (var original = new Bitmap(imagePath))
            {
                int side = Math.Min(original.Width, original.Height);
                var crop = new Rectangle((original.Width - side) / 2, (original.Height - side) / 2, side, side);
                var square = new Bitmap(pixels, pixels, PixelFormat.Format32bppArgb);
                using (Graphics g = Graphics.FromImage(square))
                {
                    g.InterpolationMode = InterpolationMode.HighQualityBicubic;
                    g.SmoothingMode = SmoothingMode.AntiAlias;
                    g.PixelOffsetMode = PixelOffsetMode.HighQuality;
                    g.Clear(Color.Transparent);
                    g.DrawImage(original, new Rectangle(0, 0, pixels, pixels), crop, GraphicsUnit.Pixel);
                }
                return square;
            }
        }

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern int PrivateExtractIcons(string file, int index, int cx, int cy,
            IntPtr[] icons, int[] ids, int count, int flags);

        [DllImport("user32.dll")]
        private static extern bool DestroyIcon(IntPtr handle);

        public static Bitmap ChromeLogo(string chromeExe, int pixels)
        {
            var handles = new IntPtr[1];
            var ids = new int[1];
            if (PrivateExtractIcons(chromeExe, 0, pixels, pixels, handles, ids, 1, 0) > 0 && handles[0] != IntPtr.Zero)
            {
                try
                {
                    using (Icon icon = Icon.FromHandle(handles[0]))
                        return new Bitmap(icon.ToBitmap(), new Size(pixels, pixels));
                }
                finally { DestroyIcon(handles[0]); }
            }
            using (Icon fallback = Icon.ExtractAssociatedIcon(chromeExe))
                return new Bitmap(fallback.ToBitmap(), new Size(pixels, pixels));
        }

        // The Chrome logo with a round profile picture in the corner, which is
        // what Windows shows on the taskbar.
        public static void BuildBadgedIcon(string chromeExe, string picturePath, string outputIco)
        {
            const int canvas = 256;
            const int badge = (int)(canvas * 0.48);
            using (Bitmap logo = ChromeLogo(chromeExe, canvas))
            using (Bitmap picture = LoadSquare(picturePath, badge))
            using (var composed = new Bitmap(canvas, canvas, PixelFormat.Format32bppArgb))
            {
                using (Graphics g = Graphics.FromImage(composed))
                {
                    g.SmoothingMode = SmoothingMode.AntiAlias;
                    g.InterpolationMode = InterpolationMode.HighQualityBicubic;
                    g.Clear(Color.Transparent);
                    g.DrawImage(logo, new Rectangle(0, 0, canvas, canvas));

                    int x = canvas - badge - 4;
                    int y = canvas - badge - 4;
                    int ring = Math.Max(3, canvas / 64);
                    using (var white = new SolidBrush(Color.White))
                        g.FillEllipse(white, x - ring, y - ring, badge + (ring * 2), badge + (ring * 2));

                    using (var clip = new GraphicsPath())
                    {
                        clip.AddEllipse(x, y, badge, badge);
                        GraphicsState saved = g.Save();
                        g.SetClip(clip);
                        g.DrawImage(picture, new Rectangle(x, y, badge, badge));
                        g.Restore(saved);
                    }
                }
                IcoWriter.Save(composed, outputIco);
            }
        }

        // ---------------------------------------------- the app's own copies --
        // Every picture in use is also kept here, named by the hash of the file
        // it came from. Parking once remembered only where that file was, so a
        // profile whose file had been moved or replaced came back plain.
        public static string LibraryFolder { get { return Path.Combine(Path.GetDirectoryName(AppRecord.FilePath), "Pictures"); } }

        private static string KeptCopy(string sourceSha)
        {
            if (String.IsNullOrEmpty(sourceSha) || !Directory.Exists(LibraryFolder)) return null;
            string[] found = Directory.GetFiles(LibraryFolder, sourceSha + ".*");
            foreach (string path in found)
                if (!path.EndsWith(".new", StringComparison.OrdinalIgnoreCase)) return path;
            return null;
        }

        // The hash a picture is known by. A kept copy answers with its name, as
        // it may have been saved from the slot rather than the original file.
        private static string SourceShaOf(string imagePath)
        {
            string folder = Path.GetDirectoryName(Path.GetFullPath(imagePath));
            return String.Equals(folder, Path.GetFullPath(LibraryFolder), StringComparison.OrdinalIgnoreCase)
                ? Path.GetFileNameWithoutExtension(imagePath) : Sha(imagePath);
        }

        private static void Keep(string file, string sourceSha)
        {
            if (String.IsNullOrEmpty(sourceSha) || KeptCopy(sourceSha) != null) return;
            Directory.CreateDirectory(LibraryFolder);
            string target = Path.Combine(LibraryFolder, sourceSha + Path.GetExtension(file).ToLowerInvariant());
            File.Copy(file, target + ".new", true);
            File.Move(target + ".new", target);
        }

        // Where a remembered picture can be read from now, or null. The kept
        // copy comes first: the file at the old path may hold other art by now.
        public static string Locate(string picturePath, string sourceSha)
        {
            try
            {
                string kept = KeptCopy(sourceSha);
                if (kept != null) return kept;
            }
            catch { }
            return !String.IsNullOrEmpty(picturePath) && File.Exists(picturePath) ? picturePath : null;
        }

        // For a profile that came back with no slot free: it goes plain, but the
        // picture stays with it for the next time it is parked and brought back.
        public static void Remember(ProfileEntry profile, string picture)
        {
            ProfileNote note = AppRecord.For(profile.Key);
            if (note.HasPicture) return;
            note.PicturePath = picture;
            AppRecord.Save();
        }

        // For pictures given before copies were kept. When the original file
        // is gone or changed, the picture is taken from the profile itself.
        public static void KeepAll(List<ProfileEntry> everyone)
        {
            foreach (ProfileEntry profile in everyone)
            {
                try
                {
                    ProfileNote note = AppRecord.For(profile.Key);
                    if (String.IsNullOrEmpty(note.SourceSha) || KeptCopy(note.SourceSha) != null) continue;
                    string slotFile = AvatarCatalog.FileForIndex(note.AvatarIndex);
                    string slotPath = slotFile == null ? null : Path.Combine(AvatarsFolder(profile.UserDataDir), slotFile);
                    if (File.Exists(note.PicturePath) && SameHash(Sha(note.PicturePath), note.SourceSha))
                        Keep(note.PicturePath, note.SourceSha);
                    else if (slotPath != null && File.Exists(slotPath) && SameHash(Sha(slotPath), note.PictureSha))
                        Keep(slotPath, note.SourceSha);
                }
                catch { }
            }
            foreach (ArchivedProfile entry in Archive.All())
            {
                try
                {
                    if (!String.IsNullOrEmpty(entry.SourceSha) && File.Exists(entry.PicturePath) &&
                        KeptCopy(entry.SourceSha) == null && SameHash(Sha(entry.PicturePath), entry.SourceSha))
                        Keep(entry.PicturePath, entry.SourceSha);
                }
                catch { }
            }
        }

        private static bool SameHash(string a, string b) { return String.Equals(a, b, StringComparison.OrdinalIgnoreCase); }

        public static void ApplyPicture(ProfileEntry profile, string imagePath, string chromeExe,
            List<ProfileEntry> everyone)
        {
            string extension = Path.GetExtension(imagePath ?? "").ToLowerInvariant();
            if (extension != ".png" && extension != ".ico" && extension != ".jpg" && extension != ".jpeg" && extension != ".bmp")
                throw new ArgumentException("Choose a PNG, ICO, JPG or BMP image.");

            if (!File.Exists(imagePath)) throw new FileNotFoundException("That picture file is gone.", imagePath);
            string sourceSha = SourceShaOf(imagePath);

            // A profile already wearing this exact picture lends its slot, so
            // the same role icon never costs a second one.
            ProfileEntry twin = SlotTwin(profile, sourceSha, everyone);
            int slot = SlotFor(profile, sourceSha, everyone);
            if (slot < 0)
                throw new InvalidOperationException(
                    "All " + AvatarCatalog.SlotCount + " of Chrome's picture slots are already carrying a different picture. " +
                    "Pick a picture one of your profiles already uses, or restore a picture on a profile you no longer need.");

            string avatarsFolder = AvatarsFolder(profile.UserDataDir);
            string backupFolder = BackupFolder(profile.UserDataDir);
            Directory.CreateDirectory(avatarsFolder);
            Directory.CreateDirectory(backupFolder);

            string slotFile = AvatarCatalog.FileForIndex(slot);
            string slotPath = Path.Combine(avatarsFolder, slotFile);

            ProfileNote note = AppRecord.For(profile.Key);
            // The avatar it wore before this app ever touched it. Recorded once,
            // so Restore gives back that one and not whichever slot it ended on.
            if (note.OriginalAvatarIndex < 0 && !note.HasPicture)
                note.OriginalAvatarIndex = profile.AvatarIndex;

            // Record the untouched state once, so Restore always has a way back.
            string manifestPath = Path.Combine(backupFolder, slotFile + ".manifest.json");
            if (!File.Exists(manifestPath))
            {
                bool existed = File.Exists(slotPath);
                if (existed) File.Copy(slotPath, Path.Combine(backupFolder, "original_" + slotFile), true);
                var manifest = new Dictionary<string, object>();
                manifest["filename"] = slotFile;
                manifest["original_file_existed"] = existed;
                manifest["created_at"] = DateTime.Now.ToString("s", CultureInfo.InvariantCulture);
                Jsn.Write(manifestPath, manifest);
            }

            // When a twin lends its slot the image is already correct; writing
            // it again would only risk disturbing the profiles sharing it.
            if (twin == null || twin.AvatarIndex != slot || !File.Exists(slotPath))
            {
                using (Bitmap square = LoadSquare(imagePath, AvatarPixels))
                {
                    string temp = slotPath + ".cps-tmp";
                    square.Save(temp, ImageFormat.Png);
                    if (File.Exists(slotPath)) File.Replace(temp, slotPath, null);
                    else File.Move(temp, slotPath);
                }
            }

            if (profile.AvatarIndex != slot) ChromeData.SetAvatarIndex(profile, slot);

            string iconPath = Path.Combine(profile.FolderPath, "Google Profile.ico");
            string iconBackup = Path.Combine(backupFolder, "taskbar_" + profile.ProfileDir + "_Google Profile.ico");
            string noOriginal = Path.Combine(backupFolder, "taskbar_" + profile.ProfileDir + "_Google Profile.no_original");
            if (File.Exists(iconPath) && !File.Exists(iconBackup) && !File.Exists(noOriginal))
                File.Copy(iconPath, iconBackup);
            else if (!File.Exists(iconPath) && !File.Exists(iconBackup) && !File.Exists(noOriginal))
                File.WriteAllText(noOriginal, "");
            // The running window's taskbar button, and Google Profile.ico,
            // which Chrome points that button at; see Taskbar.
            try { Taskbar.Apply(profile, imagePath, true); } catch { }

            note.PicturePath = imagePath;
            note.PictureSha = Sha(slotPath);
            note.SourceSha = sourceSha;
            note.AvatarIndex = slot;
            AppRecord.Save();
            try { Keep(imagePath, sourceSha); } catch { }
        }

        // A slot keeps the picture painted on it after the last profile using
        // it is parked or deleted. When a profile this app gave no picture sits
        // there, Chrome would show it that old icon: Chrome's own goes back.
        // Only with Chrome closed. Parked profiles have their kept copies.
        public static void ClearLeftovers(List<ProfileEntry> everyone)
        {
            foreach (ProfileEntry profile in everyone)
            {
                try
                {
                    int slot = profile.AvatarIndex;
                    if (profile.Legacy || !AvatarCatalog.IsPictureIndex(slot) || AppRecord.For(profile.Key).HasPicture) continue;
                    bool inUse = false;
                    foreach (ProfileEntry other in everyone)
                    {
                        ProfileNote note = AppRecord.For(other.Key);
                        if (SameChrome(other, profile) && note.HasPicture && (note.AvatarIndex == slot || other.AvatarIndex == slot)) inUse = true;
                    }
                    if (inUse) continue;
                    string file = AvatarCatalog.FileForIndex(slot);
                    string slotPath = Path.Combine(AvatarsFolder(profile.UserDataDir), file);
                    string manifestPath = Path.Combine(BackupFolder(profile.UserDataDir), file + ".manifest.json");
                    string original = Path.Combine(BackupFolder(profile.UserDataDir), "original_" + file);
                    if (!File.Exists(manifestPath)) continue;
                    // Without a saved original Chrome fetches its own again.
                    if (File.Exists(original)) File.Copy(original, slotPath, true);
                    else if (File.Exists(slotPath)) File.Delete(slotPath);
                    File.Delete(manifestPath);
                    if (File.Exists(original)) File.Delete(original);
                }
                catch { }
            }
        }

        public static string RestorePicture(ProfileEntry profile, List<ProfileEntry> everyone)
        {
            string avatarsFolder = AvatarsFolder(profile.UserDataDir);
            string backupFolder = BackupFolder(profile.UserDataDir);
            var messages = new List<string>();

            ProfileNote note = AppRecord.For(profile.Key);
            int slot = AvatarCatalog.IsPictureIndex(note.AvatarIndex) ? note.AvatarIndex : profile.AvatarIndex;

            // Point the profile back at the avatar it wore before this app gave
            // it a picture. Without this it keeps whichever slot it ended up on
            // and shows that slot's stock artwork, which is a different avatar.
            int original = note.OriginalAvatarIndex;
            if (!AvatarCatalog.IsPictureIndex(original) && original != AvatarCatalog.PlaceholderIndex)
                original = AvatarCatalog.PlaceholderIndex;
            if (original != slot && AvatarCatalog.IsPictureIndex(original))
            {
                // Its old avatar may since have been painted over for somebody
                // else; going back to it would wear that profile's picture.
                foreach (ProfileEntry other in everyone)
                {
                    if (other.Key == profile.Key) continue;
                    if (!String.Equals(other.UserDataDir, profile.UserDataDir, StringComparison.OrdinalIgnoreCase)) continue;
                    if (other.AvatarIndex == original && AppRecord.For(other.Key).HasPicture)
                    {
                        original = AvatarCatalog.PlaceholderIndex;
                        break;
                    }
                }
            }

            // Anyone else still keeping a picture here holds the slot image.
            int sharers = PictureSharersOnSlot(profile, slot, everyone).Count;

            if (profile.AvatarIndex != original)
            {
                ChromeData.SetAvatarIndex(profile, original);
                messages.Add("The profile is back on its original avatar.");
            }

            string slotFile = sharers > 0 ? null : AvatarCatalog.FileForIndex(slot);
            if (sharers > 0)
                messages.Add(sharers == 1
                    ? "One other profile still uses that picture, so the picture itself was left alone."
                    : sharers + " other profiles still use that picture, so the picture itself was left alone.");
            if (slotFile != null)
            {
                string slotPath = Path.Combine(avatarsFolder, slotFile);
                string manifestPath = Path.Combine(backupFolder, slotFile + ".manifest.json");
                string originalCopy = Path.Combine(backupFolder, "original_" + slotFile);
                if (File.Exists(manifestPath))
                {
                    var manifest = Jsn.Read(manifestPath);
                    object existedValue;
                    bool existed = manifest.TryGetValue("original_file_existed", out existedValue) && Convert.ToBoolean(existedValue);
                    if (existed && File.Exists(originalCopy))
                    {
                        File.Copy(originalCopy, slotPath, true);
                        messages.Add("Chrome's own picture is back.");
                    }
                    else
                    {
                        if (File.Exists(slotPath)) File.Delete(slotPath);
                        messages.Add("The replacement was removed; Chrome will fetch its own picture again.");
                    }
                    File.Delete(manifestPath);
                    if (File.Exists(originalCopy)) File.Delete(originalCopy);
                }
                else messages.Add("No saved original was found for this picture slot.");
            }

            string iconPath = Path.Combine(profile.FolderPath, "Google Profile.ico");
            string iconBackup = Path.Combine(backupFolder, "taskbar_" + profile.ProfileDir + "_Google Profile.ico");
            string noOriginal = Path.Combine(backupFolder, "taskbar_" + profile.ProfileDir + "_Google Profile.no_original");
            if (File.Exists(iconBackup))
            {
                File.Copy(iconBackup, iconPath, true);
                File.Delete(iconBackup);
                Shell.NotifyIconChanged(iconPath);
                messages.Add("The original taskbar icon is back.");
            }
            else if (File.Exists(noOriginal))
            {
                if (File.Exists(iconPath)) File.Delete(iconPath);
                File.Delete(noOriginal);
                Shell.NotifyIconChanged(iconPath);
                messages.Add("The taskbar icon this app made was removed.");
            }

            Taskbar.Remove(profile);

            note.PicturePath = "";
            note.PictureSha = "";
            note.SourceSha = "";
            note.AvatarIndex = -1;
            note.OriginalAvatarIndex = -1;
            AppRecord.Save();
            return String.Join(" ", messages.ToArray());
        }

        // Chrome was measured not to overwrite these files, but a Chrome update
        // could. Anything that no longer matches what the app wrote is put back.
        public static int ReapplyChangedPictures(string chromeExe)
        {
            int fixedCount = 0;
            try
            {
                List<ProfileEntry> everyone = ChromeData.ListAll();
                foreach (ProfileEntry profile in everyone)
                {
                    ProfileNote note = AppRecord.For(profile.Key);
                    if (String.IsNullOrEmpty(note.PictureSha) || String.IsNullOrEmpty(note.PicturePath)) continue;
                    bool ownSlot = AvatarCatalog.IsPictureIndex(note.AvatarIndex);
                    string slotFile = AvatarCatalog.FileForIndex(ownSlot ? note.AvatarIndex : profile.AvatarIndex);
                    if (slotFile == null) continue;
                    string slotPath = Path.Combine(AvatarsFolder(profile.UserDataDir), slotFile);
                    bool imageIntact = File.Exists(slotPath) &&
                        String.Equals(Sha(slotPath), note.PictureSha, StringComparison.OrdinalIgnoreCase);
                    bool wearingIt = ownSlot && profile.AvatarIndex == note.AvatarIndex;

                    // Profiles given a picture before the taskbar icon existed.
                    if (imageIntact)
                        try { Taskbar.Apply(profile, slotPath, false); } catch { }

                    // In its slot, and the profile is on it. Nothing to do.
                    if (imageIntact && wearingIt) continue;

                    // The picture is still in its slot and only the profile
                    // moved off it - which is what a section reopening with no
                    // slot free leaves behind. Checking the image alone missed
                    // this: four profiles sat on the stock avatar for days with
                    // their pictures intact one index away. Pointing a profile
                    // back writes no image, so nothing sharing that slot is
                    // disturbed, and it works even if the picture file the user
                    // originally chose is long gone.
                    if (imageIntact && ownSlot)
                    {
                        ChromeData.SetAvatarIndex(profile, note.AvatarIndex);
                        fixedCount++;
                        continue;
                    }

                    string picture = Locate(note.PicturePath, note.SourceSha);
                    if (picture == null) continue;
                    ApplyPicture(profile, picture, chromeExe, everyone);
                    fixedCount++;
                }
            }
            catch { }
            return fixedCount;
        }
    }

    // --------------------------------------------------------------- shell --
    internal static class Shell
    {
        private const int SHCNE_UPDATEITEM = 0x00002000;
        private const int SHCNF_PATHW = 0x0005;

        [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
        private static extern void SHChangeNotify(int eventId, uint flags, IntPtr item1, IntPtr item2);

        // Makes Windows drop every cached icon. Telling it about one file is
        // not enough for the taskbar, which went on drawing the old picture.
        public static void RefreshAllIcons()
        {
            try { SHChangeNotify(0x08000000, 0x1000, IntPtr.Zero, IntPtr.Zero); } catch { }
        }

        public static void NotifyIconChanged(string path)
        {
            try
            {
                IntPtr text = Marshal.StringToHGlobalUni(path);
                try { SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, text, IntPtr.Zero); }
                finally { Marshal.FreeHGlobal(text); }
            }
            catch { }
        }

        private static void SetProperty(object target, string name, object value)
        {
            target.GetType().InvokeMember(name, BindingFlags.SetProperty, null, target, new object[] { value });
        }

        private static string GetProperty(object target, string name)
        {
            object value = target.GetType().InvokeMember(name, BindingFlags.GetProperty, null, target, null);
            return value == null ? "" : value.ToString();
        }

        // Desktop shortcuts that open this exact profile. Matched on the
        // arguments rather than the file name, so a shortcut that has been
        // renamed is still found - and nothing else is ever touched.
        public static List<string> ShortcutsFor(ProfileEntry profile)
        {
            var found = new List<string>();
            string marker = "--profile-directory=\"" + profile.ProfileDir + "\"";
            string dirMarker = "--user-data-dir=\"" + profile.UserDataDir + "\"";

            Type shellType = Type.GetTypeFromProgID("WScript.Shell");
            if (shellType == null) return found;
            object shell = Activator.CreateInstance(shellType);
            try
            {
                foreach (Environment.SpecialFolder place in new[]
                    { Environment.SpecialFolder.DesktopDirectory, Environment.SpecialFolder.CommonDesktopDirectory })
                {
                    string desktop = Environment.GetFolderPath(place);
                    if (String.IsNullOrEmpty(desktop) || !Directory.Exists(desktop)) continue;
                    foreach (string link in Directory.GetFiles(desktop, "*.lnk"))
                    {
                        try
                        {
                            object shortcut = shellType.InvokeMember("CreateShortcut",
                                BindingFlags.InvokeMethod, null, shell, new object[] { link });
                            string arguments = GetProperty(shortcut, "Arguments");
                            if (arguments.IndexOf(marker, StringComparison.OrdinalIgnoreCase) >= 0 &&
                                arguments.IndexOf(dirMarker, StringComparison.OrdinalIgnoreCase) >= 0)
                                found.Add(link);
                        }
                        catch { }
                    }
                }
            }
            finally { if (Marshal.IsComObject(shell)) Marshal.ReleaseComObject(shell); }
            return found;
        }

        public static void RemoveShortcut(string path)
        {
            try
            {
                if (File.Exists(path)) File.Delete(path);
                NotifyIconChanged(path);
            }
            catch { }
        }

        // A desktop shortcut that runs this app to open a whole project. Its
        // icon is the project's coloured letter, as the list shows it.
        public static string CreateProjectShortcut(Project project, string colour)
        {
            string iconFolder = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                "ChromeProfileStudio", "ProjectIcons");
            Directory.CreateDirectory(iconFolder);
            string iconPath = Path.Combine(iconFolder, project.Id + ".ico");
            Color fill;
            try { fill = ColorTranslator.FromHtml(String.IsNullOrEmpty(colour) ? "#6C5CE7" : colour); }
            catch { fill = Color.FromArgb(108, 92, 231); }
            string letter = (String.IsNullOrEmpty(project.Tag) ? project.Name : project.Tag).Substring(0, 1).ToUpperInvariant();
            using (var art = new Bitmap(256, 256, PixelFormat.Format32bppArgb))
            {
                using (Graphics g = Graphics.FromImage(art))
                using (var path = new GraphicsPath())
                using (var brush = new SolidBrush(fill))
                using (var font = new Font("Segoe UI Semibold", 132f, FontStyle.Bold, GraphicsUnit.Pixel))
                using (var format = new StringFormat { Alignment = StringAlignment.Center, LineAlignment = StringAlignment.Center })
                {
                    g.SmoothingMode = SmoothingMode.AntiAlias;
                    g.TextRenderingHint = System.Drawing.Text.TextRenderingHint.AntiAliasGridFit;
                    g.Clear(Color.Transparent);
                    const int r = 56;
                    path.AddArc(8, 8, r, r, 180, 90);
                    path.AddArc(248 - r, 8, r, r, 270, 90);
                    path.AddArc(248 - r, 248 - r, r, r, 0, 90);
                    path.AddArc(8, 248 - r, r, r, 90, 90);
                    path.CloseFigure();
                    g.FillPath(brush, path);
                    g.DrawString(letter, font, Brushes.White, new RectangleF(0, 6, 256, 256), format);
                }
                IcoWriter.Save(art, iconPath);
            }

            string fileName = project.Name;
            foreach (char bad in Path.GetInvalidFileNameChars()) fileName = fileName.Replace(bad, ' ');
            string link = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), fileName.Trim() + ".lnk");
            Type shellType = Type.GetTypeFromProgID("WScript.Shell");
            if (shellType == null) throw new InvalidOperationException("The Windows shortcut service is unavailable.");
            object shell = Activator.CreateInstance(shellType);
            try
            {
                object shortcut = shellType.InvokeMember("CreateShortcut", BindingFlags.InvokeMethod, null, shell, new object[] { link });
                SetProperty(shortcut, "TargetPath", Application.ExecutablePath);
                SetProperty(shortcut, "Arguments", "--open-project \"" + project.Id + "\"");
                SetProperty(shortcut, "WorkingDirectory", Path.GetDirectoryName(Application.ExecutablePath));
                SetProperty(shortcut, "IconLocation", iconPath + ",0");
                SetProperty(shortcut, "Description", "Open every profile of " + project.Name + ".");
                shortcut.GetType().InvokeMember("Save", BindingFlags.InvokeMethod, null, shortcut, null);
            }
            finally { if (Marshal.IsComObject(shell)) Marshal.ReleaseComObject(shell); }
            NotifyIconChanged(link);
            return link;
        }

        public static string CreateShortcut(string fileName, string chromeExe, ProfileEntry profile,
            string website, string iconPath)
        {
            string desktop = Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory);
            foreach (char bad in Path.GetInvalidFileNameChars()) fileName = fileName.Replace(bad, ' ');
            string path = Path.Combine(desktop, fileName.Trim() + ".lnk");

            Type shellType = Type.GetTypeFromProgID("WScript.Shell");
            if (shellType == null) throw new InvalidOperationException("The Windows shortcut service is unavailable.");
            object shell = Activator.CreateInstance(shellType);
            try
            {
                object shortcut = shellType.InvokeMember("CreateShortcut", BindingFlags.InvokeMethod, null, shell, new object[] { path });
                var arguments = new StringBuilder();
                arguments.Append("--user-data-dir=\"").Append(profile.UserDataDir).Append("\" ");
                arguments.Append("--profile-directory=\"").Append(profile.ProfileDir).Append("\" --new-window");
                if (!String.IsNullOrEmpty(website)) arguments.Append(" \"").Append(website).Append("\"");
                SetProperty(shortcut, "TargetPath", chromeExe);
                SetProperty(shortcut, "Arguments", arguments.ToString());
                SetProperty(shortcut, "WorkingDirectory", Path.GetDirectoryName(chromeExe));
                SetProperty(shortcut, "IconLocation",
                    (!String.IsNullOrEmpty(iconPath) && File.Exists(iconPath)) ? iconPath + ",0" : chromeExe + ",0");
                SetProperty(shortcut, "Description", "Open the " + profile.Name + " Chrome profile.");
                shortcut.GetType().InvokeMember("Save", BindingFlags.InvokeMethod, null, shortcut, null);
            }
            finally { if (Marshal.IsComObject(shell)) Marshal.ReleaseComObject(shell); }
            Shell.NotifyIconChanged(path);
            return path;
        }
    }
}
