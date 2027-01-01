#include "platform/windows/taskbar/taskbar_port.h"
#include "platform/windows/taskbar/taskbar_core_process.h"
#include "platform/windows/taskbar/taskbar_frameworks.h"
#include "platform/windows/taskbar/taskbar_visibility.h"
#include "platform/windows/taskbar/taskbar_backing.h"
#include "platform/windows/diagnostics/runtime_log.h"
#include <windows.h>
#include <dwmapi.h>
#include <shellapi.h>
#include <tlhelp32.h>
#include <winternl.h>
#include <cstring>
#include <cwchar>

namespace lume::platform::windows {
using taskbar::Error;
namespace {
template<class T> T Function(HMODULE module, const char* name) {
    const auto address = module ? GetProcAddress(module, name) : nullptr;
    T result = nullptr; static_assert(sizeof(result) == sizeof(address));
    std::memcpy(&result, &address, sizeof(result)); return result;
}
struct Accent { DWORD state, flags, color, animation; };
extern "C" Accent lens_taskbar_accent();
extern "C" taskbar::Mode lens_taskbar_mode_for(DWORD,bool,bool);
extern "C" UINT_PTR lens_taskbar_auto_hide(UINT_PTR,bool);
static_assert(sizeof(Accent)==16 && ABS_AUTOHIDE==1);
struct Attribute { int attribute; void* data; SIZE_T bytes; };
using Composition = BOOL (WINAPI*)(HWND, Attribute*);
std::uint64_t Created(HANDLE process) {
    FILETIME birth{}, exit{}, kernel{}, user{};
    if (!GetProcessTimes(process, &birth, &exit, &kernel, &user)) return 0;
    return (static_cast<std::uint64_t>(birth.dwHighDateTime) << 32) | birth.dwLowDateTime;
}
bool Identity(HWND window, taskbar::Appearance& out) {
    wchar_t name[64]{};
    if (!GetClassNameW(window, name, 64) ||
        (wcscmp(name, L"Shell_TrayWnd") && wcscmp(name, L"Shell_SecondaryTrayWnd"))) return false;
    DWORD pid = 0; GetWindowThreadProcessId(window, &pid);
    HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    if (!process) return false;
    wchar_t path[32768]{}; DWORD size = 32768;
    const auto created = Created(process);
    const bool explorer = QueryFullProcessImageNameW(process, 0, path, &size) &&
        _wcsicmp(std::filesystem::path(path).filename().c_str(), L"explorer.exe") == 0;
    CloseHandle(process);
    if (!explorer || !created) return false;
    out.window = reinterpret_cast<std::uintptr_t>(window); out.process = pid; out.processCreated = created;
    return true;
}
bool Current(const taskbar::Appearance& saved) {
    taskbar::Appearance current;
    return Identity(reinterpret_cast<HWND>(static_cast<std::uintptr_t>(saved.window)), current) &&
        taskbar::SameTarget(saved, current);
}
// Adapt the backing-store fix from TranslucentTB e8bbe7669d2d5358db49a5147cb78dea2fbf62fe
// (GPL-3.0). Upstream does this in Explorer's WM_PAINT. Lens keeps its API 5
// core unchanged and services the same GDI backing from its existing worker.
// No desktop capture or child-window drawing. Counters are geometry only.
struct BackingPass {
    unsigned seen=0,offscreen=0,bridges=0,hiddenBridges=0,legacyHosts=0,protectedChildren=0;
    unsigned cleared=0,primed=0,skipped=0,failed=0;
};
struct BackingLog {
    unsigned passes=0,totalCleared=0,totalPrimed=0,records=0,lastMask=0;
    ULONGLONG logged=0;
    void Note(const BackingPass& p,bool event){
        ++passes;totalCleared+=p.cleared;totalPrimed+=p.primed;
        const auto mask=(p.cleared?1u:0u)|(p.primed?2u:0u)|(p.failed?4u:0u)|
            (p.skipped?8u:0u)|(p.bridges?16u:0u);
        const auto now=GetTickCount64();
        // Log the initial pass and a few state changes, never every paint.
        const bool firstClear=p.cleared&&totalCleared==p.cleared;
        const bool firstPrime=p.primed&&totalPrimed==p.primed;
        if(records>=20 || (!firstClear&&!firstPrime&&records&&(mask==lastMask||now-logged<1000)))return;
        ++records;lastMask=mask;logged=now;
        diag::Log("taskbar-backing","pass="+std::to_string(passes)+" event="+std::to_string(event?1:0)+
            " trays="+std::to_string(p.seen)+" hidden="+std::to_string(p.offscreen)+
            " bridges="+std::to_string(p.bridges)+" hiddenBridges="+std::to_string(p.hiddenBridges)+
            " bands="+std::to_string(p.legacyHosts)+" protected="+std::to_string(p.protectedChildren)+
            " cleared="+std::to_string(p.cleared)+" primed="+std::to_string(p.primed)+
            " skipped="+std::to_string(p.skipped)+" failed="+std::to_string(p.failed)+
            " totalCleared="+std::to_string(totalCleared)+" totalPrimed="+std::to_string(totalPrimed));
    }
};
bool BelongsTo(HWND child,DWORD owner) {
    DWORD pid=0;
    return child && GetWindowThreadProcessId(child,&pid)!=0 && pid==owner;
}
void ClearXamlBacking(HWND tray,DWORD shell,bool event,BackingPass& pass) {
    ++pass.seen;
    if (!tray || !IsWindowVisible(tray) || IsIconic(tray) || IsHungAppWindow(tray)) {++pass.skipped;return;}
    taskbar::Appearance owner;
    if (!Identity(tray, owner) || owner.process != shell || GetAncestor(tray, GA_ROOT) != tray) {++pass.skipped;return;}
    DWORD cloaked = 0;
    if (FAILED(DwmGetWindowAttribute(tray, DWMWA_CLOAKED, &cloaked, sizeof(cloaked))) || cloaked) {++pass.skipped;return;}
    taskbar_backing::Layout layout;
    RECT client{};
    MONITORINFO info{sizeof(info)};
    if (!GetWindowRect(tray,&layout.tray) || !GetClientRect(tray,&client) || IsRectEmpty(&client) ||
        !GetMonitorInfoW(MonitorFromWindow(tray,MONITOR_DEFAULTTONEAREST),&info)) {++pass.skipped;return;}
    const bool visible=taskbar_backing::Exposed(layout.tray,info.rcMonitor);
    if(!visible){
        ++pass.offscreen;
        if(!event)return;
    }
    unsigned count=0;
    for(HWND child=GetWindow(tray,GW_CHILD);child;child=GetWindow(child,GW_HWNDNEXT)){
        if(++count>96){++pass.skipped;return;}
        wchar_t cls[96]{};
        if(!GetClassNameW(child,cls,static_cast<int>(std::size(cls)))){++pass.skipped;return;}
        const bool shown=IsWindowVisible(child)!=FALSE;
        if(!shown&&!taskbar_backing::IsBridge(cls))continue;
        RECT bounds{};
        if(!GetWindowRect(child,&bounds)){++pass.skipped;return;}
        const bool same=BelongsTo(child,shell);
        const bool band=same&&shown&&taskbar_backing::EmptyLegacyBand(child,cls,
            [shell](HWND parent,const wchar_t* name){
                const HWND found=FindWindowExW(parent,nullptr,name,nullptr);
                return BelongsTo(found,shell)?found:nullptr;
            },IsWindowVisible);
        if(!layout.Child(child,cls,bounds,same,shown,band)){
            ++pass.skipped;return;
        }
    }
    pass.bridges+=layout.bridges;
    pass.hiddenBridges+=layout.hiddenBridges;
    pass.legacyHosts+=layout.legacyHosts;
    pass.protectedChildren+=static_cast<unsigned>(layout.count);
    RECT current{};
    if (!layout.bridge || !Current(owner) || !BelongsTo(layout.bridge,shell) ||
        GetAncestor(layout.bridge,GA_PARENT)!=tray || !GetWindowRect(tray,&current) ||
        !EqualRect(&layout.tray,&current)) {++pass.skipped;return;}
    // DCX_CLIPCHILDREN would hide the precise stripe needing repair.
    const HDC dc=GetDCEx(tray,nullptr,DCX_WINDOW|DCX_CACHE);
    if (!dc) {++pass.failed;return;}
    const bool drawn=layout.Paint(dc,client);
    ReleaseDC(tray,dc);
    if(!drawn)++pass.failed;
    else if(visible)++pass.cleared;
    else ++pass.primed;
}
bool Conflict() {
    DWORD session = 0; ProcessIdToSessionId(GetCurrentProcessId(), &session);
    HANDLE snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (snapshot == INVALID_HANDLE_VALUE) return true;
    PROCESSENTRY32W entry{}; entry.dwSize = sizeof(entry); bool conflict = false;
    for (BOOL more = Process32FirstW(snapshot, &entry); more; more = Process32NextW(snapshot, &entry)) {
        if (_wcsicmp(entry.szExeFile, L"TranslucentTB.exe") &&
            _wcsicmp(entry.szExeFile, L"LumeTaskbarCore.exe") &&
            _wcsicmp(entry.szExeFile, L"LensTaskbar.exe")) continue;
        DWORD candidate = 0;
        if (ProcessIdToSessionId(entry.th32ProcessID, &candidate) && candidate == session) {
            conflict = true; break;
        }
    }
    CloseHandle(snapshot); return conflict;
}
}
struct WindowsTaskbarPort::Impl {
    Impl(TaskbarPaths value, const std::atomic_bool& c) : paths(std::move(value)), cancel(c) {
        core = std::make_unique<TaskbarCoreProcess>(cancel, [this](bool recovery, TaskbarCoreLaunch& launch) {
            if (Conflict()) return Error::Conflict;
            std::atomic_bool recoveryCancellation{false};
            const auto& cancellation = recovery ? recoveryCancellation : cancel;
            const bool arm64 = mode == taskbar::Mode::Windows11Arm64;
            const auto staged = StageTaskbarPayload(paths, arm64, cancellation, launch.executable);
            if (staged != Error::None) return staged;
            // The verified child overwrites a per-host report in place. Matching
            // child and Explorer identities reject content from earlier runs.
            launch.diagnosticsFile = paths.cacheRoot /
                (L"core-status-" + std::to_wstring(GetCurrentProcessId()) + L".json");
            // An already-installed core must still restore Explorer during
            // shutdown. Missing-framework deployment, however, is cancellable:
            // closing Lume must not begin or wait for a new installation.
            if (recovery && QueryTaskbarFrameworks(arm64).Ready()) return Error::None;
            return EnsureTaskbarFrameworks(launch.executable.parent_path() / L"frameworks", arm64, cancel);
        });
    }
    ~Impl() {
        // A failed normal shutdown deliberately leaves the durable ownership
        // journal intact. Job close is only final process containment.
        core.reset();
        Release();
    }
    void Release() {
        if (ownership) { ReleaseMutex(ownership); CloseHandle(ownership); ownership = nullptr; }
    }
    Error Acquire(bool transparency, taskbar::Mode& output) {
        if (!paths.allowSystemEffects) return Error::SystemEffectsDisabled;
        const bool alreadyOwned = ownership != nullptr;
        const auto fail = [&](Error error) { if (!alreadyOwned) Release(); return error; };
        if (!ownership) {
            HANDLE mutex = CreateMutexW(nullptr, FALSE, L"Local\\Lume.NativeTaskbar.Owner.v1");
            if (!mutex) return Error::Busy;
            const DWORD wait = WaitForSingleObject(mutex, 0);
            if (wait != WAIT_OBJECT_0 && wait != WAIT_ABANDONED) { CloseHandle(mutex); return Error::Busy; }
            ownership = mutex;
        }
        using Version = LONG (WINAPI*)(PRTL_OSVERSIONINFOW);
        RTL_OSVERSIONINFOW version{}; version.dwOSVersionInfoSize = sizeof(version);
        const auto read = Function<Version>(GetModuleHandleW(L"ntdll.dll"), "RtlGetVersion");
        if (!read || read(&version) != 0 || version.dwMajorVersion < 10) return fail(Error::Unsupported);
        SYSTEM_INFO info{}; GetNativeSystemInfo(&info);
        const bool arm64 = info.wProcessorArchitecture == PROCESSOR_ARCHITECTURE_ARM64;
        const auto supported=lens_taskbar_mode_for(version.dwBuildNumber,arm64,
            info.wProcessorArchitecture==PROCESSOR_ARCHITECTURE_AMD64);
        if(supported==taskbar::Mode::Unknown)return fail(Error::Unsupported);
        mode=supported;
        output = mode;
        if (transparency) {
            if (!core->HasProcess() && Conflict()) return fail(Error::Conflict);
            if (mode == taskbar::Mode::Classic) {
                get = Function<Composition>(GetModuleHandleW(L"user32.dll"), "GetWindowCompositionAttribute");
                set = Function<Composition>(GetModuleHandleW(L"user32.dll"), "SetWindowCompositionAttribute");
                if (!get || !set) return fail(Error::Unsupported);
            } else {
                std::filesystem::path executable;
                const auto error = StageTaskbarPayload(paths, arm64, cancel, executable);
                if (error != Error::None) return fail(error);
                // Framework installation runs on the taskbar worker for the
                // actual launch user, before any appearance/recovery mutation.
                const auto frameworks = EnsureTaskbarFrameworks(executable.parent_path() / L"frameworks", arm64, cancel);
                if (frameworks != Error::None) return fail(frameworks);
            }
        }
        return Error::None;
    }
    Error StartCore() {
        if (!paths.allowSystemEffects) return Error::SystemEffectsDisabled;
        return core->Start();
    }
    Error StopCore(bool previous) {
        if (!paths.allowSystemEffects) return Error::SystemEffectsDisabled;
        return core->Stop(previous);
    }
    BackingLog backingLog;
    TaskbarPaths paths;
    const std::atomic_bool& cancel;
    taskbar::Mode mode = taskbar::Mode::Unknown;
    Composition get = nullptr, set = nullptr;
    HANDLE ownership = nullptr;
    std::unique_ptr<TaskbarCoreProcess> core;
};
WindowsTaskbarPort::WindowsTaskbarPort(TaskbarPaths p, const std::atomic_bool& c)
    : impl_(std::make_unique<Impl>(std::move(p), c)) {}
WindowsTaskbarPort::~WindowsTaskbarPort() = default;
Error WindowsTaskbarPort::Acquire(bool transparency, taskbar::Mode& mode) { return impl_->Acquire(transparency, mode); }
void WindowsTaskbarPort::Release() { impl_->Release(); }
Error WindowsTaskbarPort::ReadAutoHide(bool& value) {
    const auto window = FindWindowW(L"Shell_TrayWnd", nullptr);
    if (!window) return Error::ReadAutoHide;
    APPBARDATA data{}; data.cbSize = sizeof(data); data.hWnd = window;
    value = (SHAppBarMessage(ABM_GETSTATE, &data) & ABS_AUTOHIDE) != 0;
    return Error::None;
}
Error WindowsTaskbarPort::SetAutoHide(bool value) {
    if (!impl_->paths.allowSystemEffects) return Error::SystemEffectsDisabled;
    if (!impl_->ownership) return Error::Busy;
    const auto window = FindWindowW(L"Shell_TrayWnd", nullptr);
    if (!window) return Error::ApplyAutoHide;
    APPBARDATA data{}; data.cbSize = sizeof(data); data.hWnd = window;
    const auto current = SHAppBarMessage(ABM_GETSTATE, &data);
    data.lParam = static_cast<LPARAM>(lens_taskbar_auto_hide(current,value));
    SHAppBarMessage(ABM_SETSTATE, &data);
    data.lParam = 0;
    // Windows 11 applies the change asynchronously: an immediate read can still
    // report the old state although the taskbar does change. Wait briefly.
    for (int i = 0; i < 20; ++i) {
        if (((SHAppBarMessage(ABM_GETSTATE, &data) & ABS_AUTOHIDE) != 0) == value) return Error::None;
        if (impl_->cancel) return Error::Cancelled;
        Sleep(50);
    }
    return Error::ApplyAutoHide;
}
Error WindowsTaskbarPort::ReadVisibility(std::vector<taskbar::Visibility>& output) {
    struct State { std::vector<taskbar::Visibility> found; bool ok = true; } state;
    EnumWindows([](HWND window, LPARAM data) -> BOOL {
        auto& state = *reinterpret_cast<State*>(data);
        wchar_t name[64]{};
        if (!GetClassNameW(window, name, 64) ||
            (wcscmp(name, L"Shell_TrayWnd") && wcscmp(name, L"Shell_SecondaryTrayWnd"))) return TRUE;
        taskbar::Visibility original;
        // A recognized taskbar whose identity cannot be verified is a failure,
        // not a non-taskbar. Otherwise a denied secondary screen silently drops
        // out and complete hiding would be reported as successful on all screens.
        if (!Identity(window, original)) { state.ok = false; return FALSE; }
        if (!taskbar_visibility::Capture(window, original) || state.found.size() >= taskbar::MaxTaskbars) {
            state.ok = false; return FALSE;
        }
        state.found.push_back(original); return TRUE;
    }, reinterpret_cast<LPARAM>(&state));
    if (!state.ok) return Error::ReadVisibility;
    if (state.found.empty()) return Error::Discover;
    output = std::move(state.found); return Error::None;
}
Error WindowsTaskbarPort::Hide(const taskbar::Visibility& original) {
    if (!impl_->paths.allowSystemEffects) return Error::SystemEffectsDisabled;
    if (!impl_->ownership) return Error::Busy;
    if (!Current(original)) return Error::ApplyVisibility;
    return taskbar_visibility::Hide(reinterpret_cast<HWND>(static_cast<std::uintptr_t>(original.window)))
        ? Error::None : Error::ApplyVisibility;
}
taskbar::RestoreResult WindowsTaskbarPort::RestoreVisibility(const taskbar::Visibility& original) {
    if (!impl_->paths.allowSystemEffects || !impl_->ownership) return taskbar::RestoreResult::Failed;
    const auto window = reinterpret_cast<HWND>(static_cast<std::uintptr_t>(original.window));
    if (!IsWindow(window)) return taskbar::RestoreResult::Gone;
    DWORD pid = 0; GetWindowThreadProcessId(window, &pid);
    if (pid != original.process) return taskbar::RestoreResult::Gone;
    taskbar::Appearance current;
    // A transient query/access failure is not proof that the original taskbar
    // vanished. Keep its visibility journal until identity can be checked.
    if (!Identity(window, current)) return taskbar::RestoreResult::Failed;
    if (!taskbar::SameTarget(original, current)) return taskbar::RestoreResult::Gone;
    return taskbar_visibility::Restore(window, original)
        ? taskbar::RestoreResult::Restored : taskbar::RestoreResult::Failed;
}
void WindowsTaskbarPort::RepairHidden() {
    if (impl_->paths.allowSystemEffects) taskbar_visibility::RepairOrphans();
}
Error WindowsTaskbarPort::ReadClassic(std::vector<taskbar::Appearance>& output) {
    struct State { Composition get; std::vector<taskbar::Appearance> found; Error error = Error::None; } state{impl_->get, {}, Error::None};
    if (!state.get) return Error::ReadAppearance;
    EnumWindows([](HWND window, LPARAM data) -> BOOL {
        auto& state = *reinterpret_cast<State*>(data); taskbar::Appearance original;
        if (!Identity(window, original)) return TRUE;
        Accent accent{}; Attribute attribute{19, &accent, sizeof(accent)};
        if (!state.get(window, &attribute)) {
            // Win10 19045 accepts SetWindowCompositionAttribute for the
            // classic taskbar but rejects the corresponding read with
            // ERROR_INVALID_PARAMETER (87). A zero AccentPolicy is the
            // safe disabled baseline for restoration; every other error
            // remains a strict failure.
            if (GetLastError() != ERROR_INVALID_PARAMETER) {
                state.error = Error::ReadAppearance; return FALSE;
            }
            accent = {};
        }
        original.accent = accent.state; original.flags = accent.flags;
        original.color = accent.color; original.animation = accent.animation;
        state.found.push_back(original);
        return state.found.size() <= taskbar::MaxTaskbars;
    }, reinterpret_cast<LPARAM>(&state));
    if (state.error != Error::None) return state.error;
    if (state.found.empty() || state.found.size() > taskbar::MaxTaskbars) return Error::Discover;
    output = std::move(state.found); return Error::None;
}
Error WindowsTaskbarPort::MakeTransparent(const taskbar::Appearance& target) {
    if (!impl_->paths.allowSystemEffects) return Error::SystemEffectsDisabled;
    if (!impl_->ownership) return Error::Busy;
    if (!Current(target) || !impl_->set) return Error::ApplyAppearance;
    // ACCENT_ENABLE_TRANSPARENTGRADIENT uses the zero gradient color only with
    // flag 2; flag 0 falls back to the theme tint (same flags as TranslucentTB).
    Accent accent=lens_taskbar_accent(); Attribute attribute{19, &accent, sizeof(accent)};
    return impl_->set(reinterpret_cast<HWND>(static_cast<std::uintptr_t>(target.window)), &attribute)
        ? Error::None : Error::ApplyAppearance;
}
taskbar::RestoreResult WindowsTaskbarPort::RestoreAppearance(const taskbar::Appearance& original) {
    if (!impl_->paths.allowSystemEffects || !impl_->ownership) return taskbar::RestoreResult::Failed;
    if (!Current(original)) return taskbar::RestoreResult::Gone;
    if (!impl_->set) impl_->set = Function<Composition>(GetModuleHandleW(L"user32.dll"), "SetWindowCompositionAttribute");
    Accent accent{original.accent, original.flags, original.color, original.animation};
    Attribute attribute{19, &accent, sizeof(accent)};
    return impl_->set && impl_->set(reinterpret_cast<HWND>(static_cast<std::uintptr_t>(original.window)), &attribute)
        ? taskbar::RestoreResult::Restored : taskbar::RestoreResult::Failed;
}
Error WindowsTaskbarPort::StartCore() { return impl_->StartCore(); }
void WindowsTaskbarPort::ResetCoreFailure() { impl_->core->ResetFailure(); }
bool WindowsTaskbarPort::CoreAlive() const { return impl_->core->Ready(); }
taskbar::TransparencyStatus WindowsTaskbarPort::Transparency() const { return impl_->core->Transparency(); }
void WindowsTaskbarPort::RefreshTransparentBacking(bool event) {
    if (!impl_->paths.allowSystemEffects || !impl_->ownership || impl_->cancel || !impl_->core->Ready() ||
        (impl_->mode != taskbar::Mode::Windows11X64 && impl_->mode != taskbar::Mode::Windows11Arm64)) return;
    // Match the exact primary tray owner used by the API 5 status reader.
    // GetShellWindow may instead be the desktop host in another process.
    const HWND primary=FindWindowW(L"Shell_TrayWnd",nullptr);
    DWORD shell=0;
    if(!primary || !GetWindowThreadProcessId(primary,&shell) || !shell)return;
    // Do not draw after Explorer re-created the taskbar with a stale report.
    const auto report=impl_->core->Transparency();
    if(!taskbar_backing::Confirmed(report) || !BelongsTo(primary,shell))return;
    std::array<HWND,taskbar::MaxTaskbars> trays{};
    trays[0]=primary;
    std::size_t count=1;
    HWND secondary=nullptr;
    while((secondary=FindWindowExW(nullptr,secondary,L"Shell_SecondaryTrayWnd",nullptr))!=nullptr){
        if(!BelongsTo(secondary,shell))continue;
        if(count==trays.size())return;
        trays[count++]=secondary;
    }
    BackingPass pass;
    if(count==report.registeredTaskbars){
        for(std::size_t i=0;i<count&&!impl_->cancel;++i)
            ClearXamlBacking(trays[i],shell,event,pass);
    }else pass.skipped=static_cast<unsigned>(count);
    impl_->backingLog.Note(pass,event);
}
bool WindowsTaskbarPort::CoreReloadResolved() const { return impl_->core->ReloadResolved(); }
Error WindowsTaskbarPort::StopCore(bool recover) { return impl_->StopCore(recover); }
std::uintptr_t WindowsTaskbarPort::ExitSignal() const { return impl_->core->ExitSignal(); }
}  // namespace lume::platform::windows
