#include "apps/shell/taskbar_session.h"
#include "platform/windows/taskbar/taskbar_desktop_recovery.h"
#include "platform/windows/diagnostics/runtime_log.h"
#include "apps/shell/feature_status.h"
#include <atomic>

namespace lume::shell {
namespace {
constexpr UINT Changed = WM_APP + 141;
constexpr UINT RecoveryCheck = WM_APP + 142;
constexpr UINT_PTR RecoveryTimer = 1;
struct Schedule {
    unsigned checks=0;
    bool armed=false,posted=false;
};
static_assert(sizeof(Schedule)==8);
enum class Check { Idle,Post,Immediate };
extern "C" bool lens_tray_suppressed(const taskbar::Status*,taskbar::Preferences,bool applying,bool stopped);
extern "C" Check lens_tray_arm(Schedule*,bool changed,bool fromEvent);
extern "C" int lens_tray_followup(Schedule*,bool timed);
}
struct TaskbarSession::Impl {
    Impl(HINSTANCE instance, platform::windows::TaskbarPaths paths, Notify changed,
         settings::IFileStore* files, platform::windows::TaskbarRuntime::PortFactory factory)
        : notify(std::move(changed)), systemRecovery(paths.allowSystemEffects && !factory), runtime(std::move(paths), [this] {
            if (window && !posted.exchange(true) && !PostMessageW(window, Changed, 0, 0)) posted = false;
        }, files, std::move(factory)) {
        requested = runtime.Snapshot().state.preferences;
        WNDCLASSEXW wc{}; wc.cbSize = sizeof(wc); wc.hInstance = instance;
        wc.lpfnWndProc = WindowProc; wc.lpszClassName = L"LumeTaskbarSession";
        if (!RegisterClassExW(&wc) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) return;
        window = CreateWindowExW(0, wc.lpszClassName, L"", 0, 0, 0, 0, 0,
                                 HWND_MESSAGE, nullptr, instance, this);
        if (window && systemRecovery && !recoveryOwner) {
            recoveryOwner = this;
            foregroundHook = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, nullptr,
                RecoveryEvent, 0, 0, WINEVENT_OUTOFCONTEXT);
            if (!foregroundHook) StopRecovery();
            else ArmRecovery();
        }
    }
    ~Impl() { notify = {}; Shutdown(); }
    static LRESULT CALLBACK WindowProc(HWND window, UINT message, WPARAM w, LPARAM l) {
        auto* self = reinterpret_cast<Impl*>(GetWindowLongPtrW(window, GWLP_USERDATA));
        if (message == WM_NCCREATE) {
            self = static_cast<Impl*>(reinterpret_cast<CREATESTRUCTW*>(l)->lpCreateParams);
            SetWindowLongPtrW(window, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
        }
        if (self && message == Changed) {
            self->posted = false;
            if (!self->stopped) {
                const auto status = self->runtime.Snapshot();
                if (!status.applying) self->requested = status.state.preferences;
                if (self->foregroundHook) self->ArmRecovery();
                // Worker status arrives in the background (Explorer restarts, recovery):
                // the page shows the error, but the manager is never brought forward.
                if (self->notify) self->notify(self->State(), false);
            }
            return 0;
        }
        if (self && message == WM_TIMER && w == RecoveryTimer) {
            self->RecoveryTick(true); return 0;
        }
        if (self && message == RecoveryCheck) {
            self->schedule.posted = false;
            self->RecoveryTick(false); return 0;
        }
        return DefWindowProcW(window, message, w, l);
    }
    std::wstring State() const {
        return feature_status::TaskbarState(runtime.Snapshot(), requested, window != nullptr);
    }
    bool Apply(taskbar::Preferences value) {
        if (stopped || !window || !runtime.Apply(value)) return false;
        requested = value; return true;
    }
    bool Shutdown() {
        stopped = true;
        StopRecovery();
        const bool ok = runtime.Shutdown();
        if (window) { DestroyWindow(window); window = nullptr; }
        return ok;
    }
    bool SuppressRecovery() const {
        const auto status = runtime.Snapshot();
        return lens_tray_suppressed(&status.state,requested,status.applying,stopped);
    }
    void StopRecovery() {
        if (foregroundHook) { UnhookWinEvent(foregroundHook); foregroundHook = nullptr; }
        if (trayHook) { UnhookWinEvent(trayHook); trayHook = nullptr; }
        if (window) KillTimer(window, RecoveryTimer);
        schedule = {}; settledDesktop = nullptr;
        desktopRecovery.Reset();
        trayProcess = 0;
        if (recoveryOwner == this) recoveryOwner = nullptr;
    }
    void ArmRecovery(DWORD eventTime = 0, DWORD eventKind = 0) {
        namespace recovery = platform::windows::taskbar_desktop_recovery;
        DWORD shell = 0;
        GetWindowThreadProcessId(GetShellWindow(), &shell);
        if (shell != trayProcess) {
            if (trayHook) { UnhookWinEvent(trayHook); trayHook = nullptr; }
            trayProcess = shell;
            if (shell) trayHook = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_LOCATIONCHANGE, nullptr,
                RecoveryEvent, shell, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        }
        const HWND desktop = SuppressRecovery() ? nullptr : recovery::CurrentDesktop();
        const bool changed=desktop!=settledDesktop;
        if (!desktop || changed) {
            if (window) KillTimer(window,RecoveryTimer);
            desktopRecovery.Reset();
            settledDesktop=desktop;
            if (!desktop) {schedule={};return;}
        }
        const auto action=lens_tray_arm(&schedule,changed,eventKind!=0);
        if(action==Check::Idle)return;
        recoveryEventTime=eventTime;
        recoveryEventKind=eventKind;
        if(action==Check::Immediate)RecoveryTick(false);
        else if(!PostMessageW(window,RecoveryCheck,0,0)) {
            schedule.posted=false;
            if(!schedule.checks)schedule.armed=false;
        }
    }
    void RecoveryTick(bool timed) {
        namespace recovery = platform::windows::taskbar_desktop_recovery;
        if (recoveryChecking) return;
        if (!schedule.armed || !settledDesktop || SuppressRecovery() || recovery::CurrentDesktop() != settledDesktop) {
            desktopRecovery.Reset();
            KillTimer(window, RecoveryTimer); schedule = {}; settledDesktop = nullptr; return;
        }
        recoveryChecking = true;
        struct Finish { bool& active; ~Finish() { active = false; } } finish{recoveryChecking};
        const auto sampledAt = GetTickCount64();
        desktopRecovery.Tick(settledDesktop, SuppressRecovery());
        if (!schedule.checks) platform::windows::diag::Log("taskbar-desktop",
            "first-check event=" + std::to_string(recoveryEventKind) +
            " eventTick=" + std::to_string(recoveryEventTime) +
            " sampledTick=" + std::to_string(sampledAt) +
            " finishedTick=" + std::to_string(GetTickCount64()));
        const int delay=lens_tray_followup(&schedule,timed);
        if(!delay)KillTimer(window,RecoveryTimer);
        else if(delay>0&&!SetTimer(window,RecoveryTimer,static_cast<UINT>(delay),nullptr))schedule.armed=false;
    }
    static void CALLBACK RecoveryEvent(HWINEVENTHOOK, DWORD event, HWND target, LONG object, LONG child, DWORD, DWORD eventTime) {
        if (!recoveryOwner || recoveryOwner->stopped) return;
        if (event == EVENT_SYSTEM_FOREGROUND) {
            // Even the same Explorer HWND must settle again after an app exits.
            recoveryOwner->settledDesktop = nullptr;
            recoveryOwner->ArmRecovery(eventTime, event); return;
        }
        if (object != OBJID_WINDOW || child != CHILDID_SELF || !target) return;
        wchar_t name[64]{};
        DWORD targetProcess = 0; GetWindowThreadProcessId(target, &targetProcess);
        if (GetClassNameW(target, name, 64) &&
            (!wcscmp(name, L"Shell_TrayWnd") || !wcscmp(name, L"Shell_SecondaryTrayWnd")))
            recoveryOwner->ArmRecovery(eventTime, event);
        else if (targetProcess == recoveryOwner->trayProcess &&
            (!wcscmp(name, L"Progman") || !wcscmp(name, L"WorkerW")))
            recoveryOwner->ArmRecovery(eventTime, event);
    }
    Notify notify;
    HWND window = nullptr;
    std::atomic_bool posted{false};
    bool systemRecovery = false;
    platform::windows::TaskbarRuntime runtime;
    taskbar::Preferences requested;
    bool stopped = false;
    HWINEVENTHOOK foregroundHook = nullptr, trayHook = nullptr;
    DWORD trayProcess = 0;
    HWND settledDesktop = nullptr;
    Schedule schedule;
    bool recoveryChecking = false;
    DWORD recoveryEventTime = 0, recoveryEventKind = 0;
    platform::windows::taskbar_desktop_recovery::Recovery desktopRecovery;
    static inline thread_local Impl* recoveryOwner = nullptr;
};
TaskbarSession::TaskbarSession(HINSTANCE i, platform::windows::TaskbarPaths p, Notify n,
                               settings::IFileStore* f, platform::windows::TaskbarRuntime::PortFactory factory)
    : impl_(std::make_unique<Impl>(i, std::move(p), std::move(n), f, std::move(factory))) {}
TaskbarSession::~TaskbarSession() = default;
bool TaskbarSession::Restore() { return impl_->window && !impl_->stopped && impl_->runtime.Restore(); }
bool TaskbarSession::Apply(taskbar::Preferences p) { return impl_->Apply(p); }
bool TaskbarSession::RevealForTray() { return impl_->window && !impl_->stopped && impl_->runtime.RevealForTray(); }
taskbar::Preferences TaskbarSession::Preferences() const { return impl_->requested; }
std::wstring TaskbarSession::State() const { return impl_->State(); }
bool TaskbarSession::Running() const { return impl_->runtime.Snapshot().state.running; }
bool TaskbarSession::HasWork() const {
    const auto snapshot = impl_->runtime.Snapshot();
    return snapshot.applying || snapshot.worker || snapshot.state.pendingRecovery || snapshot.state.running;
}
bool TaskbarSession::HasRecovery() const { return impl_->runtime.Snapshot().state.pendingRecovery; }
bool TaskbarSession::Shutdown() { return impl_->Shutdown(); }
}  // namespace lume::shell
