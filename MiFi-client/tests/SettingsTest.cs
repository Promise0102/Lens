using System;
using System.IO;

namespace UdxDesktop
{
    // Keep the regression test completely outside the installed user's profile.
    internal static class Bootstrap
    {
        internal static readonly string Home = Path.Combine(Path.GetTempPath(), "MiFi-test-" + Guid.NewGuid().ToString("N"));
        static int assertions = 0;
        static void Assert(bool ok, string name)
        {
            if (!ok) throw new Exception("Failed: " + name);
            ++assertions;
        }

        public static void Main()
        {
            Directory.CreateDirectory(Home);
            try
            {
                Assert(Settings.Load().Url == Settings.DefaultUrl, "first launch");
                foreach (var value in new [] {"192.168.66.1:6677", "http://192.168.66.1:6677/", " http://192.168.66.1:6677 "})
                    Assert(Settings.Parse(value).AbsoluteUri == Settings.DefaultUrl, value);
                foreach (var value in new [] {"https://router.lan/", "172.16.32.1", "10.0.0.1:80", "127.0.0.1:17677", "http://[fd00::1]/"})
                    Assert(Settings.Parse(value) != null, value);
                foreach (var value in new [] {"", "https://example.com/", "http://10.1.2.3@evil.test", "ftp://192.168.1.1",
                    "http://10.0.0.1/api/info", "file:///test", "192.168.1.1:0", "10.0.0.1/?test", "192.168.1.1/#anchor", "10.0.0.1:90000",
                    "172.15.0.1", "172.32.0.1", "javascript:alert(1)", "https://8.8.8.8", "http://192.168.1.1:6677\\foo"})
                    Assert(Settings.Parse(value) == null, "reject " + value);
                var cfg = new Settings { Url="http://10.0.0.1:6677/", Pinned=true, Page="sms", X=18.5, Y=-6 };
                Assert(cfg.Save(), "write");
                var read = Settings.Load();
                Assert(read.Url == cfg.Url && read.Pinned && read.Page == "sms" && read.X == 18.5 && read.Y == -6, "restore");
                read.Page = "bad'page"; Assert(read.Save(), "replace");
                Assert(Settings.Load().Page == "monitor", "bad page fallback");
                File.WriteAllText(Path.Combine(Home,"settings.json"), "{");
                Assert(Settings.Load().Url == Settings.DefaultUrl,"malformed JSON fallback");
            }
            finally
            {
                File.Delete(Path.Combine(Home, "settings.json"));
                File.Delete(Path.Combine(Home, "settings.json.new"));
                Directory.Delete(Home);
            }
            Console.WriteLine("Passed {0} URL, state and recovery checks.",assertions);
        }
    }
}
