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
    Str behaviors[6];
    Preferences::PerformanceSettings Copy() const {
        Preferences::PerformanceSettings result;
        result.focusBehavior = behaviors[0].Copy();
        result.maximizedBehavior = behaviors[1].Copy();
        result.fullscreenBehavior = behaviors[2].Copy();
        result.audioBehavior = behaviors[3].Copy();
        result.displayOffBehavior = behaviors[4].Copy();
        result.batteryBehavior = behaviors[5].Copy();
        return result;
    }
};
inline Perf View(const Preferences::PerformanceSettings& p) {
    return {{Text(p.focusBehavior), Text(p.maximizedBehavior), Text(p.fullscreenBehavior),
             Text(p.audioBehavior), Text(p.displayOffBehavior), Text(p.batteryBehavior)}};
}
struct List { const Str* data; std::size_t size; };
inline List Paths(const std::vector<std::string>& paths, std::vector<Str>& spans) {
    spans.reserve(paths.size());
    for (const auto& path : paths) spans.push_back(Text(path));
    return {spans.data(), spans.size()};
}
struct Prefs {
    Str language, theme, directory;
    List games, gameBehaviors;
    Perf performance;
    int scale;
    bool balanced, autostart, reminders;
    Preferences Copy() const {
        Preferences result{language.Copy(), balanced, autostart, directory.Copy(), scale, {},
                           theme.Copy(), reminders, performance.Copy(), {}};
        for (std::size_t i = 0; i < games.size; ++i) result.gamePrograms.push_back(games.data[i].Copy());
        for (std::size_t i = 0; i < gameBehaviors.size; ++i) result.gameBehaviors.push_back(gameBehaviors.data[i].Copy());
        return result;
    }
};
static_assert(sizeof(void*) != 8 || (sizeof(Perf) == 96 && sizeof(Prefs) == 184), "settings ABI must match lens-core");
inline Prefs View(const Preferences& p, std::vector<Str>& spans) {
    // Both descriptors borrow the same backing vector until the Rust call returns.
    spans.clear();
    spans.reserve(p.gamePrograms.size() + p.gameBehaviors.size());
    const auto games = Paths(p.gamePrograms,spans);
    for (const auto& action : p.gameBehaviors) spans.push_back(Text(action));
    const List actions{p.gameBehaviors.empty() ? nullptr : spans.data() + games.size, p.gameBehaviors.size()};
    return {Text(p.language), Text(p.uiTheme), Text(p.wallpaperDirectory), games, actions,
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
    Str gameBehavior{};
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
