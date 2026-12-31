global using System.IO;
global using System.Net.Http;
using System.Runtime.InteropServices;
using System.Text.Json;

namespace Lens.Brim;

// Called in-process on Lens worker threads. No socket, command line or files
// are used to exchange user data. The caller owns the returned UTF-8 block.
public static class Entry
{
    [UnmanagedCallersOnly]
    public static nint Invoke(nint data)
    {
        try
        {
            using var doc = JsonDocument.Parse(Marshal.PtrToStringUTF8(data)!);
            var request = doc.RootElement;
            string response = request.GetProperty("op").GetString() switch
            {
                "track" or "transport" or "cover" or "lookup" or "parse" or "stop" or "musicTest" => MusicModule.Invoke(request),
                "toastStart" or "toastPoll" or "toastStop" or "toastTest" => ToastEvents.Invoke(request),
                "wechat" or "toast" or "clearChat" or "chatTest" => NoticeModule.Invoke(request),
                _ => "{}"
            };
            return Marshal.StringToCoTaskMemUTF8(response);
        }
        catch (Exception) { return 0; }
    }
}
