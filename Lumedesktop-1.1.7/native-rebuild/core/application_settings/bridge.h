#pragma once
#include "core/application_settings/application_settings.h"
#include "core/widget/widget_bridge.h"
#include "platform/windows/widget_ui/widget_paint.h"

namespace lume::application_settings::bridge {
using widget::bridge::Str;
using widget::bridge::Text;
using widget::bridge::Sink;
using widget::bridge::To;
using platform::windows::widget_paint::Wide;
using platform::windows::widget_paint::Writer;
using platform::windows::widget_paint::Borrow;
using platform::windows::widget_paint::To;

// Borrowed descriptors. Never pass an STL object across the ABI by value.
struct Perf {
    Str behaviors[5], policy, algorithm;
    bool restart;
    Preferences::PerformanceSettings Copy() const {
        return {behaviors[0].Copy(), behaviors[1].Copy(), behaviors[2].Copy(),
                behaviors[3].Copy(), behaviors[4].Copy(), restart, policy.Copy(), algorithm.Copy()};
    }
};
inline Perf View(const Preferences::PerformanceSettings& p) {
    return {{Text(p.fullscreenBehavior), Text(p.focusBehavior), Text(p.batteryBehavior),
             Text(p.powerSaverBehavior), Text(p.remoteDesktopBehavior)},
            Text(p.displayPausePolicy), Text(p.algorithm), p.restartAfterLockScreen};
}
struct List { const Str* data; std::size_t size; };
inline List Paths(const std::vector<std::string>& paths, std::vector<Str>& spans) {
    spans.reserve(paths.size());
    for (const auto& path : paths) spans.push_back(Text(path));
    return {spans.data(), spans.size()};
}
struct Prefs {
    Str language, theme, directory;
    List games;
    Perf performance;
    int scale;
    bool balanced, autostart, reminders;
    Preferences Copy() const {
        Preferences result{language.Copy(), balanced, autostart, directory.Copy(), scale, {},
                           theme.Copy(), reminders, performance.Copy()};
        for (std::size_t i = 0; i < games.size; ++i) result.gamePrograms.push_back(games.data[i].Copy());
        return result;
    }
};
inline Prefs View(const Preferences& p, std::vector<Str>& spans) {
    return {Text(p.language), Text(p.uiTheme), Text(p.wallpaperDirectory), Paths(p.gamePrograms,spans),
            View(p.performanceSettings), p.interfaceScale, p.balancedMode, p.autostart, p.updateReminders};
}
struct Progress {
    Str status, version;
    int progress;
    UpdateState Copy() const { return {status.Copy(), version.Copy(), progress}; }
};
inline Progress View(const UpdateState& u) { return {Text(u.status), Text(u.version), u.progress}; }
struct State {
    Prefs preferences;
    std::uint64_t revision;
    Str error;
    Progress update;
    bool busy;
};
struct Registration {
    bool exists;
    std::uint32_t type;
    const std::uint8_t* data;
    std::size_t size;
    StartupEntry Copy() const {
        StartupEntry entry{exists,type,{}};
        if (size) entry.bytes.assign(data, data + size);
        return entry;
    }
};
inline Registration View(const StartupEntry& e) {
    return {e.exists,e.type,e.bytes.data(),e.bytes.size()};
}
struct Host {
    Service* context;
    bool (*cancelled)(Service*);
    ReadStatus (*read)(Service*,Sink);
    bool (*save)(Service*,Str);
    bool (*registration)(Service*,void*,bool (*)(void*,const Registration*));
    bool (*write)(Service*,const Registration*);
    bool (*apply)(Service*,const Perf*);
};
struct Request {
    int action, number{};
    bool flag{};
    Str language{}, theme{}, directory{};
    Perf performance{};
    List games{};
    Progress update{};
    Str error{};
};
enum class Route { Ignore, Snapshot, Queue, DataFolder, Game };
struct Queue { int slot=0; bool requested=false; };
enum class Decision { Reject, Handled, Start, Busy };
using Output = bool (*)(void*,const State*);
extern "C" {
bool lens_settings_valid(const Perf*);
bool lens_settings_decode(Str,void*,Output);
bool lens_settings_encode(const Prefs*,Sink);
void lens_settings_snapshot(const State*,const Str*,bool,Writer);
bool lens_settings_command(Wide,void*,bool(*)(void*,Wide));
bool lens_settings_enabled(Wide,void*,bool(*)(void*,const Registration*));
bool lens_settings_same(const Registration*,const Registration*);
StartupEntryKind lens_settings_classify(const Registration*,Wide);
Handle* lens_settings_new(Wide,bool);
void lens_settings_drop(Handle*);
bool lens_settings_execute(Handle*,const Host*,const Request*,void*,Output);
Route lens_settings_route(int);
Decision lens_settings_preflight(const Queue*,bool,Str);
void lens_settings_accepted(Queue*,bool);
void lens_settings_completed(Queue*);
void lens_settings_drained(Queue*);
bool lens_settings_flush_on_exit(const Queue*);
void lens_settings_session_error(Str,Str,Sink);
}
}
