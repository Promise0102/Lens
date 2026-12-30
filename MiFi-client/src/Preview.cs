using System;
using System.IO;
using System.IO.Compression;
using System.Text;
using Microsoft.Web.WebView2.Core;

namespace UdxDesktop
{
    // A reserved origin, never resolved by DNS. No local listener, no device requests.
    internal sealed class Preview
    {
        internal const string Url = "https://udx710-preview.invalid/";
        internal bool Active;
#if FIXTURE
        int simulatedInboxReads;
#endif
        // Open just the requested entry. Never deserialize the whole site's JS
        // and CSS as UTF-16 JSON strings for a 100-byte status response.
        static byte[] ReadPart(string path)
        {
            using(var stream=typeof(Preview).Assembly.GetManifestResourceStream("preview-assets.zip"))
            using(var zip=new ZipArchive(stream,ZipArchiveMode.Read))
            {
                var part=zip.GetEntry(path=="/"?"index.html":path.TrimStart('/'));
                if (part==null || part.Length>5000000)return null;
                var bytes=new byte[(int)part.Length];
                using(var raw=part.Open()) {
                    int pos=0;
                    while(pos<bytes.Length){
                        int n=raw.Read(bytes,pos,bytes.Length-pos);
                        if(n<=0)return null;
                        pos+=n;
                    }
                }
                return bytes;
            }
        }
        internal string Data(string path)
        {
            if(!Active || !path.StartsWith("/api/",StringComparison.Ordinal))return null;
            var bytes=ReadPart(path);
            if(bytes==null)return null;
            var value=Encoding.UTF8.GetString(bytes);
#if FIXTURE
            if(path=="/api/sms" && ++simulatedInboxReads>=2)
                return "[{\"id\":97,\"timestamp\":1989999999,\"sender\":\"测试助手\",\"content\":\"仅用于模拟新短信到达\"}," + value.Substring(1);
#endif
            return value;
        }
        internal void Attach(CoreWebView2 core)
        {
            try {
                core.AddWebResourceRequestedFilter("*", CoreWebView2WebResourceContext.All,
                    CoreWebView2WebResourceRequestSourceKinds.All);
            } catch (NotImplementedException) {
                core.AddWebResourceRequestedFilter("*", CoreWebView2WebResourceContext.All);
            }
            core.WebResourceRequested += Handle;
            core.DownloadStarting += delegate(object _, CoreWebView2DownloadStartingEventArgs e) {
                if (Active) e.Cancel = true;
            };
        }
        void Handle(object sender, CoreWebView2WebResourceRequestedEventArgs e)
        {
            Uri uri;
            bool local = Uri.TryCreate(e.Request.Uri, UriKind.Absolute, out uri) &&
                uri.GetLeftPart(UriPartial.Authority) + "/" == Url;
            if (!Active && !local) return;
            byte[] bytes=null;
            string body=null, type = "application/json";
            int code;
            if (!Active || !local || (e.Request.Method != "GET" && e.Request.Method != "HEAD"))
            {
                code = 403; body = "{\"error\":\"离线体验只提供模拟数据，操作不会生效。\"}";
            }
            else
            {
                string path = uri.AbsolutePath;
                if(path.StartsWith("/api/",StringComparison.Ordinal))body=Data(path);
                else bytes=ReadPart(path);
                if (body==null && bytes==null)
                {
                    code = 404; body = "{\"error\":\"此功能需连接真实设备。\"}";
                }
                else
                {
                    code = 200;
                    if (path == "/") type = "text/html";
                    else if (path.EndsWith(".css")) type = "text/css";
                    else if (path.EndsWith(".js")) type = "text/javascript";
                }
            }
            var headers = "Content-Type: " + type + "; charset=utf-8\r\nCache-Control: no-store\r\n" +
                "Content-Security-Policy: default-src 'none'; connect-src 'self'; script-src 'self' 'unsafe-inline' 'unsafe-eval'; " +
                "style-src 'self' 'unsafe-inline'; img-src 'self' data:; form-action 'none'; base-uri 'none'; frame-src 'none'\r\n";
            var content = new MemoryStream(bytes??Encoding.UTF8.GetBytes(body),false);
            e.Response = ((CoreWebView2)sender).Environment.CreateWebResourceResponse(content,code,
                code == 200 ? "OK" : code == 403 ? "Forbidden" : "Not Found",headers);
        }
    }
}
