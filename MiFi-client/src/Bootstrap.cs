using System;
using System.IO;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.Versioning;
using System.Text;
using System.Threading;
using System.Windows;

[assembly: AssemblyTitle("Lens · WiFi")]
[assembly: AssemblyProduct("Lens")]
[assembly: AssemblyDescription("WiFi 路由器管理窗口")]
[assembly: AssemblyVersion("1.0.0.0")]
[assembly: AssemblyFileVersion("1.1.7.14")]
[assembly: TargetFramework(".NETFramework,Version=v4.8")]

namespace UdxDesktop
{
    internal static class Bootstrap
    {
        static readonly Assembly Bundle = Assembly.GetExecutingAssembly();
#if FIXTURE
        internal static readonly string Home = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "SimulationProfile");
#else
        internal static readonly string Home = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Lume-MiFi");
#endif
        internal static byte[] Bytes(string name)
        {
            using (var stream = Bundle.GetManifestResourceStream(name))
            using (var buffer = new MemoryStream())
            {
                if (stream == null) throw new FileNotFoundException(name);
                stream.CopyTo(buffer);
                return buffer.ToArray();
            }
        }
        internal static string Text(string name) { return Encoding.UTF8.GetString(Bytes(name)).TrimStart('\uFEFF'); }

        static Assembly Resolve(object sender, ResolveEventArgs e)
        {
            var name = new AssemblyName(e.Name).Name;
            return name == "Microsoft.Web.WebView2.Core" || name == "Microsoft.Web.WebView2.Wpf"
                ? Assembly.Load(Bytes(name + ".dll")) : null;
        }

        static string UnpackLoader()
        {
            var data = Bytes("WebView2Loader.dll");
            var dir = Path.Combine(Home, "WebView2-1.0.3537.50-x64");
            var path = Path.Combine(dir, "WebView2Loader.dll");
            Directory.CreateDirectory(dir);
            if (File.Exists(path) && new FileInfo(path).Length == data.Length &&
                System.Linq.Enumerable.SequenceEqual(File.ReadAllBytes(path), data)) return dir;
            string temp = path + "." + Guid.NewGuid().ToString("N");
            File.WriteAllBytes(temp, data);
            if (File.Exists(path)) File.Replace(temp, path, null);
            else File.Move(temp, path);
            return dir;
        }

        // Each action is represented by a distinct per-session, per-user event.
        // No free-form command or router data crosses the process boundary.
        internal enum ActionId { Restore, Monitor, Sms, Traffic, Advanced, Widget, Demo }

        static ActionId RequestedAction(string[] args)
        {
            foreach (string arg in args)
            {
                if (arg == "--widget") return ActionId.Widget;
                if (arg == "--demo") return ActionId.Demo;
                if (arg == "--sms") return ActionId.Sms;
                if (arg == "--monitor") return ActionId.Monitor;
                if (arg == "--advanced") return ActionId.Advanced;
                if (arg == "--traffic") return ActionId.Traffic;
            }
            return ActionId.Restore;
        }

        static string Page(ActionId action)
        {
            switch (action)
            {
                case ActionId.Monitor: return "monitor";
                case ActionId.Advanced: return "advanced";
                case ActionId.Sms: return "sms";
                case ActionId.Traffic: return "traffic";
                default: return null;
            }
        }

        [STAThread]
        public static void Main(string[] args)
        {
            AppDomain.CurrentDomain.AssemblyResolve += Resolve;
            try
            {
                string key = @"Local\LumaDesk-WiFi-" + System.Security.Principal.WindowsIdentity.GetCurrent().User.Value;
#if FIXTURE
                key += "-test";
#endif
                var events = new EventWaitHandle[Enum.GetValues(typeof(ActionId)).Length];
                try
                {
                    for (int i = 0; i < events.Length; i++)
                        events[i] = new EventWaitHandle(false, EventResetMode.AutoReset, key + "-" + (ActionId)i);
                    bool first;
                    ActionId action = RequestedAction(args);
                    using (var instance = new Mutex(false, key, out first))
                    {
                        if (!first) { events[(int)action].Set(); return; }
                        Start(UnpackLoader(), events, args, action);
                    }
                }
                finally
                {
                    foreach (var signal in events) if (signal != null) signal.Dispose();
                }
            }
            catch (Exception e)
            {
#if FIXTURE
                Directory.CreateDirectory(Home);
                File.WriteAllText(Path.Combine(Home, "startup-error.txt"), e.ToString());
#else
                if (RequestedAction(args) != ActionId.Widget)
                    MessageBox.Show("无法启动 WiFi 小窗。\n" + e.GetBaseException().Message, "Lens", MessageBoxButton.OK, MessageBoxImage.Error);
#endif
            }
        }

        [MethodImpl(MethodImplOptions.NoInlining)]
        static void Start(string loader, EventWaitHandle[] events, string[] args, ActionId action)
        {
            Microsoft.Web.WebView2.Core.CoreWebView2Environment.SetLoaderDllFolderPath(loader);
            BackgroundCard handoff=null;
            if(action==ActionId.Widget) {
                handoff=new BackgroundCard();
                int request=handoff.Run(events,(int)ActionId.Widget);
                if(request<0)return;
                action=(ActionId)request;
                if(action!=ActionId.Widget)args=action==ActionId.Demo?new[]{"--demo"}:new string[0];
            }
            Run(events,args,Page(action),handoff);
        }
        [MethodImpl(MethodImplOptions.NoInlining)]
        static void Run(EventWaitHandle[] events, string[] args, string page, BackgroundCard handoff)
        {
            var app = new Application { ShutdownMode = ShutdownMode.OnMainWindowClose };
            var shell = new Shell(args, page, handoff);
            var listeners = new RegisteredWaitHandle[events.Length];
            try
            {
                for (int i = 0; i < events.Length; i++)
                {
                    var action = (ActionId)i;
                    listeners[i] = ThreadPool.RegisterWaitForSingleObject(events[i], delegate {
                        if (!app.Dispatcher.HasShutdownStarted)
                            app.Dispatcher.BeginInvoke(new Action(delegate {
                                if (action == ActionId.Widget) shell.AttachCard();
                                else if (action == ActionId.Demo) shell.OpenDemo();
                                else shell.OpenShortcut(Page(action));
                            }));
                    }, null, Timeout.Infinite, false);
                }
                // Run(Window) calls Show(), even with opacity=0. Background
                // launches must never create a top-level management window.
                app.MainWindow = shell;
                if (RequestedAction(args)==ActionId.Widget) {
                    app.Dispatcher.BeginInvoke(new Action(shell.StartBackground));
                    app.Run();
                } else app.Run(shell);
            }
            finally
            {
                foreach (var listener in listeners) if (listener != null) listener.Unregister(null);
            }
        }
    }
}
