// From MoFeng2223/BrimDeck 3c2494d, src/BrimDeck.Core/Notices/WeChatRows.cs. Apache-2.0.
// Lens keeps the row parser and change detection, emitting title/body only.
// The native inbox owns history. The watcher retains only the latest row per
// conversation for comparison. Keep message line breaks and map media labels.
using System.Text.RegularExpressions;

namespace BrimDeck.Core.Notices;

// One row of desktop WeChat's chat list, as the row's accessible name words it (WeChat 4.2.0.13, read 2026-11-24):
//   <chat>\n[<n>条] <latest message>\n<time>\n消息免打扰\n
// The count, the mute line and "已置顶" are there only when they apply; the count may stand on a line of its own, and a long
// message runs over several lines. A group's message starts with its sender ("小林: 好的"). The row's id is "session_item_"
// and the chat's name, so two chats of one name cannot be told apart. Only the latest message of a chat is ever there.
internal sealed record WeChatRow(string Name, int Unread, string Summary, string Time, bool Muted, bool MentionsMe, bool Selected)
{
    // Rows that stand for many accounts or chats at once; nothing is reported for them.
    private static readonly HashSet<string> Folders = new(StringComparer.OrdinalIgnoreCase)
    {
        "公众号", "服务号", "订阅号", "订阅号消息", "折叠的聊天", "折叠置顶聊天", "Official Accounts", "Service Accounts", "Subscriptions", "Folded Chats"
    };
    public bool Folder => Folders.Contains(Name);
}

internal static partial class WeChatRows
{
    public const string IdPrefix = "session_item_";
    public const string ListId = "session_list";
    // The count stops growing here ("[99+条]").
    public const int UnreadCap = 99;
    private static readonly string[] MuteMarks = ["消息免打扰", "Mute Notifications", "Muted"];
    private static readonly string[] PinMarks = ["已置顶", "置顶", "Sticky on Top", "Pinned"];
    private static readonly string[] MentionMarks = ["[有人@我]", "[Mentioned you]", "[You were mentioned]"];

    [GeneratedRegex(@"^\[([0-9]{1,4})\+?条\]\s*")] private static partial Regex UnreadMark();
    // "12:41", "11/23", "2026/11/23", "昨天", "星期一", "Yesterday", "Monday", each perhaps with a time of day after it.
    [GeneratedRegex(@"^(?:(?:昨天|前天|星期[一二三四五六日天]|Yesterday|(?:Mon|Tues|Wednes|Thurs|Fri|Satur|Sun)day|\d{1,4}/\d{1,2}(?:/\d{1,4})?)(?:\s+\d{1,2}:\d{2})?|\d{1,2}:\d{2}(?:\s?[AaPp][Mm])?)$")]
    private static partial Regex TimeLine();
    [GeneratedRegex(@"^([01]?[0-9]|2[0-3]):([0-5][0-9])$")] private static partial Regex ClockTime();

    // The row a name and an id say; null for an element that is not a chat's row.
    public static WeChatRow? Parse(string? id, string? name, bool selected)
    {
        if (id is null || !id.StartsWith(IdPrefix, StringComparison.Ordinal) || string.IsNullOrEmpty(name)) return null;
        var lines = name.ReplaceLineEndings("\n").Split('\n');
        // The id carries the chat's name whole; the first line is the same name.
        string chat = id[IdPrefix.Length..].Trim() is { Length: > 0 } fromId ? fromId : lines[0].Trim();
        if (chat.Length == 0) return null;
        // Only consume badges in the metadata suffix. A line such as "置顶"
        // inside a message, and empty lines between paragraphs, are content.
        int end = lines.Length;
        bool muted = false;
        while (end > 1)
        {
            string tag = lines[end - 1].Trim();
            if (MuteMarks.Contains(tag, StringComparer.OrdinalIgnoreCase)) muted = true;
            else if (tag.Length > 0 && !PinMarks.Contains(tag, StringComparer.OrdinalIgnoreCase)) break;
            end--;
        }
        string time = "";
        if (end > 1 && TimeLine().IsMatch(lines[end - 1].Trim())) time = lines[--end].Trim();
        string summary = string.Join('\n', lines, 1, end - 1).Trim();
        // The count and the mention mark lead the message, in either order; the mark stays part of the words.
        string mention = Mention(summary);
        summary = summary[mention.Length..].TrimStart();
        int unread = 0;
        if (UnreadMark().Match(summary) is { Success: true } mark)
        {
            unread = Math.Min(int.Parse(mark.Groups[1].ValueSpan), UnreadCap);
            summary = summary[mark.Length..];
        }
        if (mention.Length == 0) { mention = Mention(summary); summary = summary[mention.Length..].TrimStart(); }
        return new WeChatRow(chat, unread, (mention + " " + MessageText(summary)).Trim(), time, muted, mention.Length > 0, selected);
    }

    // Normalize only an explicit media tag, alone or after a group sender.
    // Keep the sender, caption, duration and filename. Plain text stays verbatim.
    public static string MessageText(string text)
    {
        int start = 0;
        int colon = text.IndexOfAny([':', '：', '\n']);
        if (colon is > 0 and <= 128 && text[colon] != '\n' && text[0] is not ('[' or '【' or '［'))
        {
            start = colon + 1;
            while (start < text.Length && char.IsWhiteSpace(text[start])) start++;
        }
        if (start >= text.Length) return text;
        char close = text[start] switch { '[' => ']', '【' => '】', '［' => '］', _ => '\0' };
        if (close == '\0') return text;
        int end = text.IndexOf(close, start + 1);
        if (end < 0 || end - start > 24) return text;
        string? kind = text[(start + 1)..end].Trim().ToLowerInvariant() switch
        {
            "图片" or "图片消息" or "照片" or "image" or "photo" or "picture" => "图片",
            "语音" or "语音消息" or "语音信息" or "voice" or "voice message" => "语音",
            "视频" or "视频消息" or "小视频" or "短视频" or "video" => "视频",
            "文件" or "文件消息" or "file" => "文件",
            "表情" or "表情包" or "动画表情" or "自定义表情" or "sticker" or "emoji" => "表情",
            "位置" or "location" => "位置",
            "名片" or "个人名片" or "contact card" => "名片",
            "链接" or "link" => "链接",
            "小程序" or "mini program" => "小程序",
            _ => null
        };
        return kind is null ? text : text[..start] + "[" + kind + "]" + text[(end + 1)..];
    }

    private static string Mention(string summary)
        => MentionMarks.FirstOrDefault(text => summary.StartsWith(text, StringComparison.OrdinalIgnoreCase)) is { } found ? summary[..found.Length] : "";

    // Whether a row's time is a time of day within a few minutes of now: a message that has just arrived.
    public static bool JustNow(string time, DateTime now)
    {
        if (ClockTime().Match(time) is not { Success: true } match) return false;
        int minutes = int.Parse(match.Groups[1].ValueSpan) * 60 + int.Parse(match.Groups[2].ValueSpan);
        int gap = Math.Abs(minutes - (now.Hour * 60 + now.Minute));
        return Math.Min(gap, 24 * 60 - gap) <= 2;
    }
}

// Tells new messages from one reading of WeChat's chat list to the next. The list says only each chat's latest message and how
// many are unread, so a message is new when a chat's unread count grew. The first reading is only remembered. Two more cases:
// a chat first seen with unread messages counts when its time is this minute (it moved up into view with the message), and the
// chat that is open in WeChat, which may keep no count, counts when its latest message changed within Confirm of a flash of
// WeChat's taskbar button (flashed), whichever of the two is seen first. A muted chat tells only of a message that mentions the
// user, a row standing for many accounts tells nothing, and nothing is told while the user is in WeChat. Each message is a
// notice of its own under the chat's name, so the notices page lists a chat's messages together. One thread at a time.
internal sealed class WeChatWatch
{
    public static readonly TimeSpan Confirm = TimeSpan.FromSeconds(3);
    private const int MaxRemembered = 400;
    private readonly Dictionary<string, (WeChatRow Row, long Order)> _seen = new(StringComparer.Ordinal);
    // The open chat whose latest message changed without a count, waiting for a flash to say it was a message for the user.
    private (string Name, DateTime At)? _waiting;
    private bool _primed;
    private long _order;

    public IReadOnlyList<WeChatRow> Observe(IReadOnlyList<WeChatRow> rows, bool flashed, bool inWeChat, DateTime now)
    {
        var incoming = new List<WeChatRow>();
        if (_waiting is { } stale && (now - stale.At > Confirm || now < stale.At)) _waiting = null;
        foreach (var row in rows)
        {
            if (row.Folder) continue;
            bool known = _seen.TryGetValue(row.Name, out var last);
            _seen[row.Name] = (row, ++_order);
            if (!_primed || inWeChat) continue;
            bool changed = known && (row.Summary != last.Row.Summary || row.Time != last.Row.Time);
            bool grew = known ? row.Unread > last.Row.Unread || row.Unread >= WeChatRows.UnreadCap && changed : row.Unread > 0 && WeChatRows.JustNow(row.Time, now);
            bool open = false;
            // Some WeChat builds omit the badge on a single message. Only
            // associate a known, freshly changed row with a real app flash.
            // An initial list, a scrolled-in old row or a clock change alone
            // is not a new message.
            bool waiting = _waiting?.Name == row.Name;
            bool fresh = known && row.Summary.Length > 0 && row.Summary != last.Row.Summary &&
                         WeChatRows.JustNow(row.Time, now);
            if (!grew && row.Unread == 0 && (row.Selected && changed || fresh || waiting))
            {
                open = flashed;
                _waiting = flashed ? null : changed ? (row.Name, now) : _waiting;
            }
            if (!(grew || open) || row.Muted && !row.MentionsMe) continue;
            incoming.Add(row);
        }
        _primed = true;
        if (_seen.Count > MaxRemembered)
            foreach (var old in _seen.OrderBy(pair => pair.Value.Order).Take(_seen.Count - MaxRemembered).Select(pair => pair.Key).ToList()) _seen.Remove(old);
        return incoming;
    }
}
