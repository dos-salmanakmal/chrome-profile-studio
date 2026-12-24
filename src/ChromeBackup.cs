using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;

namespace ChromeProfileStudio
{
    // One profile in a backup: read from Chrome or from the app's parked
    // copies when the file is made, and from the file's list when it is used.
    internal sealed class BackupItem
    {
        public string Folder = "";              // its folder inside the file
        public string Source = "";              // its folder on this PC, when backing up
        public string Name = "", BaseName = "", Website = "", ProjectId = "";
        public string PictureFile = "", SourceSha = "";
        public int OriginalAvatarIndex = -1;
        public bool Parked, HadShortcut;
        public List<string> Extensions = new List<string>();
        public long Bytes;
    }

    // ------------------------------------------------------ the backup file --
    // A zip holding a list (backup.json), the chosen profiles' folders without
    // what Chrome rebuilds by itself, and their pictures. Restoring unpacks a
    // profile as a parked copy and brings it back the way unparking does, so
    // names, projects, pictures and Chrome's own list are handled in one place.
    //
    // Chrome locks cookies and saved passwords to one Windows account on one
    // PC. The file carries them still locked and never the key, so they work
    // again only where they were made; everything else works on any PC.
    internal sealed class BackupFile
    {
        public const string Extension = ".cpsbackup";
        private const string ListName = "backup.json";
        private const string Kind = "chrome-profile-studio-backup";
        private const int Format = 1;

        // Google Docs Offline and Chrome's payments part come with Chrome.
        private static readonly string[] BuiltIn = { "ghbmnnjooekpmoecnnnilnnbdlolhkhi", "nmmhkkegccagdldgiimedpiccmgmieda" };
        private static readonly string[] PictureTypes = { ".png", ".jpg", ".jpeg", ".bmp", ".gif", ".ico", ".webp" };

        public string FilePath = "";
        public string Created = "", KeyId = "";
        public List<Project> Projects = new List<Project>();
        public List<BackupItem> Items = new List<BackupItem>();

        public Project ProjectOf(BackupItem item)
        {
            return Projects.Find(delegate(Project p) { return p.Id == item.ProjectId; });
        }

        // Recognises the PC and Windows account whose Chrome locked the logins,
        // without holding anything that could unlock them.
        public static string CurrentKeyId()
        {
            try
            {
                object value;
                var state = Jsn.Read(Path.Combine(ChromeData.UserDataRoot, "Local State"));
                if (!state.TryGetValue("os_crypt", out value)) return "";
                var keys = value as Dictionary<string, object>;
                string locked = Jsn.Str(keys, "encrypted_key") + "|" + Jsn.Str(keys, "app_bound_encrypted_key");
                if (locked.Length < 2) return "";
                using (var hasher = SHA256.Create())
                    return BitConverter.ToString(hasher.ComputeHash(Encoding.UTF8.GetBytes(locked))).Replace("-", "");
            }
            catch { return ""; }
        }

        // ------------------------------------------------------- what is here --
        public static BackupFile OfThisPc()
        {
            var all = new BackupFile();
            all.KeyId = CurrentKeyId();
            all.Projects.AddRange(ChromeProfileStudio.Projects.All());
            foreach (ProfileEntry profile in ChromeData.ListAll())
            {
                if (!Directory.Exists(profile.FolderPath)) continue;
                ProfileNote note = AppRecord.For(profile.Key);
                var item = new BackupItem();
                item.Source = profile.FolderPath;
                item.Name = profile.Name;
                item.BaseName = String.IsNullOrEmpty(note.BaseName) ? profile.Name : note.BaseName;
                item.Website = note.Website ?? "";
                item.ProjectId = note.Project ?? "";
                item.OriginalAvatarIndex = note.HasPicture ? note.OriginalAvatarIndex : profile.AvatarIndex;
                item.HadShortcut = Shell.ShortcutsFor(profile).Count > 0;
                all.AddWithPicture(item, note.PicturePath, note.SourceSha);
            }
            foreach (ArchivedProfile parked in Archive.All())
            {
                if (parked.Reason != ArchivedProfile.ReasonParked || parked.Restored || !Directory.Exists(parked.FolderPath)) continue;
                var item = new BackupItem();
                item.Source = parked.FolderPath;
                item.Name = parked.Name;
                item.BaseName = parked.BaseName;
                item.Website = parked.Website;
                item.ProjectId = parked.Project;
                item.OriginalAvatarIndex = parked.OriginalAvatarIndex;
                item.HadShortcut = parked.HadShortcut;
                item.Parked = true;
                all.AddWithPicture(item, parked.PicturePath, parked.SourceSha);
            }
            return all;
        }

        private void AddWithPicture(BackupItem item, string picturePath, string sourceSha)
        {
            string picture = Pictures.Locate(picturePath, sourceSha);
            if (picture != null && IsPicture(picture))
            {
                item.PictureFile = picture;
                try { item.SourceSha = String.IsNullOrEmpty(sourceSha) ? Pictures.Sha(picture) : sourceSha; }
                catch { item.PictureFile = ""; }
            }
            if (ProjectOf(item) == null) item.ProjectId = "";
            item.Extensions = ExtensionsIn(item.Source);
            Items.Add(item);
        }

        private static bool IsPicture(string path)
        {
            return Array.IndexOf(PictureTypes, Path.GetExtension(path).ToLowerInvariant()) >= 0;
        }

        private static List<string> ExtensionsIn(string folder)
        {
            var found = new List<string>();
            try
            {
                foreach (string path in Directory.GetDirectories(Path.Combine(folder, "Extensions")))
                {
                    string id = Path.GetFileName(path);
                    if (IsExtensionId(id) && Array.IndexOf(BuiltIn, id) < 0) found.Add(id);
                }
            }
            catch { }
            return found;
        }

        private static bool IsExtensionId(string id) { return Regex.IsMatch(id ?? "", "^[a-p]{32}$"); }

        // ------------------------------------------------------------- saving --
        // Writes the chosen profiles. Returns the files that could not be read.
        // say gets a line and a percentage and may throw to stop.
        public List<string> Save(string path, Action<string, int> say)
        {
            ManyAtOnce();
            var missed = new List<string>();
            long total = 1, done = 0;
            var files = new List<List<FileInfo>>();
            foreach (BackupItem item in Items)
            {
                say("Looking through " + item.Name + "...", 0);
                var list = new List<FileInfo>();
                Collect(new DirectoryInfo(LongPath.Of(item.Source)), list, missed);
                item.Bytes = 0;
                foreach (FileInfo file in list) item.Bytes += file.Length;
                total += item.Bytes;
                files.Add(list);
            }

            string half = path + ".part";
            try
            {
                using (var stream = new FileStream(half, FileMode.Create, FileAccess.ReadWrite))
                using (var zip = new ZipArchive(stream, ZipArchiveMode.Create))
                {
                    var pictures = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                    for (int i = 0; i < Items.Count; i++)
                    {
                        BackupItem item = Items[i];
                        item.Folder = "profiles/" + (i + 1).ToString(CultureInfo.InvariantCulture) + "/";
                        int root = LongPath.Of(item.Source).TrimEnd('\\').Length + 1;
                        // Read ahead, many files at once; written in turn.
                        var ahead = new Queue<Task<byte[]>>();
                        int next = 0;
                        foreach (FileInfo file in files[i])
                        {
                            for (; next < files[i].Count && ahead.Count < Ahead; next++)
                            {
                                FileInfo coming = files[i][next];
                                ahead.Enqueue(Task.Run(delegate { return coming.Length > Small ? null : ReadSmall(coming.FullName); }));
                            }
                            say("Saving " + item.Name + "...", (int)(done * 100 / total));
                            byte[] content = ahead.Dequeue().Result;
                            string inside = item.Folder + file.FullName.Substring(root).Replace('\\', '/');
                            if (content != null)
                                using (Stream to = zip.CreateEntry(inside, CompressionLevel.Fastest).Open()) to.Write(content, 0, content.Length);
                            else
                                try { Put(zip, inside, file.FullName); } catch (UnreadableException) { missed.Add(file.FullName); }
                            done += file.Length;
                        }
                        if (item.PictureFile.Length > 0)
                        {
                            string inside = "pictures/" + item.SourceSha + Path.GetExtension(item.PictureFile).ToLowerInvariant();
                            try { if (pictures.Add(inside)) Put(zip, inside, item.PictureFile); item.PictureFile = inside; }
                            catch (UnreadableException) { missed.Add(item.PictureFile); item.PictureFile = ""; }
                        }
                    }
                    // Last, so a file cut short has no list and is refused.
                    using (var writer = new StreamWriter(zip.CreateEntry(ListName).Open(), new UTF8Encoding(false)))
                        writer.Write(new JavaScriptSerializer { MaxJsonLength = Int32.MaxValue }.Serialize(List()));
                }
                if (File.Exists(path)) File.Replace(half, path, null);
                else File.Move(half, path);
            }
            finally { try { if (File.Exists(half)) File.Delete(half); } catch { } }
            return missed;
        }

        private sealed class UnreadableException : Exception { }

        private static void Collect(DirectoryInfo folder, List<FileInfo> into, List<string> missed)
        {
            try
            {
                into.AddRange(folder.GetFiles());
                foreach (DirectoryInfo child in folder.GetDirectories())
                    if (!Archive.IsThrowaway(child.Name)) Collect(child, into, missed);
            }
            catch (Exception) { missed.Add(folder.FullName); }
        }

        // Extensions are thousands of tiny files, and Windows checks each one
        // as it is opened or made. One by one that took minutes; most of it is
        // waiting, so many are done at once.
        private const int Ahead = 192, Workers = 64;
        private const long Small = 512 * 1024;

        private static void ManyAtOnce()
        {
            int workers, ports;
            ThreadPool.GetMinThreads(out workers, out ports);
            if (workers < Workers) ThreadPool.SetMinThreads(Workers, ports);
        }

        // Null when it cannot be read this way; Put then tries, and says so.
        private static byte[] ReadSmall(string file)
        {
            try
            {
                using (var from = new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
                using (var whole = new MemoryStream()) { from.CopyTo(whole); return whole.ToArray(); }
            }
            catch { return null; }
        }

        // Only a file that cannot be read may be left out. A full disk must
        // stop the backup, so failed writes are not caught here.
        private static long Put(ZipArchive zip, string inside, string file)
        {
            FileStream from;
            try { from = new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete); }
            catch (Exception) { throw new UnreadableException(); }
            using (from)
            {
                var buffer = new byte[81920];
                int count;
                long written = 0;
                try { count = from.Read(buffer, 0, buffer.Length); } catch (Exception) { throw new UnreadableException(); }
                using (Stream to = zip.CreateEntry(inside, CompressionLevel.Fastest).Open())
                    while (count > 0)
                    {
                        to.Write(buffer, 0, count);
                        written += count;
                        try { count = from.Read(buffer, 0, buffer.Length); } catch (Exception) { throw new UnreadableException(); }
                    }
                return written;
            }
        }

        private Dictionary<string, object> List()
        {
            var root = new Dictionary<string, object>();
            root["kind"] = Kind;
            root["format"] = Format;
            root["created"] = DateTime.Now.ToString("s", CultureInfo.InvariantCulture);
            root["keyId"] = KeyId;
            var projects = new List<object>();
            foreach (Project project in Projects)
            {
                var values = new Dictionary<string, object>();
                values["id"] = project.Id; values["name"] = project.Name;
                values["tag"] = project.Tag; values["format"] = project.Format;
                projects.Add(values);
            }
            root["projects"] = projects.ToArray();
            var items = new List<object>();
            foreach (BackupItem item in Items)
            {
                var values = new Dictionary<string, object>();
                values["folder"] = item.Folder; values["name"] = item.Name; values["baseName"] = item.BaseName;
                values["website"] = item.Website; values["project"] = item.ProjectId;
                values["picture"] = item.PictureFile; values["sourceSha"] = item.SourceSha;
                values["avatar"] = item.OriginalAvatarIndex;
                values["parked"] = item.Parked ? 1 : 0; values["shortcut"] = item.HadShortcut ? 1 : 0;
                values["extensions"] = item.Extensions.ToArray();
                items.Add(values);
            }
            root["profiles"] = items.ToArray();
            return root;
        }

        // ------------------------------------------------------------ reading --
        // Throws InvalidDataException, with a line fit to show, for anything
        // that is not a whole backup made by this app.
        public static BackupFile Read(string path)
        {
            const string bad = "This is not a Chrome Profile Studio backup, or it is damaged.";
            var file = new BackupFile();
            file.FilePath = path;
            try
            {
                using (ZipArchive zip = ZipFileAt(path))
                {
                    ZipArchiveEntry list = zip.GetEntry(ListName);
                    if (list == null || list.Length > 50 * 1024 * 1024) throw new InvalidDataException(bad);
                    Dictionary<string, object> root;
                    using (var reader = new StreamReader(list.Open(), Encoding.UTF8))
                        root = new JavaScriptSerializer { MaxJsonLength = Int32.MaxValue }.DeserializeObject(reader.ReadToEnd()) as Dictionary<string, object>;
                    if (root == null || Jsn.Str(root, "kind") != Kind) throw new InvalidDataException(bad);
                    if (Jsn.Int(root, "format", 0) > Format)
                        throw new InvalidDataException("This backup was made by a newer Chrome Profile Studio. Update the app on this computer first.");
                    file.Created = Jsn.Str(root, "created") ?? "";
                    file.KeyId = Jsn.Str(root, "keyId") ?? "";
                    foreach (Dictionary<string, object> values in Rows(root, "projects"))
                    {
                        var project = new Project();
                        project.Id = Jsn.Str(values, "id") ?? "";
                        project.Name = Plain(Jsn.Str(values, "name"), "Project");
                        project.Tag = Plain(Jsn.Str(values, "tag"), "");
                        string format = Jsn.Str(values, "format");
                        if (Array.IndexOf(ChromeProfileStudio.Projects.Formats, format) >= 0) project.Format = format;
                        file.Projects.Add(project);
                    }
                    foreach (Dictionary<string, object> values in Rows(root, "profiles"))
                    {
                        var item = new BackupItem();
                        item.Folder = Jsn.Str(values, "folder") ?? "";
                        if (!Regex.IsMatch(item.Folder, "^profiles/[0-9]+/$")) throw new InvalidDataException(bad);
                        item.Name = Plain(Jsn.Str(values, "name"), "Profile");
                        item.BaseName = Plain(Jsn.Str(values, "baseName"), item.Name);
                        string site = Jsn.Str(values, "website") ?? "";
                        item.Website = site.Length > 0 && ChromeData.WebsiteProblem(site).Length == 0 ? site : "";
                        item.ProjectId = Jsn.Str(values, "project") ?? "";
                        item.SourceSha = Jsn.Str(values, "sourceSha") ?? "";
                        item.PictureFile = Jsn.Str(values, "picture") ?? "";
                        if (!Regex.IsMatch(item.SourceSha, "^[0-9A-Fa-f]{64}$") || !IsPicture(item.PictureFile)) item.PictureFile = "";
                        item.OriginalAvatarIndex = Jsn.Int(values, "avatar", -1);
                        item.Parked = Jsn.Int(values, "parked", 0) != 0;
                        item.HadShortcut = Jsn.Int(values, "shortcut", 0) != 0;
                        object ids;
                        if (values.TryGetValue("extensions", out ids) && ids is object[])
                            foreach (object id in (object[])ids) if (IsExtensionId(id as string)) item.Extensions.Add((string)id);
                        file.Items.Add(item);
                    }
                    var byFolder = new Dictionary<string, BackupItem>();
                    foreach (BackupItem item in file.Items) byFolder[item.Folder] = item;
                    foreach (ZipArchiveEntry entry in zip.Entries)
                    {
                        Match inside = Regex.Match(entry.FullName, "^profiles/[0-9]+/");
                        BackupItem item;
                        if (inside.Success && byFolder.TryGetValue(inside.Value, out item)) item.Bytes += entry.Length;
                    }
                }
            }
            catch (InvalidDataException error)
            {
                throw new InvalidDataException(error.Message.StartsWith("This backup") ? error.Message : bad);
            }
            catch (ArgumentException) { throw new InvalidDataException(bad); }
            catch (InvalidOperationException) { throw new InvalidDataException(bad); }
            return file;
        }

        private static ZipArchive ZipFileAt(string path)
        {
            return new ZipArchive(new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read), ZipArchiveMode.Read);
        }

        private static List<Dictionary<string, object>> Rows(Dictionary<string, object> root, string key)
        {
            var rows = new List<Dictionary<string, object>>();
            object value;
            if (root.TryGetValue(key, out value) && value is object[])
                foreach (object row in (object[])value)
                    if (row is Dictionary<string, object>) rows.Add((Dictionary<string, object>)row);
            return rows;
        }

        // A name from the file: one line, and no longer than a name can be.
        private static string Plain(string text, string fallback)
        {
            text = Regex.Replace(text ?? "", @"[\x00-\x1F]+", " ").Trim();
            if (text.Length > 120) text = text.Substring(0, 120).Trim();
            return text.Length == 0 ? fallback : text;
        }

        // ----------------------------------------------------------- unpacking --
        // Unpacks the chosen profiles beside the parked ones. Nothing is in the
        // app's lists yet; if this is stopped halfway, what it made is removed.
        public List<ArchivedProfile> Unpack(List<BackupItem> chosen, Action<string, int> say)
        {
            ManyAtOnce();
            var made = new List<ArchivedProfile>();
            var writing = new Queue<Task>();
            var folders = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            bool elsewhere = KeyId.Length == 0 || KeyId != CurrentKeyId();
            long total = 1, done = 0;
            foreach (BackupItem item in chosen) total += item.Bytes;
            try
            {
                using (ZipArchive zip = ZipFileAt(FilePath))
                    foreach (BackupItem item in chosen)
                    {
                        var entry = new ArchivedProfile();
                        entry.Id = Archive.MakeId(item.Name);
                        entry.Name = item.Name;
                        entry.BaseName = item.BaseName;
                        entry.Website = item.Website;
                        entry.OriginalAvatarIndex = item.OriginalAvatarIndex;
                        entry.HadShortcut = item.HadShortcut;
                        entry.Reason = ArchivedProfile.ReasonParked;
                        entry.When = DateTime.Now.ToString("s", CultureInfo.InvariantCulture);
                        made.Add(entry);
                        string target = LongPath.Of(entry.FolderPath);
                        Directory.CreateDirectory(target);
                        foreach (ZipArchiveEntry part in zip.Entries)
                        {
                            if (!part.FullName.StartsWith(item.Folder, StringComparison.Ordinal)) continue;
                            say("Restoring " + item.Name + "...", (int)(done * 100 / total));
                            string relative = part.FullName.Substring(item.Folder.Length).Replace('/', '\\');
                            // Chrome keeps tabs twice. The locked copy cannot be
                            // read on another PC; without it the plain one is used.
                            if (elsewhere && relative.StartsWith("Sessions_Encrypted\\", StringComparison.OrdinalIgnoreCase)) continue;
                            string path = Inside(target, relative);
                            if (part.Length > Small || path.EndsWith("\\")) Take(part, path);
                            else
                            {
                                var content = new MemoryStream();
                                using (Stream from = part.Open()) from.CopyTo(content);
                                if (writing.Count >= Ahead) writing.Dequeue().GetAwaiter().GetResult();
                                string folder = Path.GetDirectoryName(path);
                                if (folders.Add(folder)) Directory.CreateDirectory(folder);
                                writing.Enqueue(Task.Run(delegate { File.WriteAllBytes(path, content.ToArray()); }));
                            }
                            done += part.Length;
                        }
                        while (writing.Count > 0) writing.Dequeue().GetAwaiter().GetResult();
                        entry.Bytes = item.Bytes;
                        if (item.PictureFile.Length > 0)
                        {
                            ZipArchiveEntry picture = zip.GetEntry(item.PictureFile);
                            if (picture != null)
                            {
                                entry.SourceSha = item.SourceSha;
                                entry.PicturePath = Path.Combine(Pictures.LibraryFolder,
                                    item.SourceSha + Path.GetExtension(item.PictureFile).ToLowerInvariant());
                                if (Pictures.Locate("", item.SourceSha) == null) Take(picture, entry.PicturePath);
                            }
                        }
                    }
                return made;
            }
            catch
            {
                foreach (Task last in writing) try { last.Wait(); } catch { }
                Discard(made);
                throw;
            }
        }

        public static void Discard(List<ArchivedProfile> made)
        {
            foreach (ArchivedProfile entry in made)
                try { if (Directory.Exists(entry.FolderPath)) Directory.Delete(LongPath.Of(entry.FolderPath), true); } catch { }
        }

        // A path from the file may only ever lead inside the profile's folder.
        private static string Inside(string target, string relative)
        {
            string[] steps = relative.TrimEnd('\\').Split('\\');
            foreach (string step in steps)
                if (step.Length == 0 || step == "." || step == ".." || step.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0)
                    throw new InvalidDataException("This backup is damaged: it holds a file with an unsafe name.");
            return target.TrimEnd('\\') + "\\" + relative;
        }

        private static void Take(ZipArchiveEntry part, string path)
        {
            if (path.EndsWith("\\")) { Directory.CreateDirectory(path); return; }
            Directory.CreateDirectory(Path.GetDirectoryName(path));
            using (Stream from = part.Open())
            using (var to = new FileStream(path, FileMode.Create, FileAccess.Write)) from.CopyTo(to);
        }

        // Puts the unpacked profiles in place: into their project, made if this
        // PC has none of that name, and into Chrome unless they were parked.
        public List<string> PutBack(List<BackupItem> chosen, List<ArchivedProfile> made, string chromeExe)
        {
            var said = new List<string>();
            var groups = new Dictionary<string, List<ArchivedProfile>>();
            for (int i = 0; i < chosen.Count; i++)
            {
                Project wanted = ProjectOf(chosen[i]);
                Project here = null;
                if (wanted != null)
                {
                    here = ChromeProfileStudio.Projects.All().Find(delegate(Project p)
                    { return String.Equals(p.Name, wanted.Name, StringComparison.CurrentCultureIgnoreCase); });
                    if (here == null) here = ChromeProfileStudio.Projects.Create(wanted.Name, wanted.Tag, wanted.Format);
                }
                made[i].Project = here == null ? "" : here.Id;
                made[i].MoveIn = !chosen[i].Parked;
                Archive.All().Add(made[i]);
                if (chosen[i].Parked) continue;
                if (!groups.ContainsKey(made[i].Project)) groups[made[i].Project] = new List<ArchivedProfile>();
                groups[made[i].Project].Add(made[i]);
            }
            Archive.Save();
            foreach (var group in groups)
                foreach (string line in ChromeProfileStudio.Projects.Reopen(ChromeProfileStudio.Projects.ById(group.Key), group.Value, chromeExe))
                    if (!line.EndsWith(" back.")) said.Add(line);
            // Moved into Chrome, so there is no copy to list; the file has it.
            foreach (ArchivedProfile entry in made)
                if (entry.MoveIn && !Directory.Exists(entry.FolderPath)) Archive.Forget(entry);
            return said;
        }
    }
}
