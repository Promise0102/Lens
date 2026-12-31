using BrimDeck.Core.Notices;
using BrimDeck.Native;
using System.Runtime.InteropServices;
using System.Text.Json;

namespace Lens.Brim;

// Only the notification worker calls Invoke. Event callbacks carry identifiers,
// never bodies. Lens still requires access via UserNotificationListener.
internal sealed class ToastEvents
{
    private static ToastEvents? active;
    private readonly WindowsNoticeLogBatch batch = new();
    private WindowsNoticeLog? log;
    private volatile bool broken;

    [DllImport("user32.dll")]
    private static extern bool PostThreadMessageW(uint thread, uint message, nuint wParam, nint lParam);

    public static string Invoke(JsonElement request)
    {
        switch (request.GetProperty("op").GetString())
        {
            case "toastPoll": return active?.Poll() ?? "{}";
            case "toastTest":
                var test = new ToastEvents();
                foreach (int id in new[] { 30, 12, 30, 17 })
                    test.batch.Add(WindowsNoticeTriggers.Parse(WindowsNoticeTriggers.Delivered, "toast", "QQ", id));
                test.batch.Add(WindowsNoticeTriggers.Parse(WindowsNoticeTriggers.Delivered, "toast", "other", 17));
                return test.Poll();
        }
        active?.log?.Dispose();
        active = null;
        if (request.GetProperty("op").GetString() == "toastStop" || !WindowsNoticeLog.Enabled()) return "{}";

        var next = new ToastEvents();
        uint thread = request.GetProperty("thread").GetUInt32();
        uint wake = request.GetProperty("wake").GetUInt32();
        next.log = WindowsNoticeLog.Start(change =>
        {
            lock (next.batch) if (!next.batch.Add(change)) return;
            PostThreadMessageW(thread, wake, 0, 0);
        }, () => { next.broken = true; PostThreadMessageW(thread, wake, 0, 0); });
        if (next.log == null) return "{}";
        active = next;
        return JsonSerializer.Serialize(new { running = true });
    }

    private string Poll()
    {
        if (broken) return "{}";
        var items = new List<object>();
        lock (batch)
        {
            while (batch.TryNext(out uint id, out var app))
            {
                items.Add(new { id, app });
                batch.CompleteIds(id);
            }
            var snapshot = batch.Snapshot();
            batch.CompleteReconcile(snapshot.ReconcileVersion);
            return JsonSerializer.Serialize(new { running = true, items, reconcile = snapshot.Reconcile });
        }
    }
}
