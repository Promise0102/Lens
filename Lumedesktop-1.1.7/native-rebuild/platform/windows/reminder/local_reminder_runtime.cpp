#include "platform/windows/reminder/local_reminder_runtime.h"
#include "core/todo/todo_model.h"
#include "platform/windows/reminder/reminder_attention.h"
#include "platform/windows/reminder/reminder_policy.h"
#include "platform/windows/text_util.h"
#include <unordered_map>
#include <algorithm>
#include <tuple>
#include <utility>

namespace lume::platform::windows {
namespace {
constexpr wchar_t kClass[] = L"LumeLocalReminderRuntime";
constexpr UINT kRefresh = WM_APP + 0x392;
constexpr UINT_PTR kTimer = 1;
constexpr UINT_PTR kAttentionTimer = 2;
constexpr UINT kAttention = WM_APP + 0x393;
// OUTOFCONTEXT callbacks are dispatched on the installing UI thread.
thread_local std::unordered_map<HWINEVENTHOOK, HWND> attentionTargets;
void CALLBACK AttentionChanged(HWINEVENTHOOK hook, DWORD, HWND, LONG, LONG, DWORD, DWORD) {
    const auto found = attentionTargets.find(hook);
    if (found != attentionTargets.end()) PostMessageW(found->second, kAttention, 0, 0);
}
namespace policy=reminder_policy;
static_assert(static_cast<int>(LocalReminderError::LedgerLoadFailed)==3&&
              static_cast<int>(LocalReminderError::LedgerWriteFailed)==4&&
              static_cast<int>(LocalReminderError::PresenterFailed)==5&&
              static_cast<int>(LocalReminderError::RepositoryUnavailable)==7);
policy::Local LocalTime(const todo::ILocalTimePort& time,todo::Millis at){
    const auto local=time.ToLocal(at);
    if(!local)return {};
    return {local->date.year,local->date.month,local->date.day,local->hour,local->minute,true};
}
ReminderNotice Notice(const todo::TaskView& task,const todo::ILocalTimePort& time,todo::Millis now){
    ReminderNotice result{task.id,*task.reminderAt,text::Wide(task.title),{},{}};
    const auto start=task.schedule?task.schedule->startAt:*task.reminderAt;
    const auto end=task.schedule?task.schedule->endAt:0;
    const policy::Schedule schedule{LocalTime(time,start),task.schedule?LocalTime(time,end):policy::Local{},
        start,end,now,task.schedule.has_value()};
    policy::lens_reminder_label(schedule,&result,[](void* ctx,policy::Text when,policy::Text status)noexcept{
        auto& notice=*static_cast<ReminderNotice*>(ctx);
        notice.time.assign(when.ptr,when.size);notice.status.assign(status.ptr,status.size);
    });
    return result;
}
bool Active(const todo::TaskView& task) {
    return policy::lens_reminder_active(!task.id.empty(),task.completed,task.deletedAt.has_value(),task.reminderAt.has_value());
}
} // namespace

struct LocalReminderRuntime::Impl : std::enable_shared_from_this<Impl> {
    HINSTANCE instance;
    reminder::ReminderLedger ledger;
    LocalReminderPorts ports;
    ReminderAppearance appearance;
    std::unique_ptr<ReminderPresenter> presenter;
    HWND window = nullptr;
    HWINEVENTHOOK attentionHook = nullptr;
    bool attentionTimerArmed = false;
    bool started = false, stopped = false, refreshing = false, posted = false;
    bool refreshClock = false, timerArmed = false, retry = false;
    std::size_t pending = 0;
    std::optional<todo::Millis> nextAt;
    std::vector<reminder::Key> quietKeys;
    LocalReminderError error = LocalReminderError::None;
    using State = std::tuple<bool, std::size_t, std::size_t, LocalReminderError, reminder::ErrorCode>;
    std::optional<State> lastState;

    Impl(HINSTANCE i, settings::IFileStore& files, std::string path, LocalReminderPorts p, ReminderAppearance a)
        : instance(i), ledger(files, std::move(path)), ports(std::move(p)), appearance(a) {}
    ~Impl() { Stop(); }
    bool Allowed() const {
        return ports.canPresent ? ports.canPresent() : ReminderMayPresent(QueryReminderAttention());
    }
    void WatchAttention() {
        const bool needed = presenter && presenter->Count() > 0;
        if (needed && !attentionTimerArmed)
            attentionTimerArmed = SetTimer(window, kAttentionTimer, 250, nullptr) != 0;
        else if (!needed && attentionTimerArmed) {
            KillTimer(window, kAttentionTimer); attentionTimerArmed = false;
        }
        // If monitoring cannot be armed, prefer dismissing a notice to leaving
        // an unmonitored window over a future game or work session.
        if (needed && !attentionTimerArmed) presenter->Keep({});
    }
    void CheckAttention() {
        if (stopped || !presenter || !presenter->Count()) return;
        if (!Allowed()) { presenter->Keep({}); Queue(); }
        WatchAttention();
    }
    bool Work() const {
        return policy::lens_reminder_work(started,stopped,presenter&&presenter->Count(),pending,nextAt.has_value(),retry);
    }
    void Changed() {
        const State state{Work(), presenter ? presenter->Count() : 0, pending, error, ledger.Error()};
        if (lastState && *lastState == state) return;
        lastState = state;
        const auto callback = ports.changed;
        if (callback) callback();
    }
    void Queue(bool clock = false) {
        if (!started || stopped || !window) return;
        refreshClock = refreshClock || clock;
        if (!posted) posted = PostMessageW(window, kRefresh, 0, 0) != FALSE;
    }
    void CancelTimer() {
        if (window && timerArmed) KillTimer(window, kTimer);
        timerArmed = false;
    }
    void Arm(todo::Millis now) {
        CancelTimer();
        if(!window||stopped)return;
        const auto delay=policy::lens_reminder_delay(now,nextAt.value_or(0),nextAt.has_value(),retry,
            USER_TIMER_MINIMUM,USER_TIMER_MAXIMUM);
        if(!delay)return;
        timerArmed=SetTimer(window,kTimer,delay,nullptr)!=0;
        if (!timerArmed) { error = LocalReminderError::TimerFailed; retry = true; }
    }
    void Deliver(const std::vector<todo::TaskView>& due,todo::Millis now){
        using policy::Effect;
        using policy::Reply;
        std::unique_ptr<policy::Batch,decltype(&policy::lens_reminder_drop)> batch{
            policy::lens_reminder_batch(due.size(),bool(ports.deliver)),policy::lens_reminder_drop};
        auto step=policy::lens_reminder_step(batch.get());
        while(step.op!=Effect::Done){
            const auto key=[&](){
                const auto& task=due[step.index];
                return reminder::Key{task.id,*task.reminderAt};
            };
            Reply reply=Reply::Yes;
            switch(step.op){
            case Effect::Offer:
                if(!ports.deliver(Notice(due[step.index],*ports.time,now)))reply=Reply::No;
                break;
            case Effect::Mark:
                if(!ledger.MarkHandled({key()}))reply=Reply::WriteFailed;
                break;
            case Effect::Allowed:if(!Allowed())reply=Reply::No;break;
            case Effect::Hide:presenter->Keep({});break;
            case Effect::Quiet:quietKeys.push_back(key());break;
            case Effect::SaveQuiet:
                if(quietKeys.empty()||ledger.MarkHandled(quietKeys))quietKeys.clear();
                else reply=Reply::WriteFailed;
                break;
            case Effect::Capacity:
                if(!presenter->CanShow()){
                    reply=presenter->Count()==0&&presenter->Capacity()>0?Reply::PresenterFailed:Reply::Wait;
                }
                break;
            case Effect::Show:{
                const auto notice=Notice(due[step.index],*ports.time,now);
                bool attempted=false,committed=false;
                const auto shown=presenter->Show(notice,appearance,[&]{
                    attempted=true;
                    if(!Allowed())quietKeys.push_back(key());
                    committed=ledger.MarkHandled({key()});
                    return committed;
                },[&]{if(ports.presented)ports.presented(notice);});
                if(!shown)reply=attempted&&!committed?Reply::WriteFailed:Reply::PresenterFailed;
                break;
            }
            case Effect::Done:break;
            }
            step=policy::lens_reminder_next(batch.get(),reply);
            pending=step.pending;
        }
        error=static_cast<LocalReminderError>(step.error);
        retry=error!=LocalReminderError::None;
    }
    void Refresh() {
        if (!started || stopped) return;
        if (refreshing) { Queue(); return; }
        refreshing = true;
        CancelTimer();
        if (std::exchange(refreshClock, false) && ports.refreshTime) ports.refreshTime();
        if (stopped) { refreshing = false; return; }
        auto snapshot = ports.read();
        const auto now = ports.now();
        if (stopped) { refreshing = false; return; }
        // Each occurrence of a repeating schedule is its own (task, time) reminder.
        todo::AppendReminderOccurrences(snapshot.tasks, now, *ports.time);
        error = LocalReminderError::None;
        retry = false;
        pending = 0;
        nextAt.reset();
        if(!snapshot.writable||(!ledger.Ready()&&!ledger.Load())){
            // Keep visible windows when the repository cannot supply an authoritative snapshot.
            const auto active=static_cast<std::size_t>(std::count_if(snapshot.tasks.begin(),snapshot.tasks.end(),Active));
            const auto state=policy::lens_reminder_unavailable(snapshot.writable,active);
            pending=state.pending;retry=state.retry;error=static_cast<LocalReminderError>(state.error);
        }else{
            // A failed disk write must not turn a suppressed reminder into a
            // popup when attention becomes available again in this session.
            if (!quietKeys.empty()) {
                if (ledger.MarkHandled(quietKeys)) quietKeys.clear();
                else { error = LocalReminderError::LedgerWriteFailed; retry = true; }
            }
            const auto plan = ledger.Evaluate(snapshot, now);
            nextAt = plan.nextAt;
            // Evaluate excludes handled keys; already displayed windows must be
            // retained from the current repository, including handled keys.
            std::vector<ReminderNotice> active;
            for (const auto& task : snapshot.tasks)
                if (Active(task) && *task.reminderAt <= now) active.push_back(Notice(task, *ports.time, now));
            presenter->Keep(active);
            pending = plan.due.size();
            if (!plan.expired.empty() && !ledger.MarkHandled(plan.expired)) {
                error = LocalReminderError::LedgerWriteFailed;
                retry = true;
            }
            if(!retry)Deliver(plan.due,now);
        }
        if (!stopped) { WatchAttention(); Arm(now); }
        refreshing = false;
        if (!stopped) Changed();
    }
    bool Start() {
        if (stopped) return false;
        if (started) return true;
        if (!ports.read || !ports.time || !ports.now) { error = LocalReminderError::InvalidPorts; return false; }
        WNDCLASSEXW wc{};
        wc.cbSize = sizeof(wc); wc.hInstance = instance; wc.lpfnWndProc = Proc; wc.lpszClassName = kClass;
        if (!RegisterClassExW(&wc) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) {
            error = LocalReminderError::WindowCreationFailed; return false;
        }
        // Broadcasts do not reach message-only windows. This top-level window
        // is never shown and has no taskbar button or input surface.
        if (!CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, kClass, L"", WS_POPUP,
                             0, 0, 0, 0, nullptr, nullptr, instance, this)) {
            error = LocalReminderError::WindowCreationFailed; return false;
        }
        const std::weak_ptr<Impl> weak = shared_from_this();
        presenter = std::make_unique<ReminderPresenter>(instance,
            [weak](const std::string& id) {
                const auto self = weak.lock();
                if (!self || self->stopped) return false;
                const auto callback = self->ports.openTask;
                return callback && callback(id);
            }, [weak] { if (const auto self = weak.lock()) self->Queue(); },
            [weak] { const auto self = weak.lock(); return self && !self->stopped && self->Allowed(); });
        attentionHook = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, nullptr,
            AttentionChanged, 0, 0, WINEVENT_OUTOFCONTEXT);
        if (attentionHook) attentionTargets.emplace(attentionHook, window);
        presenter->UpdateAppearance(appearance);
        started = true;
        Refresh();
        return !stopped;
    }
    void Stop() {
        if (stopped) return;
        stopped = true;
        if (attentionHook) {
            attentionTargets.erase(attentionHook); UnhookWinEvent(attentionHook); attentionHook = nullptr;
        }
        if (attentionTimerArmed && window) KillTimer(window, kAttentionTimer);
        attentionTimerArmed = false;
        CancelTimer();
        if (presenter) presenter->Shutdown();
        if (window) DestroyWindow(window);
        started = false; posted = false; pending = 0; nextAt.reset(); retry = false;
        ports.openTask = {}; ports.changed = {};
    }
    static LRESULT CALLBACK Proc(HWND hwnd, UINT message, WPARAM wp, LPARAM lp) {
        if (message == WM_NCCREATE) {
            const auto self = static_cast<Impl*>(reinterpret_cast<CREATESTRUCTW*>(lp)->lpCreateParams);
            self->window = hwnd;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
        }
        const auto raw = reinterpret_cast<Impl*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
        if (!raw) return DefWindowProcW(hwnd, message, wp, lp);
        const auto self = raw->shared_from_this();
        switch (message) {
        case WM_NCDESTROY:
            self->window = nullptr; SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0); break;
        case kRefresh: self->posted = false; self->Refresh(); return 0;
        case kAttention: self->CheckAttention(); return 0;
        case WM_TIMER:
            if (wp == kAttentionTimer) { self->CheckAttention(); return 0; }
            if (wp == kTimer) { self->CancelTimer(); self->Queue(self->retry); return 0; }
            break;
        case WM_TIMECHANGE: self->Queue(true); return 0;
        case WM_SETTINGCHANGE:
            // Includes TimeZoneInformation and work-area changes. Refreshing
            // the injected clock is inexpensive and avoids OS-specific names.
            if (self->presenter) self->presenter->UpdateAppearance(self->appearance);
            self->Queue(true); return 0;
        case WM_DISPLAYCHANGE:
            if (self->presenter) self->presenter->UpdateAppearance(self->appearance);
            self->Queue(); return 0;
        case WM_POWERBROADCAST:
            if (wp == PBT_APMRESUMEAUTOMATIC || wp == PBT_APMRESUMESUSPEND || wp == PBT_APMRESUMECRITICAL) self->Queue(true);
            return TRUE;
        case WM_CLOSE: return 0;
        }
        return DefWindowProcW(hwnd, message, wp, lp);
    }
};

LocalReminderRuntime::LocalReminderRuntime(HINSTANCE i, settings::IFileStore& files, std::string path,
                                         LocalReminderPorts ports, ReminderAppearance appearance)
    : impl_(std::make_shared<Impl>(i, files, std::move(path), std::move(ports), appearance)) {}
LocalReminderRuntime::~LocalReminderRuntime() { Shutdown(); }
bool LocalReminderRuntime::Start() { const auto self = impl_; return self->Start(); }
void LocalReminderRuntime::Refresh() { const auto self = impl_; self->Refresh(); }
void LocalReminderRuntime::UpdateAppearance(const ReminderAppearance& appearance) {
    const auto self = impl_;
    if (self->stopped) return;
    self->appearance = appearance;
    if (self->presenter) self->presenter->UpdateAppearance(appearance);
    self->Queue();
}
void LocalReminderRuntime::Shutdown() { const auto self = impl_; self->Stop(); }
bool LocalReminderRuntime::HasWork() const { return impl_->Work(); }
HWND LocalReminderRuntime::Handle() const { return impl_->window; }
std::size_t LocalReminderRuntime::PresenterCount() const { return impl_->presenter ? impl_->presenter->Count() : 0; }
HWND LocalReminderRuntime::PresenterHandle(std::size_t index) const { return impl_->presenter ? impl_->presenter->Handle(index) : nullptr; }
std::size_t LocalReminderRuntime::PendingCount() const { return impl_->pending; }
bool LocalReminderRuntime::TimerArmed() const { return impl_->timerArmed; }
std::optional<todo::Millis> LocalReminderRuntime::NextAt() const { return impl_->nextAt; }
LocalReminderError LocalReminderRuntime::Error() const { return impl_->error; }
reminder::ErrorCode LocalReminderRuntime::LedgerError() const { return impl_->ledger.Error(); }
} // namespace lume::platform::windows
