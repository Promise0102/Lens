#pragma once

#include <windows.h>

namespace lume::platform::windows::control_center {
// One request is bound to one already-opened Explorer flyout. Start means
// attach the icon source only. It must never click the shell chevron again.
class TrayOpening final {
public:
    enum class Step { Wait, Start, Read, Stop };
    Step Advance(ULONGLONG now, const RECT& rect, unsigned dpi, bool visible,
                 bool active, bool presented, bool cancelled) noexcept {
        if (stopped_ || cancelled) return Stop();
        if (presented) return visible && active ? Step::Read : Stop();
        if (!started_) {
            started_ = true;
            begin_ = now;
        }
        if (now - begin_ >= 1500) return Stop();
        if (!visible || !dpi || IsRectEmpty(&rect)) {
            if (!missing_) missingSince_ = now;
            missing_ = true;
            settled_ = false;
            if (now - missingSince_ >= 100) return Stop();
            return Step::Wait;
        }
        if (missing_ && now - missingSince_ >= 100) return Stop();
        missing_ = false;
        if (!settled_ || dpi != dpi_ || !EqualRect(&bounds_, &rect)) {
            bounds_ = rect;
            dpi_ = dpi;
            stableSince_ = now;
            settled_ = true;
            return Step::Wait;
        }
        if (now - stableSince_ < 24) return Step::Wait;
        // Static flyouts can send just one frame during the opening animation.
        // Request a fresh first frame if that one was empty or clipped.
        if (!attempts_ || (attempts_ < 3 && now - lastStart_ >= (attempts_ == 1 ? 200u : 400u))) {
            ++attempts_;
            lastStart_ = now;
            return Step::Start;
        }
        if (active) return Step::Read;
        return attempts_ < 3 ? Step::Wait : Stop();
    }
    void AttachedAt(ULONGLONG now) noexcept { lastStart_ = now; }
    unsigned Attempts() const noexcept { return attempts_; }
private:
    Step Stop() noexcept { stopped_ = true; return Step::Stop; }
    RECT bounds_{};
    ULONGLONG begin_ = 0, stableSince_ = 0, missingSince_ = 0, lastStart_ = 0;
    unsigned attempts_ = 0, dpi_ = 0;
    bool started_ = false, stopped_ = false, settled_ = false, missing_ = false;
};
} // namespace lume::platform::windows::control_center
