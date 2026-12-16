using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text;

namespace ChromeProfileStudio
{
    // A testing section: a named set of profiles that can be closed together,
    // parked with all their data, and brought back later wearing the same icons.
    internal sealed class Project
    {
        public const string FormatTagComma = "tag-comma";    // Cleaning, Admin
        public const string FormatTagDash = "tag-dash";      // Cleaning - Admin
        public const string FormatBracket = "name-bracket";  // Admin (Cleaning)
        public const string FormatPlain = "plain";           // Admin

        public string Id = "";
        public string Name = "";
        public string Tag = "";
        public string Created = "";
        // How members are named in Chrome's profile panel.
        public string Format = FormatTagComma;

        // Dropdowns show this. DisplayMember reads properties, not fields.
        public override string ToString() { return Name; }
    }

    // What reopening a section would cost, worked out before anything happens.
    internal sealed class ReopenPlan
    {
        public List<ArchivedProfile> Chosen = new List<ArchivedProfile>();
        public int NewIconsNeeded;      // distinct pictures with nowhere to sit yet
        public int SlotsFree;           // slots a new picture could be written to
        public List<string> WithoutPicture = new List<string>();

        public bool Short { get { return NewIconsNeeded > SlotsFree; } }
    }

    internal static class Projects
    {
        private static string pathOverride;

        public static string FilePath
        {
            get
            {
                if (pathOverride != null) return pathOverride;
                return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                    "ChromeProfileStudio", "projects.json");
            }
            set { pathOverride = value; cache = null; }
        }

        private static List<Project> cache;

        public static List<Project> All()
        {
            if (cache != null) return cache;
            cache = new List<Project>();
            try
            {
                var root = Jsn.Read(FilePath);
                object listValue;
                if (root.TryGetValue("projects", out listValue))
                {
                    var items = listValue as object[];
                    if (items != null)
                        foreach (object item in items)
                        {
                            var values = item as Dictionary<string, object>;
                            if (values == null) continue;
                            var project = new Project();
                            project.Id = Jsn.Str(values, "id") ?? "";
                            project.Name = Jsn.Str(values, "name") ?? "";
                            project.Tag = Jsn.Str(values, "tag") ?? "";
                            project.Created = Jsn.Str(values, "created") ?? "";
                            string format = Jsn.Str(values, "format");
                            project.Format = String.IsNullOrEmpty(format) ? Project.FormatTagComma : format;
                            if (project.Id.Length > 0) cache.Add(project);
                        }
                }
            }
            catch { }
            return cache;
        }

        public static void Save()
        {
            try
            {
                var items = new List<object>();
                foreach (Project project in All())
                {
                    var values = new Dictionary<string, object>();
                    values["id"] = project.Id;
                    values["name"] = project.Name;
                    values["tag"] = project.Tag;
                    values["created"] = project.Created;
                    values["format"] = project.Format;
                    items.Add(values);
                }
                var root = new Dictionary<string, object>();
                root["projects"] = items.ToArray();
                Directory.CreateDirectory(Path.GetDirectoryName(FilePath));
                Jsn.Write(FilePath, root);
            }
            catch { }
        }

        public static Project ById(string id)
        {
            if (String.IsNullOrEmpty(id)) return null;
            foreach (Project project in All())
                if (String.Equals(project.Id, id, StringComparison.OrdinalIgnoreCase)) return project;
            return null;
        }

        // The project tag is what appears in Chrome's profile panel, where long
        // names are cut off, so it defaults to the first word of the name.
        public static string SuggestTag(string name)
        {
            if (String.IsNullOrEmpty(name)) return "";
            string[] words = name.Trim().Split(new[] { ' ', '\t' }, StringSplitOptions.RemoveEmptyEntries);
            if (words.Length == 0) return "";
            string first = words[0];
            if (first.Length > 14) first = first.Substring(0, 14);
            return Char.ToUpperInvariant(first[0]) + first.Substring(1);
        }

        public static readonly string[] Formats =
        {
            Project.FormatTagComma, Project.FormatTagDash, Project.FormatBracket, Project.FormatPlain
        };

        public static string FormatLabel(string format)
        {
            if (format == Project.FormatTagDash) return "Cleaning - Admin";
            if (format == Project.FormatBracket) return "Admin (Cleaning)";
            if (format == Project.FormatPlain) return "Admin   (no tag)";
            return "Cleaning, Admin";
        }

        public static string DisplayName(string tag, string baseName)
        {
            return DisplayName(tag, baseName, Project.FormatTagComma);
        }

        public static string DisplayName(string tag, string baseName, string format)
        {
            if (String.IsNullOrEmpty(tag) || format == Project.FormatPlain) return baseName;
            if (format == Project.FormatTagDash) return tag + " - " + baseName;
            if (format == Project.FormatBracket) return baseName + " (" + tag + ")";
            return tag + ", " + baseName;
        }

        public static string NameIn(Project project, string baseName)
        {
            if (project == null) return baseName;
            return DisplayName(project.Tag, baseName, project.Format);
        }

        // What a row dropped into its own name box used to leave behind: the
        // row's drag text, "p:c:\...\user data|profile 2", sometimes nested.
        private static readonly System.Text.RegularExpressions.Regex DragText =
            new System.Text.RegularExpressions.Regex(@"p:[a-z]:\\(?:(?!p:[a-z]:\\)[^|])*\|(?:default|profile \d+)",
                System.Text.RegularExpressions.RegexOptions.IgnoreCase);

        // The plain name inside a shown one: "Admin (Cleaning) (Cleaning)" is
        // "Admin". The tag is added back by NameIn, so a name that already
        // carries it must lose it first or it is doubled.
        public static string CleanBase(Project project, string name)
        {
            string was = name ?? "", now = was;
            string before;
            do { before = now; now = DragText.Replace(now, ""); } while (now != before);
            now = now.Trim();
            if (project != null && !String.IsNullOrEmpty(project.Tag) && project.Format != Project.FormatPlain)
            {
                string end = " (" + project.Tag + ")", comma = project.Tag + ", ", dash = project.Tag + " - ";
                do
                {
                    before = now;
                    if (now.EndsWith(end, StringComparison.CurrentCultureIgnoreCase)) now = now.Substring(0, now.Length - end.Length).Trim();
                    if (now.StartsWith(comma, StringComparison.CurrentCultureIgnoreCase)) now = now.Substring(comma.Length).Trim();
                    if (now.StartsWith(dash, StringComparison.CurrentCultureIgnoreCase)) now = now.Substring(dash.Length).Trim();
                } while (now != before);
            }
            return now.Length == 0 ? was : now;
        }

        // Puts right names damaged by earlier versions: doubled tags and drag
        // text. A name that is already as it should be is not touched.
        public static int RepairNames()
        {
            int repaired = 0;
            foreach (ProfileEntry profile in ChromeData.ListAll())
            {
                try
                {
                    ProfileNote note = AppRecord.For(profile.Key);
                    Project project = ById(note.Project);
                    string plain = CleanBase(project, profile.Name), full = NameIn(project, plain);
                    if (full != profile.Name)
                    {
                        if (ChromeData.NameExists(full)) continue;
                        ChromeData.Rename(profile, full);
                        repaired++;
                    }
                    if (project != null && note.BaseName != plain) { note.BaseName = plain; AppRecord.Save(); }
                }
                catch { }
            }
            return repaired;
        }

        public static bool NameTaken(string name, Project except)
        {
            foreach (Project project in All())
            {
                if (except != null && project.Id == except.Id) continue;
                if (String.Equals(project.Name, name, StringComparison.CurrentCultureIgnoreCase)) return true;
            }
            return false;
        }

        public static Project Create(string name, string tag)
        {
            return Create(name, tag, Project.FormatTagComma);
        }

        public static Project Create(string name, string tag, string format)
        {
            var safe = new StringBuilder();
            foreach (char c in name)
            {
                if (Char.IsLetterOrDigit(c)) safe.Append(Char.ToLowerInvariant(c));
                else if (safe.Length > 0 && safe[safe.Length - 1] != '-') safe.Append('-');
            }
            string id = safe.ToString().Trim('-');
            if (id.Length == 0) id = "project";
            string candidate = id;
            int suffix = 2;
            while (ById(candidate) != null) { candidate = id + "-" + suffix; suffix++; }

            var project = new Project();
            project.Id = candidate;
            project.Name = name;
            project.Tag = String.IsNullOrEmpty(tag) ? SuggestTag(name) : tag;
            project.Created = DateTime.Now.ToString("s", CultureInfo.InvariantCulture);
            project.Format = String.IsNullOrEmpty(format) ? Project.FormatTagComma : format;
            All().Add(project);
            Save();
            return project;
        }

        public static void Remove(Project project)
        {
            if (project == null) return;
            All().Remove(project);
            Save();
        }

        // ------------------------------------------------------ membership --
        public static List<ProfileEntry> Members(Project project, List<ProfileEntry> everyone)
        {
            var found = new List<ProfileEntry>();
            if (project == null) return found;
            foreach (ProfileEntry profile in everyone)
                if (String.Equals(AppRecord.For(profile.Key).Project, project.Id, StringComparison.OrdinalIgnoreCase))
                    found.Add(profile);
            return found;
        }

        public static bool IsOpen(Project project, List<ProfileEntry> everyone)
        {
            return Members(project, everyone).Count > 0;
        }

        public static string BaseNameOf(ProfileEntry profile)
        {
            ProfileNote note = AppRecord.For(profile.Key);
            if (!String.IsNullOrEmpty(note.BaseName)) return note.BaseName;
            return profile.Name;
        }

        // Puts a profile into a section, which renames it "Tag, Name".
        public static void Join(ProfileEntry profile, Project project)
        {
            ProfileNote note = AppRecord.For(profile.Key);
            // Outside a project the profile's own name is the true one; a base
            // kept from an earlier project may be out of date.
            bool inOne = !String.IsNullOrEmpty(note.Project) && !String.IsNullOrEmpty(note.BaseName);
            note.BaseName = CleanBase(project, inOne ? note.BaseName : profile.Name);
            note.Project = project.Id;
            AppRecord.Save();
            ChromeData.Rename(profile, NameIn(project, note.BaseName));
        }

        // Taking a profile out of a section gives it its plain name back.
        public static void Leave(ProfileEntry profile)
        {
            ProfileNote note = AppRecord.For(profile.Key);
            string plain = CleanBase(ById(note.Project), String.IsNullOrEmpty(note.BaseName) ? profile.Name : note.BaseName);
            note.BaseName = plain;
            note.Project = "";
            AppRecord.Save();
            if (profile.Name != plain) ChromeData.Rename(profile, plain);
        }

        // ---------------------------------------------------------- closing --
        // Parks every profile in the section: data kept, profile out of Chrome,
        // and the desktop shortcuts pointing at it taken away.
        public static int Close(Project project, List<ProfileEntry> everyone)
        {
            int parked = 0;
            foreach (ProfileEntry profile in Members(project, everyone))
            {
                CloseOne(project, profile);
                parked++;
            }
            return parked;
        }

        // Parks a single member: the same as closing the section, for one.
        public static void CloseOne(Project project, ProfileEntry profile)
        {
            List<string> shortcuts = Shell.ShortcutsFor(profile);
            foreach (string path in shortcuts) Shell.RemoveShortcut(path);
            Taskbar.Remove(profile);
            Archive.Park(profile, ArchivedProfile.ReasonParked, project.Id, shortcuts.Count > 0);
        }

        // Sends every open member to the Deleted tab. Parked members are never
        // touched: parking is not deleting, so they stay in the section, and
        // the section itself stays for as long as it still holds any.
        // Returns how many were deleted; keptParked says how many stayed.
        public static int DeleteWholeSection(Project project, List<ProfileEntry> everyone, out int keptParked)
        {
            int sent = 0;
            foreach (ProfileEntry profile in Members(project, everyone))
            {
                List<string> shortcuts = Shell.ShortcutsFor(profile);
                foreach (string path in shortcuts) Shell.RemoveShortcut(path);
                Taskbar.Remove(profile);
                Archive.Park(profile, ArchivedProfile.ReasonDeleted, "", shortcuts.Count > 0);
                sent++;
            }
            keptParked = Archive.InProject(project.Id).Count;
            if (keptParked == 0) Remove(project);
            return sent;
        }

        public static bool IsClosed(Project project, List<ProfileEntry> everyone)
        {
            return !IsOpen(project, everyone) && Archive.InProject(project.Id).Count > 0;
        }

        // --------------------------------------------------------- reopening --
        // Worked out before anything is touched, so the warning can be shown up
        // front rather than halfway through.
        public static ReopenPlan Plan(Project project, List<ArchivedProfile> chosen,
            List<ProfileEntry> everyone, string userDataDir)
        {
            var plan = new ReopenPlan();
            plan.Chosen.AddRange(chosen);
            plan.SlotsFree = Pictures.WritableSlotCount(everyone, userDataDir);

            // A picture already sitting on a slot costs nothing to reuse.
            var onSlots = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (ProfileEntry profile in everyone)
            {
                ProfileNote note = AppRecord.For(profile.Key);
                if (note.HasPicture && !String.IsNullOrEmpty(note.SourceSha)) onSlots.Add(note.SourceSha);
            }

            var wanted = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (ArchivedProfile entry in chosen)
            {
                string picture = Pictures.Locate(entry.PicturePath, entry.SourceSha);
                if (picture == null) continue;
                string sha = String.IsNullOrEmpty(entry.SourceSha) ? Pictures.Sha(picture) : entry.SourceSha;
                if (onSlots.Contains(sha)) continue;
                wanted.Add(sha);
            }
            plan.NewIconsNeeded = wanted.Count;

            if (plan.Short)
            {
                int spare = plan.SlotsFree;
                var granted = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                foreach (ArchivedProfile entry in chosen)
                {
                    string picture = Pictures.Locate(entry.PicturePath, entry.SourceSha);
                    if (picture == null) continue;
                    string sha = String.IsNullOrEmpty(entry.SourceSha) ? Pictures.Sha(picture) : entry.SourceSha;
                    if (onSlots.Contains(sha) || granted.Contains(sha)) continue;
                    if (spare > 0) { granted.Add(sha); spare--; }
                    else plan.WithoutPicture.Add(entry.Name);
                }
            }
            return plan;
        }

        // Brings the chosen profiles back, with their icons where that is free.
        public static List<string> Reopen(Project project, List<ArchivedProfile> chosen, string chromeExe)
        {
            return Reopen(project, chosen, chromeExe, null);
        }

        // Profiles come back without a window; Open starts them. A running
        // Chrome takes one in when it is first opened (it reads the name and
        // the picture from the profile's own Preferences), and its menu lists
        // the rest once Chrome has closed. Only one that was picked in Chrome's
        // own menu, which is what intoDir means, opens straight away.
        public static List<string> Reopen(Project project, List<ArchivedProfile> chosen, string chromeExe, string intoDir)
        {
            var said = new List<string>();
            var plain = new List<string>();
            var opened = new List<ProfileEntry>();
            bool live = ChromeLive.MainRunning();

            foreach (ArchivedProfile entry in chosen)
            {
                string name = NameIn(project, CleanBase(project, String.IsNullOrEmpty(entry.BaseName) ? entry.Name : entry.BaseName));
                // Never hand back a name a live profile already wears: two
                // identical rows in Chrome's panel are impossible to tell apart.
                if (ChromeData.NameExists(name))
                {
                    string stem = name;
                    int n = 2;
                    while (ChromeData.NameExists(stem + " (" + n + ")")) n++;
                    name = stem + " (" + n + ")";
                    said.Add("A profile called \"" + stem + "\" was already open, so this one came back as \"" + name + "\".");
                }
                ProfileEntry made;
                try { made = Archive.Bring(entry, name, null, intoDir); }
                catch (Exception error) { said.Add("Could not bring back " + entry.Name + ": " + error.Message); continue; }

                string art = Pictures.Locate(entry.PicturePath, entry.SourceSha);
                if (art != null)
                {
                    try { Pictures.ApplyPicture(made, art, chromeExe, ChromeData.ListAll()); }
                    catch { plain.Add(name); Pictures.Remember(made, art); }
                }

                if (entry.HadShortcut && !String.IsNullOrEmpty(chromeExe))
                {
                    try
                    {
                        ProfileEntry fresh = ChromeData.Find(made.Key) ?? made;
                        string icon = Path.Combine(fresh.FolderPath, "Google Profile.ico");
                        Shell.CreateShortcut("Chrome Profile " + name, chromeExe, fresh, "", icon);
                    }
                    catch { }
                }

                // Not Forget: see ArchivedProfile.Restored. The copy stays,
                // hidden, until the app next sees the profile in Chrome.
                Archive.KeepAfterRestore(entry, name, made.Key);
                opened.Add(made);
            }

            if (live && intoDir != null)
                foreach (ProfileEntry made in opened) ChromeLive.Launch(chromeExe, made);

            said.Add(chosen.Count == 1 ? "1 profile is back." : chosen.Count + " profiles are back.");
            if (plain.Count > 0)
                said.Add("No picture slot was free for " + String.Join(", ", plain.ToArray()) +
                         " - the picture is remembered and can be put on later.");
            return said;
        }
    }
}
