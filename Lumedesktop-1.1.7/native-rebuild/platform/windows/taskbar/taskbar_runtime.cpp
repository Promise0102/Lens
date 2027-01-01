#include "platform/windows/taskbar/taskbar_runtime.h"
#include "platform/windows/taskbar/taskbar_port.h"
#include "platform/windows/taskbar/taskbar_backing.h"
#include "platform/windows/taskbar/taskbar_watch.h"
#include "platform/windows/local_settings_file_store.h"
#include "platform/windows/diagnostics/runtime_log.h"
#include "core/widget/widget_bridge.h"
#include <mutex>
#include <optional>
#include <thread>

namespace lume::platform::windows {
namespace {
enum class Step { Apply, Tick, Maintain, Shutdown };
struct Work {bool watch; Step step; bool reportFailure;};
struct Effect {
    const char* status;
    const char* kind;
    const char* stage;
    unsigned registered,applied;
};
static_assert(sizeof(Effect)==32 && sizeof(Work)==12 && sizeof(taskbar::Status)==40);
extern "C" {
bool lens_taskbar_external(const taskbar::Status*);
Effect lens_taskbar_effect(const taskbar::Status*,widget::bridge::Str);
Work lens_taskbar_work(const taskbar::Status*,bool,bool,bool,bool);
bool lens_taskbar_idle(const taskbar::Status*,bool);
ULONGLONG lens_taskbar_reveal(ULONGLONG,unsigned,bool);
}
bool TrayInteractionActive() {
    const auto foreground = GetForegroundWindow();
    wchar_t name[96]{};
    if (!foreground || !GetClassNameW(foreground, name, 96)) return false;
    return wcscmp(name,L"Shell_TrayWnd")==0 || wcscmp(name,L"NotifyIconOverflowWindow")==0 ||
        wcscmp(name,L"TopLevelWindowForOverflowXamlIsland")==0;
}
bool Equal(const taskbar::Status& a, const taskbar::Status& b) {
    return a.preferences == b.preferences && a.mode == b.mode && a.error == b.error &&
        a.running == b.running && a.pendingRecovery == b.pendingRecovery && a.taskbars == b.taskbars &&
        a.active == b.active && a.hideApplied == b.hideApplied &&
        a.effectiveAutoHide == b.effectiveAutoHide && a.fullyHidden == b.fullyHidden &&
        a.autoHideDemand == b.autoHideDemand;
}
bool Equal(const taskbar::TransparencyStatus& a, const taskbar::TransparencyStatus& b) {
    return a.effectStatus == b.effectStatus && a.taskbarType == b.taskbarType && a.stage == b.stage && a.hresult == b.hresult &&
        a.registeredTaskbars == b.registeredTaskbars && a.backgrounds == b.backgrounds &&
        a.appliedTaskbars == b.appliedTaskbars;
}
}
struct TaskbarRuntime::Impl {
    Impl(TaskbarPaths paths, Notify changed, settings::IFileStore* files, PortFactory factory)
        : notify(std::move(changed)), store(files ? *files : localFiles),
          port(factory ? factory(paths, cancel) : paths.allowSystemEffects ? std::make_unique<WindowsTaskbarPort>(paths, cancel) : nullptr),
          controller(port ? std::make_unique<taskbar::Controller>(store, paths.stateFile, *port) : nullptr) {
        if (controller) { status.state = controller->Snapshot(); status.loaded = controller->Loaded(); }
        else { status.state.error = paths.allowSystemEffects ? taskbar::Error::Unsupported : taskbar::Error::SystemEffectsDisabled; status.loaded = taskbar::LoadState::Failed; }
    }
    ~Impl() { Shutdown(); }
    void Publish(bool exiting = false, std::optional<taskbar::Error> error = {}) {
        Notify callback;
        const auto nextState = controller->Snapshot();
        taskbar::TransparencyStatus transparency;
        if(lens_taskbar_external(&nextState))transparency=port->Transparency();
        const auto effect=lens_taskbar_effect(&nextState,widget::bridge::Text(transparency.effectStatus));
        if(effect.status)transparency.effectStatus=effect.status;
        if(effect.kind){
            transparency.taskbarType=effect.kind;
            transparency.stage=effect.stage;
            transparency.registeredTaskbars=transparency.backgrounds=effect.registered;
            transparency.appliedTaskbars=effect.applied;
        }
        if (!exiting && !error && !cancel && backing.Take(nextState, transparency, GetTickCount64()))
            port->RefreshTransparentBacking(backing.Event());
        {
            std::lock_guard<std::mutex> lock(mutex);
            auto next = controller->Snapshot(); if (error) next.error = *error;
            const bool applying = pending.has_value();
            if (!Equal(status.state, next) || !Equal(status.transparency, transparency) || status.applying != applying || exiting) {
                status.state = next; status.loaded = controller->Loaded();
                if (!Equal(status.transparency, transparency)) {
                    diag::Log("taskbar-effect", "status=" + transparency.effectStatus + " stage=" + transparency.stage +
                        " type=" + transparency.taskbarType +
                        " hr=" + std::to_string(transparency.hresult) +
                        " registered=" + std::to_string(transparency.registeredTaskbars) +
                        " backgrounds=" + std::to_string(transparency.backgrounds) +
                        " applied=" + std::to_string(transparency.appliedTaskbars));
                }
                status.transparency = std::move(transparency);
                status.applying = applying; ++status.revision; callback = notify;
            }
            if (exiting) status.worker = false;
        }
        if (callback) callback();
    }
    bool Start(std::optional<taskbar::Preferences> next, std::optional<bool> demand = {}, unsigned revealMs = 0) {
        std::lock_guard<std::mutex> operation(operationMutex);
        std::thread finished;
        {
            std::lock_guard<std::mutex> lock(mutex);
            if (stopped || !controller || status.loaded == taskbar::LoadState::Failed) return false;
            if (revealMs) revealUntil = lens_taskbar_reveal(GetTickCount64(),revealMs,false);
            if (status.worker) {
                if (next) { pending = *next; accepted = *next; }
                if (demand) pendingDemand = *demand;
                cancel = true; status.applying = true;
                SetEvent(requestEvent); return true;
            }
            if (worker.joinable()) finished = std::move(worker);
        }
        if (finished.joinable()) finished.join();
        {
            std::lock_guard<std::mutex> lock(mutex);
            if (next) pending = *next;
            if (demand) demandValue = *demand; // No worker runs, so the mutex owns it.
            if (!next && !demandValue && !revealUntil && !status.state.preferences.enabled && !status.state.pendingRecovery) return true;
            requestEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
            if (!requestEvent) { status.state.error = taskbar::Error::Watch; return false; }
            cancel = false; status.worker = true; status.applying = true;
            try { worker = std::thread([this] { Run(); }); }
            catch (...) {
                CloseHandle(requestEvent); requestEvent = nullptr;
                status.worker = false; status.applying = false; status.state.error = taskbar::Error::Watch;
                return false;
            }
            if (next) accepted = *next;
        }
        return true;
    }
    void CloseEvent() {
        std::lock_guard<std::mutex> lock(mutex);
        if (requestEvent) { CloseHandle(requestEvent); requestEvent = nullptr; }
    }
    void Run() {
        TaskbarWatch watch;
        backing = {};
        bool watching = false;
        taskbar_backing::Clock timer;
        for (;;) {
            std::optional<taskbar::Preferences> request;
            bool stop = false, demand = false, reveal = false;
            {
                std::lock_guard<std::mutex> lock(mutex);
                stop = stopped; request = pending; pending.reset();
                if (pendingDemand) { demandValue = *pendingDemand; pendingDemand.reset(); }
                demand = demandValue;
                if (revealUntil && GetTickCount64() >= revealUntil) {
                    const bool active=TrayInteractionActive();revealUntil=lens_taskbar_reveal(GetTickCount64(),0,active);
                }
                reveal = revealUntil != 0;
                ResetEvent(requestEvent);
                if (!stop) cancel = false;
            }
            if (stop) {
                const bool restored = controller->Shutdown(request);
                watch.Stop(); CloseEvent(); Publish(true);
                controller.reset(); port.reset();
                std::lock_guard<std::mutex> lock(mutex);
                shutdownOk = restored; status.applying = false;
                return;
            }
            if (controller->AutoHideDemand() != demand) {
                controller->SetAutoHideDemand(demand);
                timer = {};
            }
            controller->SetTrayReveal(reveal);
            const auto before = controller->Snapshot();
            const bool reloaded = before.error == taskbar::Error::CoreRestartRequired && port->CoreReloadResolved();
            if (reloaded) port->ResetCoreFailure();
            if (request) { timer = {}; }
            const auto plan=[&](bool failed){
                return lens_taskbar_work(&before,request.has_value(),request&&request->enabled,reloaded,failed);
            };
            auto work=plan(false);
            if (!watching && work.watch) {
                watching=watch.Start();
                if(!watching)work=plan(true);
            }
            // Keep recovery on the owning thread even if the listener failed.
            bool ok=false;
            switch(work.step){
            case Step::Shutdown:ok=controller->Shutdown();break;
            case Step::Apply:ok=request&&controller->Apply(*request);break;
            case Step::Maintain:ok=controller->MaintainHiding();break;
            case Step::Tick:ok=controller->Tick();break;
            }
            if (!ok && controller->Snapshot().error == taskbar::Error::Cancelled) {
                // Superseded by a newer request: run it instead of reporting.
                std::lock_guard<std::mutex> lock(mutex);
                if (stopped || pending || pendingDemand) continue;
            }
            const std::optional<taskbar::Error> watchError = work.reportFailure && ok
                ? std::optional<taskbar::Error>{taskbar::Error::Watch} : std::nullopt;
            Publish(false, watchError);
            const auto state = controller->Snapshot();
            watch.TrackRedraw(taskbar_backing::lens_backing_track(&state));
            const bool idle=lens_taskbar_idle(&state,work.watch&&!watching);
            {
                std::lock_guard<std::mutex> lock(mutex);
                if (stopped || pending || pendingDemand) continue;
                accepted.reset(); // Settled failures remain failures; exit only flushes unfinished requests.
                if (idle) status.worker = false;
            }
            if (idle) {
                watch.Stop(); CloseEvent(); Publish(true, watchError); return;
            }
            timer.Arm(state,ok,reveal,backing,GetTickCount64());
            bool repeat = false;
            while (!repeat) {
                HANDLE handles[2]{requestEvent, nullptr}; DWORD count = 1;
                const auto signal = port->ExitSignal();
                if (state.running && signal) handles[count++] = reinterpret_cast<HANDLE>(signal);
                const auto now = GetTickCount64();
                const DWORD wait = timer.due ? static_cast<DWORD>(timer.due > now ? timer.due - now : 0) : INFINITE;
                const auto result = MsgWaitForMultipleObjectsEx(count, handles, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                if (result == WAIT_OBJECT_0 || result == WAIT_TIMEOUT) { repeat = true; continue; }
                if (count == 2 && result == WAIT_OBJECT_0 + 1) { repeat = true; timer.settle = false; continue; }
                if (result == WAIT_OBJECT_0 + count) {
                    MSG message{};
                    while (PeekMessageW(&message, nullptr, 0, 0, PM_REMOVE)) {
                        TranslateMessage(&message); DispatchMessageW(&message);
                    }
                    timer.Event(state,watch.Consume(),backing,GetTickCount64());
                } else {
                    Publish(false, taskbar::Error::Watch);
                    WaitForSingleObject(requestEvent, INFINITE); repeat = true;
                }
            }
        }
    }
    bool Shutdown() {
        std::lock_guard<std::mutex> operation(operationMutex);
        std::thread finishing;
        {
            std::lock_guard<std::mutex> lock(mutex);
            if (stopped && !worker.joinable()) return shutdownOk;
            stopped = true; pending = accepted; cancel = true;
            if (requestEvent) SetEvent(requestEvent);
            if (worker.joinable()) finishing = std::move(worker);
        }
        if (finishing.joinable()) finishing.join();
        std::lock_guard<std::mutex> lock(mutex);
        status.worker = false; status.applying = false;
        return shutdownOk;
    }
    TaskbarRuntimeStatus Snapshot() const { std::lock_guard<std::mutex> lock(mutex); return status; }
    LocalSettingsFileStore localFiles;
    Notify notify;
    taskbar::RecordStore store;
    std::atomic_bool cancel{false};
    std::unique_ptr<taskbar::ITaskbarPort> port;
    std::unique_ptr<taskbar::Controller> controller;
    taskbar_backing::Schedule backing;
    mutable std::mutex mutex;
    std::mutex operationMutex;
    std::optional<taskbar::Preferences> pending;
    std::optional<taskbar::Preferences> accepted;
    std::optional<bool> pendingDemand;
    bool demandValue = false;
    ULONGLONG revealUntil = 0;
    std::thread worker;
    HANDLE requestEvent = nullptr;
    TaskbarRuntimeStatus status;
    bool stopped = false, shutdownOk = true;
};
TaskbarRuntime::TaskbarRuntime(TaskbarPaths p, Notify n, settings::IFileStore* f, PortFactory factory)
    : impl_(std::make_unique<Impl>(std::move(p), std::move(n), f, std::move(factory))) {}
TaskbarRuntime::~TaskbarRuntime() = default;
bool TaskbarRuntime::Apply(taskbar::Preferences p) { return impl_->Start(p); }
bool TaskbarRuntime::Restore() {
    {
        // No worker runs before the first Start, so this thread may use the controller.
        std::lock_guard<std::mutex> lock(impl_->mutex);
        if (impl_->controller && !impl_->status.worker) impl_->controller->RepairOrphans();
    }
    return impl_->Start({});
}
bool TaskbarRuntime::RequireAutoHide(bool value) { return impl_->Start({}, value); }
bool TaskbarRuntime::RevealForTray(unsigned milliseconds) { return milliseconds && impl_->Start({}, {}, milliseconds); }
bool TaskbarRuntime::Shutdown() { return impl_->Shutdown(); }
TaskbarRuntimeStatus TaskbarRuntime::Snapshot() const { return impl_->Snapshot(); }
}  // namespace lume::platform::windows
