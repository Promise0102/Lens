// BrimDeck, Apache-2.0. See licenses/BrimDeck-LICENSE.txt.
// https://github.com/MoFeng2223/BrimDeck/blob/3c2494d965315427f25feaa84560073f6a4c19d6/src/BrimDeck.Core/NeteaseSongDetails.cs
// Lens keeps only a public artwork URL for the requested numeric ID.
// The caller supplies an HTTP client with redirects and cookies disabled.
using System.Net.Http;
using System.Text.Json;

namespace BrimDeck.Core;

public sealed record NeteaseSongDetails(string Id, string? CoverUrl)
{
    public static NeteaseSongDetails? Parse(JsonElement song, string requestedId)
    {
        if (song.ValueKind != JsonValueKind.Object) return null;
        if (!song.TryGetProperty("id", out var id) || id.ValueKind != JsonValueKind.Number || !id.TryGetInt64(out var number)) return null;
        // Only the requested song may fill the gap: a search/detail reply for another id must not relabel the playing one.
        if (number.ToString() != requestedId) return null;
        if (!song.TryGetProperty("album", out var album) || album.ValueKind != JsonValueKind.Object ||
            !album.TryGetProperty("picUrl", out var pic) || pic.ValueKind != JsonValueKind.String) return null;
        var cover = NeteaseLog.SafeCover(pic.GetString() ?? "");
        return cover == null ? null : new(requestedId, cover);
    }
}

// Looks up song details by id and caches them. Lookups are silent and optional: the live player source still shows
// the song without them, so a failed or slow request must never hold up metadata, artwork or controls.
public sealed class NeteaseSongDetailService : IDisposable
{
    // A song whose detail is missing or whose request failed is asked again only after this long, so a refresh
    // tick or a position report cannot turn a persistently empty id into a request on every frame.
    internal static readonly TimeSpan RetryDelay = TimeSpan.FromMinutes(2);
    private const int CacheCapacity = 200;
    private readonly HttpClient _http;
    private readonly Dictionary<string, NeteaseSongDetails> _cache = new(StringComparer.Ordinal);
    private readonly Queue<string> _cacheOrder = new();
    private readonly Dictionary<string, Task<NeteaseSongDetails?>> _pending = new(StringComparer.Ordinal);
    private readonly Dictionary<string, DateTimeOffset> _retryAfter = new(StringComparer.Ordinal);
    private readonly object _gate = new();
    private bool _disposed;

    public NeteaseSongDetailService(HttpClient http) => _http = http;

    // What is already known, for the synchronous metadata read on the UI thread.
    public NeteaseSongDetails? Known(string id)
    {
        lock (_gate) return _cache.TryGetValue(id, out var details) ? details : null;
    }

    public Task<NeteaseSongDetails?> GetAsync(string id)
    {
        if (string.IsNullOrWhiteSpace(id) || _disposed) return Task.FromResult<NeteaseSongDetails?>(null);
        Task<NeteaseSongDetails?> task;
        lock (_gate)
        {
            if (_cache.TryGetValue(id, out var known)) return Task.FromResult<NeteaseSongDetails?>(known);
            // A recent miss or failure is left alone until its cooldown passes; a pending request still serves
            // callers that arrive while it is in flight.
            if (_retryAfter.TryGetValue(id, out var until) && until > DateTimeOffset.UtcNow)
                return Task.FromResult<NeteaseSongDetails?>(null);
            if (!_pending.TryGetValue(id, out task!))
            {
                task = FetchAsync(id);
                if (!task.IsCompleted) _pending[id] = task;
            }
        }
        return task;
    }

    private async Task<NeteaseSongDetails?> FetchAsync(string id)
    {
        NeteaseSongDetails? found = null;
        try
        {
            using var response = await _http.GetAsync($"https://music.163.com/api/song/detail?ids=[{Uri.EscapeDataString(id)}]");
            if (response.IsSuccessStatusCode)
            {
                await using var stream = await response.Content.ReadAsStreamAsync();
                using var document = await JsonDocument.ParseAsync(stream);
                if (document.RootElement.TryGetProperty("songs", out var songs) && songs.ValueKind == JsonValueKind.Array)
                    foreach (var song in songs.EnumerateArray())
                        if ((found = NeteaseSongDetails.Parse(song, id)) is not null) break;
            }
        }
        catch (Exception ex) when (ex is HttpRequestException or JsonException or OperationCanceledException or InvalidOperationException)
        {
            found = null;
        }
        finally
        {
            lock (_gate)
            {
                _pending.Remove(id);
                // Both an error and an empty reply are cooling down; a hit is cached and clears any earlier miss.
                if (found is not null)
                {
                    if (!_cache.ContainsKey(id)) _cacheOrder.Enqueue(id);
                    _cache[id] = found; _retryAfter.Remove(id);
                    while (_cacheOrder.Count > CacheCapacity) _cache.Remove(_cacheOrder.Dequeue());
                }
                else
                {
                    if (_retryAfter.Count >= CacheCapacity)
                    {
                        var cutoff = DateTimeOffset.UtcNow;
                        foreach (var key in _retryAfter.Where(p => p.Value <= cutoff).Select(p => p.Key).ToArray()) _retryAfter.Remove(key);
                        if (_retryAfter.Count >= CacheCapacity) _retryAfter.Clear();
                    }
                    _retryAfter[id] = DateTimeOffset.UtcNow.Add(RetryDelay);
                }
            }
        }
        return found;
    }

    public void Dispose()
    {
        lock (_gate) { if (_disposed) return; _disposed = true; _cache.Clear(); _cacheOrder.Clear(); _retryAfter.Clear(); }
        _http.Dispose();
    }
}
