using System.Net;
using System.Text.Json;
using BrimDeck.Core;

// Local diagnostics use only artificial rows and an in-memory HTTP handler.
// No player, profile, WebView or network connection is opened.
internal static class MusicChecks
{
    private sealed class Provider : HttpMessageHandler
    {
        public int Calls { get; private set; }
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken token)
        {
            Calls++;
            string body = request.RequestUri?.PathAndQuery switch
            {
                "/api/song/lyric?id=100&lv=-1&kv=-1&tv=-1&yv=-1" =>
                    """{"yrc":{"lyric":"[900,800](900,300,0)甲(1200,500,0)乙"},"lrc":{"lyric":"[00:00]fallback"}}""",
                "/api/song/lyric?id=101&lv=-1&kv=-1&tv=-1&yv=-1" =>
                    """{"lrc":{"lyric":"[00:00]暂无歌词\n[00:02]无歌词"}}""",
                "/api/search/get/web?type=1&limit=8&s=Test%20Row" =>
                    """{"result":{"songs":[{"name":"Test","duration":8500,"artists":[{"name":"Row"}],"id":115},{"name":"Test","duration":5000,"artists":[{"name":"Row"}],"id":102}]}}""",
                "/api/song/lyric?id=102&lv=-1&kv=-1&tv=-1&yv=-1" =>
                    """{"yrc":{"lyric":"[0,1000](0,1000,0)暂无歌词"},"lrc":{"lyric":"[00:03.125]found"}}""",
                "/api/song/detail?ids=[100]" => """{"songs":[{"id":99,"album":{"picUrl":"https://p1.music.126.net/wrong.jpg"}},{"id":100,"album":{"picUrl":"http://p2.music.126.net/ok.png?drop=1"}}]}""",
                "/api/song/detail?ids=[101]" => """{"songs":[{"id":101,"album":{"picUrl":"https://other.invalid/wrong.jpg"}}]}""",
                _ => throw new InvalidDataException("Unknown test route.")
            };
            return Task.FromResult(new HttpResponseMessage(HttpStatusCode.OK) { Content = new StringContent(body) });
        }
    }

    internal static string Run()
    {
        if (BrimDeck.Native.NeteaseProcess.EarliestTick(30_000, -10_000) != 0 ||
            BrimDeck.Native.NeteaseProcess.EarliestTick(30_000, 5_000) != 24_000 ||
            BrimDeck.Native.NeteaseProcess.EarliestTick(30_000, 40_000) != 0) return "{}";
        var state = new NeteaseLogState();
        var now = DateTimeOffset.UnixEpoch;
        foreach (var row in new[] {
            """[10:2:0101/000000:100:]【playing】,"nativePlay",{"track":{"id":100,"name":"Test","artists":[{"name":"Row"}],"duration":5000}}""",
            """[10:2:0101/000000:200:]【playing】,"native播放资源load完成，开始播放",{"songId":100}""",
            """[10:2:0101/000000:400:]【playing】,"setPlayingPosition",1.5""",
            """[10:2:0101/000000:800:]【playing】,"pause","100_A" """
        })
        {
            if (NeteaseLog.Parse(row, 10, 900) is not { } e) return "{}";
            state = state.Apply(e, now, 900);
        }
        using var snap = JsonDocument.Parse(MusicModule.Snapshot(state, now));
        var root = snap.RootElement;
        if (root.GetProperty("positionMs").GetInt32() != 1900 || root.GetProperty("playing").GetBoolean() ||
            root.GetProperty("songId").GetString() != "netease:100") return "{}";
        var cache = new NeteaseTrackCache();
        cache.Remember(new NeteaseLogEvent(NeteaseLogKind.Track, 0)
        {
            Title = "Test", SongId = "100", DurationSeconds = 5, CoverUrl = "http://p1.music.126.net/test.jpg?drop=1"
        });
        state = new NeteaseLogState().Apply(
            new NeteaseLogEvent(NeteaseLogKind.Restore, 1100) { SongId = "100", Seconds = 2, Paused = false },
            now, 1600, cache);
        if (state.Track?.Position(now).TotalMilliseconds != 2500) return "{}";
        state = state.Apply(new(NeteaseLogKind.Buffering, 1600), now, 1600);
        using var frozen = JsonDocument.Parse(MusicModule.Snapshot(state, now.AddSeconds(5), 11));
        if (!frozen.RootElement.GetProperty("buffering").GetBoolean() ||
            frozen.RootElement.GetProperty("pid").GetInt32() != 11 ||
            frozen.RootElement.GetProperty("artwork").GetString() != "https://p1.music.126.net/test.jpg" ||
            frozen.RootElement.GetProperty("positionMs").GetInt32() != 2500) return "{}";
        state = state.Apply(new(NeteaseLogKind.Buffered, 1800), now.AddMilliseconds(200), 1800);
        if (state.Track?.Position(now.AddMilliseconds(700)).TotalMilliseconds != 3000) return "{}";
        if (Lyrics.Parse("[00:00]暂无歌词\n[00:02]测试行", null, 5, "test").Lines is not [{ Seconds: 2, Text: "测试行" }] ||
            Lyrics.Parse("[00:00]纯音乐，请欣赏", null, 5, "test").Instrumental != true) return "{}";
        using var local = JsonDocument.Parse(MusicModule.Invoke(JsonSerializer.SerializeToElement(new
        {
            op = "parse", text = "[offset:50]\n[00:01]<00:01>甲<00:01.5>乙<00:02>\n[00:02]\n[00:03]丙"
        })));
        var lines = local.RootElement.GetProperty("lines");
        if (lines.GetArrayLength() != 2 || lines[0].GetProperty("ms").GetInt32() != 1050 ||
            lines[0].GetProperty("words")[1].GetProperty("durationMs").GetInt32() != 500) return "{}";
        using var pieces = JsonDocument.Parse(MusicModule.Invoke(JsonSerializer.SerializeToElement(new
        {
            op = "parse", text = "[1000,2000](1000,500,0)甲\n[1000,2000](1500,500,0)乙\n[00:01]A B\n[00:03]示例\n[00:03]sample"
        })));
        var rows = pieces.RootElement.GetProperty("lines");
        if (rows.GetArrayLength() != 2 || rows[0].GetProperty("text").GetString() != "甲乙" ||
            rows[0].GetProperty("words").GetArrayLength() != 2 || rows[0].GetProperty("translation").GetString() != "A B" ||
            rows[1].GetProperty("text").GetString() != "示例 · sample") return "{}";
        var handler = new Provider();
        using var http = new HttpClient(handler);
        var service = new LyricsService(http);
        var track = new MediaTrack { Title = "Test", Artist = "Row", SongId = "netease:100", End = TimeSpan.FromSeconds(5) };
        const string exe = @"D:\Music\cloudmusic.exe";
        if (!NeteaseTransport.Matches(exe, "\"" + exe + "\"--webcmd=\"%1\"") ||
             NeteaseTransport.Matches(exe, "\"D:\\Other\\cloudmusic.exe\" --webcmd=\"%1\"") ||
             NeteaseTransport.Url("other", 0, track) != null ||
             NeteaseTransport.Url("seek", -1, track) != null ||
             NeteaseTransport.Url("seek", 5.1, track) != null ||
             NeteaseTransport.Url("seek", double.NaN, track) != null) return "{}";
        foreach (var command in new[] { "previous", "pause", "resume", "next", "seek" })
        {
            var url = NeteaseTransport.Url(command, 2.875, track);
            if (url == null || !url.StartsWith("orpheus://", StringComparison.Ordinal)) return "{}";
            using var payload = JsonDocument.Parse(Convert.FromBase64String(url["orpheus://".Length..]));
            if (payload.RootElement.GetProperty("cmd").GetString() != command ||
                command == "seek" && payload.RootElement.GetProperty("value").GetDouble() != 2.875) return "{}";
        }
        var exact = service.FindAsync(track, default).GetAwaiter().GetResult();
        if (exact.Lines is not [{ Text: "甲乙", Words.Count: 2 }] || handler.Calls != 1) return "{}";
        var second = service.FindAsync(track with { SongId = "netease:101" }, default).GetAwaiter().GetResult();
        if (second.Lines is not [{ Text: "found", Seconds: 3.125 }] || handler.Calls != 4) return "{}";
        using var details = new NeteaseSongDetailService(http);
        string cover = MusicModule.Cover("netease:100", details);
        return cover == """{"artwork":"https://p2.music.126.net/ok.png"}""" &&
               MusicModule.Cover("100", details) == cover &&
               MusicModule.Cover("101", details) == """{"artwork":""}""" &&
               MusicModule.Cover("qq:100", details) == """{"artwork":""}""" &&
               handler.Calls == 6 ? """{"ok":true}""" : "{}";
    }
}
