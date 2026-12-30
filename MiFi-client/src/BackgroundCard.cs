using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Threading;
using Microsoft.Web.WebView2.Core;

namespace UdxDesktop
{
    // The desktop card needs no WPF Window or rendering thread. Use a short
    // lived, invisible controller with the same profile and router origin
    // as the manager. A user opening the manager takes over the same pipe,
    // current device session and in-memory SMS baseline.
    internal sealed class BackgroundCard
    {
        internal readonly CardLink Link = new CardLink();
        internal readonly CardValues Values = new CardValues();
        internal readonly Preview Preview = new Preview();
        internal readonly Stopwatch Age = new Stopwatch();
        internal CardTransport Transport;
        internal string Origin;
        readonly DispatcherFrame frame = new DispatcherFrame();
        readonly DispatcherTimer clock = new DispatcherTimer { Interval=TimeSpan.FromSeconds(2) };
        readonly JavaScriptSerializer json = new JavaScriptSerializer {MaxJsonLength=16384,RecursionLimit=8};
        CoreWebView2Controller controller;
        IntPtr parent;
        int attempts, action = -1;
        bool busy, connected, probing, done, needsLogin, querying, hasSample;
        int probeVersion;
        long retryAt;
        readonly Stopwatch elapsed = Stopwatch.StartNew();

        [DllImport("user32.dll", CharSet=CharSet.Unicode,SetLastError=true)]
        static extern IntPtr CreateWindowExW(int ex,string cls,string name,int style,int x,int y,int w,int h,
            IntPtr owner,IntPtr menu,IntPtr module,IntPtr arg);
        [DllImport("user32.dll")]
        static extern bool DestroyWindow(IntPtr hwnd);

        internal int Run(EventWaitHandle[] events, int widget)
        {
#if FIXTURE
            Preview.Active = true;
#endif
            Origin = Preview.Active ? Preview.Url : Settings.Load().Url;
            var dispatcher = Dispatcher.CurrentDispatcher;
            var previous = SynchronizationContext.Current;
            SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext(dispatcher));
            var listeners = new RegisteredWaitHandle[events.Length];
            try {
                for(int i=0;i<events.Length;i++) {
                    int index=i;
                    listeners[i]=ThreadPool.RegisterWaitForSingleObject(events[i],delegate {
                        if(!dispatcher.HasShutdownStarted)dispatcher.BeginInvoke(new Action(delegate {
                            if(done) { events[index].Set();return; }
                            if(index==widget){attempts=0;Tick(null,EventArgs.Empty);}
                            else {action=index;Finish();}
                        }));
                    },null,Timeout.Infinite,false);
                }
                clock.Tick+=Tick;
                clock.Start();
                dispatcher.BeginInvoke(new Action(delegate { Tick(null,EventArgs.Empty); }));
                Dispatcher.PushFrame(frame);
                return action;
            } finally {
                done=true;
                clock.Stop();
                clock.Tick-=Tick;
                foreach(var listener in listeners)if(listener!=null)listener.Unregister(null);
                CloseProbe();
                SynchronizationContext.SetSynchronizationContext(previous);
                if(action<0) {
                    Link.Dispose(); Values.Clear();
                    if(Transport!=null)Transport.Dispose();
                }
            }
        }
        void Finish() {
            if(action>=0 && busy)return;
            done=true;
            frame.Continue=false;
        }
        void CloseProbe() {
            var old=controller;
            controller=null;
            if(old!=null)try{old.Close();}catch(Exception){}
            if(parent!=IntPtr.Zero){DestroyWindow(parent);parent=IntPtr.Zero;}
        }
        bool SameOrigin(string target) {
            Uri uri;
            return Uri.TryCreate(target,UriKind.Absolute,out uri) && uri.UserInfo.Length==0 &&
                String.Equals(uri.GetLeftPart(UriPartial.Authority),new Uri(Origin).GetLeftPart(UriPartial.Authority),
                              StringComparison.OrdinalIgnoreCase);
        }
        // The hidden controller only loads the sign-in state and the default
        // monitoring view. Router configuration actions belong to the explicit
        // management window. Some firmware exposes writes even via GET.
        bool ProbeRequest(string method,string url) {
            if((method!="GET" && method!="HEAD") || !SameOrigin(url))return false;
            var path=new Uri(url).AbsolutePath.TrimEnd('/');
            if(path.IndexOf('%')>=0)return false;
            if(!path.StartsWith("/api/",StringComparison.OrdinalIgnoreCase))return true;
            switch(path) {
            case "/api/auth/status":case "/api/security/status":case "/api/info":
            case "/api/current_band":case "/api/data":case "/api/roaming":
            case "/api/get/Total":case "/api/get/set":return true;
            default:return false;
            }
        }
        async Task<string> SessionAsync(int version)
        {
            var env=await CoreWebView2Environment.CreateAsync(null,Path.Combine(Bootstrap.Home,"Browser"),
                new CoreWebView2EnvironmentOptions("--no-proxy-server"));
            if(done || !probing || version!=probeVersion)return null;
            parent=CreateWindowExW(0x08000080,"STATIC","",unchecked((int)0x80000000),0,0,1,1,
                IntPtr.Zero,IntPtr.Zero,IntPtr.Zero,IntPtr.Zero);
            if(parent==IntPtr.Zero)return null;
            var owner=parent;
            var created=await env.CreateCoreWebView2ControllerAsync(owner);
            if(done || !probing || version!=probeVersion || owner!=parent){created.Close();return null;}
            controller=created;
            created.IsVisible=false;
            var core=created.CoreWebView2;
            core.Settings.AreHostObjectsAllowed=false;
            core.Settings.AreDefaultScriptDialogsEnabled=false;
            core.Settings.IsGeneralAutofillEnabled=false;
            core.Settings.IsPasswordAutosaveEnabled=false;
            core.Settings.IsWebMessageEnabled=false;
            core.Settings.AreDevToolsEnabled=false;
            core.Settings.IsBuiltInErrorPageEnabled=false;
            core.BasicAuthenticationRequested+=delegate(object sender, CoreWebView2BasicAuthenticationRequestedEventArgs e){e.Cancel=true;};
            core.NewWindowRequested+=delegate(object sender, CoreWebView2NewWindowRequestedEventArgs e){e.Handled=true;};
            core.PermissionRequested+=delegate(object sender, CoreWebView2PermissionRequestedEventArgs e){e.State=CoreWebView2PermissionState.Deny;};
            core.DownloadStarting+=delegate(object sender, CoreWebView2DownloadStartingEventArgs e){e.Cancel=true;};
            Preview.Attach(core);
            core.WebResourceRequested+=delegate(object sender, CoreWebView2WebResourceRequestedEventArgs e){
                if(Preview.Active)return;
                string url=e.Request.Uri;
                if(!ProbeRequest(e.Request.Method,url))
                    e.Response=env.CreateWebResourceResponse(null,403,"Forbidden","Cache-Control: no-store\r\n");
            };
            var ready=new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
            core.NavigationStarting+=delegate(object sender, CoreWebView2NavigationStartingEventArgs e){
                if(!SameOrigin(e.Uri))e.Cancel=true;
            };
            core.NavigationCompleted+=delegate(object sender, CoreWebView2NavigationCompletedEventArgs e){
                ready.TrySetResult(e.IsSuccess && e.HttpStatusCode<400);
            };
            core.Navigate(Origin);
            if(!await ready.Task)return null;
            string probe=Bootstrap.Text("snapshot.js")+"("+json.Serialize(new Uri(Origin).GetLeftPart(UriPartial.Authority))+")";
            while(!done && controller==created && SameOrigin(core.Source)) {
                var proof=await core.ExecuteScriptAsync(probe);
                if(done || controller!=created || !SameOrigin(core.Source))return null;
                if(proof!=null && proof!="null")return json.Deserialize<string>(proof);
                await Task.Delay(220);
            }
            return null;
        }

        static void ObserveFailure(Task operation) {
            operation.ContinueWith(t=>GC.KeepAlive(t.Exception),TaskContinuationOptions.OnlyOnFaulted);
        }

#if !FIXTURE
        // After an offline start do not repeatedly recreate the WebView while
        // the device remains unavailable. Never send a login or follow redirects.
        async Task<bool> Reachable() {
            var request=(System.Net.HttpWebRequest)System.Net.WebRequest.Create(Origin);
            request.Proxy=null;
            request.AllowAutoRedirect=false;
            request.KeepAlive=false;
            request.UseDefaultCredentials=false;
            using(var timeout=new CancellationTokenSource(4200))
            using(timeout.Token.Register(request.Abort))
            using(var response=(System.Net.HttpWebResponse)await request.GetResponseAsync())
                return (int)response.StatusCode>=200 && (int)response.StatusCode<300;
        }
#endif
        async void Probe()
        {
            probing=true;
            retryAt=elapsed.ElapsedMilliseconds+25000;
            try {
                int version=++probeVersion;
#if !FIXTURE
                if(version>1 && (!await Reachable() || done))return;
#endif
                var work=SessionAsync(version);
                if(await Task.WhenAny(work,Task.Delay(12000))!=work) {
                    ObserveFailure(work);
                    return;
                }
                var proof=await work;
                if(done || proof==null)return;
                if(proof.Length==0){needsLogin=true;return;}
                Transport=new CardTransport(Origin,proof,Preview);
                Refresh();
            } catch(Exception) { }
            finally {probing=false;CloseProbe();}
        }

        async void Refresh()
        {
            querying=true;
            Age.Restart();
            var current=Transport;
            try {
                var reply=await current.ReadAsync();
                if(done || current!=Transport)return;
                if(reply.Unauthorized){
                    needsLogin=true;Transport=null;current.Dispose();Values.Clear();return;
                }
                await Task.Run(()=>Values.Update(reply.Info,reply.Band,reply.Inbox));
                hasSample=true;
            } catch(Exception) { if(!done)Values.Update(null,null,null); }
            finally { querying=false; }
        }

        async void Tick(object sender,EventArgs e)
        {
            if(busy || done)return;
            busy=true;
            try {
                if(!connected)connected=await Task.Run(()=>Link.Connect());
                if(!connected){if(++attempts>=3)Finish();return;}
                if(Transport==null && !needsLogin && !probing && elapsed.ElapsedMilliseconds>=retryAt)Probe();
                if(Transport!=null && !querying && Age.ElapsedMilliseconds>=15000)Refresh();
                var packet=Transport!=null && hasSample ? Values.Packet(Preview.Active) :
                    ShellPacket(needsLogin?"login":probing||querying?"loading":"offline",Preview.Active);
                connected=await Task.Run(()=>Link.Send(packet));
                if(!connected){if(++attempts>=3)Finish();return;}
                attempts=0;
#if FIXTURE
                File.AppendAllText(Path.Combine(Bootstrap.Home,"link.txt"),"sent true WPF=false browser="+(controller!=null)+"\n");
                if(!probing && packet.Contains("\"status\":\"ok\"") &&
                   Array.IndexOf(Environment.GetCommandLineArgs(),"--exercise-window")>=0)action=(int)Bootstrap.ActionId.Widget;
#endif
            } catch(Exception) { if(++attempts>=3)Finish(); }
            finally { busy=false;if(action>=0)Finish(); }
        }

        static string ShellPacket(string state,bool demo) {
            return "{\"status\":\""+state+"\",\"demo\":"+(demo?"true":"false")+
                ",\"network\":\"\",\"band\":\"\",\"temp\":\"\",\"messages\":[]}";
        }
    }
}

