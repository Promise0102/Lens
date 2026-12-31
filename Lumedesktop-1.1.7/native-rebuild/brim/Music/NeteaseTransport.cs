using System.Diagnostics;
using System.Text.Json;
using Microsoft.Win32;
using BrimDeck.Core;
using BrimDeck.Native;

// Windows Orpheus command formats, documented by qzygr/ncm-bridge,
// scripts/protocol/orpheus_commands.json. Only the running player's own
// registered single-instance handler gets the four controls or a seek.
internal static class NeteaseTransport
{
    internal static bool Matches(string path, string? command)
    {
        if (command == null || !Path.IsPathFullyQualified(path) ||
            !string.Equals(Path.GetFileName(path), "cloudmusic.exe", StringComparison.OrdinalIgnoreCase)) return false;
        var prefix = "\"" + path + "\"";
        return command.StartsWith(prefix, StringComparison.OrdinalIgnoreCase) &&
            command[prefix.Length..].Trim().Equals("--webcmd=\"%1\"", StringComparison.OrdinalIgnoreCase);
    }

    internal static string? Handler(NeteaseProcess player)
    {
        try
        {
            if (!player.IsAlive()) return null;
            using var process = Process.GetProcessById(player.Id);
            string? exe = process.MainModule?.FileName;
            using var key = Registry.ClassesRoot.OpenSubKey(@"orpheus\shell\open\command");
            return exe != null && Matches(exe, key?.GetValue(null) as string) ? exe : null;
        }
        catch (Exception ex) when (ex is ArgumentException or InvalidOperationException or
            UnauthorizedAccessException or System.ComponentModel.Win32Exception or System.Security.SecurityException or IOException)
        {
            return null;
        }
    }

    internal static string? Url(string cmd, double seconds, MediaTrack track)
    {
        byte[] payload;
        if (cmd == "seek" && track.HasTimeline && double.IsFinite(seconds) && seconds >= 0 &&
            seconds <= track.Duration.TotalSeconds)
            payload = JsonSerializer.SerializeToUtf8Bytes(new { cmd, value = Math.Round(seconds, 3) });
        else if (cmd is "pause" or "resume" or "previous" or "next")
            payload = JsonSerializer.SerializeToUtf8Bytes(new { cmd });
        else return null;
        return "orpheus://" + Convert.ToBase64String(payload);
    }

    internal static bool Send(NeteaseProcess player, MediaTrack track, string cmd, double seconds)
    {
        var url = Url(cmd, seconds, track);
        if (url == null || Handler(player) is not { } exe) return false;
        // Never execute the registry command line. Use only the validated
        // image path and a single locally generated argument, without a shell.
        var info = new ProcessStartInfo(exe)
        {
            UseShellExecute = false, CreateNoWindow = true, WindowStyle = ProcessWindowStyle.Hidden,
            WorkingDirectory = Path.GetDirectoryName(exe)!
        };
        info.ArgumentList.Add("--webcmd=" + url);
        using var forwarded = Process.Start(info);
        return forwarded != null;
    }
}
