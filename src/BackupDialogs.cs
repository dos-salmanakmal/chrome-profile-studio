using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Threading;
using System.Windows.Forms;

namespace ChromeProfileStudio
{
    // Ticks projects and profiles, for making a backup or restoring from one.
    internal sealed class ChooseProfilesDialog : Form
    {
        private readonly TreeView tree;
        private readonly Button ok;
        private bool settling;

        public List<BackupItem> Chosen
        {
            get
            {
                var picked = new List<BackupItem>();
                foreach (TreeNode group in tree.Nodes)
                    foreach (TreeNode node in group.Nodes) if (node.Checked) picked.Add((BackupItem)node.Tag);
                return picked;
            }
        }

        public ChooseProfilesDialog(string title, string heading, string hint, BackupFile file, string okText)
        {
            Text = title;
            FormBorderStyle = FormBorderStyle.FixedDialog;
            MaximizeBox = false; MinimizeBox = false; ShowInTaskbar = false;
            StartPosition = FormStartPosition.CenterParent;
            ClientSize = new Size(500, 512);
            BackColor = Skin.Card;
            Font = Skin.Body(9.75f);

            var top = Skin.Label(heading, false);
            top.Font = Skin.Title(12f);
            top.Location = new Point(22, 18);
            Controls.Add(top);

            var note = Skin.Label(hint, true);
            note.AutoSize = false; note.Location = new Point(24, 46); note.Size = new Size(452, 74);
            Controls.Add(note);

            tree = new TreeView { Location = new Point(24, 126), Size = new Size(452, 316), CheckBoxes = true, ShowLines = false,
                BorderStyle = BorderStyle.FixedSingle, BackColor = Skin.Page, ForeColor = Skin.Ink, ItemHeight = 24, HideSelection = true };
            foreach (Project project in file.Projects) Group(project.Name, file.Items.FindAll(delegate(BackupItem i) { return i.ProjectId == project.Id; }));
            Group("Profiles without a project", file.Items.FindAll(delegate(BackupItem i) { return file.ProjectOf(i) == null; }));
            Controls.Add(tree);

            Button all = Skin.Button("Select all", false);
            all.Location = new Point(24, 460); all.Size = new Size(96, 32);
            all.Click += delegate { TickAll(true); };
            Controls.Add(all);
            Button none = Skin.Button("Select none", false);
            none.Location = new Point(126, 460); none.Size = new Size(104, 32);
            none.Click += delegate { TickAll(false); };
            Controls.Add(none);
            Button cancel = Skin.Button("Cancel", false);
            cancel.Location = new Point(262, 460); cancel.Size = new Size(74, 32);
            cancel.DialogResult = DialogResult.Cancel;
            Controls.Add(cancel);
            ok = Skin.Button(okText, true);
            ok.Location = new Point(342, 460); ok.Size = new Size(134, 32);
            ok.DialogResult = DialogResult.OK;
            Controls.Add(ok);
            AcceptButton = ok; CancelButton = cancel;

            tree.AfterCheck += delegate(object sender, TreeViewEventArgs e) { Settle(e.Node); };
            TickAll(true);
            tree.ExpandAll();
            if (tree.Nodes.Count > 0) tree.Nodes[0].EnsureVisible();
        }

        private void Group(string name, List<BackupItem> items)
        {
            if (items.Count == 0) return;
            TreeNode group = tree.Nodes.Add(name + "  (" + items.Count + ")");
            foreach (BackupItem item in items)
                group.Nodes.Add(new TreeNode(item.Name + (item.Parked ? "   - parked" : "")) { Tag = item });
        }

        // A project's tick follows its profiles, and theirs follow it.
        private void Settle(TreeNode changed)
        {
            if (settling) return;
            settling = true;
            foreach (TreeNode child in changed.Nodes) child.Checked = changed.Checked;
            if (changed.Parent != null)
            {
                bool every = true;
                foreach (TreeNode child in changed.Parent.Nodes) if (!child.Checked) every = false;
                changed.Parent.Checked = every;
            }
            settling = false;
            ok.Enabled = Chosen.Count > 0;
        }

        private void TickAll(bool on) { foreach (TreeNode group in tree.Nodes) { group.Checked = !on; group.Checked = on; } }
    }

    // Where a backup file is dropped, or looked for.
    internal sealed class DropBackupDialog : Form
    {
        public string Picked = "";

        public DropBackupDialog()
        {
            Text = "Restore from a backup";
            FormBorderStyle = FormBorderStyle.FixedDialog;
            MaximizeBox = false; MinimizeBox = false; ShowInTaskbar = false;
            StartPosition = FormStartPosition.CenterParent;
            ClientSize = new Size(480, 300);
            BackColor = Skin.Card;
            Font = Skin.Body(9.75f);
            AllowDrop = true;

            var zone = new Label { Location = new Point(24, 24), Size = new Size(432, 206), BackColor = Skin.Tint, ForeColor = Skin.Ink,
                TextAlign = ContentAlignment.MiddleCenter, Font = Skin.Title(12f), Text = "Drop your backup file here\r\n\r\nor click to choose it", Cursor = Cursors.Hand };
            zone.Paint += delegate(object sender, PaintEventArgs e)
            {
                using (var pen = new Pen(Skin.Accent, 2f) { DashStyle = System.Drawing.Drawing2D.DashStyle.Dash })
                    e.Graphics.DrawRectangle(pen, 4, 4, zone.Width - 9, zone.Height - 9);
            };
            zone.Click += delegate { Browse(); };
            Controls.Add(zone);

            Button cancel = Skin.Button("Cancel", false);
            cancel.Location = new Point(262, 248); cancel.Size = new Size(74, 32);
            cancel.DialogResult = DialogResult.Cancel;
            Controls.Add(cancel);
            Button browse = Skin.Button("Choose file...", true);
            browse.Location = new Point(342, 248); browse.Size = new Size(114, 32);
            browse.Click += delegate { Browse(); };
            Controls.Add(browse);
            AcceptButton = browse; CancelButton = cancel;

            DragEnter += delegate(object sender, DragEventArgs e)
            { e.Effect = Dropped(e) != null ? DragDropEffects.Copy : DragDropEffects.None; };
            DragDrop += delegate(object sender, DragEventArgs e)
            {
                string path = Dropped(e);
                // After the drop is over, or Explorer waits for the whole restore.
                if (path != null) BeginInvoke((Action)delegate { Take(path); });
            };
        }

        private static string Dropped(DragEventArgs e)
        {
            var paths = e.Data.GetData(DataFormats.FileDrop) as string[];
            return paths != null && paths.Length == 1 && File.Exists(paths[0]) ? paths[0] : null;
        }

        private void Browse()
        {
            using (var open = new OpenFileDialog { Title = "Choose a backup file",
                Filter = "Chrome Profile Studio backup (*" + BackupFile.Extension + ")|*" + BackupFile.Extension + "|All files (*.*)|*.*" })
                if (open.ShowDialog(this) == DialogResult.OK) Take(open.FileName);
        }

        private void Take(string path) { Picked = path; DialogResult = DialogResult.OK; }
    }

    // Shows how far a long job is, and lets it be stopped.
    internal sealed class ProgressDialog : Form
    {
        private readonly Label line;
        private readonly ProgressBar bar;
        private volatile bool stop;
        private bool finished;
        private Exception failed;
        private int shown = -1;
        private string shownText = "";

        private ProgressDialog(string title, Action<Action<string, int>> work)
        {
            Text = title;
            FormBorderStyle = FormBorderStyle.FixedDialog;
            ControlBox = false; ShowInTaskbar = false;
            StartPosition = FormStartPosition.CenterParent;
            ClientSize = new Size(420, 132);
            BackColor = Skin.Card;
            Font = Skin.Body(9.75f);
            line = new Label { Location = new Point(24, 20), Size = new Size(372, 22), ForeColor = Skin.Ink, AutoEllipsis = true, UseMnemonic = false };
            Controls.Add(line);
            bar = new ProgressBar { Location = new Point(24, 48), Size = new Size(372, 16) };
            Controls.Add(bar);
            Button cancel = Skin.Button("Cancel", false);
            cancel.Location = new Point(312, 82); cancel.Size = new Size(84, 32);
            cancel.Click += delegate { stop = true; cancel.Enabled = false; line.Text = "Stopping..."; };
            Controls.Add(cancel);
            FormClosing += delegate(object sender, FormClosingEventArgs e) { if (!finished) { stop = true; e.Cancel = true; } };
            Shown += delegate
            {
                var worker = new Thread(delegate()
                {
                    try { work(Say); } catch (Exception error) { failed = error; }
                    BeginInvoke((Action)delegate { finished = true; Close(); });
                });
                worker.IsBackground = true;
                worker.Start();
            };
        }

        private void Say(string text, int percent)
        {
            if (stop) throw new OperationCanceledException();
            if (percent == shown && text == shownText) return;
            shown = percent; shownText = text;
            BeginInvoke((Action)delegate { if (!stop) { line.Text = text; bar.Value = Math.Max(0, Math.Min(100, percent)); } });
        }

        // False when it was stopped; what went wrong is thrown to the caller.
        public static bool Run(IWin32Window owner, string title, Action<Action<string, int>> work)
        {
            using (var dialog = new ProgressDialog(title, work))
            {
                dialog.ShowDialog(owner);
                if (dialog.failed is OperationCanceledException) return false;
                if (dialog.failed != null) throw new IOException(dialog.failed.Message, dialog.failed);
                return true;
            }
        }
    }
}
