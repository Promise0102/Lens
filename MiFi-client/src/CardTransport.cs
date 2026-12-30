using System;
using System.IO;
using System.Net;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace UdxDesktop
{
    // A transient connection internal to WiFi.exe, never persisted or sent
    // through the card pipe. All paths are fixed and relative to this origin.
    internal sealed class CardTransport : IDisposable
    {
        internal sealed class Result
        {
            public bool Unauthorized=false;
            public string Info, Band, Inbox;
        }
        readonly Uri origin;
        readonly Preview preview;
        readonly CancellationTokenSource stop = new CancellationTokenSource();
        string session;
        internal bool Demo {get;private set;}
        internal CardTransport(string url,string proof,Preview source)
        {
            Demo = source.Active;
            preview=source;
            if (Demo) { origin=new Uri(Preview.Url);return; }
#if FIXTURE
            throw new InvalidOperationException("The simulation cannot use the network.");
#else
            origin=Settings.Parse(url);
            if (origin==null || String.IsNullOrWhiteSpace(proof) || proof.Length>4096 ||
                proof.IndexOfAny(new[]{'\r','\n','\0',' '})>=0)
                throw new InvalidOperationException("Invalid device session.");
            session=proof;
#endif
        }
        internal bool Matches(string url,string proof,bool demo)
        {
            return Demo==demo && (demo || (origin.AbsoluteUri==url &&
                String.Equals(session,proof,StringComparison.Ordinal)));
        }
        public void Dispose()
        {
            session=null;
            stop.Cancel();
            stop.Dispose();
        }
        internal async Task<Result> ReadAsync()
        {
            if(Demo) return new Result {Info=preview.Data("/api/info"),
                Band=preview.Data("/api/current_band"),Inbox=preview.Data("/api/sms")};
            var data=new Result();
#if !FIXTURE
            using (var timeout=CancellationTokenSource.CreateLinkedTokenSource(stop.Token)) {
                timeout.CancelAfter(7000);
                var info=GetAsync("/api/info",65536,data,timeout);
                var radio=GetAsync("/api/current_band",65536,data,timeout);
                var inbox=GetAsync("/api/sms",2*1024*1024,data,timeout);
                await Task.WhenAll(info,radio,inbox).ConfigureAwait(false);
                if(!data.Unauthorized && !stop.IsCancellationRequested) {
                    data.Info=info.Result;data.Band=radio.Result;data.Inbox=inbox.Result;
                }
            }
#else
            await Task.Yield();
#endif
            return data;
        }
#if !FIXTURE
        async Task<string> GetAsync(string path,int limit,Result output,CancellationTokenSource timeout)
        {
            try {
                var token=timeout.Token;
                if(token.IsCancellationRequested || session==null)return null;
                var request=(HttpWebRequest)WebRequest.Create(new Uri(origin,path));
                request.Method="GET";
                request.Proxy=null;
                request.UseDefaultCredentials=false;
                request.AllowAutoRedirect=false;
                request.KeepAlive=false;
                request.AutomaticDecompression=DecompressionMethods.Deflate|DecompressionMethods.GZip;
                request.Headers[HttpRequestHeader.CacheControl]="no-store";
                request.Headers[HttpRequestHeader.Authorization]="Bearer "+session;
                using(token.Register(request.Abort))
                using(var response=(HttpWebResponse)await request.GetResponseAsync().ConfigureAwait(false)) {
                    if(response.StatusCode!=HttpStatusCode.OK || response.ContentLength>limit)return null;
                    using(var raw=response.GetResponseStream())
                    using(var reader=new StreamReader(raw,Encoding.UTF8,true,4096)) {
                        var text=new StringBuilder(1024);
                        var block=new char[2048];
                        int count;
                        while((count=await reader.ReadAsync(block,0,block.Length).ConfigureAwait(false))!=0) {
                            if(text.Length+count>limit || token.IsCancellationRequested)return null;
                            text.Append(block,0,count);
                        }
                        return text.ToString();
                    }
                }
            } catch(WebException ex) {
                using(var reply=ex.Response as HttpWebResponse) {
                    if(reply!=null && (reply.StatusCode==HttpStatusCode.Unauthorized ||
                         reply.StatusCode==HttpStatusCode.Forbidden)) {
                        output.Unauthorized=true;
                        timeout.Cancel();
                    }
                }
            } catch(Exception) { }
            return null;
        }
#endif
    }
}
