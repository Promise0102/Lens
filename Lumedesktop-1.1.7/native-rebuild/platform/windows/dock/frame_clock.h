#pragma once
#include <windows.h>

namespace lume::platform::windows {
// The UI owns an opaque clock; its worker posts one outstanding frame per
// generation. LPARAM distinguishes late frames from a newly attached window.
struct RustFrameClock;
struct FrameDeadline { LONGLONG at, frequency; };
extern "C" {
RustFrameClock* lens_frame_new();
void lens_frame_drop(RustFrameClock*);
bool lens_frame_start(RustFrameClock*, HWND, UINT);
void lens_frame_pause(const RustFrameClock*);
bool lens_frame_consume(const RustFrameClock*, LPARAM);
bool lens_frame_running(const RustFrameClock*);
void lens_frame_invalidate(RustFrameClock*);
FrameDeadline lens_frame_deadline(RustFrameClock*, HWND);
}
class FrameClock final {
public:
    FrameClock() = default;
    FrameClock(const FrameClock&) = delete;
    FrameClock& operator=(const FrameClock&) = delete;
    ~FrameClock() { lens_frame_drop(clock_); }
    bool Start(HWND window, UINT message) { return lens_frame_start(clock_,window,message); }
    void Pause() { lens_frame_pause(clock_); }
    bool Consumed(LPARAM ticket = 0) { return lens_frame_consume(clock_,ticket); }
    bool Running() const { return lens_frame_running(clock_); }
    void InvalidateDisplayTiming() { lens_frame_invalidate(clock_); }
    FrameDeadline Deadline(HWND window) { return lens_frame_deadline(clock_,window); }
private:
    RustFrameClock* clock_=lens_frame_new();
};
}  // namespace lume::platform::windows
