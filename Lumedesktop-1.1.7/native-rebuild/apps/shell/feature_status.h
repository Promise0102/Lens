#pragma once
#include "core/desktop_icons/desktop_icons_store.h"
#include "platform/windows/desktop_icons/desktop_icons_runtime.h"
#include "platform/windows/taskbar/taskbar_runtime.h"
#include <string_view>

namespace lume::shell::feature_status {
struct Text {
    const char* data;
    std::size_t size;
    explicit Text(std::string_view s) : data(s.data()), size(s.size()) {}
};
struct IconMessage {
    desktop_icons::Preferences active, stored;
    bool running, completed, saved;
    std::uint32_t desktops, hidden, pending;
    desktop_icons::LoadState load;
    Text sessionError, runtimeError;
};
struct TaskbarMessage {
    taskbar::Preferences requested;
    taskbar::Status state;
    bool applying;
    taskbar::LoadState load;
    std::uint64_t revision;
    std::int32_t hresult;
    std::uint32_t registered, backgrounds, changed;
    Text effect, stage, kind, mode, error;
};
static_assert(sizeof(IconMessage)==80 && sizeof(TaskbarMessage)==160);
static_assert(int(desktop_icons::LoadState::Loaded)==1 && int(desktop_icons::LoadState::Recovered)==2 &&
              int(desktop_icons::LoadState::Failed)==3);
using Sink = void (*)(void*, const char*, std::size_t);
extern "C" void lens_icons_message(const IconMessage*, void*, Sink);
extern "C" void lens_taskbar_message(const TaskbarMessage*, void*, Sink);

inline void Copy(void* target, const char* bytes, std::size_t len) noexcept {
    // These two protocols contain only ASCII status and command identifiers.
    try { static_cast<std::wstring*>(target)->assign(bytes,bytes+len); }
    catch (...) { static_cast<std::wstring*>(target)->clear(); }
}
inline const char* IconError(platform::windows::DesktopIconsError error) {
    using platform::windows::DesktopIconsError;
    switch (error) {
        case DesktopIconsError::None: return "";
        case DesktopIconsError::Save: return "save";
        case DesktopIconsError::Rollback: return "rollback";
        case DesktopIconsError::InputBusy: return "input-busy";
        case DesktopIconsError::Visibility: return "visibility";
        case DesktopIconsError::Startup: return "runtime";
    }
    return "runtime";
}
inline std::wstring Icons(const platform::windows::DesktopIconsSnapshot& state,
        desktop_icons::Preferences preferences, desktop_icons::LoadState load,
        const std::string& error, bool completed, bool saved) {
    const IconMessage input{state.preferences, preferences, state.running, completed, saved,
        state.desktops, state.autoHidden, state.pendingRestores, load, Text(error), Text(IconError(state.error))};
    std::wstring result;
    lens_icons_message(&input,&result,Copy);
    return result;
}
inline std::wstring TaskbarState(const platform::windows::TaskbarRuntimeStatus& status,
        taskbar::Preferences requested, bool window) {
    const auto& t=status.transparency;
    const TaskbarMessage input{requested,status.state,status.applying,status.loaded,status.revision,
        t.hresult,t.registeredTaskbars,t.backgrounds,t.appliedTaskbars,Text(t.effectStatus),Text(t.stage),
        Text(t.taskbarType),Text(taskbar::ModeName(status.state.mode)),
        Text(window ? taskbar::ErrorName(status.state.error) : "runtime")};
    std::wstring result;
    lens_taskbar_message(&input,&result,Copy);
    return result;
}
}  // namespace lume::shell::feature_status
