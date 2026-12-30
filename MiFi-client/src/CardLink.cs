using System;
using System.Diagnostics;
using System.IO;
using System.IO.Pipes;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Security.Principal;
using System.Text;
using System.Threading.Tasks;
using Microsoft.Win32.SafeHandles;

namespace UdxDesktop
{
    internal sealed class CardLink : IDisposable
    {
        const int TimeoutMs = 300;
        const int Limit = 16384;
        static readonly Encoding Utf8 = new UTF8Encoding(false, true);
        readonly object gate = new object();
        NamedPipeClientStream pipe;
        bool disposed;

        [DllImport("kernel32.dll", SetLastError = true)]
        static extern bool GetNamedPipeServerProcessId(SafePipeHandle handle, out uint pid);

        [DllImport("kernel32.dll", SetLastError = true)]
        static extern bool CancelIoEx(SafePipeHandle handle, IntPtr overlapped);

        static bool IsShell(NamedPipeClientStream client, int session)
        {
            uint pid;
            if (!GetNamedPipeServerProcessId(client.SafePipeHandle, out pid) ||
                pid == 0 || pid > int.MaxValue) return false;
            var clientDir = Path.GetDirectoryName(Assembly.GetExecutingAssembly().Location);
            var parent = Directory.GetParent(clientDir);
            if (parent == null) return false;
            string expected = Path.Combine(parent.FullName, "Lens.exe");
            using (var server = Process.GetProcessById((int)pid))
            {
                return server.SessionId == session && !server.HasExited &&
                    string.Equals(Path.GetFullPath(server.MainModule.FileName), expected,
                                  StringComparison.OrdinalIgnoreCase) && !server.HasExited;
            }
        }

        public bool Connect()
        {
            NamedPipeClientStream candidate = null;
            try
            {
                lock (gate)
                {
                    if (disposed) return false;
                    if (pipe != null && pipe.IsConnected) return true;
                }
                Disconnect();
                int session;
                using (var current = Process.GetCurrentProcess()) session = current.SessionId;
#if FIXTURE
                const string pipeName = "LumaDesk.Card.Simulation.";
#else
                const string pipeName = "LumaDesk.Card.v2.";
#endif
                candidate = new NamedPipeClientStream(".", pipeName + session,
                    PipeDirection.Out, PipeOptions.Asynchronous, TokenImpersonationLevel.Identification);
                candidate.Connect(TimeoutMs);
                if (!IsShell(candidate, session)) return false;
                lock (gate)
                {
                    if (disposed) return false;
                    pipe = candidate;
                    candidate = null;
                    return true;
                }
            }
            catch (Exception) { return false; }
            finally { Close(candidate); }
        }

        public bool Send(string json)
        {
            NamedPipeClientStream current;
            lock (gate) current = disposed ? null : pipe;
            if (current == null) return false;
            try
            {
                if (!string.IsNullOrEmpty(json) && json.Length < Limit && Utf8.GetByteCount(json) < Limit)
                {
                    byte[] data = Utf8.GetBytes(json);
                    // One overlapped write per message. Never wait for the receiver to drain.
                    Task write = current.WriteAsync(data, 0, data.Length);
                    if (write.Wait(TimeoutMs)) return true;
                    write.ContinueWith(t => { var ignored = t.Exception; }, TaskContinuationOptions.OnlyOnFaulted);
                }
            }
            catch (Exception) { }
            Disconnect();
            return false;
        }

        static void Close(NamedPipeClientStream client)
        {
            if (client == null) return;
            try { if (client.IsConnected) CancelIoEx(client.SafePipeHandle, IntPtr.Zero); }
            catch (Exception) { }
            try { client.Dispose(); } catch (Exception) { }
        }

        void Disconnect()
        {
            NamedPipeClientStream previous;
            lock (gate) { previous = pipe; pipe = null; }
            Close(previous);
        }

        public void Dispose()
        {
            lock (gate) disposed = true;
            Disconnect();
        }
    }
}
