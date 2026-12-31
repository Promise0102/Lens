// BrimDeck, Apache-2.0. See licenses/BrimDeck-LICENSE.txt.
// https://github.com/MoFeng2223/BrimDeck/blob/3c2494d965315427f25feaa84560073f6a4c19d6/src/BrimDeck.Core/Lyrics.cs
// Lens subset: LRC, YRC, timing, credits, translations and a NetEase-only lookup. Native Lens owns display and caching.
using System.Globalization;
using System.Net;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace BrimDeck.Core;

// A word of a timed line (Karaoke): the second it is sung, how many characters of the line it covers, and how long it is
// sung (0 where the lyric does not say: the word then lasts until the next one). The words keep the order they are sung,
// so each lights up as its time passes.
public sealed record LyricWord(double Time, int Count, double Duration = 0);
// Lines without per-word times carry no Words (null): they are shown whole, with no Karaoke highlighting.
// Translation is the line in the listener's language (a Chinese translation of a foreign song), empty when there is none.
public sealed record LyricLine(double Seconds, string Text, IReadOnlyList<LyricWord>? Words = null, string Translation = "");
public sealed partial record Lyrics(IReadOnlyList<LyricLine> Lines, bool Synced, string Source, bool Instrumental = false)
{
    public static Lyrics Empty { get; } = new([], true, "");
    // A pause between lines shorter than this many seconds keeps the line before it shown; a longer one is shown as "♪".
    public const double Gap = 5;
    public static Lyrics Parse(string? lrc, string? plain, double duration, string source, bool instrumental = false)
    {
        var result = new List<LyricLine>();
        double offset = 0;
        var offsetMatch = OffsetRegex().Match(lrc ?? "");
        if (offsetMatch.Success && double.TryParse(offsetMatch.Groups[1].Value, CultureInfo.InvariantCulture, out var ms)) offset = ms / 1000;
        foreach (var row in (lrc ?? "").Split('\n'))
        {
            if (ParseCredit(row, offset) is { } credit) { result.Add(credit); continue; }
            var stamps = StampRegex().Matches(row);
            if (stamps.Count == 0) continue;
            // Word-timed LRC puts a <mm:ss.xx> tag before each word; the tags are dropped, and the words are
            // kept so the line can light up as it is sung (Karaoke). The same words are kept with every line a row stamps.
            var words = WordTimedRows(row[(stamps[^1].Index + stamps[^1].Length)..], offset, out string text);
            foreach (Match stamp in stamps)
                result.Add(new(Math.Max(0, StampSeconds(stamp) + offset), text, words));
        }
        if (result.Count > 0) return Timed(result, source, instrumental);
        var lines = (plain ?? "").Split('\n').Select(l => l.Trim()).Where(l => l.Length > 0).ToArray();
        if (lines.Length == 0) return new([], true, source, instrumental);
        if (InstrumentalNotice(lines)) return new([], true, source, true);
        // Plain lyrics have no timing information; retain their order for manual scrolling.
        return new(lines.Select(line => new LyricLine(0, line)).ToArray(), false, source, instrumental);
    }
    // A timestamp match carries minutes, seconds and an optional fraction; shared by the line and word tags.
    internal static double StampSeconds(Match stamp)
    {
        double time = int.Parse(stamp.Groups[1].Value) * 60 + int.Parse(stamp.Groups[2].Value);
        if (stamp.Groups[3].Success) time += double.Parse("0." + stamp.Groups[3].Value, CultureInfo.InvariantCulture);
        return time;
    }
    // A translation lyric (NetEase's tlyric, QQ's trans) is an LRC on the same clock as the lyric it translates, or rows of
    // words in the lyric's language. Each translation row is paired with the lyric line whose time it is nearest to (within
    // Tolerance), so a row a few hundredths apart from its line still lands on it. Lines left bare have no translation.
    internal static Lyrics WithTranslations(Lyrics lyrics, string? translation)
    {
        if (string.IsNullOrWhiteSpace(translation) || !lyrics.Synced || lyrics.Lines.Count == 0) return lyrics;
        var rows = Parse(translation, null, 0, lyrics.Source).Lines;
        const double Tolerance = .6;
        var lines = lyrics.Lines.ToArray();
        int i = 0;
        double best = double.PositiveInfinity;
        bool any = false;
        foreach (var row in rows)
        {
            if (row.Text.Length == 0 || row.Text == "//") continue;
            while (i + 1 < lines.Length && Math.Abs(lines[i + 1].Seconds - row.Seconds) <= Math.Abs(lines[i].Seconds - row.Seconds))
            { i++; best = double.PositiveInfinity; }
            double distance = Math.Abs(lines[i].Seconds - row.Seconds);
            if (distance > Tolerance || distance >= best || lines[i].Text.Length == 0 || row.Text == lines[i].Text) continue;
            lines[i] = lines[i] with { Translation = row.Text };
            best = distance;
            any = true;
        }
        return any ? lyrics with { Lines = lines } : lyrics;
    }
    private static LyricLine? ParseCredit(string row, double offset)
    {
        if (!row.TrimStart().StartsWith('{')) return null;
        try
        {
            using var json = JsonDocument.Parse(row);
            var root = json.RootElement;
            // TryGetDouble throws InvalidOperationException on a string or null, which JsonException does not cover:
            // check the kind first so a malformed "t" is skipped and the rest of the lyric still parses.
            if (!root.TryGetProperty("t", out var time) || time.ValueKind != JsonValueKind.Number || !time.TryGetDouble(out double milliseconds) || !double.IsFinite(milliseconds)
                || !root.TryGetProperty("c", out var parts) || parts.ValueKind != JsonValueKind.Array) return null;
            var text = string.Concat(parts.EnumerateArray().Where(p => p.ValueKind == JsonValueKind.Object)
                .Select(p => p.TryGetProperty("tx", out var tx) && tx.ValueKind == JsonValueKind.String ? tx.GetString() : "")).Trim();
            return text.Length == 0 ? null : new(Math.Max(0, milliseconds / 1000 + offset), text);
        }
        catch (JsonException) { return null; }
    }
    // Some LRC files put a blank line wherever a line ends before the next one starts, often less than a second ahead of it.
    // A blank line the next line follows within Gap seconds is dropped, so the line before it stays shown through the pause.
    internal static List<LyricLine> WithoutShortGaps(List<LyricLine> lines)
    {
        var kept = new List<LyricLine>(lines.Count);
        double? next = null;
        for (int i = lines.Count - 1; i >= 0; i--)
        {
            bool blank = string.IsNullOrWhiteSpace(lines[i].Text);
            if (blank && next is { } start && start - lines[i].Seconds < Gap) continue;
            kept.Add(lines[i]);
            if (!blank) next = lines[i].Seconds;
        }
        kept.Reverse();
        return kept;
    }
    // Word-timed LRC puts a <mm:ss.xx> tag before each word, its time on the song's clock. The characters a word
    // covers run from its tag up to the next tag (or the line's end); a tag with no characters before the next one
    // is a time boundary that closes the word before it. The text before the first tag has no word time of its own;
    // it is kept in the line and carried by the first word so no character is lost from the shown line. Without tags
    // the whole line is returned as its text and no words.
    private static IReadOnlyList<LyricWord>? WordTimedRows(string seed, double offset, out string text)
    {
        var matches = WordTagRegex().Matches(seed);
        if (matches.Count == 0) { text = seed.Trim(); return null; }
        var words = new List<LyricWord>();
        var builder = new StringBuilder();
        // Everything before the first tag precedes any word time. Keep it in the text, and let the first word
        // carry those characters: it gets no invented time of its own, but its characters still sweep in order.
        int lead = matches[0].Index;
        builder.Append(seed, 0, lead);
        for (int i = 0; i < matches.Count; i++)
        {
            var match = matches[i];
            string fragment = seed[(match.Index + match.Length)..(i + 1 < matches.Count ? matches[i + 1].Index : seed.Length)];
            double time = Math.Max(0, StampSeconds(match) + offset);
            if (fragment.Length == 0)
            {
                // A tag with no text is the end of the word before it: give that word a duration so the sweep
                // crosses it until this boundary instead of finishing the moment the word starts.
                if (words.Count > 0 && words[^1].Duration <= 0 && time > words[^1].Time)
                    words[^1] = words[^1] with { Duration = time - words[^1].Time };
                continue;
            }
            words.Add(new LyricWord(time, fragment.Length + lead));
            lead = 0;
            builder.Append(fragment);
        }
        text = builder.ToString().Trim();
        // A line trimmed about its text is trimmed about its words as well, so they cover exactly the shown line:
        // the whitespace dropped at a side comes off the first (or last) word that carried it.
        if (words.Count > 0 && text.Length < builder.Length)
        {
            int droppedLead = 0;
            while (droppedLead < builder.Length && char.IsWhiteSpace(builder[droppedLead])) droppedLead++;
            int droppedTrail = 0;
            while (droppedTrail < builder.Length - droppedLead && char.IsWhiteSpace(builder[^(1 + droppedTrail)])) droppedTrail++;
            if (droppedLead > 0) words[0] = words[0] with { Count = Math.Max(0, words[0].Count - droppedLead) };
            if (droppedTrail > 0) words[^1] = words[^1] with { Count = Math.Max(0, words[^1].Count - droppedTrail) };
        }
        return words.Count > 0 ? words : null;
    }
    // NetEase yrc lyrics give a song word at a time. A row opens a line with its start and its whole length in
    // milliseconds, then each word with the time it is sung on the song's clock, how long it is sung and, after a
    // fixed third field, the word itself: [17400,2080](17400,300,0)被(17700,300,0)我. The words let a line light
    // up as it is sung (Karaoke). A row without a comma after its start is an ordinary LRC line, which some
    // replies mix into the yrc field.
    public static Lyrics ParseYrc(string? yrc, double duration, string source, bool instrumental = false)
    {
        if (string.IsNullOrWhiteSpace(yrc)) return new([], true, source, instrumental);
        double offset = 0;
        var offsetMatch = OffsetRegex().Match(yrc);
        if (offsetMatch.Success && double.TryParse(offsetMatch.Groups[1].Value, CultureInfo.InvariantCulture, out var ms)) offset = ms / 1000;
        static bool Milliseconds(string value, out double seconds)
        {
            seconds = 0;
            return long.TryParse(value, NumberStyles.None, CultureInfo.InvariantCulture, out long raw) && (seconds = raw / 1000d) >= 0;
        }
        var result = new List<LyricLine>();
        foreach (var row in yrc.Split('\n'))
        {
            if (ParseCredit(row, offset) is { } credit) { result.Add(credit); continue; }
            string line = row.Trim();
            if (line.Length == 0 || line[0] != '[' || line.IndexOf(']') < 0) continue;
            int close = line.IndexOf(']');
            string header = line[1..close];
            string tail = line[(close + 1)..];
            // A row without a comma holds an ordinary LRC line, kept without word timings.
            if (header.IndexOf(',') < 0)
            {
                var stamp = StampRegex().Match(line);
                if (!stamp.Success) continue;
                double time = int.Parse(stamp.Groups[1].Value) * 60 + int.Parse(stamp.Groups[2].Value);
                if (stamp.Groups[3].Success) time += double.Parse("0." + stamp.Groups[3].Value, CultureInfo.InvariantCulture);
                result.Add(new(Math.Max(0, time + offset), tail.Trim()));
                continue;
            }
            // A word's token holds the time it is sung and its duration, with a fixed third field; the word follows
            // it, from the token's end up to the next token or the row's end. The duration is kept with the word, so the
            // sweep can cross it a character at a time rather than lighting it whole (LyricSweep).
            var words = new List<LyricWord>();
            var builder = new StringBuilder();
            for (int position = 0; ;)
            {
                if (tail.IndexOf('(', position) != position) break;
                int tokenEnd = tail.IndexOf(')', position + 1);
                if (tokenEnd < 0) break;
                var fields = tail[(position + 1)..tokenEnd].Split(',');
                if (fields.Length < 2 || !Milliseconds(fields[0], out double at)) break;
                Milliseconds(fields[1], out double sung);
                // The next word starts at the next whole token: a word may hold a "(" of its own ("Crying(Live)").
                int next = YrcTokenRegex().Match(tail, tokenEnd + 1) is { Success: true } token ? token.Index : -1;
                string fragment = next < 0 ? tail[(tokenEnd + 1)..] : tail[(tokenEnd + 1)..next];
                position = next < 0 ? tail.Length : next;
                if (fragment.Length == 0) continue;
                words.Add(new LyricWord(Math.Max(0, at + offset), fragment.Length, sung));
                builder.Append(fragment);
            }
            if (words.Count == 0) continue;
            string text = builder.ToString();
            // A trailing space a line draws at its end is dropped with the word that carried it, so the words
            // cover exactly the shown line.
            int trailing = text.Length - text.TrimEnd(' ', '\t').Length;
            if (trailing > 0) { text = text[..^trailing]; words[^1] = words[^1] with { Count = Math.Max(0, words[^1].Count - trailing) }; }
            int comma = header.IndexOf(',');
            if (comma < 0 || text.Length == 0 || !Milliseconds(header[..comma], out double start)) continue;
            result.Add(new(Math.Max(0, start + offset), text, words));
        }
        return Timed(result, source, instrumental);
    }

    private static Lyrics Timed(List<LyricLine> rows, string source, bool instrumental)
    {
        // A timestamped status is not a lyric. Keep the gap in a mixed response,
        // but let the next source try if the whole response is just a status.
        for (int i = 0; i < rows.Count; i++)
            if (rows[i].Text.Trim() is "暂无歌词" or "无歌词" or "没有歌词" or "暂无滚动歌词" or "歌词加载中" or "正在加载歌词")
                rows[i] = new(rows[i].Seconds, "");
        if (rows.All(row => string.IsNullOrWhiteSpace(row.Text))) return new([], true, source, instrumental);
        if (InstrumentalNotice(rows.Select(row => row.Text))) return new([], true, source, true);
        return new(WithoutShortGaps([.. rows.OrderBy(row => row.Seconds).Distinct()]), true, source, instrumental);
    }
    // QQ Music, NetEase and KuGou give a song without words a lyric of only credits ("作曲 : Yiruma") and a notice such as
    // "纯音乐，请欣赏" or "此歌曲为没有填词的纯音乐，请您欣赏"; such a lyric is the song's mark as instrumental. A notice worded
    // otherwise is not recognised, and its lines are shown as a lyric.
    internal static bool InstrumentalNotice(IEnumerable<string> lines)
    {
        var texts = lines.Select(text => text.Trim()).Where(text => text.Length > 0).ToArray();
        static bool Notice(string text) => text.Contains("纯音乐", StringComparison.Ordinal) && text.Contains("欣赏", StringComparison.Ordinal);
        return texts.Any(Notice) && texts.All(text => Notice(text) || CreditRegex().IsMatch(text));
    }
    [GeneratedRegex(@"\[offset:([+-]?\d+)\]", RegexOptions.IgnoreCase)] internal static partial Regex OffsetRegex();
    [GeneratedRegex(@"\(\d{1,10},\d{1,10},-?\d{1,10}\)")] internal static partial Regex YrcTokenRegex();
    [GeneratedRegex(@"\[(\d{1,3}):(\d{2})(?:[.:](\d{1,3}))?\]")] internal static partial Regex StampRegex();
    [GeneratedRegex(@"<(\d{1,3}):(\d{2})(?:[.:](\d{1,3}))?>")] internal static partial Regex WordTagRegex();
    [GeneratedRegex(@"\A[^:：]{1,16}[:：]")] private static partial Regex CreditRegex();
}

internal sealed partial class LyricsService(HttpClient _http)
{
    public const int MaxResponseBytes = 2 * 1024 * 1024;
    private const int MaxRedirects = 2;
    // Lens supplies the online permission and lookup deadline. A numeric song ID
    // from the client is authoritative, so it does not require artist or duration.
    public async Task<Lyrics> FindAsync(MediaTrack track, CancellationToken token)
    {
        long id = NeteaseSongId(track.SongId);
        if (id > 0)
        {
            var own = await FindNeteaseId(id, track.Duration.TotalSeconds, token);
            if (own.Instrumental || own.Lines.Count > 0) return own;
        }
        if (string.IsNullOrWhiteSpace(track.Title) || (string.IsNullOrWhiteSpace(track.Artist) && track.Duration == TimeSpan.Zero))
            return Lyrics.Empty;
        return await FindNetease(track, token, id);
    }
    private async Task<JsonElement?> Get(string url, CancellationToken token)
    {
        for (int attempt = 0; attempt < 2; attempt++)
        {
            using var timeout = CancellationTokenSource.CreateLinkedTokenSource(token);
            timeout.CancelAfter(TimeSpan.FromSeconds(8));
            try
            {
                var address = new Uri(url);
                for (int redirects = 0; ; redirects++)
                {
                    using var request = new HttpRequestMessage(HttpMethod.Get, address);
                    request.Headers.UserAgent.ParseAdd("Lens/1.1");
                    if (address.Host == "music.163.com") request.Headers.Referrer = new Uri("https://music.163.com/");
                    using var response = await _http.SendAsync(request, HttpCompletionOption.ResponseHeadersRead, timeout.Token);
                    if ((int)response.StatusCode is >= 300 and < 400)
                    {
                        // Only to HTTPS on the same host, and only a few times: a lookup never ends up somewhere else.
                        if (redirects >= MaxRedirects || response.Headers.Location is not { } location) return null;
                        var next = location.IsAbsoluteUri ? location : new Uri(address, location);
                        if (!next.IsDefaultPort || next.UserInfo.Length > 0 || next.Scheme != Uri.UriSchemeHttps || !string.Equals(next.Host, address.Host, StringComparison.OrdinalIgnoreCase)) return null;
                        address = next;
                        continue;
                    }
                    if (response.StatusCode == HttpStatusCode.NotFound) return null;
                    response.EnsureSuccessStatusCode();
                    if (response.Content.Headers.ContentLength > MaxResponseBytes) return null;
                    await using var stream = await response.Content.ReadAsStreamAsync(timeout.Token);
                    var body = await ReadLimitedAsync(stream, timeout.Token);
                    if (body is null) return null;
                    // As a stream, which skips a byte order mark the way reading the response directly did.
                    using var json = JsonDocument.Parse(new MemoryStream(body, writable: false));
                    return json.RootElement.Clone();
                }
            }
            catch (Exception ex) when (ex is HttpRequestException or JsonException || ex is OperationCanceledException && !token.IsCancellationRequested)
            {
                bool temporary = ex is JsonException or OperationCanceledException || ex is HttpRequestException http &&
                    (http.StatusCode is null or HttpStatusCode.RequestTimeout || (int)http.StatusCode >= 500);
                if (attempt != 0 || !temporary) return null;
                await Task.Delay(200, token);
            }
        }
        return null;
    }
    // The reply, or null once it is larger than MaxResponseBytes, whatever its declared length said.
    private static async Task<byte[]?> ReadLimitedAsync(Stream stream, CancellationToken token)
    {
        using var buffer = new MemoryStream();
        var chunk = new byte[16384];
        int read;
        while ((read = await stream.ReadAsync(chunk, token)) > 0)
        {
            if (buffer.Length + read > MaxResponseBytes) return null;
            buffer.Write(chunk, 0, read);
        }
        return buffer.ToArray();
    }
    private static string Str(JsonElement element, string name) => element.ValueKind == JsonValueKind.Object && element.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String ? value.GetString() ?? "" : "";
    private static double Num(JsonElement element, string name) => element.ValueKind == JsonValueKind.Object && element.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.Number && value.TryGetDouble(out var number) ? number : 0;
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern int LCMapStringEx(string locale, uint flags, string source, int sourceLength,
        StringBuilder destination, int destinationLength, IntPtr version, IntPtr reserved, IntPtr sortHandle);
    // LCMAP_SIMPLIFIED_CHINESE.
    private const uint SimplifiedChinese = 0x02000000;
    private static string Simplify(string value)
    {
        if (value.Length == 0) return value;
        var result = new StringBuilder(value.Length + 1);
        return LCMapStringEx("zh-CN", SimplifiedChinese, value, -1, result, result.Capacity, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero) > 0 ? result.ToString() : value;
    }

    private static string Normalize(string value) => NormalizeRegex().Replace(value, "").ToUpperInvariant();
    // Players and providers write one name in either script (李耀陽, 李耀阳); names are compared in simplified Chinese.
    internal static string MatchText(string value) => Normalize(Simplify(value));

    // How well a provider's song fits the track; a lower one fits better. Title 0: the same title; 1: the same title once a
    // note at the end of either is removed ("(Live)", "【DJ版】", "- Remastered 2011", "feat. …"), that is another version of
    // the song, taken only when no result has the title itself. Artists 0: all the track's artists; 1: some of them.
    internal readonly record struct Fit(int Title, int Artists, double Gap);
    // A song whose title marks it as without words ("(伴奏)", "Instrumental") is not the sung track (measured: an accompaniment
    // lasts as long as the song to the second, so the length does not tell them apart).
    [GeneratedRegex(@"[\s\p{P}\p{S}]")] private static partial Regex NormalizeRegex();
    [GeneratedRegex(@"伴奏|纯音乐|instrumental|karaoke|off\s*vocal", RegexOptions.IgnoreCase)] private static partial Regex WordlessRegex();
    [GeneratedRegex(@"\s*(?:\([^()]*\)|（[^（）]*）|\[[^\[\]]*\]|【[^【】]*】)\s*$")] private static partial Regex TrailingNoteRegex();
    [GeneratedRegex(@"\s+(?:feat\.?|ft\.|featuring)\s.*$", RegexOptions.IgnoreCase)] private static partial Regex FeaturedNoteRegex();
    [GeneratedRegex(@"\s[-–—]\s.*(?:remaster|live|version|edit|mix|mono|stereo|acoustic|版|现场|重制)[^-–—]*$", RegexOptions.IgnoreCase)] private static partial Regex VersionNoteRegex();
    [GeneratedRegex(@"\s*(?:[/、,，&;；]|\s(?:feat\.?|ft\.|featuring)\s)\s*", RegexOptions.IgnoreCase)] private static partial Regex ArtistSplitRegex();
    internal static string BareTitle(string title)
    {
        string text = title.Trim();
        while (true)
        {
            string next = VersionNoteRegex().Replace(FeaturedNoteRegex().Replace(TrailingNoteRegex().Replace(text, ""), ""), "").Trim();
            // A title that is all note ("(Untitled)") stays as it is.
            if (next == text || next.Length == 0) return text;
            text = next;
        }
    }
    private static string[] ArtistNames(string artist) => [.. ArtistSplitRegex().Split(artist)
        .Select(MatchText).Where(name => name.Length > 0).Distinct()];
    // seconds: the song's length at the provider. A track with no artist (some players report none) is told by its title and
    // length alone; FindAsync asks for none without a length.
    internal static Fit? FitOf(MediaTrack track, string title, string artist, double seconds)
    {
        double gap = 0;
        if (track.Duration.TotalSeconds > 0 && (gap = Math.Abs(seconds - track.Duration.TotalSeconds)) > 2) return null;
        if (WordlessRegex().IsMatch(title) && !WordlessRegex().IsMatch(track.Title)) return null;
        string expected = MatchText(track.Title), found = MatchText(title);
        int titleFit = expected.Length > 0 && expected == found ? 0 : MatchText(BareTitle(track.Title)) is { Length: > 0 } bare && bare == MatchText(BareTitle(title)) ? 1 : -1;
        if (titleFit < 0) return null;
        var names = ArtistNames(track.Artist);
        if (names.Length == 0) return new(titleFit, 0, gap);
        var theirs = ArtistNames(artist);
        int shared = names.Count(name => theirs.Any(other => other.Contains(name, StringComparison.Ordinal) || name.Contains(other, StringComparison.Ordinal)));
        return shared == 0 ? null : new(titleFit, shared == names.Length ? 0 : 1, gap);
    }
    // The items that fit the track, the best first; items that fit equally keep their order.
    private static IEnumerable<T> Fitting<T>(MediaTrack track, IEnumerable<T> items, Func<T, (string Title, string Artist, double Seconds)> song) =>
        items.Select(item => (Item: item, Fit: song(item) is var (title, artist, seconds) ? FitOf(track, title, artist, seconds) : null))
            .Where(row => row.Fit is not null).OrderBy(row => row.Fit!.Value.Title).ThenBy(row => row.Fit!.Value.Artists).ThenBy(row => row.Fit!.Value.Gap)
            .Select(row => row.Item);
    // The words to search a provider with: the title, then the artist when the player reported one.
    private static string SearchWords(MediaTrack track) => (track.Title + " " + track.Artist).Trim();
    // Cloudy reports NetEase IDs for online songs and matched downloads, and negative IDs for unmatched local files.
    private static long NeteaseSongId(string songId)
    {
        var number = songId.StartsWith("cloudy:", StringComparison.Ordinal) ? songId.AsSpan("cloudy:".Length)
            : songId.StartsWith("netease:", StringComparison.Ordinal) ? songId.AsSpan("netease:".Length) : default;
        return long.TryParse(number, NumberStyles.None, CultureInfo.InvariantCulture, out long id) && id > 0 ? id : 0;
    }
    private async Task<Lyrics> FindNeteaseId(long id, double duration, CancellationToken token)
    {
        // lv, kv, tv and yv name the lyric versions the caller already holds; the reply leaves out a version that is
        // not newer. lv=1 therefore received an empty lyric for every song still at its first version (measured), and
        // yv asks for the word-timed yrc the same way.
        var data = await Get($"https://music.163.com/api/song/lyric?id={id}&lv=-1&kv=-1&tv=-1&yv=-1", token);
        if (data is not { ValueKind: JsonValueKind.Object } value) return Lyrics.Empty;
        // NetEase marks a song without words; its lyric then holds only credits and a notice.
        if (value.TryGetProperty("pureMusic", out var pure) && pure.ValueKind == JsonValueKind.True) return new([], true, "网易云音乐", true);
        // The word-timed lyric (yrc, or klyric in older replies) wins over the plain one when it has words; the plain
        // lrc is the fallback for a song without word timings.
        static string WordTimed(JsonElement root, string name) => root.TryGetProperty(name, out var entry) && entry.ValueKind == JsonValueKind.Object ? Str(entry, "lyric") : "";
        string translation = WordTimed(value, "tlyric");
        string wordTimed = WordTimed(value, "yrc");
        if (wordTimed.Length == 0) wordTimed = WordTimed(value, "klyric");
        if (wordTimed.Length > 0)
        {
            var karaoke = Lyrics.WithTranslations(Lyrics.ParseYrc(wordTimed, duration, "网易云音乐"), translation);
            if (karaoke.Lines.Count > 0 || karaoke.Instrumental) return karaoke;
        }
        return value.TryGetProperty("lrc", out var lrc) ? Lyrics.WithTranslations(Lyrics.Parse(Str(lrc, "lyric"), null, duration, "网易云音乐"), translation) : Lyrics.Empty;
    }
    private async Task<Lyrics> FindNetease(MediaTrack track, CancellationToken token, long skipId = 0)
    {
        var search = await Get("https://music.163.com/api/search/get/web?type=1&limit=8&s=" + Uri.EscapeDataString(SearchWords(track)), token);
        // Abroad replies put an opaque string in "result" instead of the song list; probing that string throws.
        if (search is not { ValueKind: JsonValueKind.Object } root || !root.TryGetProperty("result", out var result) || result.ValueKind != JsonValueKind.Object
            || !result.TryGetProperty("songs", out var songs) || songs.ValueKind != JsonValueKind.Array) return Lyrics.Empty;
        static string Artists(JsonElement song) => song.TryGetProperty("artists", out var artists) && artists.ValueKind == JsonValueKind.Array ? string.Join(" / ", artists.EnumerateArray().Select(a => Str(a, "name"))) : "";
        var matches = Fitting(track, songs.EnumerateArray().Where(song => song.ValueKind == JsonValueKind.Object && song.TryGetProperty("id", out _)), song => (Str(song, "name"), Artists(song), Num(song, "duration") / 1000)).ToArray();
        // The artist-less fallback must identify a single artist, as in the native Lens matcher.
        if (string.IsNullOrWhiteSpace(track.Artist) && matches.Select(song => MatchText(Artists(song))).Distinct().Skip(1).Any()) return Lyrics.Empty;
        foreach (var song in matches)
        {
            if (!long.TryParse(song.GetProperty("id").ToString(), NumberStyles.None, CultureInfo.InvariantCulture, out long id) || id <= 0 || id == skipId) continue;
            var lyrics = await FindNeteaseId(id, track.Duration.TotalSeconds, token);
            if (lyrics.Lines.Count > 0 || lyrics.Instrumental) return lyrics;
        }
        return Lyrics.Empty;
    }
}
