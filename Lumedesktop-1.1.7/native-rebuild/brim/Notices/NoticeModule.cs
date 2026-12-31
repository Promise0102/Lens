// Lens adapter for BrimDeck's native WeChat/Windows notice readers.
// Account and flash handling adapted from MoFeng2223/BrimDeck 3c2494d,
// src/BrimDeck/Native/WeChatSource.cs (Apache-2.0). Lens schedules polling
// and checks consent, lock state, and Tencent signatures in the native worker.
using System.Text.Json;
using BrimDeck.Core.Notices;
using BrimDeck.Native;

internal static class NoticeModule
{
    private sealed class Account(nint window)
    {
        public readonly nint Window = window;
        public readonly WeChatReader Reader = new();
        public readonly WeChatWatch Watch = new();
        public long? FlashedAt;
    }

    private static readonly Dictionary<int, Account> Accounts = [];

    public static string Invoke(JsonElement request)
    {
        switch (request.GetProperty("op").GetString())
        {
            case "toast":
                string appId = request.GetProperty("appId").GetString() ?? "";
                var lines = request.GetProperty("lines").EnumerateArray().Select(x => x.GetString() ?? "").ToList();
                if (WindowsNoticeApps.Identify(new(appId, lines)) is not { } who) return "{}";
                return JsonSerializer.Serialize(new { source = who.Source, title = who.Title, body = who.Body });
            case "wechat":
                lock (Accounts) return Poll(request);
            case "clearChat":
                lock (Accounts) Accounts.Clear();
                return "{}";
            case "chatTest":
                return JsonSerializer.Serialize(new { ok = SelfTest() });
            default:
                return "{}";
        }
    }

    private static string Poll(JsonElement request)
    {
        // Missing/empty consent scope is fail-closed. Only previously verified
        // main process ids can be passed to UI Automation.
        HashSet<int> allowed = [];
        if (request.TryGetProperty("allowedPids", out var pids) && pids.ValueKind == JsonValueKind.Array)
            foreach (var p in pids.EnumerateArray())
                if (p.TryGetInt32(out var id) && id > 0) allowed.Add(id);
        var windows = WeChatReader.FindMains(allowed);
        foreach (var gone in Accounts.Keys.Where(id => windows.All(w => w.Pid != id)).ToList()) Accounts.Remove(gone);
        bool flash = request.TryGetProperty("flash", out var f) && f.ValueKind == JsonValueKind.True;
        int from = request.TryGetProperty("pid", out var source) && source.TryGetInt32(out int pid) ? pid : 0;
        var items = new List<object>();
        bool reading = false;
        foreach (var main in windows)
        {
            if (!Accounts.TryGetValue(main.Pid, out var account) || account.Window != main.Handle)
                Accounts[main.Pid] = account = new(main.Handle);
            if (flash && (from == 0 || from == main.Pid)) account.FlashedAt = Environment.TickCount64;
            if (WeChatReader.Validate(main) is not { Visible: true }) continue;
            if (account.Reader.Rows(main.Handle) is not { Count: > 0 } rows) continue;
            if (WeChatReader.Validate(main) is not { Visible: true }) continue;
            reading = true;
            bool flashed = account.FlashedAt is long at && Environment.TickCount64 - at <= WeChatWatch.Confirm.TotalMilliseconds;
            foreach (var row in account.Watch.Observe(rows, flashed, WeChatReader.InFront(main.Pid), DateTime.Now))
                items.Add(new { title = row.Name, body = row.Summary.Length > 0 ? row.Summary : "有新消息", pid = main.Pid });
        }
        return JsonSerializer.Serialize(new { reading, items });
    }

    // In-memory fixtures only. No desktop access and no changes to live state.
    private static bool SelfTest()
    {
        static WeChatRow Row(string name, string text, bool selected = false, string tags = "") =>
            WeChatRows.Parse("session_item_" + name, name + "\n" + text + "\n12:41\n" + tags, selected)!;
        var now = new DateTime(2026, 1, 1, 12, 41, 0);
        var watch = new WeChatWatch();
        WeChatRow[] baseline = [Row("项目组", "[3条] 原摘要"), Row("同学", "之前"), Row("交流", "之前", true)];
        if (watch.Observe(baseline, false, false, now).Count != 0) return false;
        WeChatRow[] next = [
            Row("项目组", "[4条]\n小林: 明天\n出发", tags: "已置顶"), Row("同学", "[1条] 到了"),
            Row("静音", "[2条] 无提醒", tags: "消息免打扰"), Row("订阅号", "[2条] 文章"),
            Row("交流", "刚刚更新", true), Row("提及", "[有人@我] [1条] 紧急", tags: "消息免打扰")];
        if (watch.Observe(next, false, false, now) is not
            [{ Summary: "小林: 明天\n出发" }, { Name: "同学" }, { Name: "提及", MentionsMe: true }]) return false;
        if (watch.Observe(next, true, false, now.AddSeconds(1)) is not [{ Name: "交流" }]) return false;
        if (watch.Observe(next, true, false, now.AddSeconds(2)).Count != 0) return false;
        if (watch.Observe([Row("同学", "[3条] 前台")], true, true, now).Count != 0) return false;
        var noBadge = new WeChatWatch();
        noBadge.Observe([Row("会话", "旧行")], false, false, now);
        if (noBadge.Observe([Row("会话", "新行")], false, false, now).Count != 0 ||
            noBadge.Observe([Row("会话", "新行")], true, false, now.AddSeconds(1)) is not [{ Summary: "新行" }] ||
            noBadge.Observe([Row("会话", "新行")], true, false, now.AddSeconds(2)).Count != 0) return false;
        if (Row("群", "[2条] 小林: 【照片】").Summary != "小林: [图片]" ||
            Row("好友", "[1条] [Voice message] 3秒").Summary != "[语音] 3秒" ||
            Row("好友", "[1条] [文件] 计划.txt").Summary != "[文件] 计划.txt" ||
            Row("好友", "[1条] 正文\n\n置顶\n12:00").Summary != "正文\n\n置顶\n12:00" ||
            Row("好友", "[1条] 图片发给我看看").Summary != "图片发给我看看") return false;
        return WindowsNoticeApps.Identify(new("QQ", ["群", "小林", "第一行", "第一行"])) is
                { Source: "qq", Title: "群", Body: "小林\n第一行\n第一行" }
            && WindowsNoticeApps.Identify(new("OpenAI.Codex_2p2nqsd0c76g0!App", ["完成"])) is
                { Source: "ai", Title: "", Body: "完成" }
            && WindowsNoticeApps.Identify(new("Tencent.Weixin", [])) is { Source: "wechat" }
            && WindowsNoticeApps.Identify(new("WeChat", ["群", "同学：[小视频]"])) is { Body: "同学：[视频]" }
            && WindowsNoticeApps.Identify(new("Chrome", ["Codex", "QQ"])) is null
            && WindowsNoticeApps.Identify(new(@"D:\QQMusic.exe", [])) is null;
    }
}
