using System;
using System.Collections.Generic;
using System.Drawing;
using System.Windows.Forms;

namespace ChromeProfileStudio
{
    // The small windows the project and archive features need. They share the
    // main window's palette so nothing looks bolted on.
    internal static class Skin
    {
        // The workspace look: a white sheet, one violet accent, grey rules,
        // and type that stays out of the way. The HTML pages and these
        // dialogs read from the same values, so the app is one piece.
        public static readonly Color Page = Color.FromArgb(255, 255, 255);
        public static readonly Color Card = Color.FromArgb(250, 250, 252);
        public static readonly Color Ink = Color.FromArgb(43, 43, 64);
        public static readonly Color Muted = Color.FromArgb(107, 107, 133);
        public static readonly Color Accent = Color.FromArgb(123, 104, 238);
        public static readonly Color Line = Color.FromArgb(224, 224, 232);
        public static readonly Color Tint = Color.FromArgb(237, 235, 254);
        public static readonly Color Success = Color.FromArgb(19, 131, 74);
        public static readonly Color Danger = Color.FromArgb(200, 30, 74);
        public static readonly Color Dim = Color.FromArgb(154, 154, 174);
        public static readonly Color OnAccent = Color.FromArgb(255, 255, 255);
        public static readonly Color Rule = Color.FromArgb(237, 237, 241);

        public const string Face = "Segoe UI";
        public const string Mono = "Consolas";

        public static Font Title(float size) { return new Font(Face, size, FontStyle.Bold); }
        public static Font Body(float size) { return new Font(Face, size); }
        public static Font Figure(float size) { return new Font(Mono, size); }

        // Kept so callers need no change: the sheet is plain paper now, so
        // this paints the background and nothing else.
        public static void PaintGrid(Graphics g, Rectangle area)
        {
            using (var brush = new SolidBrush(Page)) g.FillRectangle(brush, area);
        }

        public static Button Button(string text, bool primary)
        {
            var button = new Button
            {
                Text = text,
                FlatStyle = FlatStyle.Flat,
                BackColor = primary ? Accent : Page,
                ForeColor = primary ? OnAccent : Ink,
                Font = new Font(Face, 9f, FontStyle.Bold),
                Cursor = Cursors.Hand
            };
            button.FlatAppearance.BorderSize = 1;
            button.FlatAppearance.BorderColor = primary ? Accent : Line;
            button.FlatAppearance.MouseOverBackColor = primary
                ? Color.FromArgb(106, 87, 221)
                : Color.FromArgb(246, 246, 249);
            return button;
        }

        public static Label Label(string text, bool muted)
        {
            return new Label { Text = text, ForeColor = muted ? Muted : Ink, AutoSize = true };
        }

        // Every typed-in field looks the same: white ground and a hairline
        // rule, with no system chrome.
        public static void Field(Control box)
        {
            box.BackColor = Page;
            box.ForeColor = Ink;
            var text = box as TextBox;
            if (text != null) text.BorderStyle = BorderStyle.FixedSingle;
            var list = box as ListBox;
            if (list != null) list.BorderStyle = BorderStyle.FixedSingle;
        }
    }

    // One entry in the naming dropdown.
    internal sealed class FormatChoice
    {
        public string Key;
        public string Shown;
        public override string ToString() { return Shown; }
    }

    // Names a section, its short tag, and how its profiles are named in
    // Chrome's profile panel.
    internal sealed class ProjectNameDialog : Form
    {
        private readonly TextBox nameBox, tagBox;
        private readonly ComboBox formatBox;
        private readonly Label example, clash;
        private readonly Project editing;
        private bool tagEdited;

        public string ProjectName { get { return nameBox.Text.Trim(); } }
        public string ShortTag { get { return tagBox.Text.Trim(); } }

        public string Format
        {
            get
            {
                var choice = formatBox.SelectedItem as FormatChoice;
                return choice == null ? Project.FormatTagComma : choice.Key;
            }
        }

        public ProjectNameDialog(string title, Project existing)
        {
            editing = existing;
            string name = existing == null ? "" : existing.Name;
            string tag = existing == null ? "" : existing.Tag;
            string format = existing == null ? Project.FormatTagComma : existing.Format;

            Text = title;
            FormBorderStyle = FormBorderStyle.FixedDialog;
            MaximizeBox = false; MinimizeBox = false;
            StartPosition = FormStartPosition.CenterParent;
            ClientSize = new Size(470, 320);
            BackColor = Skin.Card;
            Font = new Font("Segoe UI", 9.75f);

            var heading = Skin.Label("Name this section", false);
            heading.Font = Skin.Title(12f);
            heading.Location = new Point(22, 18);
            Controls.Add(heading);

            var hint = Skin.Label("Something like \"Cleaning app testing\".", true);
            hint.Location = new Point(24, 44);
            Controls.Add(hint);

            nameBox = new TextBox
            {
                Text = name ?? "",
                Location = new Point(24, 70),
                Size = new Size(420, 26),
                BorderStyle = BorderStyle.FixedSingle
            };
            Skin.Field(nameBox);
            Controls.Add(nameBox);

            clash = Skin.Label("", true);
            clash.ForeColor = Skin.Danger;
            clash.Location = new Point(24, 100);
            Controls.Add(clash);

            var tagLabel = Skin.Label("Short tag:", true);
            tagLabel.Location = new Point(24, 126);
            Controls.Add(tagLabel);

            tagBox = new TextBox
            {
                Text = String.IsNullOrEmpty(tag) ? Projects.SuggestTag(name) : tag,
                Location = new Point(24, 148),
                Size = new Size(160, 26),
                BorderStyle = BorderStyle.FixedSingle
            };
            Skin.Field(tagBox);
            Controls.Add(tagBox);

            var formatLabel = Skin.Label("How profiles are named:", true);
            formatLabel.Location = new Point(204, 126);
            Controls.Add(formatLabel);

            formatBox = new ComboBox
            {
                Location = new Point(204, 148),
                Size = new Size(240, 26),
                DropDownStyle = ComboBoxStyle.DropDownList,
                FlatStyle = FlatStyle.Flat
            };
            foreach (string key in Projects.Formats)
            {
                var choice = new FormatChoice { Key = key, Shown = Projects.FormatLabel(key) };
                formatBox.Items.Add(choice);
                if (key == format) formatBox.SelectedItem = choice;
            }
            if (formatBox.SelectedItem == null && formatBox.Items.Count > 0) formatBox.SelectedIndex = 0;
            Skin.Field(formatBox);
            Controls.Add(formatBox);

            var exampleTitle = Skin.Label("A profile called Admin would read:", true);
            exampleTitle.Location = new Point(24, 192);
            Controls.Add(exampleTitle);

            example = Skin.Label("", false);
            example.Font = Skin.Title(11f);
            example.ForeColor = Skin.Accent;
            example.Location = new Point(24, 214);
            Controls.Add(example);

            nameBox.TextChanged += delegate
            {
                if (!tagEdited) tagBox.Text = Projects.SuggestTag(nameBox.Text);
                Refresh2();
            };
            tagBox.TextChanged += delegate
            {
                if (tagBox.Focused) tagEdited = true;
                Refresh2();
            };
            formatBox.SelectedIndexChanged += delegate { Refresh2(); };
            Refresh2();

            Button ok = Skin.Button("Save", true);
            ok.Location = new Point(330, 262); ok.Size = new Size(114, 32);
            ok.Click += delegate
            {
                if (ProjectName.Length == 0)
                {
                    MessageBox.Show(this, "Give the section a name first.", "Name needed",
                        MessageBoxButtons.OK, MessageBoxIcon.Information);
                    return;
                }
                if (Projects.NameTaken(ProjectName, editing))
                {
                    DialogResult answer = MessageBox.Show(this,
                        "A section called \"" + ProjectName + "\" already exists.\r\n\r\n" +
                        "Two sections with the same name are easy to mix up. Use this name anyway?",
                        "Name already used", MessageBoxButtons.YesNo, MessageBoxIcon.Warning);
                    if (answer != DialogResult.Yes) return;
                }
                DialogResult = DialogResult.OK;
            };
            Controls.Add(ok);

            Button cancel = Skin.Button("Cancel", false);
            cancel.Location = new Point(226, 262); cancel.Size = new Size(96, 32);
            cancel.Click += delegate { DialogResult = DialogResult.Cancel; };
            Controls.Add(cancel);

            AcceptButton = ok; CancelButton = cancel;
        }

        private void Refresh2()
        {
            example.Text = Projects.DisplayName(ShortTag, "Admin", Format);
            clash.Text = Projects.NameTaken(ProjectName, editing)
                ? "A section with this name already exists." : "";
        }
    }

    // Puts ticked profiles into a section: an existing one, or a new one.
    internal sealed class ChooseSectionDialog : Form
    {
        private readonly ComboBox sections;
        private readonly RadioButton existingChoice, newChoice;

        public bool WantsNew { get { return newChoice.Checked; } }
        public Project Chosen { get { return sections.SelectedItem as Project; } }

        public ChooseSectionDialog(int profileCount, List<Project> open)
        {
            Text = "Put profiles in a section";
            FormBorderStyle = FormBorderStyle.FixedDialog;
            MaximizeBox = false; MinimizeBox = false;
            StartPosition = FormStartPosition.CenterParent;
            ClientSize = new Size(460, 240);
            BackColor = Skin.Card;
            Font = new Font("Segoe UI", 9.75f);

            var heading = Skin.Label(profileCount == 1
                ? "Where should this profile go?"
                : "Where should these " + profileCount + " profiles go?", false);
            heading.Font = Skin.Title(12f);
            heading.Location = new Point(22, 18);
            Controls.Add(heading);

            existingChoice = new RadioButton
            {
                Text = "Add to a section you already have",
                Location = new Point(24, 58),
                Size = new Size(400, 24),
                Checked = open.Count > 0,
                Enabled = open.Count > 0
            };
            Controls.Add(existingChoice);

            sections = new ComboBox
            {
                Location = new Point(46, 86),
                Size = new Size(380, 26),
                DropDownStyle = ComboBoxStyle.DropDownList,
                FlatStyle = FlatStyle.Flat,
                Enabled = open.Count > 0
            };
            foreach (Project project in open) sections.Items.Add(project);
            if (sections.Items.Count > 0) sections.SelectedIndex = 0;
            Skin.Field(sections);
            Controls.Add(sections);

            newChoice = new RadioButton
            {
                Text = "Make a new section",
                Location = new Point(24, 124),
                Size = new Size(400, 24),
                Checked = open.Count == 0
            };
            Controls.Add(newChoice);

            EventHandler toggle = delegate { sections.Enabled = existingChoice.Checked; };
            existingChoice.CheckedChanged += toggle;
            newChoice.CheckedChanged += toggle;

            Button ok = Skin.Button("Continue", true);
            ok.Location = new Point(322, 186); ok.Size = new Size(114, 32);
            ok.Click += delegate
            {
                if (existingChoice.Checked && Chosen == null)
                {
                    MessageBox.Show(this, "Pick a section first.", "No section chosen",
                        MessageBoxButtons.OK, MessageBoxIcon.Information);
                    return;
                }
                DialogResult = DialogResult.OK;
            };
            Controls.Add(ok);

            Button cancel = Skin.Button("Cancel", false);
            cancel.Location = new Point(218, 186); cancel.Size = new Size(96, 32);
            cancel.Click += delegate { DialogResult = DialogResult.Cancel; };
            Controls.Add(cancel);

            AcceptButton = ok; CancelButton = cancel;
        }
    }

    // Ticks items from a list, with Select all. Used for reopening a parked
    // section and for opening the profiles of an open one.
    internal sealed class PickListDialog : Form
    {
        private readonly CheckedListBox list;

        public List<int> Chosen
        {
            get
            {
                var picked = new List<int>();
                for (int i = 0; i < list.Items.Count; i++) if (list.GetItemChecked(i)) picked.Add(i);
                return picked;
            }
        }

        public PickListDialog(string title, string heading, string hint, List<string> labels, string okText)
        {
            Text = title;
            FormBorderStyle = FormBorderStyle.FixedDialog;
            MaximizeBox = false; MinimizeBox = false;
            StartPosition = FormStartPosition.CenterParent;
            ClientSize = new Size(460, 400);
            BackColor = Skin.Card;
            Font = new Font("Segoe UI", 9.75f);

            var title2 = Skin.Label(heading, false);
            title2.Font = Skin.Title(12f);
            title2.Location = new Point(22, 18);
            Controls.Add(title2);

            var note = Skin.Label(hint, true);
            note.Location = new Point(24, 44);
            Controls.Add(note);

            list = new CheckedListBox
            {
                Location = new Point(24, 72),
                Size = new Size(412, 250),
                BorderStyle = BorderStyle.FixedSingle,
                CheckOnClick = true,
                IntegralHeight = false
            };
            foreach (string label in labels) list.Items.Add(label, true);
            Skin.Field(list);
            Controls.Add(list);

            Button all = Skin.Button("Select all", false);
            all.Location = new Point(24, 332); all.Size = new Size(104, 30);
            all.Click += delegate { for (int i = 0; i < list.Items.Count; i++) list.SetItemChecked(i, true); };
            Controls.Add(all);

            Button none = Skin.Button("Select none", false);
            none.Location = new Point(134, 332); none.Size = new Size(110, 30);
            none.Click += delegate { for (int i = 0; i < list.Items.Count; i++) list.SetItemChecked(i, false); };
            Controls.Add(none);

            Button ok = Skin.Button(okText, true);
            ok.Location = new Point(316, 332); ok.Size = new Size(120, 30);
            ok.Click += delegate { DialogResult = DialogResult.OK; };
            Controls.Add(ok);

            Button cancel = Skin.Button("Cancel", false);
            cancel.Location = new Point(248, 332); cancel.Size = new Size(62, 30);
            cancel.Click += delegate { DialogResult = DialogResult.Cancel; };
            Controls.Add(cancel);

            AcceptButton = ok; CancelButton = cancel;
        }
    }

    // The guard on the one action that cannot be undone: the name has to be
    // typed out, which no amount of clicking through boxes can do by accident.
    internal sealed class TypeNameDialog : Form
    {
        private readonly TextBox entry;
        private readonly Button ok;

        public TypeNameDialog(string profileName, string sizeText)
        {
            Text = "Permanently delete";
            FormBorderStyle = FormBorderStyle.FixedDialog;
            MaximizeBox = false; MinimizeBox = false;
            StartPosition = FormStartPosition.CenterParent;
            ClientSize = new Size(470, 248);
            BackColor = Skin.Card;
            Font = new Font("Segoe UI", 9.75f);

            var heading = Skin.Label("This cannot be undone", false);
            heading.Font = Skin.Title(12f);
            heading.ForeColor = Skin.Danger;
            heading.Location = new Point(22, 18);
            Controls.Add(heading);

            var body = new Label
            {
                Text = "\"" + profileName + "\" and everything in it - " + sizeText + " of tabs, cookies, " +
                       "logins, bookmarks and history - will be erased from this computer.\r\n\r\n" +
                       "There is no copy anywhere else. Nothing can bring it back.",
                Location = new Point(24, 48),
                Size = new Size(420, 76),
                ForeColor = Skin.Ink
            };
            Controls.Add(body);

            var ask = Skin.Label("Type the profile's name to confirm:", true);
            ask.Location = new Point(24, 132);
            Controls.Add(ask);

            entry = new TextBox
            {
                Location = new Point(24, 156),
                Size = new Size(420, 26),
                BorderStyle = BorderStyle.FixedSingle
            };
            entry.TextChanged += delegate
            {
                ok.Enabled = String.Equals(entry.Text.Trim(), profileName, StringComparison.CurrentCulture);
                ok.BackColor = ok.Enabled ? Skin.Danger : Color.FromArgb(229, 231, 235);
                ok.ForeColor = ok.Enabled ? Skin.OnAccent : Skin.Dim;
            };
            Skin.Field(entry);
            Controls.Add(entry);

            ok = Skin.Button("Delete forever", true);
            ok.Location = new Point(312, 196); ok.Size = new Size(132, 32);
            ok.Enabled = false;
            ok.BackColor = Color.FromArgb(229, 231, 235);
            ok.ForeColor = Skin.Muted;
            ok.Click += delegate { DialogResult = DialogResult.OK; };
            Controls.Add(ok);

            Button cancel = Skin.Button("Keep it", false);
            cancel.Location = new Point(216, 196); cancel.Size = new Size(88, 32);
            cancel.Click += delegate { DialogResult = DialogResult.Cancel; };
            Controls.Add(cancel);

            CancelButton = cancel;
        }
    }
}
