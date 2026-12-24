using System;
using System.Drawing;
using System.Windows.Forms;

namespace ChromeProfileStudio
{
    // The X hides the window at once, and a maximized window behind it has its
    // own X in the very same corner, so the second half of a double click
    // closed that window too. For a moment after the X, this small, all but
    // invisible window stays under the mouse and takes any further click.
    internal sealed class ClickShield : Form
    {
        private readonly Timer life = new Timer();

        private ClickShield(Point around)
        {
            FormBorderStyle = FormBorderStyle.None;
            ShowInTaskbar = false;
            StartPosition = FormStartPosition.Manual;
            AutoScaleMode = AutoScaleMode.None;
            Opacity = 0.01;   // at 0 Windows lets clicks through
            Size half = SystemInformation.CaptionButtonSize;
            Bounds = new Rectangle(around.X - half.Width, around.Y - half.Height, half.Width * 2, half.Height * 2);
            life.Interval = SystemInformation.DoubleClickTime + 250;
            life.Tick += delegate { Close(); };
            // Someone still clicking gets the same time again.
            MouseDown += delegate { life.Stop(); life.Start(); };
        }

        // Call just before hiding a window whose X was clicked. Closed any
        // other way (Alt+F4, the taskbar), the mouse is elsewhere: no shield.
        public static void Cover(Form closing)
        {
            Point mouse = Cursor.Position;
            Rectangle title = closing.Bounds;
            title.Height = SystemInformation.CaptionHeight * 2;
            if (!title.Contains(mouse)) return;
            var shield = new ClickShield(mouse);
            shield.Show();
            shield.life.Start();
        }

        protected override bool ShowWithoutActivation { get { return true; } }

        protected override CreateParams CreateParams
        {
            get
            {
                CreateParams made = base.CreateParams;
                made.ExStyle |= 0x08000000 | 0x00000080 | 0x00000008; // no-activate, tool window, topmost
                return made;
            }
        }

        protected override void WndProc(ref Message m)
        {
            const int WM_MOUSEACTIVATE = 0x0021, MA_NOACTIVATE = 3;
            if (m.Msg == WM_MOUSEACTIVATE) { m.Result = (IntPtr)MA_NOACTIVATE; return; }
            base.WndProc(ref m);
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing) life.Dispose();
            base.Dispose(disposing);
        }
    }
}
