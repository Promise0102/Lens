#include "core/desktop_icons/desktop_icons_policy.h"
#include "core/desktop_icons/desktop_icons_input.h"
#include <stdexcept>
#include <type_traits>

namespace lume::desktop_icons {
// The classes contain only the value types in lens-core/desktop_icons.rs.
// No HWND, timer or callback is invoked across this interface.
static_assert(sizeof(Preferences) == 12 && sizeof(Observation) == 20 && sizeof(Change) == 4);
static_assert(std::is_standard_layout_v<Policy> && sizeof(Policy) == 32);
static_assert(std::is_standard_layout_v<DoubleClick> && sizeof(DoubleClick) == (sizeof(void*) == 8 ? 24 : 16));

extern "C" {
bool lens_icons_valid(const Preferences*);
bool lens_icons_visible(Change);
bool lens_icons_configure(Policy*, Preferences);
Change lens_icons_attached(const Policy*, const Observation*);
Change lens_icons_toggle(const Policy*, const Observation*);
Change lens_icons_tick(Policy*, const Observation*);
Change lens_icons_input(const Policy*, const Observation*, bool);
Change lens_icons_stop(const Observation*);
void lens_icons_confirm(Policy*, Change, const Observation*);
std::uint32_t lens_icons_next_wake(const Policy*, const Observation*);
bool lens_icons_press(DoubleClick*, std::uintptr_t, bool, int, int, std::uint32_t, std::uint32_t, int, int);
}

bool Valid(const Preferences& p) noexcept { return lens_icons_valid(&p); }
bool MakesVisible(Change change) noexcept { return lens_icons_visible(change); }
Policy::Policy(Preferences p) : preferences_(p) {
    if (!Valid(p)) throw std::invalid_argument("desktop icon delay");
}
bool Policy::Configure(const Preferences& p) noexcept { return lens_icons_configure(this, p); }
void Policy::Detached() noexcept { autoHidden_ = false; }
Change Policy::Attached(const Observation& o) const noexcept { return lens_icons_attached(this, &o); }
Change Policy::ManualToggle(const Observation& o) const noexcept { return lens_icons_toggle(this, &o); }
Change Policy::Tick(const Observation& o) noexcept { return lens_icons_tick(this, &o); }
Change Policy::DesktopInput(const Observation& o, bool button) const noexcept {
    return lens_icons_input(this, &o, button);
}
Change Policy::Stop(const Observation& o) const noexcept { return lens_icons_stop(&o); }
void Policy::Confirm(Change change, const Observation& o) noexcept { lens_icons_confirm(this, change, &o); }
std::optional<std::uint32_t> Policy::NextWake(const Observation& o) const noexcept {
    if (auto ms = lens_icons_next_wake(this, &o)) return ms;
    return {};
}
bool DoubleClick::Press(std::uintptr_t target, bool blank, int x, int y, std::uint32_t now,
                        std::uint32_t interval, int halfWidth, int halfHeight) noexcept {
    return lens_icons_press(this, target, blank, x, y, now, interval, halfWidth, halfHeight);
}
}  // namespace lume::desktop_icons
