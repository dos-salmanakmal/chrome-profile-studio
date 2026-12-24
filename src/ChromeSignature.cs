using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Net;
using System.Net.WebSockets;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using Microsoft.Win32;

namespace ChromeProfileStudio
{
    // ----------------------------------------------- the startup signature --
    // Chrome signs "Continue where you left off", and the signature is
    // different on every PC (measured 24 Dec 2026: one copied from another PC
    // is thrown away, together with the setting). On one PC it is the same for
    // every profile. So Chrome itself makes it: a hidden Chrome on an empty
    // throwaway folder turns the setting on in its own settings page, and the
    // signature it saves is kept for next time.
    internal static class StartupSignature
    {
        private const string Setting = "session.restore_on_startup";

        internal static string CacheFile = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "ChromeProfileStudio", "startup-signature.json");

        private static readonly object gate = new object();

        // This PC's signature, or null when Chrome could not be asked. Takes a
        // few seconds the first time and after a Chrome update.
        public static string Get(string chromeExe)
        {
            if (String.IsNullOrEmpty(chromeExe) || !File.Exists(chromeExe)) return null;
            lock (gate)
            {
                string madeFor = MadeFor(chromeExe);
                try
                {
                    var kept = Jsn.Read(CacheFile);
                    string known = Jsn.Str(kept, "signature");
                    if (!String.IsNullOrEmpty(known) && Jsn.Str(kept, "madeFor") == madeFor) return known;
                }
                catch { }

                string made = null;
                // Off the window's thread, so waiting for Chrome cannot deadlock it.
                try { made = Task.Run(() => AskChrome(chromeExe)).Result; } catch { }
                if (String.IsNullOrEmpty(made)) return null;
                try
                {
                    Directory.CreateDirectory(Path.GetDirectoryName(CacheFile));
                    var keep = new Dictionary<string, object>();
                    keep["madeFor"] = madeFor;
                    keep["signature"] = made;
                    Jsn.Write(CacheFile, keep);
                }
                catch { }
                return made;
            }
        }

        // The PC and Chrome version a kept signature belongs to.
        private static string MadeFor(string chromeExe)
        {
            string pc = "", version = "";
            try
            {
                using (RegistryKey machine = RegistryKey.OpenBaseKey(RegistryHive.LocalMachine,
                    Environment.Is64BitOperatingSystem ? RegistryView.Registry64 : RegistryView.Default))
                using (RegistryKey key = machine.OpenSubKey(@"SOFTWARE\Microsoft\Cryptography"))
                    if (key != null) pc = Convert.ToString(key.GetValue("MachineGuid"));
            }
            catch { }
            try { version = FileVersionInfo.GetVersionInfo(chromeExe).FileVersion; } catch { }
            return Environment.MachineName + "|" + pc + "|" + version;
        }

        private static string AskChrome(string chromeExe)
        {
            string root = Path.Combine(Path.GetTempPath(), "cps-signature-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(root);
            Process chrome = null;
            try
            {
                var psi = new ProcessStartInfo(chromeExe, "--headless=new --remote-debugging-port=0 --user-data-dir=\"" + root +
                    "\" --profile-directory=Default --no-first-run --no-default-browser-check about:blank");
                psi.UseShellExecute = false;
                chrome = Process.Start(psi);
                DateTime deadline = DateTime.UtcNow.AddSeconds(20);

                // Chrome writes the port it chose, then its own address.
                string[] door = null;
                while (door == null)
                {
                    if (DateTime.UtcNow > deadline || chrome.HasExited) return null;
                    try
                    {
                        string[] lines = File.ReadAllLines(Path.Combine(root, "DevToolsActivePort"));
                        if (lines.Length >= 2) door = lines;
                    }
                    catch (IOException) { }
                    if (door == null) Thread.Sleep(100);
                }

                string host = "127.0.0.1:" + door[0].Trim();
                var request = (HttpWebRequest)WebRequest.Create("http://" + host + "/json/new?chrome://settings/onStartup");
                request.Method = "PUT";
                request.ContentLength = 0;
                request.Proxy = null;
                request.Timeout = 10000;
                string page;
                using (WebResponse response = request.GetResponse())
                using (var reader = new StreamReader(response.GetResponseStream()))
                    page = Jsn.Str(Parse(reader.ReadToEnd()), "webSocketDebuggerUrl");

                // The page needs a moment before it can change settings.
                var ask = new Dictionary<string, object>();
                ask["expression"] = "window.chrome && chrome.settingsPrivate ? chrome.settingsPrivate.setPref('" + Setting + "', " +
                    SecurePrefs.RestoreLastSession + ") : false";
                ask["awaitPromise"] = true;
                ask["returnByValue"] = true;
                while (!SaidYes(Send(page, "Runtime.evaluate", ask)))
                {
                    if (DateTime.UtcNow > deadline) return null;
                    Thread.Sleep(150);
                }

                // Chrome saves its settings on the way out.
                try { Send("ws://" + host + door[1].Trim(), "Browser.close", new Dictionary<string, object>()); } catch { }
                if (!chrome.WaitForExit(10000)) return null;

                string folder = Path.Combine(root, "Default");
                if (!SecurePrefs.HasRestoreLastSession(folder)) return null;
                var saved = Jsn.Read(Path.Combine(folder, "Secure Preferences"));
                return Jsn.Str(Jsn.Path(saved, "protection", "macs", "session"), "restore_on_startup");
            }
            finally
            {
                if (chrome != null)
                {
                    try { if (!chrome.HasExited) { chrome.Kill(); chrome.WaitForExit(5000); } } catch { }
                    chrome.Dispose();
                }
                // Chrome's helpers let go of the folder a moment later.
                for (int attempt = 0; attempt < 20 && Directory.Exists(root); attempt++)
                {
                    try { Directory.Delete(root, true); }
                    catch { Thread.Sleep(150); }
                }
            }
        }

        private static Dictionary<string, object> Parse(string json)
        {
            return new JavaScriptSerializer().DeserializeObject(json) as Dictionary<string, object>;
        }

        private static bool SaidYes(string answer)
        {
            object value;
            return Jsn.Path(Parse(answer), "result", "result").TryGetValue("value", out value) && true.Equals(value);
        }

        private static string Send(string address, string method, Dictionary<string, object> parameters)
        {
            var message = new Dictionary<string, object>();
            message["id"] = 1;
            message["method"] = method;
            message["params"] = parameters;
            byte[] bytes = Encoding.UTF8.GetBytes(new JavaScriptSerializer().Serialize(message));
            using (var limit = new CancellationTokenSource(8000))
            using (var socket = new ClientWebSocket())
            {
                socket.Options.Proxy = null;
                socket.ConnectAsync(new Uri(address), limit.Token).Wait();
                socket.SendAsync(new ArraySegment<byte>(bytes), WebSocketMessageType.Text, true, limit.Token).Wait();
                using (var answer = new MemoryStream())
                {
                    var buffer = new byte[8192];
                    WebSocketReceiveResult part;
                    do
                    {
                        part = socket.ReceiveAsync(new ArraySegment<byte>(buffer), limit.Token).Result;
                        answer.Write(buffer, 0, part.Count);
                    }
                    while (!part.EndOfMessage);
                    return Encoding.UTF8.GetString(answer.ToArray());
                }
            }
        }
    }
}
