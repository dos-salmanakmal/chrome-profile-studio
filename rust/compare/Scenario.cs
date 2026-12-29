// The C# side of the comparison: the same steps as examples/scenario.rs, on a
// throwaway folder. See compare.ps1.
using System;
using System.Collections.Generic;
using System.IO;
using System.Text;

namespace ChromeProfileStudio
{
    internal static class Scenario
    {
        private static void Out(string line) { Console.WriteLine(line); }

        private static ProfileEntry P(string name)
        {
            foreach (ProfileEntry p in ChromeData.ListAll()) if (p.Name == name) return p;
            throw new Exception("no profile " + name);
        }

        private static void Show(string title)
        {
            Out("== " + title);
            List<ProfileEntry> all = ChromeData.ListAll();
            foreach (ProfileEntry p in all)
                Out(p.ProfileDir + " | " + p.Name + " | " + p.AvatarIndex + " | " + (p.GooglePhoto ?? "-") + " | " + Taskbar.AppIdFor(p));
            Out("slots " + Pictures.IconSlotsUsed(all, ChromeData.UserDataRoot) + " free " + Pictures.WritableSlotCount(all, ChromeData.UserDataRoot));
            foreach (ArchivedProfile a in Archive.All())
                Out("kept " + a.Name + " | " + a.BaseName + " | " + a.Reason + " | " + a.Project + " | " + a.Restored + " | " + a.Complete + " | " + a.Bytes / 1024);
        }

        [STAThread]
        private static void Main(string[] args)
        {
            // On its own: a path used while Main is prepared would settle it first.
            LongPath.Allow();
            Run(args);
        }

        private static void Run(string[] args)
        {
            Console.OutputEncoding = new UTF8Encoding(false);
            string root = args[0], exe = args[1], art = args[2];
            string app = Path.Combine(root, "App");
            ChromeData.UserDataRoot = Path.Combine(root, "User Data");
            ChromeData.StudioRoot = Path.Combine(app, "Profiles");
            AppRecord.FilePath = Path.Combine(app, "profiles.json");
            Projects.FilePath = Path.Combine(app, "projects.json");
            Archive.Root = Path.Combine(app, "Archive");
            ChromeLive.FilePath = Path.Combine(app, "chrome-pending.json");
            StartupSignature.CacheFile = Path.Combine(app, "startup-signature.json");
            ChromeLive.SetChromeExe(exe);

            Out("running " + ChromeLive.MainRunning());
            foreach (string site in File.ReadAllLines(Path.Combine(art, "sites.txt")))
                Out(site + " -> " + ChromeData.FullAddress(site) + " | " + ChromeData.WebsiteProblem(site));
            foreach (string name in File.ReadAllLines(Path.Combine(art, "names.txt")))
            {
                var tagged = new Project { Id = "x", Name = "x", Tag = "Cleaning", Format = Project.FormatTagComma };
                var line = new StringBuilder(name + " -> " + Projects.SuggestTag(name) + " | " + Projects.CleanBase(null, name) + " | " + Projects.CleanBase(tagged, name));
                foreach (string format in Projects.Formats) line.Append(" | " + Projects.DisplayName("Cleaning", name, format));
                Out(line.ToString());
            }
            Show("start");

            ProfileEntry made = ChromeData.CreateProfile("Zoë Test", 26, true);
            Out("made " + made.ProfileDir + " restore " + SecurePrefs.HasRestoreLastSession(made.FolderPath));
            Project project = Projects.Create("Cleaning app testing", "");
            Project second = Projects.Create("Cleaning app testing", "CX", Project.FormatBracket);
            Out(project.Id + " " + project.Tag + " " + second.Id);
            Projects.Join(P("Admin"), project);
            Projects.Join(P("Client"), project);
            Projects.Join(P("Zoë Test"), second);
            Show("joined");

            string red = Path.Combine(art, "red.png"), blue = Path.Combine(art, "blue.png");
            Pictures.ApplyPicture(P("Cleaning, Admin"), red, exe, ChromeData.ListAll());
            Pictures.ApplyPicture(P("Cleaning, Client"), red, exe, ChromeData.ListAll());
            Pictures.ApplyPicture(P("Worker"), blue, exe, ChromeData.ListAll());
            Pictures.ApplyPicture(P("Person 1"), blue, exe, ChromeData.ListAll());
            Show("pictures");
            Badges.Prevent();
            Out(Pictures.RestorePicture(P("Worker"), ChromeData.ListAll()));
            Out(Pictures.RestorePicture(P("Person 1"), ChromeData.ListAll()));
            ChromeData.Rename(P("Worker"), "Worker Two");
            Projects.Leave(P("Zoë Test (CX)"));
            Show("restored");

            AppRecord.For(P("Worker Two").Key).Website = "https://example.com/a b";
            AppRecord.Save();
            Archive.RefreshSafety(ChromeData.ListAll());
            ArchivedProfile parked = Archive.Park(P("Cleaning, Client"), ArchivedProfile.ReasonParked, project.Id);
            Archive.Park(P("Zoë Test"), ArchivedProfile.ReasonDeleted, "");
            Show("parked");
            Out(String.Join(" / ", Projects.Reopen(project, new List<ArchivedProfile> { parked }, exe).ToArray()));
            Show("reopened");
            Out("retired " + Archive.RetireRestoredCopies(ChromeData.ListAll()));

            // Deleted inside Chrome: gone from its list and the disk.
            ProfileEntry gone = P("Worker Two");
            ChromeData.Forget(gone);
            Directory.Delete(gone.FolderPath, true);
            foreach (ArchivedProfile a in Archive.CollectChromeSideDeletions(ChromeData.ListAll())) Out("rescued " + a.Name + " " + a.Website);
            Show("rescued");

            Archive.Park(P("Cleaning, Admin"), ArchivedProfile.ReasonParked, project.Id);
            BackupFile backup = BackupFile.OfThisPc();
            string file = Path.Combine(root, "one.cpsbackup");
            Out("missed " + backup.Save(file, delegate { }).Count);
            // Also restores the one the other version made, when there is one.
            foreach (string path in new[] { file, Path.Combine(art, "other.cpsbackup") })
            {
                if (!File.Exists(path)) continue;
                BackupFile read = BackupFile.Read(path);
                foreach (BackupItem i in read.Items)
                    Out("item " + i.Name + " | " + i.BaseName + " | " + i.Website + " | " + i.ProjectId + " | " + i.Parked + " | " + i.OriginalAvatarIndex + " | " + i.Bytes + " | " + String.Join(",", i.Extensions.ToArray()));
                List<ArchivedProfile> unpacked = read.Unpack(read.Items, delegate { });
                Out(String.Join(" / ", read.PutBack(read.Items, unpacked, exe).ToArray()));
                Show("put back");
                if (path == file) File.Copy(file, Path.Combine(root, "made.cpsbackup"));
            }

            // What waits for a running Chrome, and how it goes in.
            ChromeLive.QueueSet("Default", "Queued name", 30);
            ChromeLive.QueueRemove("Profile 1");
            ChromeLive.LinkArchive("Profile 1", "some-id");
            Directory.CreateDirectory(Path.Combine(ChromeData.UserDataRoot, "Profile 2000"));
            ChromeLive.QueueAdd("Profile 2000", "Added", 31);
            File.Copy(ChromeLive.FilePath, Path.Combine(app, "queue-seen.json"));
            Show("queued");
            Out("applied " + ChromeLive.Apply());
            Show("applied");
            Badges.Prevent();
            Out("reapplied " + Pictures.ReapplyChangedPictures(exe));
            Pictures.KeepAll(ChromeData.ListAll());
            Out("repaired " + Projects.RepairNames());
            Show("end");
        }
    }
}
