using System;
using System.IO;
using System.Net;
using System.Web.Script.Serialization;

namespace UdxDesktop
{
    internal sealed class Settings
    {
        public const string DefaultUrl = "http://192.168.66.1:6677/";
        public string Url { get; set; }
        public string Page { get; set; }
        public bool Pinned { get; set; }
        public double Width { get; set; }
        public double Height { get; set; }
        public double? X { get; set; }
        public double? Y { get; set; }

        public Settings()
        {
            Url = DefaultUrl;
            Page = "monitor";
            Width = 464;
            Height = 680;
        }

        public static bool IsPage(string page)
        {
            return page == "monitor" || page == "advanced" || page == "sms" || page == "traffic";
        }

        // Accept local management origins only. Never persist a login, token or query.
        public static Uri Parse(string input)
        {
            if (String.IsNullOrWhiteSpace(input)) return null;
            var raw = input.Trim();
            if (raw.IndexOfAny(new[] { '\\', '?', '#', '@', '\r', '\n', '\t', ' ' }) >= 0) return null;
            if (!raw.Contains("://")) raw = "http://" + raw;
            Uri uri;
            if (!Uri.TryCreate(raw, UriKind.Absolute, out uri) ||
                (uri.Scheme != Uri.UriSchemeHttp && uri.Scheme != Uri.UriSchemeHttps) ||
                uri.AbsolutePath != "/" || uri.Port < 1 || uri.UserInfo != "") return null;
            var host = uri.DnsSafeHost.ToLowerInvariant();
            if (host == "localhost" || host.EndsWith(".lan",StringComparison.Ordinal) ||
                host.EndsWith(".local",StringComparison.Ordinal) || host.EndsWith(".home.arpa",StringComparison.Ordinal)) return uri;
            IPAddress ip;
            if (!IPAddress.TryParse(host, out ip)) return null;
            if (ip.IsIPv4MappedToIPv6) ip = ip.MapToIPv4();
            byte[] b = ip.GetAddressBytes();
            if (IPAddress.IsLoopback(ip)) return uri;
            if (b.Length == 16) return ip.IsIPv6LinkLocal || (b[0] & 0xfe) == 0xfc ? uri : null;
            return b[0] == 10 || (b[0] == 172 && b[1] >= 16 && b[1] <= 31) ||
                (b[0] == 192 && b[1] == 168) || (b[0] == 169 && b[1] == 254) ? uri : null;
        }

        static string FilePath { get { return Path.Combine(Bootstrap.Home,"settings.json"); } }
        public static Settings Load()
        {
            try
            {
                if (File.Exists(FilePath) && new FileInfo(FilePath).Length < 16384)
                {
                    var cfg = new JavaScriptSerializer().Deserialize<Settings>(File.ReadAllText(FilePath));
                    var origin = Parse(cfg.Url);
                    if (origin != null)
                    {
                        cfg.Url = origin.AbsoluteUri;
                        if (!IsPage(cfg.Page)) cfg.Page = "monitor";
                        if (cfg.Width < 380 || cfg.Width > 8000 || double.IsNaN(cfg.Width)) cfg.Width = 464;
                        if (cfg.Height < 432 || cfg.Height > 8000 || double.IsNaN(cfg.Height)) cfg.Height = 680;
                        return cfg;
                    }
                }
            }
            catch (Exception) { /* A damaged preference file is recoverable. */ }
            return new Settings();
        }
        public bool Save()
        {
            try
            {
                var file = FilePath;
                File.WriteAllText(file + ".new", new JavaScriptSerializer().Serialize(this));
                if (File.Exists(file)) File.Replace(file + ".new", file, null);
                else File.Move(file + ".new",file);
                return true;
            }
            catch (Exception) { return false; }
        }
    }
}
