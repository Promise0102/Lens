using System;
using System.Diagnostics;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Threading;

namespace UdxDesktop
{
    // The verified sibling Lens receives bounded display fields only.
    // The session and all raw API replies stay in this client process.
    internal sealed partial class Shell
    {
        readonly DispatcherTimer cardClock = new DispatcherTimer();
        readonly DispatcherTimer inboxClock = new DispatcherTimer { Interval=TimeSpan.FromSeconds(3) };
        readonly CardLink cardLink = new CardLink();
        readonly string sessionProbe = Bootstrap.Text("snapshot.js");
        CardValues summary = new CardValues();
        readonly Stopwatch sampleAge = new Stopwatch();
        readonly Stopwatch probeAge = new Stopwatch();
        readonly JavaScriptSerializer wire = new JavaScriptSerializer { MaxJsonLength=16384, RecursionLimit=8 };
        CardTransport transport;
        bool idleCard, sampling, rejected;
        string summaryOrigin, lastMarks;
        int summaryGeneration;
        Task<bool> refresh;
        bool started, cardActive, cardOnly, exitRequested, systemEnding, cardBusy, checkingInbox;
        int connectionAttempts;
#if FIXTURE
        bool exercised;
        async void ExerciseWindow()
        {
            if(exercised || Array.IndexOf(Environment.GetCommandLineArgs(),"--exercise-window")<0)return;
            exercised=true;
            var log=System.IO.Path.Combine(Bootstrap.Home,"window-transition.txt");
            try {
                if(IsVisible||new System.Windows.Interop.WindowInteropHelper(this).Handle!=IntPtr.Zero)
                    throw new InvalidOperationException("Main HWND was created during background start.");
                if(!idleCard || browser!=null || hiddenSource!=null) throw new InvalidOperationException("Idle browser retained");
                OpenShortcut("sms");
                for(int i=0;i<100 && (view!=View.Online || active!="sms");++i)await Task.Delay(120);
                if(!IsVisible || browser==null || !host.Children.Contains(browser) || hiddenSource!=null || core==null)
                    throw new InvalidOperationException("Foreground initialization failed");
                var ready=await core.ExecuteScriptAsync("!!document.querySelector('#app main header h2') && document.querySelector('#app main header h2').textContent.trim()==='短信管理'");
                if(ready!="true")throw new InvalidOperationException("No SMS page after explicit open");
                Close();
                for(int i=0;i<80 && !idleCard;++i)await Task.Delay(120);
                if(IsVisible || !cardActive || closing || !idleCard || browser!=null)throw new InvalidOperationException("Card lifecycle failed");
                System.IO.File.WriteAllText(log,"PASS invisible startup / release browser / explicit open to SMS / close / release browser / card active");
            }
            catch(Exception error){System.IO.File.WriteAllText(log,error.ToString());}
        }
#endif

        async void TickInbox(object sender, EventArgs e)
        {
            if (closing || cardActive || checkingInbox || !IsVisible ||
                view!=View.Online || !documentReady || active!="sms" ||
                core==null || networkBanner) return;
            checkingInbox=true;
            try {
                // Keep the same baseline and 90 s highlight when the inbox is
                // opened on its own. No preview is sent to an inactive card.
                await ReadCardAsync();
            }
            catch(Exception) { /* A closing/reloading view needs no UI alert. */ }
            finally { checkingInbox=false; }
        }

        public void OpenDemo()
        {
            if (closing) return;
            Restore();
            if (!preview.Active || view==View.Retry) Connect(true);
        }

        public void AttachCard()
        {
            if (closing) return;
            connectionAttempts = 0;
            if (!cardClock.IsEnabled)
            {
                cardClock.Interval = TimeSpan.FromSeconds(2);
                cardClock.Tick -= TickCard;
                cardClock.Tick += TickCard;
                cardClock.Start();
            }
            if (!cardBusy) TickCard(null,EventArgs.Empty);
        }

        void LostReader()
        {
            cardActive = false;
            if (++connectionAttempts < 3) return;
            cardClock.Stop();
            ResetSummary();
            // Lume disabled its widget or exited. Do not leave an invisible
            // WebView running, or dismiss a window the user explicitly opened.
            if (cardOnly && !IsVisible && !closing)
            {
                exitRequested=true;
                Close();
            }
            else if (!IsVisible && !closing && view==View.Online) Stow();
        }

        static string EmptyPacket(string status, bool demo)
        {
            return "{\"status\":\""+status+"\",\"network\":\"\",\"band\":\"\",\"temp\":\"\",\"demo\":"+
                (demo?"true":"false")+",\"messages\":[]}";
        }

        void ResetSummary()
        {
            ++summaryGeneration;
            rejected=false;
            sampleAge.Reset();
            if(transport!=null)transport.Dispose();
            transport=null;
            refresh=null;
            summaryOrigin=null;
            summary.Clear();
            summary=new CardValues();
            lastMarks=null;
        }

        string WaitForDocument(bool demo)
        {
            if(!cardOnly || IsVisible)probeAge.Reset();
            else if(!probeAge.IsRunning)probeAge.Start();
            else if(probeAge.ElapsedMilliseconds>=12000) {
                Fail("未识别到设备管理页，请核对地址后重新连接。",false);
                return EmptyPacket("offline",demo);
            }
            return EmptyPacket("loading",demo);
        }

        void ReleaseIdleView()
        {
            if (IsVisible || !cardOnly || !cardActive || !documentReady || view!=View.Online) return;
            // Preserve the same in-memory feed and highlight baseline when
            // switching to the lightweight card. Do not drop a minimized editor.
            idleCard=true;
            documentReady=false;
            probeAge.Reset();
            Stop();
            DisposeBrowser();
        }

        async Task<bool> RefreshSummary(CardTransport session, int version)
        {
            var data=await session.ReadAsync();
            if (closing || session!=transport || version!=summaryGeneration) return false;
            if (data.Unauthorized) {
                ResetSummary();
                rejected=true;
                ReleaseIdleView();
                return false;
            }
            var currentValues=summary;
            await Task.Run(()=>currentValues.Update(data.Info,data.Band,data.Inbox));
            return !closing && session==transport && version==summaryGeneration;
        }

        async Task<string> ReadCardAsync()
        {
            bool demo=preview.Active;
            if (view==View.Opening) return EmptyPacket("loading",demo);
            if (sampling) return EmptyPacket("loading",demo);
            sampling=true;
            try {
                if(rejected) {
                    ReleaseIdleView();
                    return EmptyPacket("login",demo);
                }
                if (!idleCard) {
                    if(!documentReady || core==null || !SameRouter(core.Source))
                        return EmptyPacket("offline",demo);
                    if(networkBanner && cardOnly && !IsVisible){
                        if(transport!=null)ReleaseIdleView();
                        else Fail("设备暂时离线。",true);
                        return EmptyPacket("offline",demo);
                    }
                    if(networkBanner)return EmptyPacket("offline",demo);
                    bool shelved=transport!=null && ((!IsVisible && !cardOnly) ||
                        (IsVisible && sampleAge.IsRunning && sampleAge.ElapsedMilliseconds<15000));
                    if (!shelved) {
                        var current=core;
                        int id=operation,generation=summaryGeneration;
                        string origin=new Uri(Target).GetLeftPart(UriPartial.Authority);
                        var check=current.ExecuteScriptAsync(sessionProbe+"("+wire.Serialize(origin)+")");
                        if(await Task.WhenAny(check,Task.Delay(3600))!=check){
                            if (id==operation && current==core && !closing)return WaitForDocument(demo);
                            return EmptyPacket("offline",demo);
                        }
                        string raw=await check;
                        if(closing || id!=operation || generation!=summaryGeneration || current!=core || !SameRouter(current.Source) ||
                           preview.Active!=demo || networkBanner)return EmptyPacket("loading",demo);
                        if(raw=="null" || raw==null)return WaitForDocument(demo);
                        probeAge.Reset();
                        var proof=wire.Deserialize<string>(raw);
                        if(String.IsNullOrEmpty(proof)){
                            if(transport!=null)ResetSummary();
                            ReleaseIdleView();
                            return EmptyPacket("login",demo);
                        }
                        if(transport==null || !transport.Matches(Target,proof,demo)){
                            ResetSummary();
                            transport=new CardTransport(Target,proof,preview);
                            summaryOrigin=Target;
                        }
                        ReleaseIdleView();
                    }
                }
                if(transport==null)return EmptyPacket("login",demo);
                // The pipe heartbeat is independent of the network refresh.
                // Keep its latency bounded when a modem takes seconds to answer.
                if(refresh==null && (!sampleAge.IsRunning || sampleAge.ElapsedMilliseconds>=15000)){
                    sampleAge.Restart();
                    refresh=RefreshSummary(transport,summaryGeneration);
                }
                var work=refresh;
                if(work!=null){
                    if(await Task.WhenAny(work,Task.Delay(1100))!=work)
                        return EmptyPacket("loading",demo);
                    bool valid;
                    try {valid=await work;}
                    finally {if(work==refresh)refresh=null;}
                    if(!valid || closing || transport==null || demo!=preview.Active)
                        return EmptyPacket("login",preview.Active);
                }
                if(IsVisible && core!=null && documentReady && SameRouter(core.Source)){
                    var marks=summary.Marks();
                    if(marks!=lastMarks){
                        lastMarks=marks;
                        int id=operation,generation=summaryGeneration;
                        await core.ExecuteScriptAsync("window.__lumaNewSms="+marks+";window.dispatchEvent(new Event('luma-newsms'));");
                        if(closing || id!=operation || generation!=summaryGeneration)return EmptyPacket("loading",preview.Active);
                    }
                }
                if (transport==null || demo!=preview.Active)return EmptyPacket("loading",preview.Active);
                return summary.Packet(demo);
            } finally {sampling=false;}
        }

        async void TickCard(object sender, EventArgs e)
        {
            if (closing || cardBusy) return;
            cardBusy=true;
            try
            {
                if (!cardActive)
                {
                    bool connected=await Task.Run(()=>cardLink.Connect());
#if FIXTURE
                    System.IO.File.AppendAllText(System.IO.Path.Combine(Bootstrap.Home,"link.txt"),"connect "+connected+"\n");
#endif
                    if (closing) return;
                    if (!connected) { LostReader(); return; }
                    cardActive=true;
                    if (core!=null) {try {core.Resume();}catch(Exception){}}
                    if (cardOnly && init==null && !deadline.IsEnabled) Connect();
                }
                string payload;
                try { payload=await ReadCardAsync(); }
                catch (Exception) { payload=EmptyPacket("offline",false); }
                if (closing) return;
                bool sent=await Task.Run(()=>cardLink.Send(payload));
#if FIXTURE
                System.IO.File.AppendAllText(System.IO.Path.Combine(Bootstrap.Home,"link.txt"),
                    "sent "+sent+" "+view+" mainHWND="+(new System.Windows.Interop.WindowInteropHelper(this).Handle!=IntPtr.Zero)+
                    " ui="+IsVisible+"\n");
                if(sent && preview.Active && payload.Contains("\"status\":\"ok\"")) ExerciseWindow();
#endif
                if (closing) return;
                if (sent) connectionAttempts=0;
                else LostReader();
            }
            catch (Exception) { if (!closing) LostReader(); }
            finally { cardBusy=false; }
        }
    }
}
