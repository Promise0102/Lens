// BrimDeck, Apache-2.0. See licenses/BrimDeck-LICENSE.txt.
// https://github.com/MoFeng2223/BrimDeck/blob/3c2494d965315427f25feaa84560073f6a4c19d6/src/BrimDeck.Core/Music.cs
// Lens retains only the playback metadata and timeline used by the log reader and lyrics.
namespace BrimDeck.Core;

public enum MediaState { Stopped, Paused, Playing, Unknown }
public sealed record MediaTrack
{
    public string Source { get; init; } = "";
    public string Title { get; init; } = "";
    public string Artist { get; init; } = "";
    public string Album { get; init; } = "";
    public string SongId { get; init; } = "";
    public MediaState State { get; init; }
    public bool IsNeteaseLog { get; init; }
    public bool PositionKnown { get; init; } = true;
    public bool TimelinePending { get; init; }
    public bool HasTimeline => PositionKnown && Duration > TimeSpan.Zero;
    public bool CanSeek { get; init; }
    public TimeSpan Start { get; init; }
    public TimeSpan End { get; init; }
    public TimeSpan ReportedPosition { get; init; }
    public DateTimeOffset PositionAt { get; init; } = DateTimeOffset.UtcNow;
    public double Rate { get; init; } = 1;
    // Whether the position moves on by itself. A browser that waits for data still reports that it plays, at a rate of 0.
    public bool Advancing => State == MediaState.Playing && Rate != 0;
    public TimeSpan Duration => End > Start ? End - Start : TimeSpan.Zero;
    public TimeSpan Position(DateTimeOffset now)
    {
        if (!HasTimeline) return TimeSpan.Zero;
        double elapsed = State == MediaState.Playing ? Math.Max(0, (now - PositionAt).TotalSeconds) * (double.IsFinite(Rate) ? Rate : 1) : 0;
        return TimeSpan.FromSeconds(Math.Clamp((ReportedPosition - Start).TotalSeconds + elapsed, 0, Duration.TotalSeconds));
    }
}
