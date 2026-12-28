using System;
using Accessibility;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading;
using Microsoft.Win32;
using System.Windows.Forms;

namespace ChromeProfileStudio
{
    internal static class Program
    {
        [STAThread]
        private static void Main(string[] args)
        {
            LongPath.Allow();
            if (StartedInsideAnotherApp()) return;
            string request = Requests.From(args);
            bool first;
            using (var single = new Mutex(true, @"Local\ChromeProfileStudio.Single", out first))
            {
                // One copy at a time: it runs on in the notification area, so
                // a second start only hands its request to the first.
                if (!first) { if (request != Requests.Tray) Requests.Send(request); return; }
                Application.EnableVisualStyles();
                Application.SetCompatibleTextRenderingDefault(false);
                Application.Run(new StudioForm(request));
                GC.KeepAlive(single);
            }
        }

        // Started by a Store-style app, Windows gives this one a private copy
        // of its data folder: everything saved there is missing at the next
        // normal start. So it starts itself again through Explorer instead.
        private static bool StartedInsideAnotherApp()
        {
            try
            {
                int length = 0;
                if (GetCurrentPackageFullName(ref length, null) == 15700) return false; // no package
                Process.Start("explorer.exe", "\"" + Application.ExecutablePath + "\"");
                return true;
            }
            catch { return false; }   // Windows 7 has no packages
        }

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
        private static extern int GetCurrentPackageFullName(ref int length, System.Text.StringBuilder name);
    }

    // What a start of the exe asks the running app to do: show its window,
    // stay in the notification area (a start with Windows), or open a
    // project (its desktop shortcut).
    internal static class Requests
    {
        public const string Show = "show";
        public const string Tray = "tray";
        public const string OpenProject = "open-project:";

        private static string FilePath
        {
            get { return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "ChromeProfileStudio", "request.txt"); }
        }
        private const string EventName = @"Local\ChromeProfileStudio.Request";

        public static string From(string[] args)
        {
            for (int i = 0; i < args.Length; i++)
            {
                if (String.Equals(args[i], "--tray", StringComparison.OrdinalIgnoreCase)) return Tray;
                if (String.Equals(args[i], "--open-project", StringComparison.OrdinalIgnoreCase) && i + 1 < args.Length)
                    return OpenProject + args[i + 1];
            }
            return Show;
        }

        [DllImport("user32.dll")] private static extern bool AllowSetForegroundWindow(int processId);

        public static void Send(string request)
        {
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(FilePath));
                File.WriteAllText(FilePath, request);
                // This start was a click, so it may bring windows forward;
                // pass that on to the running app.
                AllowSetForegroundWindow(-1);
                using (var signal = new EventWaitHandle(false, EventResetMode.AutoReset, EventName)) signal.Set();
            }
            catch { }
        }

        // Calls back on a worker thread each time another start sends one.
        public static void Listen(Action<string> onRequest)
        {
            var worker = new Thread(delegate ()
            {
                using (var signal = new EventWaitHandle(false, EventResetMode.AutoReset, EventName))
                {
                    while (true)
                    {
                        signal.WaitOne();
                        string request = Show;
                        try { if (File.Exists(FilePath)) { request = File.ReadAllText(FilePath).Trim(); File.Delete(FilePath); } }
                        catch { }
                        try { onRequest(request); } catch { }
                    }
                }
            });
            worker.IsBackground = true;
            worker.Start();
        }
    }

    // Starting with Windows: a value under the user's Run key, nothing else.
    internal static class Startup
    {
        private const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
        private const string ValueName = "Chrome Profile Studio";

        public static void Set(bool on)
        {
            try
            {
                using (RegistryKey key = Registry.CurrentUser.CreateSubKey(RunKey))
                {
                    if (on) key.SetValue(ValueName, "\"" + Application.ExecutablePath + "\" --tray");
                    else if (key.GetValue(ValueName) != null) key.DeleteValue(ValueName, false);
                }
            }
            catch { }
        }
    }

    internal sealed class ProfileRecord
    {
        public string Name;
        public string Group;
        public string UserDataDirectory;
        public string ProfileDirectory;
        public bool StudioProfile;
        public bool VpnInstalled;
        public int SortNumber;
        public string DiskProfilePath { get { return Path.Combine(UserDataDirectory, ProfileDirectory); } }
        public override string ToString() { return Name + "   |   " + Group + "   |   " + (VpnInstalled ? "VPN installed" : "Not installed"); }
    }

    internal sealed class StudioForm : Form
    {
        private readonly Color bg = Color.FromArgb(10, 14, 24);
        private readonly Color field = Color.FromArgb(13, 20, 34);
        private TextBox from, to, chromePath, extensionUrl;
        private ListBox activity;
        private Label status;
        private CheckBox desktopShortcuts, autoInstallExtension;
        private string provider = "Browsec";
        private Label statsProfiles, statsExtensions, statsShortcuts;
        private WebBrowser browser;
        private StudioBridge bridge;
        private bool uiReady;
        private bool batchRunning;
        private string websiteForBatch = "";
        private bool restoreSession = true;
        private System.Collections.Generic.Dictionary<string, string> perLineWebsites;
        // The project a batch goes straight into, or null.
        private Project batchProject;
        // The profile list, sections and archive are pages of this window now,
        // drawn by ui.html; this is what they act through.
        private ProfilePanel panel;
        // The profile panel is now how you pick a profile, so a 500-row list is
        // no longer useful.
        internal const int NumberedLimit = 50;
        private string ProfilesRoot { get { return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "ChromeProfileStudio", "Profiles"); } }
        private string SettingsFile { get { return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "ChromeProfileStudio", "settings.ini"); } }

        // Runs on in the notification area so the taskbar pictures keep
        // working: the window's X hides it, and Quit there really stops it.
        private NotifyIcon tray;
        private bool quitting;
        private bool startWithWindows = true;
        private bool trayHintShown;
        private bool startHidden;
        private string firstRequest;

        public StudioForm(string request) : this()
        {
            firstRequest = request;
            startHidden = request != Requests.Show;
            Requests.Listen(delegate (string r) { try { BeginInvoke((Action)delegate { HandleRequest(r); }); } catch { } });
        }

        // A start that should not show the window keeps it hidden, while
        // its handle still exists for the watchers and messages.
        protected override void SetVisibleCore(bool value)
        {
            if (startHidden && value)
            {
                startHidden = false;
                if (!IsHandleCreated) CreateHandle();
                if (firstRequest != null && firstRequest.StartsWith(Requests.OpenProject))
                    BeginInvoke((Action)delegate { HandleRequest(firstRequest); });
                value = false;
            }
            base.SetVisibleCore(value);
        }

        private void HandleRequest(string request)
        {
            if (request == null || request == Requests.Tray) return;
            if (request.StartsWith(Requests.OpenProject))
            {
                string said;
                try { said = PanelBusy() ?? Panel.OpenProjectQuietly(request.Substring(Requests.OpenProject.Length)); }
                catch (Exception error) { said = "Could not open that project: " + error.Message; }
                if (!String.IsNullOrEmpty(said))
                {
                    SetStatus(said);
                    UiInvoke("profilesChanged");
                    if (!Visible && tray != null) tray.ShowBalloonTip(4000, "Chrome Profile Studio", said, ToolTipIcon.Info);
                }
                return;
            }
            ShowFromTray();
        }

        private void ShowFromTray()
        {
            Show();
            if (WindowState == FormWindowState.Minimized) WindowState = FormWindowState.Maximized;
            Activate();
            BringToFront();
        }

        private void BuildTray()
        {
            tray = new NotifyIcon();
            tray.Icon = StudioIcon(SystemInformation.SmallIconSize);
            tray.Text = "Chrome Profile Studio";
            var menu = new ContextMenu();
            menu.MenuItems.Add("Open Chrome Profile Studio", delegate { ShowFromTray(); });
            menu.MenuItems.Add("-");
            menu.MenuItems.Add("Quit", delegate { Quit(); });
            tray.ContextMenu = menu;
            tray.DoubleClick += delegate { ShowFromTray(); };
            tray.Visible = true;
        }

        private void Quit()
        {
            if (batchRunning) { ShowFromTray(); return; }
            quitting = true;
            Close();
        }

        internal void SetStartWithWindows(bool on)
        {
            startWithWindows = on;
            Startup.Set(on);
            PersistSettings();
        }

        public StudioForm()
        {
            Text = "Chrome Profile Studio"; StartPosition = FormStartPosition.CenterScreen;
            AutoScaleMode = AutoScaleMode.None; ClientSize = new Size(1584, 938); MinimumSize = new Size(1280, 800); BackColor = bg;
            ForeColor = Color.FromArgb(231, 237, 248); Font = new Font("Segoe UI", 10f); Icon = StudioIcon(SystemInformation.IconSize);
            BuildUi();
            FormClosing += delegate(object sender, FormClosingEventArgs e)
            {
                if (batchRunning)
                {
                    e.Cancel = true;
                    quitting = false;
                    MessageBox.Show(this, "Please let profile creation and extension installation finish first. The browser install confirmations are being handled for the new profiles.",
                        "Installation in progress", MessageBoxButtons.OK, MessageBoxIcon.Information);
                    return;
                }
                if (quitting || e.CloseReason != CloseReason.UserClosing) return;
                // The X hides the window; the app keeps the taskbar pictures
                // right from the notification area.
                e.Cancel = true;
                ClickShield.Cover(this);
                Hide();
                if (!trayHintShown && tray != null)
                {
                    trayHintShown = true;
                    PersistSettings();
                    tray.ShowBalloonTip(6000, "Still running",
                        "Chrome Profile Studio keeps your taskbar pictures right from here. Right-click this icon and choose Quit to stop it.",
                        ToolTipIcon.Info);
                }
            };
            FormClosed += delegate { if (tray != null) { tray.Visible = false; tray.Dispose(); } };
            WindowState = FormWindowState.Maximized;
            BuildTray();
            Startup.Set(startWithWindows);
            StartWatchers();
        }

        // The app's own icon file, packed into the exe. It holds a drawing for
        // each size, so the title bar and the tray each get a sharp one.
        private static Icon StudioIcon(Size size)
        {
            using (Stream file = typeof(StudioForm).Assembly.GetManifestResourceStream("app.ico"))
                return file == null ? Icon.ExtractAssociatedIcon(Application.ExecutablePath) : new Icon(file, size);
        }

        private Label Label(string text, int x, int y, int w, int h, float size = 10f, Color? color = null, bool bold = false)
        {
            var l = new Label { Text = text, Location = new Point(x, y), Size = new Size(w, h), ForeColor = color ?? ForeColor,
                Font = new Font("Segoe UI", size, bold ? FontStyle.Bold : FontStyle.Regular), AutoEllipsis = true };
            Controls.Add(l); return l;
        }

        private TextBox Box(int x, int y, int w, int h, string value = "")
        {
            var t = new TextBox { Location = new Point(x, y), Size = new Size(w, h), Text = value,
                BackColor = field, ForeColor = ForeColor, BorderStyle = BorderStyle.FixedSingle, Font = new Font("Segoe UI", 11f) };
            Controls.Add(t); return t;
        }

        private Button Button(string text, int x, int y, int w, int h, bool primary = false)
        {
            var b = new Button { Text = text, Location = new Point(x, y), Size = new Size(w, h), FlatStyle = FlatStyle.Flat,
                BackColor = primary ? Color.FromArgb(98, 113, 255) : Color.FromArgb(31, 43, 64), ForeColor = Color.White,
                Font = new Font("Segoe UI Semibold", 10f), Cursor = Cursors.Hand };
            b.FlatAppearance.BorderSize = 0; Controls.Add(b); return b;
        }

        private void BuildUi()
        {
            Text = "Chrome Profile Studio"; StartPosition = FormStartPosition.CenterScreen;
            AutoScaleMode = AutoScaleMode.None; ClientSize = new Size(1584, 938); MinimumSize = new Size(1280, 800);
            BackColor = Color.FromArgb(249, 248, 246); Font = new Font("Segoe UI", 10f);
            from = new TextBox { Text = "101" }; to = new TextBox { Text = "150" }; chromePath = new TextBox { Text = FindChrome() };
            extensionUrl = new TextBox(); autoInstallExtension = new CheckBox { Checked = false };
            desktopShortcuts = new CheckBox { Checked = true }; status = new Label();
            LoadSettings();
            activity = new ListBox();
            statsProfiles = new Label(); statsExtensions = new Label(); statsShortcuts = new Label();
            browser = new WebBrowser { Dock = DockStyle.Fill, ScriptErrorsSuppressed = true, IsWebBrowserContextMenuEnabled = true,
                AllowWebBrowserDrop = false, WebBrowserShortcutsEnabled = true, ScrollBarsEnabled = false };
            bridge = new StudioBridge(this); browser.ObjectForScripting = bridge;
            browser.DocumentCompleted += delegate { if (!uiReady) { uiReady = true; InitializeBrowserUi(); } };
            Controls.Add(browser);
            browser.DocumentText = UiMarkup.Html;
        }

        private void InitializeBrowserUi()
        {
            RefreshStats();
            RefreshRecentActivity();
            try
            {
                // Chrome leaves nothing behind when it deletes a profile, so the
                // app keeps its own copy of the small valuable part of each one.
                // Catching up happens first; the copying runs out of the way.
                System.Collections.Generic.List<ProfileEntry> live = ChromeData.ListAll();
                Archive.RetireRestoredCopies(live);
                System.Collections.Generic.List<ArchivedProfile> rescued = Archive.CollectChromeSideDeletions(live);
                if (rescued.Count > 0)
                    SetStatus((rescued.Count == 1 ? "1 profile was" : rescued.Count + " profiles were") +
                        " deleted in Chrome. Rescued into the Deleted tab of the Profiles window.");

                var worker = new System.Threading.Thread(delegate () { Archive.RefreshSafety(live); });
                worker.IsBackground = true;
                worker.Start();
            }
            catch { }
            UiInvoke("setChromePath", chromePath.Text);
            UiInvoke("setShortcutDefault", desktopShortcuts.Checked);
            UiInvoke("setStartupDefault", startWithWindows);
            UiInvoke("setExtensionUi", extensionUrl.Text, autoInstallExtension.Checked);
            UiInvoke("updateRange");
            if (Jsn.SetAside != null)
                MessageBox.Show(this, "One of this app's own lists was damaged, so it started a new one. Your Chrome profiles are untouched.\r\n\r\n" +
                    "The damaged file was kept here:\r\n" + Jsn.SetAside, "A list was damaged", MessageBoxButtons.OK, MessageBoxIcon.Warning);
        }

        // Started with the window, shown or not, so a start with Windows
        // keeps the taskbar pictures and Chrome's list right from the outset.
        private void StartWatchers()
        {
            try { int named = Projects.RepairNames(); if (named > 0) SetStatus(named + " profile name(s) were put right."); } catch { }
            try
            {
                int restored = Pictures.ReapplyChangedPictures(chromePath.Text);
                if (restored > 0) SetStatus(restored + " profile picture(s) had been reset by Chrome and were put back.");
            }
            catch { }
            try { Pictures.KeepAll(ChromeData.ListAll()); } catch { }
            // Gives each open profile window its picture on the taskbar.
            Taskbar.StartWatching();
            Taskbar.OpenChanged += delegate { UiInvoke("profilesChanged"); };
            // Writes changes made while Chrome was open once Chrome exits, and
            // swaps a parked profile back in if Chrome rebuilds it blank.
            ChromeLive.Changed += delegate(string line)
            {
                UiInvoke("profilesChanged");
                if (!String.IsNullOrEmpty(line)) SetStatus(line);
            };
            ChromeLive.StartWatching(chromePath.Text);
        }

        internal void UiInvoke(string function, params object[] args)
        {
            try { if (uiReady && browser.Document != null) browser.Document.InvokeScript(function, args); } catch { }
        }

        internal string ChromeExePath
        {
            get { return chromePath == null ? ChromeData.FindChromeExe() : chromePath.Text; }
        }

        internal ProfilePanel Panel
        {
            get
            {
                if (panel == null) panel = new ProfilePanel(this, delegate { return ChromeExePath; });
                return panel;
            }
        }

        // Every page action lands here first, so a running batch cannot be
        // disturbed by a profile being renamed or deleted underneath it.
        internal string PanelBusy()
        {
            return batchRunning ? "Wait for the current batch to finish first." : null;
        }

        internal void OpenManager(object sender, EventArgs e)
        {
            if (batchRunning) { SetStatus("Wait for the new-profile extension installation to finish first."); return; }
            using (var f = new ProfileManagerForm(chromePath == null ? FindChrome() : chromePath.Text, provider)) f.ShowDialog(this);
            RefreshStats();
        }

        internal void OpenFolder()
        {
            Directory.CreateDirectory(ProfilesRoot);
            Process.Start("explorer.exe", ProfilesRoot);
        }

        internal string ChooseChrome()
        {
            if (batchRunning) { SetStatus("Chrome settings are locked while the new-profile batch is running."); return ""; }
            using (var d = new OpenFileDialog { Filter = "Chrome (chrome.exe)|chrome.exe|Applications (*.exe)|*.exe", Title = "Select Google Chrome" })
                return d.ShowDialog(this) == DialogResult.OK ? d.FileName : "";
        }

        internal void OpenGithub()
        {
            if (batchRunning) { SetStatus("Wait for the new-profile extension installation to finish first."); return; }
            Process.Start(new ProcessStartInfo("https://github.com/dos-salmanakmal/chrome-profile-studio") { UseShellExecute = true });
        }

        internal void RemovePolicy()
        {
            if (batchRunning) { SetStatus("The temporary install policy is managed by the running batch."); return; }
            RemoveInstallPolicy(null, EventArgs.Empty);
        }

        internal void SaveSettings(string path, bool shortcuts)
        {
            if (batchRunning) { SetStatus("Settings are locked while the new-profile batch is running."); return; }
            if (!String.IsNullOrWhiteSpace(path)) chromePath.Text = path;
            desktopShortcuts.Checked = shortcuts;
            PersistSettings();
            RefreshStats();
            SetStatus("Settings saved");
        }

        internal void SaveExtensionSettings(string url, bool enabled)
        {
            if (batchRunning) { SetStatus("Extension settings are locked while the new-profile batch is running."); return; }
            extensionUrl.Text = (url ?? "").Trim();
            autoInstallExtension.Checked = enabled;
            PersistSettings();
            UiInvoke("setExtensionUi", extensionUrl.Text, autoInstallExtension.Checked);
            RefreshStats();
            SetStatus(enabled ? "Extension auto-install enabled for new profiles" : "Extension auto-install is off");
        }

        private void PersistSettings()
        {
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(SettingsFile));
                File.WriteAllLines(SettingsFile, new[] { chromePath.Text, provider, desktopShortcuts.Checked ? "1" : "0",
                    extensionUrl.Text ?? "", autoInstallExtension.Checked ? "1" : "0",
                    startWithWindows ? "1" : "0", trayHintShown ? "1" : "0" });
            }
            catch { }
        }

        private void LoadSettings()
        {
            try
            {
                if (!File.Exists(SettingsFile)) return;
                string[] values = File.ReadAllLines(SettingsFile);
                if (values.Length > 0 && File.Exists(values[0])) chromePath.Text = values[0];
                if (values.Length > 1 && (values[1] == "Browsec" || values[1] == "VeePN")) provider = values[1];
                if (values.Length > 2) desktopShortcuts.Checked = values[2] == "1";
                if (values.Length > 3) extensionUrl.Text = values[3];
                if (values.Length > 4) autoInstallExtension.Checked = values[4] == "1";
                if (values.Length > 5) startWithWindows = values[5] != "0";
                if (values.Length > 6) trayHintShown = values[6] == "1";
            }
            catch { }
        }

        internal void SetRange(string first, string last, string path, bool shortcuts, string storeUrl, bool installExtension)
        {
            from.Text = first; to.Text = last; chromePath.Text = path;
            desktopShortcuts.Checked = shortcuts;
            extensionUrl.Text = storeUrl ?? "";
            autoInstallExtension.Checked = installExtension;
        }

        private void RefreshStats()
        {
            if (statsProfiles == null) return;
            try
            {
                System.Collections.Generic.List<ProfileEntry> profiles = ChromeData.ListAll();
                statsProfiles.Text = profiles.Count.ToString("N0");

                string extensionId;
                int installed = 0;
                if (TryGetExtensionIdFromStoreUrl(extensionUrl.Text, out extensionId))
                    installed = profiles.Count(p => HasExtension(p.FolderPath, extensionId));
                statsExtensions.Text = installed.ToString("N0");

                string desktop = Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory);
                statsShortcuts.Text = Directory.Exists(desktop)
                    ? Directory.GetFiles(desktop, "Chrome Profile *.lnk").Length.ToString("N0") : "0";
            }
            catch { statsProfiles.Text = statsExtensions.Text = statsShortcuts.Text = "-"; }
            UiInvoke("setStats", statsProfiles.Text, statsExtensions.Text, statsShortcuts.Text);
            UiInvoke("profilesChanged");
        }

        private void RefreshRecentActivity()
        {
            if (activity == null) return;
            activity.Items.Clear();
            UiInvoke("clearActivity");
            try
            {
                System.Collections.Generic.List<ProfileEntry> profiles = ChromeData.ListAll();
                foreach (ProfileEntry profile in profiles
                    .OrderByDescending(p => Directory.Exists(p.FolderPath) ? Directory.GetCreationTimeUtc(p.FolderPath) : DateTime.MinValue)
                    .Take(3))
                {
                    activity.Items.Add(profile.Name + "      Ready");
                    UiInvoke("addActivity", profile.Name, "Ready");
                }
                if (activity.Items.Count == 0) activity.Items.Add("Create your first profiles to see activity here.");
            }
            catch { activity.Items.Add("Profile activity is unavailable."); }
        }

        internal void SelectProvider(string name)
        {
            if (batchRunning) { SetStatus("Extension settings are locked while the new-profile batch is running."); return; }
            provider = name;
            SetStatus(name + " selected");
        }

        private static string FindChrome()
        {
            var candidates = new[] {
                Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "Google", "Chrome", "Application", "chrome.exe"),
                Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86), "Google", "Chrome", "Application", "chrome.exe"),
                Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Google", "Chrome", "Application", "chrome.exe")
            };
            return candidates.FirstOrDefault(File.Exists) ?? "";
        }

        internal void CreateProfiles(object sender, EventArgs e)
        {
            if (batchRunning) return;
            activity.Items.Clear();
            UiInvoke("clearActivity");
            int first, last;
            if (!Int32.TryParse(from.Text, out first) || !Int32.TryParse(to.Text, out last) ||
                first < 0 || last < first || last - first > (NumberedLimit - 1))
            {
                MessageBox.Show(this, "Enter a valid range of up to " + NumberedLimit + " profile numbers.",
                    "Check the range", MessageBoxButtons.OK, MessageBoxIcon.Warning);
                return;
            }
            if (!File.Exists(chromePath.Text))
            { MessageBox.Show(this, "Choose a valid chrome.exe first.", "Chrome not found", MessageBoxButtons.OK, MessageBoxIcon.Warning); return; }

            var names = new System.Collections.Generic.List<string>();
            for (int n = first; n <= last; n++) names.Add(n.ToString(System.Globalization.CultureInfo.InvariantCulture));
            RunCreation(names, websiteForBatch, desktopShortcuts.Checked, restoreSession, autoInstallExtension.Checked, extensionUrl.Text);
        }

        // Numbered and named batches are the same job: a list of profile names.
        internal void CreateNamedProfiles(string namesText, string website, bool shortcuts,
            bool continueWhereLeftOff, bool installExtension, string storeUrl, string projectId)
        {
            batchProject = String.IsNullOrEmpty(projectId) ? null : Projects.ById(projectId);
            if (batchRunning) return;
            activity.Items.Clear();
            UiInvoke("clearActivity");
            if (!File.Exists(chromePath.Text))
            { MessageBox.Show(this, "Choose a valid chrome.exe first.", "Chrome not found", MessageBoxButtons.OK, MessageBoxIcon.Warning); return; }

            var names = new System.Collections.Generic.List<string>();
            var websites = new System.Collections.Generic.Dictionary<string, string>();
            foreach (string rawLine in (namesText ?? "").Replace("\r", "").Split('\n'))
            {
                string line = rawLine.Trim();
                if (line.Length == 0) continue;
                string name = line, lineSite = "";
                int bar = line.IndexOf('|');
                if (bar > 0)
                {
                    name = line.Substring(0, bar).Trim();
                    lineSite = line.Substring(bar + 1).Trim();
                }
                if (batchProject != null) name = Projects.CleanBase(batchProject, name);
                if (name.Length == 0) continue;
                if (names.Contains(name)) continue;
                names.Add(name);
                websites[name] = lineSite;
            }
            if (names.Count == 0)
            {
                MessageBox.Show(this, "Type at least one profile name, one per line.",
                    "No names given", MessageBoxButtons.OK, MessageBoxIcon.Information);
                return;
            }
            websiteForBatch = website;
            restoreSession = continueWhereLeftOff;
            perLineWebsites = websites;
            try { RunCreation(names, website, shortcuts, continueWhereLeftOff, installExtension, storeUrl); }
            finally { perLineWebsites = null; batchProject = null; }
        }

        private void RunCreation(System.Collections.Generic.List<string> names, string website, bool shortcuts,
            bool continueWhereLeftOff, bool installExtension, string storeUrl)
        {
            var wanted = new System.Collections.Generic.List<string>();
            int skipped = 0;
            foreach (string name in names)
            {
                if (ChromeData.NameExists(Projects.NameIn(batchProject, name))) skipped++;
                else wanted.Add(name);
            }
            if (wanted.Count == 0)
            {
                SetStatus("Every name in this batch already exists; nothing was created.");
                return;
            }

            string extensionId = null;
            if (installExtension && !TryGetExtensionIdFromStoreUrl(storeUrl, out extensionId))
            {
                MessageBox.Show(this, "Paste a valid Chrome Web Store extension URL, or turn off auto-install for this batch.",
                    "Chrome Web Store URL needed", MessageBoxButtons.OK, MessageBoxIcon.Warning);
                return;
            }
            string store = installExtension ? "https://chromewebstore.google.com/detail/" + extensionId : null;

            // A running Chrome takes a new profile in when it is first opened,
            // and its list is put right once it exits. The extension buttons
            // are then pressed only in the new profiles' own windows.
            bool live = ChromeControl.IsRunning();
            if (!live && !ChromeControl.EnsureClosed(this, "creating profiles")) { SetStatus("Creation cancelled; Chrome stayed open."); return; }

            var created = new System.Collections.Generic.List<ProfileEntry>();
            var firstSites = new System.Collections.Generic.Dictionary<string, string>();
            int errors = 0, installed = 0;
            batchRunning = true;
            ChromeLive.Hold = true;
            PersistSettings();
            try
            {
                SetStatus("Creating profiles...");
                System.Collections.Generic.List<ProfileEntry> existing = ChromeData.ListAll();
                foreach (string name in wanted)
                {
                    try
                    {
                        int slot = AvatarCatalog.PlaceholderIndex;
                        // Straight into the project: the profile is simply
                        // born with the project's name.
                        string shown = Projects.NameIn(batchProject, name);
                        ProfileEntry made = ChromeData.CreateProfile(shown, slot, continueWhereLeftOff);
                        existing.Add(made);
                        string own = "";
                        if (perLineWebsites != null && perLineWebsites.ContainsKey(name)) own = perLineWebsites[name];
                        firstSites[made.Key] = ChromeData.FirstWebsites(website, own);
                        ProfileNote note = AppRecord.For(made.Key);
                        note.Website = ChromeData.FullAddress(String.IsNullOrEmpty(own) ? website : own);
                        if (batchProject != null) { note.BaseName = name; note.Project = batchProject.Id; }
                        AppRecord.Save();
                        created.Add(made);
                        AddActivity(shown + "   CREATED");
                        if (continueWhereLeftOff && !SecurePrefs.HasRestoreLastSession(made.FolderPath))
                            AddActivity(shown + "   STARTUP SETTING NOT CHANGED - turn on \"Continue where you left off\" in Chrome's settings");
                        if (shortcuts)
                        {
                            try
                            {
                                string icon = Path.Combine(made.FolderPath, "Google Profile.ico");
                                Shell.CreateShortcut("Chrome Profile " + shown, chromePath.Text, made, "", icon);
                                AddActivity(shown + "   DESKTOP SHORTCUT");
                            }
                            catch (Exception shortcutError) { AddActivity(name + "   SHORTCUT ERROR - " + shortcutError.Message); }
                        }
                    }
                    catch (Exception error) { AddActivity(name + "   ERROR - " + error.Message); errors++; }
                }

                // Open each new profile once, at its websites, so it is ready to
                // sign in to. Opening it later never brings them up again.
                foreach (ProfileEntry made in created)
                {
                    string site = installExtension ? store : firstSites[made.Key];
                    try { ChromeData.Launch(chromePath.Text, made, site, installExtension); Thread.Sleep(900); }
                    catch (Exception error) { AddActivity(made.Name + "   OPEN ERROR - " + error.Message); }
                }

                if (installExtension)
                {
                    // All profiles share one Chrome. If it was open already, the
                    // prompt is looked for in the new profile's windows only.
                    foreach (ProfileEntry made in created)
                    {
                        SetStatus("Approving the extension for " + made.Name + (live ? "... You can also click Add to Chrome in its window." : "..."));
                        string appId = live ? Taskbar.AppIdFor(made) : null;
                        bool addClicked = ChromeButtons.WaitAndClick("Add to Chrome", DateTime.UtcNow.AddSeconds(25), appId);
                        if (addClicked) ChromeButtons.WaitAndClick("Add extension", DateTime.UtcNow.AddSeconds(20), appId);
                        DateTime wait = DateTime.UtcNow.AddSeconds(20);
                        while (DateTime.UtcNow < wait && !HasExtension(made.FolderPath, extensionId))
                        { Application.DoEvents(); Thread.Sleep(400); }
                        if (HasExtension(made.FolderPath, extensionId)) { installed++; AddActivity(made.Name + "   EXTENSION INSTALLED"); }
                        else AddActivity(made.Name + (live ? "   EXTENSION NOT ADDED YET - click Add to Chrome in its window" : "   EXTENSION INSTALL ERROR - prompt not found"));
                    }

                    // The Web Store page was what opened, so the website
                    // comes now, as a tab beside it.
                    foreach (ProfileEntry made in created)
                    {
                        string site = firstSites[made.Key];
                        if (String.IsNullOrEmpty(site)) continue;
                        try { ChromeData.OpenTab(chromePath.Text, made, site); Thread.Sleep(400); }
                        catch (Exception error) { AddActivity(made.Name + "   OPEN ERROR - " + error.Message); }
                    }
                }
            }
            catch (Exception error)
            {
                MessageBox.Show(this, "Profile creation could not finish: " + error.Message +
                    "\r\n\r\nAny profiles already created are kept.",
                    "Profile creation failed", MessageBoxButtons.OK, MessageBoxIcon.Error);
            }
            finally
            {
                batchRunning = false;
                ChromeLive.Hold = false;
                SetStatus(String.Format("{0} created - {1} already existed - {2} extensions added - {3} errors",
                    created.Count, skipped, installed, errors));
                RefreshStats();
                RefreshRecentActivity();
            }
        }

        private static bool TryGetExtensionIdFromStoreUrl(string value, out string extensionId)
        {
            extensionId = null;
            Uri uri;
            if (!Uri.TryCreate((value ?? "").Trim(), UriKind.Absolute, out uri) || uri.Scheme != Uri.UriSchemeHttps ||
                !(String.Equals(uri.Host, "chromewebstore.google.com", StringComparison.OrdinalIgnoreCase) ||
                  String.Equals(uri.Host, "chrome.google.com", StringComparison.OrdinalIgnoreCase))) return false;
            var match = System.Text.RegularExpressions.Regex.Match(uri.AbsolutePath, @"(?:^|/)([a-p]{32})(?:/|$)", System.Text.RegularExpressions.RegexOptions.IgnoreCase);
            if (!match.Success) return false;
            extensionId = match.Groups[1].Value.ToLowerInvariant();
            return true;
        }

        private static bool HasExtension(string profileFolder, string extensionId)
        {
            return Directory.Exists(Path.Combine(profileFolder, "Extensions", extensionId));
        }

private static bool CleanupOwnedInstallPolicy()
        {
            const string policyPath = @"Software\Policies\Google\Chrome\ExtensionInstallForcelist";
            const string statePath = @"Software\ChromeProfileStudio\Settings";
            try
            {
                using (RegistryKey state = Registry.CurrentUser.OpenSubKey(statePath, true))
                {
                    if (state == null) return false;
                    string id = Convert.ToString(state.GetValue("ExtensionId"));
                    string valueName = Convert.ToString(state.GetValue("PolicyValueName"));
                    if (String.IsNullOrEmpty(id) || String.IsNullOrEmpty(valueName))
                    {
                        if (state.GetValue("ExtensionId") != null) state.DeleteValue("ExtensionId", false);
                        if (state.GetValue("PolicyValueName") != null) state.DeleteValue("PolicyValueName", false);
                        if (state.GetValue("TemporaryInstall") != null) state.DeleteValue("TemporaryInstall", false);
                        if (state.ValueCount == 0) Registry.CurrentUser.DeleteSubKey(statePath, false);
                        return false;
                    }
                    string expected = id + ";https://clients2.google.com/service/update2/crx";
                    bool removed = false;
                    using (RegistryKey policy = Registry.CurrentUser.OpenSubKey(policyPath, true))
                    {
                        if (policy != null && String.Equals(Convert.ToString(policy.GetValue(valueName)), expected, StringComparison.OrdinalIgnoreCase))
                        { policy.DeleteValue(valueName, false); removed = true; }
                    }
                    // Clear only our marker. If the registry value no longer matches
                    // what we wrote, leave that value untouched.
                    state.DeleteValue("ExtensionId", false);
                    state.DeleteValue("PolicyValueName", false);
                    if (state.GetValue("TemporaryInstall") != null) state.DeleteValue("TemporaryInstall", false);
                    if (state.ValueCount == 0) Registry.CurrentUser.DeleteSubKey(statePath, false);
                    return removed;
                }
            }
            catch { return false; }
        }

        private void RemoveInstallPolicy(object sender, EventArgs e)
        {
            try
            {
                if (!CleanupOwnedInstallPolicy())
                {
                    MessageBox.Show(this, "Chrome Profile Studio has no legacy extension install policy to remove.", "No app policy found", MessageBoxButtons.OK, MessageBoxIcon.Information);
                    return;
                }
                SetStatus("Policy removed. Restart Chrome to apply the change.");
                MessageBox.Show(this, "The app's force-install policy is removed. Restart Chrome; the extension already installed in profiles may remain, but you can then remove it in chrome://extensions.",
                    "Legacy extension policy removed", MessageBoxButtons.OK, MessageBoxIcon.Information);
            }
            catch (Exception ex)
            {
                MessageBox.Show(this, "Could not remove the extension install policy. " + ex.Message, "Policy removal failed", MessageBoxButtons.OK, MessageBoxIcon.Error);
            }
        }

        private static void SetComProperty(object target, string name, object value)
        {
            target.GetType().InvokeMember(name, System.Reflection.BindingFlags.SetProperty, null, target, new object[] { value });
        }

        private void AddActivity(string line)
        {
            activity.Items.Add(line);
            UiInvoke("addActivity", line, line.IndexOf("ERROR", StringComparison.OrdinalIgnoreCase) >= 0 ? "Error" : line.IndexOf("EXIST", StringComparison.OrdinalIgnoreCase) >= 0 ? "Skipped" : "Created");
            Application.DoEvents();
        }

        private void SetStatus(string message)
        {
            if (status != null) status.Text = message;
            UiInvoke("setStatus", message);
        }
    }

    [ComVisible(true)]
    [ClassInterface(ClassInterfaceType.AutoDispatch)]
    public sealed class StudioBridge
    {
        private readonly StudioForm owner;
        internal StudioBridge(StudioForm form) { owner = form; }

        public void createProfiles(string first, string last, string path, bool shortcuts, string storeUrl, bool installExtension)
        {
            owner.SetRange(first, last, path, shortcuts, storeUrl, installExtension);
            owner.CreateProfiles(null, EventArgs.Empty);
        }

        public void createNamed(string names, string website, bool shortcuts, bool continueWhereLeftOff,
            bool installExtension, string storeUrl, string projectId)
        {
            owner.CreateNamedProfiles(names, website, shortcuts, continueWhereLeftOff, installExtension, storeUrl, projectId);
        }

        // ----------------------------------------------- the profile pages --
        // Each one answers with the line to show in the toast, or "" when the
        // user backed out of a confirmation.
        private string Guarded(Func<string> work)
        {
            string busy = owner.PanelBusy();
            if (busy != null) return busy;
            try { return work(); }
            catch (Exception error) { return "That did not work: " + error.Message; }
        }

        public string profilesJson() { return owner.Panel.Json(); }
        public string refresh() { return Guarded(delegate { return owner.Panel.CatchUp(); }); }
        public string catchUp() { return Guarded(delegate { return owner.Panel.CatchUp(); }); }
        public string focusProfile(string key) { return Guarded(delegate { return owner.Panel.FocusProfile(key); }); }
        public string openProfile(string key) { return Guarded(delegate { return owner.Panel.OpenProfile(key); }); }
        public string websiteProblem(string website) { return ChromeData.WebsiteProblem(website); }
        public string openWebsite(string keys, string section, string website) { return Guarded(delegate { return owner.Panel.OpenWebsite(keys, section, website); }); }
        public string openMany(string keys) { return Guarded(delegate { return owner.Panel.OpenMany(keys); }); }
        public string renameProfile(string key, string name) { return Guarded(delegate { return owner.Panel.Rename(key, name); }); }
        public string setWebsite(string key, string site) { return Guarded(delegate { return owner.Panel.SetWebsite(key, site); }); }
        public string changePicture(string key) { return Guarded(delegate { return owner.Panel.ChangePicture(key); }); }
        public string restorePicture(string key) { return Guarded(delegate { return owner.Panel.RestorePicture(key); }); }
        public string deleteProfile(string key) { return Guarded(delegate { return owner.Panel.DeleteProfile(key); }); }
        public string putInSection(string keys) { return Guarded(delegate { return owner.Panel.PutInSection(keys); }); }
        public string newSection() { return Guarded(delegate { return owner.Panel.NewSection(); }); }
        public string openMembers(string id, string keys) { return Guarded(delegate { return owner.Panel.OpenMembers(id, keys); }); }
        public string reopenMembers(string id, string ids) { return Guarded(delegate { return owner.Panel.ReopenMembers(id, ids); }); }
        public string closeMember(string id, string key) { return Guarded(delegate { return owner.Panel.CloseMember(id, key); }); }
        public string closeSection(string id) { return Guarded(delegate { return owner.Panel.CloseSection(id); }); }
        public string openProject(string id) { return Guarded(delegate { return owner.Panel.OpenProjectQuietly(id); }); }
        public string closeWindows(string key) { return Guarded(delegate { return owner.Panel.CloseWindows(key); }); }
        public string parkProfile(string key) { return Guarded(delegate { return owner.Panel.ParkProfile(key); }); }
        public string unparkSingle(string id) { return Guarded(delegate { return owner.Panel.UnparkSingle(id); }); }
        public string closeProject(string id) { return Guarded(delegate { return owner.Panel.CloseProjectWindows(id); }); }
        public string openProjectWindows(string id) { return Guarded(delegate { return owner.Panel.OpenProjectWindows(id); }); }
        public string renameSection(string id) { return Guarded(delegate { return owner.Panel.RenameSection(id); }); }
        public string ungroupSection(string id) { return Guarded(delegate { return owner.Panel.UngroupSection(id); }); }
        public string deleteSection(string id) { return Guarded(delegate { return owner.Panel.DeleteSection(id); }); }
        public string restoreDeleted(string id) { return Guarded(delegate { return owner.Panel.RestoreDeleted(id); }); }
        public string forgetDeleted(string id) { return Guarded(delegate { return owner.Panel.ForgetDeleted(id); }); }
        public string removeFromProject(string keys) { return Guarded(delegate { return owner.Panel.RemoveFromProject(keys); }); }
        public string moveToProject(string what, string projectId) { return Guarded(delegate { return owner.Panel.MoveToProject(what, projectId); }); }
        public string projectShortcut(string id, string colour) { return Guarded(delegate { return owner.Panel.ProjectShortcut(id, colour); }); }
        public string backupProfiles() { return Guarded(delegate { return owner.Panel.BackupProfiles(); }); }
        public string restoreBackup() { return Guarded(delegate { return owner.Panel.RestoreBackup(); }); }
        public void setStartWithWindows(bool on) { owner.SetStartWithWindows(on); }
        public void selectProvider(string selectedProvider) { owner.SelectProvider(selectedProvider); }
        public string chooseChrome() { return owner.ChooseChrome(); }
        public void openManager() { owner.OpenManager(null, EventArgs.Empty); }
        public void openFolder() { owner.OpenFolder(); }
        public void openGithub() { owner.OpenGithub(); }
        public void removePolicy() { owner.RemovePolicy(); }
        public void saveSettings(string path, bool shortcuts) { owner.SaveSettings(path, shortcuts); }
        public void saveExtensionSettings(string storeUrl, bool enabled) { owner.SaveExtensionSettings(storeUrl, enabled); }
    }

    internal static class UiMarkup
    {
        private const string EncodedHtml = "__PROFILE_STUDIO_UI_BASE64__";
        public static string Html { get { return System.Text.Encoding.UTF8.GetString(Convert.FromBase64String(EncodedHtml)); } }
    }

    internal sealed class ProfileManagerForm : Form
    {
        private readonly Color bg = Color.FromArgb(249, 248, 246);
        private readonly Color card = Color.White;
        private readonly Color muted = Color.FromArgb(103, 108, 132);
        private readonly string chromePath;
        private string provider;
        private TextBox search;
        private ComboBox providerSelect;
        private CheckedListBox profiles;
        private Label summary, status;
        private readonly System.Collections.Generic.List<ProfileRecord> allProfiles = new System.Collections.Generic.List<ProfileRecord>();

        public ProfileManagerForm(string chrome, string selectedProvider)
        {
            chromePath = chrome; provider = selectedProvider;
            Text = "Manage Chrome Profiles"; StartPosition = FormStartPosition.CenterParent;
            Size = new Size(900, 800); MinimumSize = new Size(840, 760); BackColor = bg;
            ForeColor = Color.FromArgb(231, 237, 248); Font = new Font("Segoe UI", 10f);
            BuildUi(); RefreshProfiles(); ApplyLightTheme(this);
        }

        private void BuildUi()
        {
            Size = new Size(1120, 900); MinimumSize = new Size(1000, 850);
            var header = new Panel { Location = new Point(24, 20), Size = new Size(1056, 112), BackColor = card };
            header.Paint += delegate(object s, PaintEventArgs e) {
                using (var b = new System.Drawing.Drawing2D.LinearGradientBrush(header.ClientRectangle, Color.FromArgb(255, 255, 255), Color.FromArgb(246, 244, 250), 0f)) e.Graphics.FillRectangle(b, header.ClientRectangle);
                using (var pen = new Pen(Color.FromArgb(229, 227, 226))) e.Graphics.DrawRectangle(pen, 0, 0, header.Width - 1, header.Height - 1);
            };
            Controls.Add(header);
            header.Controls.Add(new Label { Text = "Profile manager", Location = new Point(26, 18), Size = new Size(560, 40), Font = new Font("Segoe UI Semibold", 23f), ForeColor = Color.White });
            header.Controls.Add(new Label { Text = "Choose exactly which profiles should open the official extension listing.", Location = new Point(28, 64), Size = new Size(820, 25), Font = new Font("Segoe UI", 10.5f), ForeColor = muted });

            Panel listCard = Card(24, 150, 1056, 520);
            In(listCard, "PROFILE LIBRARY", 24, 20, 230, 20, 8.5f, Color.FromArgb(145, 161, 194), true);
            In(listCard, "Select profiles", 24, 47, 360, 34, 19f, Color.White, true);
            summary = In(listCard, "Scanning...", 672, 51, 354, 24, 9.5f, Color.FromArgb(142, 229, 204));
            search = new TextBox { Location = new Point(24, 101), Size = new Size(550, 40),
                BackColor = Color.FromArgb(12, 18, 30), ForeColor = ForeColor, BorderStyle = BorderStyle.FixedSingle, Font = new Font("Segoe UI", 10.5f) };
            listCard.Controls.Add(search); search.TextChanged += delegate { PopulateList(); };
            var all = ButtonIn(listCard, "Select all", 610, 100, 120, 40, false); all.Click += delegate { SetVisibleChecks(true); };
            var none = ButtonIn(listCard, "Clear", 742, 100, 88, 40, false); none.Click += delegate { SetVisibleChecks(false); };
            var refresh = ButtonIn(listCard, "Refresh", 842, 100, 184, 40, false); refresh.Click += delegate { RefreshProfiles(); };
            profiles = new CheckedListBox { Location = new Point(24, 158), Size = new Size(1002, 340), BackColor = Color.FromArgb(12, 18, 30),
                ForeColor = ForeColor, BorderStyle = BorderStyle.None, CheckOnClick = true, IntegralHeight = false,
                Font = new Font("Segoe UI", 10f), HorizontalScrollbar = true, ItemHeight = 34 };
            listCard.Controls.Add(profiles);
            profiles.ItemCheck += delegate { BeginInvoke((Action)UpdateCounts); };

            Panel installCard = Card(24, 688, 1056, 126);
            In(installCard, "INSTALL SETTINGS", 24, 16, 220, 19, 8.5f, Color.FromArgb(145, 161, 194), true);
            In(installCard, "VPN extension", 24, 48, 150, 28, 13f, Color.White, true);
            providerSelect = new ComboBox { Location = new Point(182, 45), Size = new Size(230, 38), DropDownStyle = ComboBoxStyle.DropDownList,
                BackColor = Color.FromArgb(12, 18, 30), ForeColor = Color.FromArgb(25, 25, 25), Font = new Font("Segoe UI", 10f) };
            providerSelect.Items.AddRange(new object[] { "Browsec", "VeePN" }); providerSelect.SelectedItem = provider;
            if (providerSelect.SelectedIndex < 0) providerSelect.SelectedIndex = 0;
            installCard.Controls.Add(providerSelect); providerSelect.SelectedIndexChanged += delegate { PopulateList(); };
            In(installCard, "SELECTED ONLY", 452, 52, 145, 24, 9f, Color.FromArgb(142, 229, 204), true);
            var install = ButtonIn(installCard, "Install selected", 810, 41, 216, 48, true); install.Font = new Font("Segoe UI Semibold", 10f); install.Click += StartInstall;
            In(installCard, "Chrome asks for Add to Chrome confirmation in every selected profile.", 24, 91, 760, 20, 8.5f, muted);
            status = In(this, "Choose one or more profiles to begin.", 26, 831, 1030, 24, 9.5f, Color.FromArgb(142, 229, 204));
        }

        private void ApplyLightTheme(Control parent)
        {
            foreach (Control c in parent.Controls)
            {
                if (c is Form) c.BackColor = Color.FromArgb(249, 248, 246);
                else if (c is Panel) c.BackColor = Color.White;
                else if (c is CheckedListBox || c is ListBox || c is TextBox) { c.BackColor = Color.FromArgb(250, 249, 248); c.ForeColor = Color.FromArgb(32, 37, 61); }
                else if (c is ComboBox) { c.BackColor = Color.White; c.ForeColor = Color.FromArgb(32, 37, 61); }
                else if (c is Button)
                {
                    bool primary = c.Text.IndexOf("Install", StringComparison.OrdinalIgnoreCase) >= 0;
                    c.BackColor = primary ? Color.FromArgb(79, 66, 201) : Color.FromArgb(245, 244, 249);
                    c.ForeColor = primary ? Color.White : Color.FromArgb(58, 57, 87);
                }
                else if (c is Label)
                {
                    c.ForeColor = c == status ? Color.FromArgb(24, 115, 68) : Color.FromArgb(32, 37, 61);
                    c.BackColor = Color.Transparent;
                }
                ApplyLightTheme(c);
            }
        }
        private Panel Card(int x, int y, int w, int h)
        {
            var p = new Panel { Location = new Point(x, y), Size = new Size(w, h), BackColor = Color.White, Tag = "surface" };
            p.Paint += delegate(object s, PaintEventArgs e) { using (var pen = new Pen(Color.FromArgb(229, 227, 226))) e.Graphics.DrawRectangle(pen, 0, 0, p.Width - 1, p.Height - 1); };
            Controls.Add(p); return p;
        }

        private Label In(Control parent, string text, int x, int y, int w, int h, float size, Color color, bool bold = false)
        {
            var l = new Label { Text = text, Location = new Point(x, y), Size = new Size(w, h), ForeColor = color,
                Font = new Font("Segoe UI", size, bold ? FontStyle.Bold : FontStyle.Regular), AutoEllipsis = true };
            parent.Controls.Add(l); return l;
        }

        private Button ButtonIn(Control parent, string text, int x, int y, int w, int h, bool primary)
        {
            var b = new Button { Text = text, Location = new Point(x, y), Size = new Size(w, h), FlatStyle = FlatStyle.Flat,
                BackColor = primary ? Color.FromArgb(98, 113, 255) : Color.FromArgb(31, 43, 64), ForeColor = Color.White,
                Font = new Font("Segoe UI Semibold", 9f), Cursor = Cursors.Hand };
            b.FlatAppearance.BorderSize = 0; parent.Controls.Add(b); return b;
        }

        private void RefreshProfiles()
        {
            System.Collections.Generic.IEnumerable<string> checkedItems = profiles == null
                ? (System.Collections.Generic.IEnumerable<string>)new string[0]
                : profiles.CheckedItems.Cast<ProfileRecord>().Select(p => p.DiskProfilePath);
            var checkedPaths = new System.Collections.Generic.HashSet<string>(checkedItems, StringComparer.OrdinalIgnoreCase);
            allProfiles.Clear();
            string local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            string studioRoot = Path.Combine(local, "ChromeProfileStudio", "Profiles");
            if (Directory.Exists(studioRoot))
            {
                foreach (string dir in Directory.GetDirectories(studioRoot, "Profile-*"))
                {
                    string folder = Path.GetFileName(dir); int number;
                    if (!Int32.TryParse(folder.Substring("Profile-".Length), out number)) continue;
                    allProfiles.Add(new ProfileRecord { Name = "Chrome profile " + number, Group = "APP", UserDataDirectory = dir,
                        ProfileDirectory = "Default", StudioProfile = true, SortNumber = number });
                }
            }
            string chromeRoot = Path.Combine(local, "Google", "Chrome", "User Data");
            if (Directory.Exists(chromeRoot))
            {
                foreach (string dir in Directory.GetDirectories(chromeRoot))
                {
                    string profileDir = Path.GetFileName(dir);
                    if (!(profileDir == "Default" || System.Text.RegularExpressions.Regex.IsMatch(profileDir, "^Profile \\d+$"))) continue;
                    if (!File.Exists(Path.Combine(dir, "Preferences"))) continue;
                    int number = 0;
                    if (profileDir != "Default") Int32.TryParse(profileDir.Substring("Profile ".Length), out number);
                    allProfiles.Add(new ProfileRecord { Name = profileDir == "Default" ? "Chrome Default" : "Chrome " + profileDir,
                        Group = "CHROME", UserDataDirectory = chromeRoot, ProfileDirectory = profileDir, StudioProfile = false, SortNumber = number });
                }
            }
            allProfiles.Sort(delegate(ProfileRecord a, ProfileRecord b) {
                int g = String.Compare(a.Group, b.Group, StringComparison.Ordinal); if (g != 0) return g;
                return a.SortNumber.CompareTo(b.SortNumber);
            });
            PopulateList(checkedPaths);
        }

        private void PopulateList() { PopulateList(null); }

        private void PopulateList(System.Collections.Generic.HashSet<string> preserve)
        {
            if (profiles == null) return;
            if (preserve == null) preserve = new System.Collections.Generic.HashSet<string>(profiles.CheckedItems.Cast<ProfileRecord>().Select(p => p.DiskProfilePath), StringComparer.OrdinalIgnoreCase);
            profiles.BeginUpdate(); profiles.Items.Clear();
            string query = (search == null ? "" : search.Text).Trim();
            string selectedId = providerSelect == null ? "omghfjlpggmjjaagoclmmobgdodcjboh" : (Convert.ToString(providerSelect.SelectedItem) == "VeePN" ? "majdfhpaihoncoakbjgbdhglocklcgno" : "omghfjlpggmjjaagoclmmobgdodcjboh");
            foreach (ProfileRecord p in allProfiles)
            {
                if (query.Length > 0 && p.Name.IndexOf(query, StringComparison.OrdinalIgnoreCase) < 0 && p.DiskProfilePath.IndexOf(query, StringComparison.OrdinalIgnoreCase) < 0) continue;
                p.VpnInstalled = Directory.Exists(Path.Combine(p.DiskProfilePath, "Extensions", selectedId));
                profiles.Items.Add(p, preserve.Contains(p.DiskProfilePath));
            }
            profiles.EndUpdate();
            int studio = allProfiles.Count(p => p.StudioProfile), chrome = allProfiles.Count - studio;
            summary.Text = String.Format("{0} profiles  |  {1} Studio  |  {2} Chrome", allProfiles.Count, studio, chrome);
            UpdateCounts();
        }

        private void UpdateCounts()
        {
            if (profiles == null || status == null) return;
            status.Text = String.Format("{0} selected   |   Choose the VPN provider, then start installation.", profiles.CheckedItems.Count);
        }

        private void SetVisibleChecks(bool value)
        {
            for (int i = 0; i < profiles.Items.Count; i++) profiles.SetItemChecked(i, value);
            UpdateCounts();
        }

        private void StartInstall(object sender, EventArgs e)
        {
            var selected = profiles.CheckedItems.Cast<ProfileRecord>().ToList();
            if (selected.Count == 0)
            { MessageBox.Show(this, "Tick at least one profile first.", "No profiles selected", MessageBoxButtons.OK, MessageBoxIcon.Information); return; }
            if (!File.Exists(chromePath))
            { MessageBox.Show(this, "Choose a valid chrome.exe in the main window first.", "Chrome not found", MessageBoxButtons.OK, MessageBoxIcon.Warning); return; }

            provider = Convert.ToString(providerSelect.SelectedItem);
            string id = provider == "VeePN" ? "majdfhpaihoncoakbjgbdhglocklcgno" : "omghfjlpggmjjaagoclmmobgdodcjboh";
            string store = "https://chromewebstore.google.com/detail/" + id;
            int opened = 0, failed = 0;
            foreach (ProfileRecord p in selected)
            {
                try
                {
                    string args = p.StudioProfile
                        ? "--user-data-dir=\"" + p.UserDataDirectory + "\" --no-first-run --new-window \"" + store + "\""
                        : "--user-data-dir=\"" + p.UserDataDirectory + "\" --profile-directory=\"" + p.ProfileDirectory + "\" --new-window \"" + store + "\"";
                    Process.Start(new ProcessStartInfo { FileName = chromePath, Arguments = args, UseShellExecute = false });
                    opened++;
                }
                catch (Exception ex) { failed++; status.Text = "Could not open " + p.Name + ": " + ex.Message; }
            }
            status.Text = String.Format("{0} {1} install page{2} opened; {3} error{4}. Confirm Add to Chrome in each selected profile.",
                opened, provider, opened == 1 ? "" : "s", failed, failed == 1 ? "" : "s");
        }

    }
}




