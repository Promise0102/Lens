using System;
using System.Diagnostics;
using System.IO;
using System.Net;
using System.Net.NetworkInformation;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Markup;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Shell;
using System.Windows.Threading;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.Wpf;
using Forms = System.Windows.Forms;
using Path = System.IO.Path;

namespace UdxDesktop
{
    internal sealed partial class Shell : Window
    {
        enum View { Opening, Retry, Edit, Online, MissingRuntime }
        View view;
        readonly Settings cfg;
        readonly Preview preview = new Preview();
        string Target { get { return preview.Active ? Preview.Url : cfg.Url; } }
        Grid root, host;
        string lastPanelMessage;
        TextBox address;
        Forms.NotifyIcon tray;
        Forms.ToolStripMenuItem trayPin;
        readonly DispatcherTimer deadline = new DispatcherTimer();
        readonly DispatcherTimer health = new DispatcherTimer();
        readonly DispatcherTimer change = new DispatcherTimer();
        static readonly Lazy<string> navigation = new Lazy<string>(()=>Bootstrap.Text("navigation.js")+
            "("+new JavaScriptSerializer().Serialize(Bootstrap.Text("compact.css")+"\n"+Bootstrap.Text("glass.css"))+",");
        readonly string[] shortcuts = { "monitor","advanced","sms","traffic" };
        WebView2 browser;
        HwndSource hiddenSource;
        Grid hiddenRoot;
        bool everShown;
        CoreWebView2 core;
        Task init;
        int operation;
        ulong navigationId;
        bool closing, documentReady, checking, offline, networkBanner;
        string active = "locked";
        string requestedPage;
        [DllImport("dwmapi.dll")]
        static extern int DwmSetWindowAttribute(IntPtr window, int attribute, ref int value, int size);
        const string DownloadRuntime = "https://developer.microsoft.com/microsoft-edge/webview2/";
        T Find<T>(string name) where T:FrameworkElement { return (T)root.FindName(name); }
        Button Btn(string name) { return Find<Button>(name); }
        void Label(string name, string value) { Find<TextBlock>(name).Text = value; }
        void Visible(string name, bool show) { Find<FrameworkElement>(name).Visibility = show ? Visibility.Visible : Visibility.Collapsed; }
        static SolidColorBrush Paint(string value) { return (SolidColorBrush)new BrushConverter().ConvertFromString(value); }
        static Geometry Shape(string data) { return Geometry.Parse(data); }

        public Shell(string[] args, string startupPage, BackgroundCard handoff)
        {
            cfg = Settings.Load();
            cardOnly = Array.IndexOf(args,"--widget") >= 0;
            if(handoff!=null) {
                preview=handoff.Preview;
                cardLink=handoff.Link;
                summary=handoff.Values;
                transport=handoff.Transport;
                sampleAge=handoff.Age;
                summaryOrigin=handoff.Origin;
                cardActive=true;
                if(cardOnly){idleCard=true;view=View.Online;}
            }
            if (cardOnly) {
                ShowActivated = false;
                ShowInTaskbar = false;
            }
            requestedPage = Settings.IsPage(startupPage) ? startupPage : null;
            Title = "Lens · WiFi";
#if FIXTURE
            Title += " · 本机测试";
            requestedPage="monitor";
            cfg.Url = "http://127.0.0.1:17677/";
            cfg.Page = "monitor";
            foreach (var arg in args)
            {
                if (arg == "offline") cfg.Url = "http://127.0.0.1:17679/";
                if (arg == "login") cfg.Url = "http://127.0.0.1:17678/";
                if (Settings.IsPage(arg)) cfg.Page = arg;
            }
#endif
            if (!cardOnly) BuildUi();
            deadline.Interval = TimeSpan.FromSeconds(10);
            deadline.Tick += delegate {
                if (view == View.Opening) Fail("连接超时，请确认电脑已接入路由器所在的网络。",true);
            };
            health.Interval = TimeSpan.FromSeconds(25);
            health.Tick += delegate { CheckReachable(); };
            change.Interval = TimeSpan.FromSeconds(2);
            change.Tick += delegate { change.Stop(); CheckReachable(); };
            NetworkChange.NetworkAddressChanged += NetworkChanged;
            Loaded += delegate { StartOnce(Array.IndexOf(args,"--demo") >= 0); };
            IsVisibleChanged += delegate {
                if(IsVisible) everShown=true;
                if (core!=null) {
                    core.Settings.AreDefaultScriptDialogsEnabled=IsVisible;
                    try { core.MemoryUsageTargetLevel=IsVisible?CoreWebView2MemoryUsageTargetLevel.Normal:CoreWebView2MemoryUsageTargetLevel.Low; }
                    catch (NotImplementedException) { }
                }
#if FIXTURE
                File.AppendAllText(Path.Combine(Bootstrap.Home,"visibility.txt"),"management "+IsVisible+"\n");
#endif
            };
            Closing += delegate(object sender, System.ComponentModel.CancelEventArgs e) {
                // The dashboard is disposable. Keep its session alive only while
                // the user has the desktop card enabled.
                if (cardActive && !exitRequested && !systemEnding && IsVisible) {
                    e.Cancel=true;
                    cardOnly=true;
                    Stow();
                    tray.Visible=false;
                    // Discard only an unsubmitted address edit. A previously
                    // cancelled navigation has to resume on the saved origin.
                    if(view==View.Edit) {
                        if(documentReady) ShowDevice();
                        else Connect(preview.Active);
                    }
                    if(view==View.Retry || view==View.MissingRuntime) {
                        address.Text=cfg.Url;
                        if(init!=null && init.IsCompleted)DisposeBrowser();
                    }
                }
            };
            Application.Current.SessionEnding += delegate { systemEnding=true; };
            Closed += delegate {
                closing = true; ++operation;
                ResetSummary();
                inboxClock.Stop(); cardClock.Stop(); cardLink.Dispose();
                NetworkChange.NetworkAddressChanged -= NetworkChanged;
                deadline.Stop(); health.Stop(); change.Stop();
                if (everShown) SaveBounds();

                if (browser != null) browser.Dispose();
                ReleaseHiddenSource();
            };
        }

        // Widget-only startup needs a dispatcher, not a loaded XAML tree,
        // artwork, window chrome, notification icon or context menus.
        void BuildUi()
        {
            if (root!=null) return;
            MinWidth = 380; MinHeight = 432;
            Width = Math.Min(SystemParameters.WorkArea.Width, cfg.Width);
            Height = Math.Min(SystemParameters.WorkArea.Height, cfg.Height);
            if (cfg.X.HasValue && cfg.Y.HasValue &&
                cfg.X.Value >= SystemParameters.VirtualScreenLeft - Width + 90 &&
                cfg.Y.Value >= SystemParameters.VirtualScreenTop &&
                cfg.X.Value < SystemParameters.VirtualScreenLeft + SystemParameters.VirtualScreenWidth - 90 &&
                cfg.Y.Value < SystemParameters.VirtualScreenTop + SystemParameters.VirtualScreenHeight - 48)
            {
                Left = cfg.X.Value; Top = cfg.Y.Value;
            }
            else WindowStartupLocation = WindowStartupLocation.CenterScreen;
            Background = Paint("#07090C");
            root = (Grid)XamlReader.Parse(Bootstrap.Text("Shell.xaml"));
            Content = root;
            Find<ContentControl>("Art").Content = XamlReader.Parse(Bootstrap.Text("router.xaml"));
            host = Find<Grid>("WebHost");
            address = Find<TextBox>("Address");
            address.Text = cfg.Url;
            WindowChrome.SetWindowChrome(this, new WindowChrome {
                CaptionHeight = 43, ResizeBorderThickness = new Thickness(5),
                GlassFrameThickness = new Thickness(0), CornerRadius = new CornerRadius(0),
                UseAeroCaptionButtons = false
            });
            WindowChrome.SetIsHitTestVisibleInChrome(Find<StackPanel>("Tools"), true);
#if FIXTURE
            if(Array.IndexOf(Environment.GetCommandLineArgs(),"--exercise-window")>=0) {
                WindowStartupLocation=WindowStartupLocation.Manual;
                Left=SystemParameters.VirtualScreenLeft-Width-100;
                Top=SystemParameters.VirtualScreenTop-Height-100;
                cfg.Pinned=false;
            }
#endif
            SourceInitialized += delegate {
                // Windows 11 rounds the native frame. Windows 10 ignores this attribute.
                var hwnd = new WindowInteropHelper(this).Handle;
                int rounded=2, dark=1, border=0x00978D89, acrylic=3;
                DwmSetWindowAttribute(hwnd, 33, ref rounded, sizeof(int));
                DwmSetWindowAttribute(hwnd, 20, ref dark, sizeof(int));
                DwmSetWindowAttribute(hwnd, 34, ref border, sizeof(int));
                var source = HwndSource.FromHwnd(hwnd);
                var chrome = WindowChrome.GetWindowChrome(this);
                if (source != null && source.CompositionTarget != null && chrome != null && !chrome.IsFrozen &&
                    DwmSetWindowAttribute(hwnd, 38, ref acrylic, sizeof(int)) == 0) {
                    chrome.GlassFrameThickness = new Thickness(-1);
                    Background = Brushes.Transparent;
                    source.CompositionTarget.BackgroundColor = Colors.Transparent;
                }
            };
            var frames = new IconBitmapDecoder(new MemoryStream(Bootstrap.Bytes("mifi.ico")),
                BitmapCreateOptions.PreservePixelFormat, BitmapCacheOption.OnLoad).Frames;
            Icon = frames[4];
            Find<Image>("Logo").Source = frames[6];
            var menu = new Forms.ContextMenuStrip();
            menu.Items.Add("打开 WiFi 小窗", null, delegate { Restore(); });
            menu.Items.Add("系统监控", null, delegate { OpenShortcut("monitor"); });
            menu.Items.Add("高级网络", null, delegate { OpenShortcut("advanced"); });
            menu.Items.Add("短信管理", null, delegate { OpenShortcut("sms"); });
            menu.Items.Add("流量统计", null, delegate { OpenShortcut("traffic"); });
            menu.Items.Add(new Forms.ToolStripSeparator());
            trayPin = new Forms.ToolStripMenuItem("窗口置顶", null, delegate { TogglePin(); });
            menu.Items.Add(trayPin);
            menu.Items.Add("连接设置", null, delegate { Restore(); Edit(); });
            menu.Items.Add("浏览器打开完整版", null, delegate { Launch(new Uri(cfg.Url)); });
            menu.Items.Add(new Forms.ToolStripSeparator());
            menu.Items.Add("退出", null, delegate { exitRequested=true; Close(); });
            tray = new Forms.NotifyIcon {
                Icon = System.Drawing.Icon.ExtractAssociatedIcon(System.Reflection.Assembly.GetExecutingAssembly().Location),
                Text = "Lens · WiFi", ContextMenuStrip = menu, Visible = !cardOnly
            };
            tray.MouseClick += delegate(object o, Forms.MouseEventArgs e) { if (e.Button == Forms.MouseButtons.Left) Restore(); };
            ApplyPin();
            Btn("Pin").Click += delegate { TogglePin(); };
            Btn("Options").Click += delegate {
                if (view == View.Edit && documentReady) ShowDevice(); else Edit();
            };
            Btn("Hide").Click += delegate { Stow(); };
            Btn("Exit").Click += delegate { Close(); };
            Btn("Expand").Click += delegate { WindowState = WindowState == WindowState.Maximized ? WindowState.Normal : WindowState.Maximized; };
            Btn("Back").Click += delegate { ShowDevice(); };
            Btn("Reset").Click += delegate { EditAddress(Settings.DefaultUrl); };
            Btn("Connect").Click += delegate { Submit(); };
            Btn("RetryTop").Click += delegate {
                if (preview.Active) { Edit(); return; }
                Connect();
            };
            Btn("Demo").Click += delegate { Connect(true); };
            Btn("Open").Click += delegate {
                if (view == View.MissingRuntime) Launch(new Uri(DownloadRuntime));
                else { var uri = GetAddress(); if (uri != null) Launch(uri); }
            };
            address.TextChanged += delegate {
                Visible("Validation",false);
                if (view == View.Retry && address.Text != cfg.Url) ShowPanel(View.Edit, null);
            };
            address.PreviewKeyDown += delegate(object o, KeyEventArgs e) {
                if (e.Key == Key.Enter) { e.Handled = true; Submit(); }
            };
            foreach (string page in shortcuts)
            {
                string id = page;
                Btn(id).Click += delegate { Jump(id); };
            }
            PreviewKeyDown += OnKey;
            StateChanged += delegate {
                if (WindowState == WindowState.Minimized) { Stow(); return; }
                bool max = WindowState == WindowState.Maximized;
                root.Margin = max ? new Thickness(SystemParameters.WindowResizeBorderThickness.Left + 4) : new Thickness(0);
                Btn("Expand").ToolTip = max ? "还原小窗" : "最大化";
                Find<System.Windows.Shapes.Path>("ExpandIcon").Data = Shape(max ? "M3,6 H12 V15 H3 Z M6,6 V3 H15 V12 H12" : "M4,4 H14 V14 H4 Z");
            };
            SizeChanged += delegate {
                Find<ContentControl>("Art").Height = Math.Max(63,Math.Min(179,ActualHeight - 454));
                Visible("Model", ActualWidth > 390);
            };
            Closed += delegate {
                tray.Visible=false;
                tray.Dispose();
                menu.Dispose();
            };
        }

        public void StartBackground() { StartOnce(false); }
        void StartOnce(bool demo) {
            if (started || closing) return;
            started=true;
            if (!cardOnly) Connect(demo);
            health.Start();
            inboxClock.Tick += TickInbox;
            inboxClock.Start();
            AttachCard();
        }
        // This host has no caption, taskbar entry, activation or WS_VISIBLE
        // style. It is not a transparent or offscreen copy of the WPF Window.
        Grid BrowserHost() {
            if (!cardOnly || everShown) return host;
            if (hiddenSource==null) {
                var options=new HwndSourceParameters("LumaDesk.WiFi.Background",460,600) {
                    WindowStyle=unchecked((int)0x80000000), ExtendedWindowStyle=0x08000080
                };
                hiddenSource=new HwndSource(options);
                hiddenRoot=new Grid { Width=460,Height=600 };
                hiddenSource.RootVisual=hiddenRoot;
            }
            return hiddenRoot;
        }
        void ReleaseHiddenSource() {
            if(hiddenSource==null)return;
            hiddenSource.RootVisual=null;
            hiddenSource.Dispose();
            hiddenSource=null; hiddenRoot=null;
        }
        void AttachVisibleBrowser() {
            if (hiddenRoot==null || browser==null || !IsVisible || closing) return;
            if(hiddenRoot.Children.Contains(browser)) {
                hiddenRoot.Children.Remove(browser);
                host.Children.Add(browser);
                host.UpdateLayout();
            }
            ReleaseHiddenSource();
        }

        void SaveBounds()
        {
            var box = WindowState == WindowState.Normal ? new Rect(Left,Top,ActualWidth,ActualHeight) : RestoreBounds;
            if (!box.IsEmpty && box.Width >= MinWidth && box.Height >= MinHeight)
            {
                cfg.Width = box.Width; cfg.Height = box.Height; cfg.X = box.X; cfg.Y = box.Y;
            }
            cfg.Save();
        }
        void ApplyPin()
        {
            Topmost = !cardOnly && cfg.Pinned;
            trayPin.Checked = Topmost;
            Btn("Pin").ToolTip = Topmost ? "取消置顶" : "窗口置顶";
            Mark(Btn("Pin"), Topmost);
        }
        void TogglePin() { cfg.Pinned = !cfg.Pinned; ApplyPin(); cfg.Save(); }
        static void Mark(Button b, bool on)
        {
            b.Foreground = Paint(on ? "#FFFFFF" : "#B4BAC2");
            b.Background = on ? Paint("#39FFFFFF") : Brushes.Transparent;
        }
        void OnKey(object sender, KeyEventArgs e)
        {
            if (Keyboard.Modifiers == ModifierKeys.Control && e.Key == Key.L) { Edit(); e.Handled = true; }
            else if (Keyboard.Modifiers == ModifierKeys.Control && e.Key == Key.T) { TogglePin(); e.Handled = true; }
            else if (e.Key == Key.Escape && view != View.Online)
            {
                if (documentReady) ShowDevice(); else if (view == View.Opening) Edit();
                e.Handled = true;
            }
        }
        async void Stow()
        {
            SaveBounds();
            Hide();
            if (core != null && view == View.Online && (!cardActive || (!cardOnly && transport!=null)))
            {
                var page=core;
                try { await page.TrySuspendAsync(); if (!closing && (IsVisible || (cardActive && transport==null)) && page==core) page.Resume(); }
                catch (Exception) { /* A playing page may decline suspension. */ }
            }
        }
        public void Restore()
        {
            if (closing) return;
            bool needsPage = idleCard || (cardOnly && init==null && view==View.Opening && !deadline.IsEnabled);
            bool demo=preview.Active;
            cardOnly = false;
            if(root==null){
                BuildUi();
                if(!needsPage){
                    if(view==View.Online && documentReady) ShowDevice();
                    else ShowPanel(view,lastPanelMessage);
                }
            }
            ShowActivated = true;
            ShowInTaskbar = true;
            tray.Visible = true;
            if (WindowState == WindowState.Minimized) WindowState = WindowState.Normal;
            if(needsPage)ShowPanel(View.Opening,null);
            if (!IsVisible) Show();
            ApplyPin();
            AttachVisibleBrowser();
#if !FIXTURE
            Activate();
#endif
            if (needsPage && init==null && !deadline.IsEnabled) Connect(demo);
            if (core != null) { try { core.Resume(); } catch (Exception) { } }
            if (offline) CheckReachable();
            if (!cardActive) AttachCard();
        }
        public void OpenShortcut(string page)
        {
            if (closing) return;
            Restore();
            if (!Settings.IsPage(page)) return;
            // Keep an incoming shortcut while the WebView starts or reconnects.
            // The page bridge defers navigation until the device's own login ends.
            requestedPage = page;
            if (documentReady && (view == View.Edit || view == View.Online)) ShowDevice();
        }

        void EditAddress(string value)
        {
            address.Text = value;
            address.Focus(); address.SelectAll();
        }
        void Edit()
        {
            if (view == View.Opening) Stop();
            ShowPanel(View.Edit, null);
            EditAddress(cfg.Url);
        }
        Uri GetAddress()
        {
            var uri = Settings.Parse(address.Text);
            Visible("Validation",uri == null);
            if (uri == null)
            {
                Label("Validation", "请输入局域网管理地址，例如 192.168.66.1:6677");
                address.Focus();
            }
            return uri;
        }
        void Submit()
        {
            if (view == View.Opening) { Edit(); return; }
            var uri = GetAddress();
            if (uri == null) return;
            if (uri.AbsoluteUri != cfg.Url) cfg.Page = "monitor";
            cfg.Url = uri.AbsoluteUri; cfg.Save();
            Connect();
        }
        void Launch(Uri uri)
        {
            if (uri.Scheme != Uri.UriSchemeHttps && uri.Scheme != Uri.UriSchemeHttp) return;
            try { Process.Start(new ProcessStartInfo(uri.AbsoluteUri) { UseShellExecute = true }); }
            catch (Exception) { MessageBox.Show(this,"无法打开默认浏览器。","Lens"); }
        }

        void ShowPanel(View next, string message)
        {
            view = next;
            lastPanelMessage = message;
            if(root==null)return;
            bool busy = next == View.Opening, edit = next == View.Edit, runtime = next == View.MissingRuntime;
            Visible("WebHost",false); Visible("Navigation",false); Visible("Warning",false);
            Visible("Cover",true); Visible("Back",documentReady && edit);
            Visible("Demo",!runtime && !(preview.Active && (documentReady || busy)));
            Btn("Back").Content = preview.Active ? "返回离线体验" : "返回管理页";
            Visible("Validation",false);
            Mark(Btn("Options"),edit);
            address.IsReadOnly = busy;
            Btn("Reset").IsEnabled = !busy;
            Label("Headline", busy ? (preview.Active ? "正在载入离线体验" : "正在连接路由器") : edit ? "连接设置" : runtime ? "需要 WebView2 运行时" : "暂时无法连接路由器");
            Label("Hint", message ?? (busy ? (preview.Active ? "正在读取本机模拟数据…" : "正在打开设备管理页…") : "输入路由器的局域网地址和端口。"));
            Label("ActionLabel",busy ? "取消连接" : edit ? "连接路由器" : runtime ? "重试" : "重新连接");
            Label("OpenLabel",runtime ? "获取运行时" : "浏览器完整版");
            Label("State", busy ? (preview.Active ? "离线体验" : "正在连接") : edit ? "本机设置" : runtime ? "运行时未就绪" : offline ? "网络恢复后自动重连" : "未连接");
            Find<System.Windows.Shapes.Ellipse>("LED").Fill = Paint(busy || edit ? "#45E4C3" : "#FFBD65");
            Find<System.Windows.Shapes.Path>("ActionIcon").Data = Shape(busy ? "M4,4 L14,14 M4,14 L14,4" : edit ? "M2,9 H16 M10,3 L16,9 L10,15" : "M15.5,6.5 A7,7 0 1 0 15,13 M15.5,2 V6.5 H11");
        }
        void ShowDevice()
        {
            if (!documentReady) return;
            view = View.Online;
            if(root==null)return;
            Visible("Cover",false); Visible("WebHost", true); Visible("Warning",networkBanner || preview.Active);
            Label("WarningText",preview.Active ? "离线体验  ·  仅显示模拟数据" : "暂时无法访问设备");
            Btn("RetryTop").Content = preview.Active ? "连接设备" : "重新连接";
            Mark(Btn("Options"),false);
            RenderNav();
            if (requestedPage != null)
            {
                string next = requestedPage;
                requestedPage = null;
                Jump(next);
            }
        }
        void RenderNav()
        {
            if(root==null)return;
            Visible("Navigation",view == View.Online && active != "locked" && active != "unrecognized");
            foreach (string page in shortcuts) Mark(Btn(page), active == page);
        }
        void Stop()
        {
            ++operation; deadline.Stop(); navigationId = 0;
            if (core != null) { try { core.Stop(); } catch (Exception) { } }
        }
        void Fail(string reason, bool retry)
        {
            if (preview.Active) { preview.Active = false; retry = false; reason = "离线体验未能加载，请重试。"; }
            Stop(); offline = retry; documentReady = false;
            ResetSummary();
            ShowPanel(View.Retry,reason);
            if (!IsVisible && cardOnly && init!=null && init.IsCompleted) {
                var old=core;
                Dispatcher.BeginInvoke(new Action(delegate {
                    if (!closing && !IsVisible && view==View.Retry && core==old) DisposeBrowser();
                }));
            }
        }

        async Task PrepareBrowser()
        {
            var options = new CoreWebView2EnvironmentOptions("--no-proxy-server");
            var env = await CoreWebView2Environment.CreateAsync(null,Path.Combine(Bootstrap.Home,"Browser"), options);
            if (closing) return;
            browser = new WebView2 { DefaultBackgroundColor = System.Drawing.Color.Transparent };
            var parent=BrowserHost();
            parent.Children.Add(browser);
            parent.UpdateLayout();
            await browser.EnsureCoreWebView2Async(env);
            if (closing) return;
            core = browser.CoreWebView2;
            core.Settings.AreHostObjectsAllowed = false;
            core.Settings.IsGeneralAutofillEnabled = false;
            core.Settings.IsPasswordAutosaveEnabled = false;
            core.Settings.IsStatusBarEnabled = false;
            core.Settings.IsBuiltInErrorPageEnabled = false;
            core.Settings.IsZoomControlEnabled = false;
            core.Settings.AreDevToolsEnabled = false;
            core.Settings.IsSwipeNavigationEnabled = false;
            core.Settings.IsWebMessageEnabled = true;
            core.Settings.AreDefaultScriptDialogsEnabled=IsVisible;
            core.BasicAuthenticationRequested += delegate(object sender, CoreWebView2BasicAuthenticationRequestedEventArgs e) {
                if (!IsVisible) e.Cancel=true;
            };
            preview.Attach(core);
            core.WebResourceRequested += delegate(object sender, CoreWebView2WebResourceRequestedEventArgs e) {
                if (!preview.Active && !SameRouter(e.Request.Uri) &&
                    !e.Request.Uri.StartsWith("data:",StringComparison.OrdinalIgnoreCase) &&
                    !e.Request.Uri.StartsWith("blob:",StringComparison.OrdinalIgnoreCase)) {
                    e.Response=core.Environment.CreateWebResourceResponse(null,403,"Forbidden","Cache-Control: no-store\r\n");
                    return;
                }
                if (!preview.Active && SameRouter(e.Request.Uri) &&
                    new Uri(e.Request.Uri).AbsolutePath.TrimEnd('/') == "/api/update/check") {
                    // The four-page client has no firmware updater or update prompt.
                    e.Response = core.Environment.CreateWebResourceResponse(null,204,"No Content","Cache-Control: no-store\r\n");
                }
            };
            core.PermissionRequested += delegate(object sender, CoreWebView2PermissionRequestedEventArgs e) {
                e.State = CoreWebView2PermissionState.Deny;
            };
            core.NewWindowRequested += delegate(object sender, CoreWebView2NewWindowRequestedEventArgs e) {
                e.Handled = true;
                Uri to;
                if (IsVisible && !preview.Active && e.IsUserInitiated && Uri.TryCreate(e.Uri, UriKind.Absolute, out to) &&
                    SameRouter(e.Uri)) Launch(to);
            };
            core.DownloadStarting += delegate(object sender, CoreWebView2DownloadStartingEventArgs e) { e.Cancel=true; };
            core.NavigationStarting += NavigationStarting;
            core.NavigationCompleted += NavigationDone;
            core.WebMessageReceived += Receive;
            core.ProcessFailed += delegate(object sender, CoreWebView2ProcessFailedEventArgs e) {
                if (closing || (e.ProcessFailedKind != CoreWebView2ProcessFailedKind.BrowserProcessExited &&
                    e.ProcessFailedKind != CoreWebView2ProcessFailedKind.RenderProcessExited)) return;
                Dispatcher.BeginInvoke(new Action(delegate {
                    if (closing || sender != core) return;
                    Fail("管理页已停止运行，请重新连接。",false);
                    DisposeBrowser();
                }));
            };
        }
        void DisposeBrowser()
        {
            core = null; init = null;
            if (browser != null) {
                if(hiddenRoot!=null)hiddenRoot.Children.Remove(browser);
                if(host!=null)host.Children.Remove(browser);
                browser.Dispose(); browser=null;
            }
            ReleaseHiddenSource();
        }
        async void Connect(bool demo = false)
        {
            if (closing) return;
#if FIXTURE
            demo=true;
#endif
            Stop();
            idleCard=false;
            probeAge.Reset();
            rejected=false;
            if ((demo?Preview.Url:cfg.Url)!=summaryOrigin)ResetSummary();
            lastMarks=null;
            preview.Active = demo;
            int id = operation;
            if(address!=null)address.Text = cfg.Url;
            active = "locked"; offline = networkBanner = documentReady = false;
            ShowPanel(View.Opening,null); deadline.Start();
            try
            {
                if (init == null) init = PrepareBrowser();
                await init;
                if (closing || id != operation || view != View.Opening) return;
                core.Navigate(Target);
            }
            catch (Exception e)
            {
                if (closing || id != operation) return;
                Stop(); DisposeBrowser(); preview.Active = false;
#if FIXTURE
                File.WriteAllText(Path.Combine(Bootstrap.Home,"browser-error.txt"),e.ToString());
#endif
                if (e.GetBaseException() is WebView2RuntimeNotFoundException)
                    ShowPanel(View.MissingRuntime,"请安装 Microsoft Edge WebView2 运行时后重试。");
                else ShowPanel(View.Retry,"无法启动内置浏览器，请关闭小窗后重试。");
            }
        }
        bool SameRouter(string target)
        {
            Uri uri;
            return Uri.TryCreate(target,UriKind.Absolute,out uri) && String.IsNullOrEmpty(uri.UserInfo) &&
                String.Equals(uri.GetLeftPart(UriPartial.Authority),new Uri(Target).GetLeftPart(UriPartial.Authority),StringComparison.OrdinalIgnoreCase);
        }
        void NavigationStarting(object sender, CoreWebView2NavigationStartingEventArgs e)
        {
            if (closing || (view != View.Opening && view != View.Online) || !SameRouter(e.Uri))
            {
                e.Cancel = true;
                if (!closing && view == View.Opening && e.IsRedirected)
                    Fail("管理页跳转到了其他地址，请核对设备地址。",false);
                return;
            }
            navigationId = e.NavigationId;
            if (view == View.Online)
            {
                ++operation; documentReady = false; active = "locked";
                ShowPanel(View.Opening,null); deadline.Start();
            }
        }
        async void NavigationDone(object sender, CoreWebView2NavigationCompletedEventArgs e)
        {
            if (closing || sender != core || e.NavigationId != navigationId || view != View.Opening) return;
            deadline.Stop();
            if (!e.IsSuccess || e.HttpStatusCode >= 400)
            {
                bool cert = e.WebErrorStatus.ToString().StartsWith("Certificate",StringComparison.Ordinal);
                if (cert) Fail("证书验证失败，请检查路由器的 HTTPS 配置。",false);
                else if (e.HttpStatusCode >= 400) Fail("管理页返回 HTTP " + e.HttpStatusCode + "，请核对地址和端口。", e.HttpStatusCode >= 500);
                else Fail("请确认电脑已接入路由器所在的网络，并核对管理地址。",true);
                return;
            }
            if (!SameRouter(core.Source)) { Fail("管理页地址与设置不一致。",false); return; }
            documentReady = true; networkBanner = offline = false;
            int id = operation;
            // The navigation channel accepts only fixed menu identifiers.
            string page = requestedPage ?? (preview.Active ? "sms" : cfg.Page);
            requestedPage = null;
            var origin = new Uri(Target).GetLeftPart(UriPartial.Authority);
            try { await core.ExecuteScriptAsync(navigation.Value+ "'" + page + "'," +
                new JavaScriptSerializer().Serialize(origin) + ")"); }
            catch (Exception) { /* Unmodified device pages remain usable. */ }
            if (closing || operation != id || view != View.Opening) return;
            ShowDevice();
            await Task.Delay(4500);
            if (closing || operation != id || view != View.Online || !documentReady) return;
            try
            {
                var blank = await core.ExecuteScriptAsync("!!document.querySelector('#app:empty')");
                if (!closing && operation == id && view == View.Online && blank == "true")
                    Fail("管理页资源加载失败，请重新连接。", true);
            }
            catch (Exception) { }
        }
        void Receive(object sender, CoreWebView2WebMessageReceivedEventArgs e)
        {
            if (closing || !documentReady || sender != core || !SameRouter(e.Source)) return;
            string page;
            try { page = e.TryGetWebMessageAsString(); } catch (Exception) { return; }
            if (!Settings.IsPage(page) && page != "locked" && page != "other") return;
            active = page;
            if(page=="locked") ResetSummary();
            if (!preview.Active && Settings.IsPage(page) && page != cfg.Page) { cfg.Page = page; cfg.Save(); }
            RenderNav();
        }
        async void Jump(string page)
        {
            if (core == null || view != View.Online || !Settings.IsPage(page)) return;
            try { await core.ExecuteScriptAsync("window.__mifiMove && window.__mifiMove('" + page + "')"); }
            catch (Exception) { if (!closing && view == View.Online) Warn(true); }
        }
        void Warn(bool warn)
        {
            networkBanner = warn;
            if (root==null) return;
            Visible("Warning",warn && view == View.Online);
        }
        void NetworkChanged(object sender, EventArgs e)
        {
            if (closing) return;
            Dispatcher.BeginInvoke(new Action(delegate { if (!closing) { change.Stop(); change.Start(); } }));
        }
        // Check just the configured root without a login or stored credentials.
        async void CheckReachable()
        {
            if (idleCard || preview.Active || checking || closing || (!IsVisible && !cardActive) || !(view == View.Online ||
                (view == View.Retry && offline && (address==null || address.Text == cfg.Url)))) return;
            checking = true;
            int id = operation;
            bool ok = false;
            try
            {
                var probe = (HttpWebRequest)WebRequest.Create(cfg.Url);
                probe.Method = "GET"; probe.Proxy = null; probe.AllowAutoRedirect = false; probe.KeepAlive = false;
                probe.UseDefaultCredentials = false;
                using (var cancel = new System.Threading.CancellationTokenSource(4200))
                using (cancel.Token.Register(probe.Abort))
                using (var response = (HttpWebResponse)await probe.GetResponseAsync())
                    ok = (int)response.StatusCode >= 200 && (int)response.StatusCode < 300;
            }
            catch (Exception) { }
            finally { checking = false; }
            if (closing || operation != id || (!IsVisible && !cardActive)) return;
            if (view == View.Online) Warn(!ok);
            else if (view == View.Retry && offline && ok && (address==null || address.Text == cfg.Url)) Connect();
        }
    }
}
