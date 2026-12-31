// From MoFeng2223/BrimDeck 3c2494d, src/BrimDeck.Core/Notices/WindowsNoticeApps.cs. Apache-2.0.
// Lens keeps native chat & AI toasts and the ordered text fields only. Browser,
// mail, caller, image and activation handling are deliberately excluded.
using System.IO;

namespace BrimDeck.Core.Notices;

internal static class WindowsNoticeApps
{
    internal enum NoticeCategory { Message, Task }
    internal sealed record Reading(string AppId, IReadOnlyList<string> Texts);
    internal sealed record Identity(string Source, string Title, string Body);

    private static readonly (string Prefix, NoticeCategory Category)[] Categories =
    [
        // Coding agents: their notifications say that a task finished or waits for the user.
        ("Claude_", NoticeCategory.Task), ("OpenAI.Codex_", NoticeCategory.Task), ("OpenAI.ChatGPT", NoticeCategory.Task),
        ("com.google.gemini.windows", NoticeCategory.Task), ("Anysphere.Cursor", NoticeCategory.Task),
    ];

    public static NoticeCategory Category(string appId)
    {
        foreach (var (prefix, category) in Categories)
            if (appId.StartsWith(prefix, StringComparison.OrdinalIgnoreCase)) return category;
        return NoticeCategory.Message;
    }

    // From BrimDeck.Core/Notices/NoticeIntake.cs.
    public static bool IsLocalWindowsPath(string path)
    {
        if (path.Length < 4 || !char.IsAsciiLetter(path[0]) || path[1] != ':' || path[2] is not ('\\' or '/')) return false;
        if (path.IndexOf(':', 2) >= 0 || path.Contains("..", StringComparison.Ordinal) || path.Contains("\\\\", StringComparison.Ordinal) || path.Contains("//", StringComparison.Ordinal)) return false;
        return path.IndexOfAny(['*', '?', '"', '<', '>', '|']) < 0;
    }

    // Require the Windows identity, never the display name, message or page title.
    // BrimDeck's category is broader than the desktop identities allowed by Lens.
    private static string? Source(string appId)
    {
        if (appId is "QQ") return "qq";
        if (appId is "WeChat" or "Weixin" or "Tencent.WeChat" or "Tencent.Weixin"
            or "TencentWeChatLimited.WeChatUWP_sdtnhv12zgd7a!App") return "wechat";
        if (IsLocalWindowsPath(appId) && !appId.Contains(@"\.\") && appId.IndexOfAny(['/', '\n', '\r', '\0']) < 0)
        {
            return Path.GetFileName(appId).ToLowerInvariant() switch
            {
                "qq.exe" => "qq",
                "weixin.exe" or "wechat.exe" => "wechat",
                _ => null
            };
        }
        if (appId is "Codex" or "OpenAI.Codex" or "ChatGPT" or "OpenAI.ChatGPT" or "OpenAI.ChatGPT-Desktop"
            or "Claude" or "Anthropic.Claude" or "com.squirrel.claude.Claude" or "Gemini" or "Cursor") return "ai";
        if (Category(appId) != NoticeCategory.Task) return null;
        if (appId is "Anysphere.Cursor" or "com.google.gemini.windows") return "ai";
        int bang = appId.IndexOf('!');
        if (bang < 0 || appId[..bang] is not ("OpenAI.Codex_2p2nqsd0c76g0" or "OpenAI.ChatGPT-Desktop_2p2nqsd0c76g0" or "Claude_pzs8sxrjxfjjc")) return null;
        string app = appId[(bang + 1)..];
        return app.Length is > 0 and <= 64 && app.All(c => char.IsAsciiLetterOrDigit(c) || c is '.' or '-') ? "ai" : null;
    }

    public static Identity? Identify(Reading reading)
    {
        if (Source(reading.AppId) is not { } source) return null;
        // As in WindowsNoticeSource, skip only empty elements. A repeated line
        // in the content still belongs to the message.
        var texts = reading.Texts.Select(text => text.Trim()).Where(text => text.Length > 0).ToList();
        string title = texts.Count > 0 ? texts[0] : "";
        string body = string.Join("\n", texts.Skip(1));
        if (body.Length == 0 || title.Length > 256)
        {
            title = "";
            body = string.Join("\n", texts);
        }
        return new(source, title, source == "wechat" ? WeChatRows.MessageText(body) : body);
    }
}
