// BrimDeck, Apache-2.0. See licenses/BrimDeck-LICENSE.txt.
// https://github.com/MoFeng2223/BrimDeck/blob/3c2494d965315427f25feaa84560073f6a4c19d6/src/BrimDeck/Native/NeteaseSource.cs
// Lens uses only process identity and lifetime. No restarts or player control.
using System.Diagnostics;

namespace BrimDeck.Native;

internal sealed record NeteaseProcess(int Id, long Started, long StartTick)
{
    public bool IsAlive()
    {
        try { using var process = Process.GetProcessById(Id); return !process.HasExited && process.StartTime.ToUniversalTime().Ticks == Started; }
        catch { return false; }
    }

    public static NeteaseProcess? Discover()
    {
        using var current = Process.GetCurrentProcess();
        int session = current.SessionId;
        NeteaseProcess? main = null;
        // Helpers share the executable name and start after the player. The
        // reader also checks each event against the selected PID and start time.
        foreach (var process in Process.GetProcessesByName("cloudmusic"))
        {
            using (process)
            {
                try
                {
                    if (process.HasExited || process.SessionId != session) continue;
                    var start = process.StartTime.ToUniversalTime();
                    if (main == null || start.Ticks < main.Started)
                        main = new(process.Id, start.Ticks, Math.Max(0, Environment.TickCount64 - (long)(DateTime.UtcNow - start).TotalMilliseconds - 1000));
                }
                catch (Exception ex) when (ex is System.ComponentModel.Win32Exception or InvalidOperationException) { }
            }
        }
        return main;
    }
}
