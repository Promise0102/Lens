#pragma once
#include "core/application_settings/bridge.h"
#include "platform/windows/widget_ui/window_layer_policy.h"

namespace lume::shell {
namespace game {
using application_settings::bridge::Wide;
struct Policy;
struct Probe {
    std::uint32_t (*pid)(std::uintptr_t);
    std::uint32_t (*image)(std::uint32_t,wchar_t*,std::uint32_t);
    bool (*same)(Wide,Wide);
};
struct Foreground {
    std::uint64_t now;
    std::uintptr_t window;
    bool foreign,exclusive,fullscreen,capture,desktop,windowed;
};
enum class Scope : std::uint8_t { Keep=0, Monitor=1, All=2 };
inline Scope Parse(std::string_view value) noexcept {
    return value=="pause"?Scope::All:value=="monitor"?Scope::Monitor:Scope::Keep;
}
struct Rules {
    Scope focus{},maximized{},fullscreen{},programs[16]{};
};
struct Choice { Scope scope; bool hide,explicitRule; };
static_assert(sizeof(Rules)==19 && sizeof(Choice)==3);
extern "C" {
Choice lens_render_window(Policy*,const Probe*,const Rules*,const Foreground*,bool) noexcept;
Policy* lens_game_new();
void lens_game_drop(Policy*);
void lens_game_configure(Policy*,bool,application_settings::bridge::List,bool*);
bool lens_game_observe(Policy*,const Probe*,const Foreground*,bool*);
}
inline const Probe Windows{
    [](std::uintptr_t window) noexcept -> std::uint32_t {
        DWORD pid=0;
        GetWindowThreadProcessId(reinterpret_cast<HWND>(window),&pid);
        return pid;
    },
    [](std::uint32_t pid,wchar_t* path,std::uint32_t capacity) noexcept -> std::uint32_t {
        const auto process=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,FALSE,pid);
        if (!process) return 0;
        DWORD size=capacity;
        if (!QueryFullProcessImageNameW(process,0,path,&size)) size=0;
        CloseHandle(process);
        return size;
    },
    [](Wide a,Wide b) noexcept {
        return CompareStringOrdinal(a.ptr,static_cast<int>(a.size),b.ptr,static_cast<int>(b.size),TRUE)==CSTR_EQUAL;
    }
};
}

class BalancedGamePolicy {
public:
    BalancedGamePolicy() = default;
    ~BalancedGamePolicy() { game::lens_game_drop(policy_); }
    BalancedGamePolicy(const BalancedGamePolicy&) = delete;
    BalancedGamePolicy& operator=(const BalancedGamePolicy&) = delete;
    void Configure(bool enabled,const std::vector<std::string>& paths) {
        std::vector<application_settings::bridge::Str> spans;
        game::lens_game_configure(policy_,enabled,application_settings::bridge::Paths(paths,spans),&inFront_);
    }
    bool Observe(const platform::windows::window_layer::Context& s,ULONGLONG now) {
        const game::Foreground event{now,reinterpret_cast<std::uintptr_t>(s.foreground),s.foreignForeground,
                                     s.exclusive,!s.fullscreen.empty(),s.captureOverlay,s.desktop,
                                     s.fullscreen.empty()&&!s.exclusive&&!IsRectEmpty(&s.foregroundBounds)};
        return game::lens_game_observe(policy_,&game::Windows,&event,&inFront_);
    }
    void Configure(const application_settings::Preferences& prefs) {
        const auto& p=prefs.performanceSettings;
        rules_={game::Parse(p.focusBehavior),game::Parse(p.maximizedBehavior),game::Parse(p.fullscreenBehavior)};
        for(std::size_t i=0;i<prefs.gameBehaviors.size() && i<16;++i)
            rules_.programs[i]=game::Parse(prefs.gameBehaviors[i]);
        Configure(true,prefs.gamePrograms);
    }
    game::Choice Select(const platform::windows::window_layer::Context& s,ULONGLONG now) {
        const game::Foreground event{now,reinterpret_cast<std::uintptr_t>(s.foreground),s.foreignForeground,
            s.exclusive,!s.fullscreen.empty(),s.captureOverlay,s.desktop,
            s.fullscreen.empty()&&!s.exclusive&&!IsRectEmpty(&s.foregroundBounds)};
        const auto result=game::lens_render_window(policy_,&game::Windows,&rules_,&event,s.maximized);
        inFront_=result.hide&&event.foreign;
        return result;
    }
    bool InFront() const { return inFront_; }
private:
    game::Policy* policy_=game::lens_game_new();
    bool inFront_=false;
    game::Rules rules_{};
};
}
