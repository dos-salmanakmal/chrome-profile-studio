using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;
using Accessibility;
using System.Windows.Forms;

namespace ChromeProfileStudio
{
    // Chrome's extension prompt has no command line, so the button is found in
    // Chrome's accessibility tree and clicked.
    //
    // Profiles now share a single Chrome process, so every Chrome window is
    // searched rather than one profile's own process.
    internal static class ChromeButtons
    {
        private const uint ObjIdClient = 0xFFFFFFFC;
        private const int RoleSystemPushButton = 0x2B;
        private const int StateUnavailable = 0x00000001;
        private const int StateInvisible = 0x00008000;
        private const int StateOffscreen = 0x00010000;
        private delegate bool EnumWindowCallback(IntPtr hwnd, IntPtr lParam);

        [DllImport("oleacc.dll", PreserveSig = true)]
        private static extern int AccessibleObjectFromWindow(IntPtr hwnd, uint objectId, ref Guid interfaceId,
            [MarshalAs(UnmanagedType.Interface)] out IAccessible accessible);

        [DllImport("user32.dll")]
        private static extern bool EnumWindows(EnumWindowCallback callback, IntPtr lParam);

        [DllImport("user32.dll")]
        private static extern bool EnumChildWindows(IntPtr parent, EnumWindowCallback callback, IntPtr lParam);

        [DllImport("user32.dll")]
        private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint processId);

        [DllImport("user32.dll")]
        private static extern IntPtr GetAncestor(IntPtr hwnd, uint which);

        [DllImport("user32.dll")]
        private static extern bool ShowWindow(IntPtr hwnd, int command);

        [DllImport("user32.dll")]
        private static extern bool SetForegroundWindow(IntPtr hwnd);

        public static bool WaitAndClick(string buttonName, DateTime deadline) { return WaitAndClick(buttonName, deadline, null); }

        // With an appId only that profile's own windows are searched, so a
        // button is never pressed in a window somebody else is using.
        public static bool WaitAndClick(string buttonName, DateTime deadline, string appId)
        {
            while (DateTime.UtcNow < deadline)
            {
                Application.DoEvents();
                if (TryClick(buttonName, appId)) return true;
                Thread.Sleep(300);
            }
            return false;
        }

        private static bool TryClick(string buttonName, string appId)
        {
            const uint rootOwner = 3;
            System.Collections.Generic.List<IntPtr> own = appId == null ? null : Taskbar.WindowsWithAppId(appId);
            var windows = new System.Collections.Generic.List<IntPtr>();
            var chromeIds = new System.Collections.Generic.HashSet<uint>();
            foreach (Process chrome in Process.GetProcessesByName("chrome"))
            {
                try { chromeIds.Add((uint)chrome.Id); } catch { }
            }
            if (chromeIds.Count == 0) return false;

            EnumWindows(delegate(IntPtr hwnd, IntPtr ignored)
            {
                uint processId;
                GetWindowThreadProcessId(hwnd, out processId);
                if (chromeIds.Contains(processId) && (own == null || own.Contains(hwnd) || own.Contains(GetAncestor(hwnd, rootOwner))))
                {
                    windows.Add(hwnd);
                    EnumChildWindows(hwnd, delegate(IntPtr child, IntPtr childIgnored)
                    { windows.Add(child); return true; }, IntPtr.Zero);
                }
                return true;
            }, IntPtr.Zero);

            Guid interfaceId = new Guid("618736E0-3C3D-11CF-810C-00AA00389B71");
            foreach (IntPtr hwnd in windows)
            {
                IAccessible accessible = null;
                IAccessible buttonOwner = null;
                try
                {
                    if (AccessibleObjectFromWindow(hwnd, ObjIdClient, ref interfaceId, out accessible) < 0 || accessible == null) continue;
                    int remaining = 2500;
                    object childId;
                    if (FindNamedButton(accessible, buttonName, 0, ref remaining, out buttonOwner, out childId))
                    {
                        ShowWindow(hwnd, 9);
                        SetForegroundWindow(hwnd);
                        buttonOwner.accDoDefaultAction(childId);
                        return true;
                    }
                }
                catch { }
                finally
                {
                    if (buttonOwner != null && !Object.ReferenceEquals(buttonOwner, accessible) && Marshal.IsComObject(buttonOwner))
                        try { Marshal.ReleaseComObject(buttonOwner); } catch { }
                    if (accessible != null && Marshal.IsComObject(accessible))
                        try { Marshal.ReleaseComObject(accessible); } catch { }
                }
            }
            return false;
        }

private static bool FindNamedButton(IAccessible node, string buttonName, int depth, ref int remaining,
            out IAccessible buttonOwner, out object buttonChildId)
        {
            buttonOwner = null; buttonChildId = null;
            if (node == null || depth > 18 || remaining <= 0) return false;
            int count;
            try { count = Math.Min(node.accChildCount, remaining); }
            catch { return false; }
            for (int i = 1; i <= count; i++)
            {
                if (remaining <= 0) break;
                remaining--;
                object childId = i;
                try
                {
                    string name = node.get_accName(childId);
                    int role = Convert.ToInt32(node.get_accRole(childId));
                    int state = 0;
                    try { state = Convert.ToInt32(node.get_accState(childId)); } catch { }
                    bool visible = (state & (StateUnavailable | StateInvisible | StateOffscreen)) == 0;
                    if (visible && role == RoleSystemPushButton && !String.IsNullOrEmpty(name) &&
                        name.IndexOf(buttonName, StringComparison.OrdinalIgnoreCase) >= 0)
                    {
                        buttonOwner = node; buttonChildId = childId; return true;
                    }
                    object childObject = node.get_accChild(childId);
                    IAccessible child = childObject as IAccessible;
                    if (child != null)
                    {
                        if (FindNamedButton(child, buttonName, depth + 1, ref remaining, out buttonOwner, out buttonChildId)) return true;
                        if (Marshal.IsComObject(child)) try { Marshal.ReleaseComObject(child); } catch { }
                    }
                }
                catch { }
            }
            buttonOwner = null; buttonChildId = null;
            return false;
        }
    }
}
