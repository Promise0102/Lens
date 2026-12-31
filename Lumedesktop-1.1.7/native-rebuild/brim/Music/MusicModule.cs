using System.Net;
using System.Text.Json;
using BrimDeck.Core;
using BrimDeck.Native;

// Lens calls these operations on worker threads. Only track and stop own the
// player lifetime. A slow provider never holds the playback lock.
internal static class MusicModule
{
    private static readonly object Gate = new();
    private static NeteaseProcess? player;
    private static NeteaseLogReader? reader;
    private static long checkAt;
    private static bool transport;
    private static readonly Lazy<LyricsService> Provider = new(() => new(Client(8)));
    private static readonly Lazy<NeteaseSongDetailService> Details = new(() => new(Client(4)));

    private static HttpClient Client(int seconds) => new(new HttpClientHandler
    {
        AllowAutoRedirect = false, UseCookies = false, AutomaticDecompression = DecompressionMethods.All
    })
    {
        Timeout = TimeSpan.FromSeconds(seconds),
        MaxResponseContentBufferSize = LyricsService.MaxResponseBytes
    };

    public static string Invoke(JsonElement request)
    {
        try
        {
            return Text(request, "op") switch
            {
                "track" => Track(),
                "transport" => Control(request),
                "stop" => Stop(),
                "parse" => Parse(Text(request, "text"), Duration(request)),
                "lookup" => Lookup(request),
                "cover" => Cover(Text(request, "songId"), Details.Value),
                "musicTest" => MusicChecks.Run(),
                _ => "{}"
            };
        }
        catch (Exception ex) when (ex is OperationCanceledException or HttpRequestException or IOException
            or JsonException or UnauthorizedAccessException or ArgumentException or InvalidOperationException
            or OverflowException or FormatException or System.ComponentModel.Win32Exception)
        {
            // The caller can fall back to Windows media data or local lyrics.
            return "{}";
        }
    }

    private static string Text(JsonElement request, string key) =>
        request.TryGetProperty(key, out var value) && value.ValueKind == JsonValueKind.String ? value.GetString() ?? "" : "";

    private static TimeSpan Duration(JsonElement request) =>
        request.TryGetProperty("durationMs", out var value) && value.ValueKind == JsonValueKind.Number &&
        value.TryGetDouble(out var ms) && ms is > 0 and <= 604800000 ? TimeSpan.FromMilliseconds(ms) : TimeSpan.Zero;

    private static string Stop()
    {
        lock (Gate)
        {
            reader?.Dispose();
            reader = null;
            player = null;
            transport = false;
            checkAt = 0;
        }
        return "{}";
    }

    private static string Track()
    {
        lock (Gate)
        {
            long now = Environment.TickCount64;
            if (now >= checkAt)
            {
                checkAt = now + 1000;
                if (player?.IsAlive() != true)
                {
                    reader?.Dispose();
                    reader = null;
                    player = NeteaseProcess.Discover();
                    transport = player != null && NeteaseTransport.Handler(player) != null;
                    if (player is not null)
                    {
                        reader = new NeteaseLogReader(player);
                        reader.Start();
                    }
                }
            }
            return Snapshot(reader?.State, DateTimeOffset.UtcNow, player?.Id ?? 0, transport);
        }
    }

    private static string Control(JsonElement request)
    {
        lock (Gate)
        {
            if (!transport || player == null || reader?.State.Track is not { } track ||
                track.State == MediaState.Stopped || track.SongId.Length == 0 ||
                player.Id != request.GetProperty("pid").GetInt32() || track.SongId != Text(request, "songId"))
                return "{}";
            double seconds = request.TryGetProperty("seconds", out var t) ? t.GetDouble() : -1;
            return JsonSerializer.Serialize(new { sent = NeteaseTransport.Send(player, track, Text(request, "command"), seconds) });
        }
    }

    // Only the player's public album art URL crosses the boundary. Omit all
    // query parameters and upgrade HTTP to HTTPS for Lens' image validator.
    private static string Artwork(string? url)
    {
        if (!Uri.TryCreate(url, UriKind.Absolute, out var uri) || uri.Scheme is not ("http" or "https") ||
            uri.UserInfo.Length != 0 || !uri.IsDefaultPort ||
            uri.Host is not ("p1.music.126.net" or "p2.music.126.net" or "p3.music.126.net" or "p4.music.126.net"))
            return "";
        string path = uri.AbsolutePath;
        if (path.Length is < 2 or > 1025 || path.StartsWith("//", StringComparison.Ordinal) ||
            path.Contains("..", StringComparison.Ordinal) ||
            path.Any(c => !char.IsAsciiLetterOrDigit(c) && c is not ('/' or '_' or '-' or '=' or '.')) ||
            Path.GetExtension(path).ToLowerInvariant() is not (".jpg" or ".jpeg" or ".png")) return "";
        return "https://" + uri.Host + path;
    }

    internal static string Cover(string id, NeteaseSongDetailService details)
    {
        if (id.StartsWith("netease:", StringComparison.Ordinal)) id = id["netease:".Length..];
        if (id.Length is < 1 or > 16 || id[0] == '0' || !id.All(char.IsAsciiDigit)) return """{"artwork":""}""";
        var metadata = details.GetAsync(id).GetAwaiter().GetResult();
        return JsonSerializer.Serialize(new { artwork = Artwork(metadata?.CoverUrl) });
    }

    internal static string Snapshot(NeteaseLogState? state, DateTimeOffset now, int pid = 0, bool controls = false)
    {
        if (state?.Track is not { Title.Length: > 0 } track || track.State == MediaState.Stopped) return "{}";
        return JsonSerializer.Serialize(new
        {
            pid, controls, artwork = Artwork(state.CoverUrl),
            title = track.Title, artist = track.Artist, album = track.Album, songId = track.SongId,
            durationMs = Ms(track.Duration.TotalSeconds),
            positionMs = track.HasTimeline ? Ms(track.Position(now).TotalSeconds) : -1,
            playing = track.Advancing, buffering = state.Buffering
        });
    }

    private static string Lookup(JsonElement request)
    {
        string title = Text(request, "title"), artist = Text(request, "artist"), id = Text(request, "songId");
        if (title.Length > 4096 || artist.Length > 4096 || id.Length > 160) return "{}";
        if (id.Length > 0 && id.All(char.IsAsciiDigit)) id = "netease:" + id;
        var track = new MediaTrack { Title = title, Artist = artist, SongId = id, End = Duration(request) };
        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(10));
        return Encode(Provider.Value.FindAsync(track, timeout.Token).GetAwaiter().GetResult());
    }

    private static string Parse(string text, TimeSpan duration)
    {
        if (text.Length == 0 || text.Length > LyricsService.MaxResponseBytes) return "{}";
        text = text.TrimStart('\ufeff');
        var lyrics = Lyrics.YrcTokenRegex().IsMatch(text)
            ? Lyrics.ParseYrc(text, duration.TotalSeconds, "本地歌词")
            : Lyrics.Parse(text, null, duration.TotalSeconds, "本地歌词");
        return Encode(lyrics);
    }

    private static long Ms(double seconds) => checked((long)Math.Round(seconds * 1000));

    // A NetEase row may arrive in several fragments with one start stamp.
    // Join the fragments, keeping a separate translation if the plain row
    // shares their stamp. Two ordinary lines can also be a bilingual pair.
    private static LyricLine Combine(IGrouping<long, LyricLine> group)
    {
        var first = group.First();
        if (group.Count() == 1) return first;
        var timed = group.Where(row => row.Words is { Count: > 0 })
            .DistinctBy(row => (row.Text, row.Words![0].Time)).ToArray();
        var plain = group.Where(row => row.Words is not { Count: > 0 } && row.Text.Length > 0)
            .Select(row => row.Text).Distinct().ToArray();
        if (timed.Length == 0) return first with { Text = string.Join(" · ", plain) };
        string text = string.Concat(timed.Select(row => row.Text));
        var translation = group.Select(row => row.Translation).FirstOrDefault(t => t.Length > 0)
            ?? plain.FirstOrDefault(t => t != text) ?? "";
        return timed[0] with { Text = text, Words = timed.SelectMany(row => row.Words!).ToArray(), Translation = translation };
    }

    // BrimDeck records the number of UTF-16 characters covered by each word.
    // Lens renders UTF-8 text, so split it before crossing the language boundary.
    private static IEnumerable<object> Words(LyricLine line)
    {
        if (line.Words is null) yield break;
        double previous = line.Seconds;
        foreach (var word in line.Words)
        {
            if (word.Time < previous) yield break;
            previous = word.Time;
        }
        int offset = 0;
        foreach (var word in line.Words)
        {
            int count = Math.Clamp(word.Count, 0, line.Text.Length - offset);
            if (count == 0) continue;
            yield return new { ms = Ms(word.Time), durationMs = Ms(word.Duration), text = line.Text.Substring(offset, count) };
            offset += count;
        }
    }

    internal static string Encode(Lyrics lyrics)
    {
        if (!lyrics.Instrumental && lyrics.Lines.Count == 0) return "{}";
        // Repeated row timestamps may multiply one source string many times.
        if (lyrics.Lines.Count > 2000 || lyrics.Lines.Sum(line => (long)line.Text.Length + line.Translation.Length) > 262144 ||
            lyrics.Lines.Sum(line => (long)(line.Words?.Count ?? 0)) > 16000) return "{}";
        return JsonSerializer.Serialize(new
        {
            lines = lyrics.Lines.GroupBy(line => Ms(line.Seconds)).Select(Combine).Select(line => new
            {
                ms = Ms(line.Seconds), text = line.Text, words = Words(line), translation = line.Translation
            }),
            instrumental = lyrics.Instrumental
        });
    }
}
