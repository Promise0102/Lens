#pragma once
#include <algorithm>
#include <cstdint>

// The tomato timer: focus, short break, focus, ... and a long break after the
// last round. Pure: time comes from the caller in milliseconds of any
// monotonic clock, and nothing here sleeps, draws or stores.
namespace lume::pomodoro {
enum class Phase { Focus, ShortBreak, LongBreak };
struct Settings {
    int focusMinutes = 25;      // 1..120
    int shortBreakMinutes = 5;  // 1..60
    int longBreakMinutes = 15;  // 1..60
    int rounds = 4;             // Focus sessions before the long break, 2..8.
    bool autoStart = true;      // The next phase starts by itself.
    bool sound = true;          // A system sound when a phase ends.
};
extern "C" bool lens_timer_valid(const Settings*);
inline bool Valid(const Settings& value) { return lens_timer_valid(&value); }
extern "C" std::int64_t lens_timer_length(const Settings*, Phase);
inline std::int64_t Length(const Settings& settings, Phase phase) { return lens_timer_length(&settings, phase); }
extern "C" double lens_pomodoro_progress(std::int64_t,std::int64_t);
struct Snapshot {
    Phase phase = Phase::Focus;
    bool running = false;
    int round = 1;               // The focus session in progress or coming up, from 1.
    int rounds = 4;
    int completed = 0;           // Focus sessions finished since Reset(…, true) or the day changed.
    std::int64_t remaining = 0;  // Milliseconds left in the phase.
    std::int64_t length = 1;     // Milliseconds of the whole phase.
    // 0 at the start of the phase, 1 at its end.
    double Progress() const {
        return lens_pomodoro_progress(remaining,length);
    }
};
namespace detail {
enum class Action { Init, Configure, Start, Pause, Toggle, Reset, Skip, Completed, Advance };
struct TimerState {
    Settings settings;
    Snapshot snapshot;
    std::int64_t endsAt = 0;
};
static_assert(sizeof(Settings) == 20 && sizeof(Snapshot) == 40 && sizeof(TimerState) == 72);
extern "C" bool lens_timer(TimerState*, Action, std::int64_t, const Settings* = nullptr);
}
class Timer final {
    using Action = detail::Action;
    detail::TimerState state_;
public:
    explicit Timer(Settings settings = {}) {
        lens_timer(&state_, Action::Init, 0, &settings);
    }
    const Settings& Current() const { return state_.settings; }
    Snapshot State() const { return state_.snapshot; }
    bool Configure(Settings next, std::int64_t now) {
        return lens_timer(&state_, Action::Configure, now, &next);
    }
    void Start(std::int64_t now) { lens_timer(&state_, Action::Start, now); }
    void Pause(std::int64_t now) { lens_timer(&state_, Action::Pause, now); }
    void Toggle(std::int64_t now) { lens_timer(&state_, Action::Toggle, now); }
    void Reset(std::int64_t, bool everything = false) { lens_timer(&state_, Action::Reset, everything); }
    void Skip(std::int64_t now) { lens_timer(&state_, Action::Skip, now); }
    void NewDay() { SetCompleted(0); }
    void SetCompleted(int value) { lens_timer(&state_, Action::Completed, value); }
    bool Advance(std::int64_t now) { return lens_timer(&state_, Action::Advance, now); }
};
}  // namespace lume::pomodoro
