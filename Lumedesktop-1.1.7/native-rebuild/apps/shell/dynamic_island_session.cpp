#include "apps/shell/dynamic_island_session.h"
#include "apps/shell/codex_notices.h"
#include "apps/shell/island_battery_reminder.h"
#include "platform/windows/dynamic_island/off_work_voice_captions.h"
#include "apps/shell/island_notification_preferences.h"
#include "apps/shell/island_notification_policy.h"
#include "apps/shell/island_tools_preferences.h"
#include "apps/shell/island_session_policy.h"
#include "apps/shell/island_playback.h"
#include "apps/shell/island_display_policy.h"
#include "core/widget/widget_preferences_store.h"
#include "platform/windows/local_settings_file_store.h"
#include "platform/windows/text_util.h"
#include "platform/windows/dynamic_island/island_window.h"
#include "platform/windows/dynamic_island/island_tools_data.h"
#include "platform/windows/dynamic_island/island_preview.h"
#include "platform/windows/dynamic_island/notification_receiver.h"
#include "platform/windows/dynamic_island/remote_message_receiver.h"
#include "platform/windows/dynamic_island/notification_audio.h"
#include "platform/windows/diagnostics/runtime_log.h"
#include "platform/windows/widget_ui/window_layer_policy.h"
#include "vendor/nlohmann/json.hpp"
#include <utility>
#include <exception>
#include <algorithm>
#include <chrono>
#include <ctime>
#include <cwchar>
#include <deque>
#include <atomic>
#include <limits>
#include <iterator>
#include <shellapi.h>

namespace lume::shell {
using namespace platform::windows;
namespace {
using island_display::WindowProjection;
enum class ApplyPhase:unsigned {Monitor,Display,Start};
extern "C" {
const WindowProjection* lens_island_views_new();
void lens_island_views_drop(const WindowProjection*);
void lens_island_views_stop(const WindowProjection*,bool);
IslandWindow* lens_island_views_find(const WindowProjection*,std::uint64_t);
void lens_island_views_visit(const WindowProjection*,IslandWindow*,void*,bool(*)(void*,IslandWindow*) noexcept);
bool lens_island_views_project(const WindowProjection*,IslandWindow*,island_display::Inventory,int,dynamic_island::ffi::Text,void*,
    IslandWindow*(*)(void*,std::uint64_t) noexcept,void(*)(IslandWindow*) noexcept,
    bool(*)(void*,IslandWindow*,std::size_t,ApplyPhase) noexcept);
}
constexpr std::size_t MaxHistoryBytes = 2 * 1024 * 1024;
bool MessageKind(std::string_view kind){return inbox::lens_notice_is_message(inbox::Borrow(kind));}
NotificationReceiverOptions ReceiverOptions(bool enabled,const IslandNotificationSettings& p){
    return {enabled,p.messagesQQ,p.messagesWeChat,p.messagePreview,p.wechatSummaries,p.messagesAI};
}
std::wstring HistoryTime(std::int64_t timestamp) {
    if (timestamp <= 0 || timestamp > 32535215999LL) return {};
    const auto seconds = static_cast<std::time_t>(timestamp);
    std::tm local{};
    if (localtime_s(&local, &seconds) != 0) return {};
    wchar_t value[32]{};
    if (!std::wcsftime(value, std::size(value), L"%Y-%m-%d %H:%M", &local)) return {};
    return value;
}
struct ReminderVoice {
    NotificationAudio audio;
    std::function<void(bool)> playback;
    std::function<float()> level;
    std::function<std::optional<unsigned>()> position;
    mutable unsigned lastPositionMs = 0;
    ULONGLONG startedAt = 0;
    inbox::Lease lease{};
    bool playing=false;
    void Present(bool visible){
        const auto action=inbox::lens_notice_lease(&lease,visible);
        if(action==inbox::Visibility::Start){
            startedAt=GetTickCount64();
            if(playback){playback(true);playing=true;}
            else playing=audio.PlayOffWork();
            diag::Log("island-notifications",playing?"off-work-voice=start":"off-work-voice=unavailable");
        }else if(action==inbox::Visibility::Stop)Stop();
    }
    void Stop() {
        if (!playing) return;
        playing = false;
        if (playback) playback(false);
        else audio.Stop();
    }
    float Level() const { return playing && lease.viewers ? (level ? level() : audio.Level()) : 0.f; }
    bool Playing() const {
        if (!lease.played || !lease.viewers) return false;
        return playing ? (playback || audio.Playing()) : GetTickCount64() - startedAt < NotificationAudio::DurationMilliseconds;
    }
    std::wstring Caption(bool english) const {
        if(!lease.played)return {};
        const bool fallback=!playing&&lease.viewers;
        const bool finished=!lease.viewers||(!fallback&&!playback&&!audio.Playing());
        std::optional<unsigned> actual;
        if(!fallback&&!finished)actual=position?position():(playback?std::nullopt:audio.PositionMilliseconds());
        lastPositionMs=inbox::lens_notice_position(lastPositionMs,NotificationAudio::DurationMilliseconds,
            fallback?GetTickCount64()-startedAt:0,fallback,finished,actual.value_or(0),actual.has_value());
        return std::wstring(OffWorkVoiceCaption(lastPositionMs, english));
    }
    ~ReminderVoice() { Stop(); }
};
}
struct DynamicIslandSession::Impl {
    DynamicIslandSessionOptions options;
    MaterialSelectionHandler materialSelection;
    HINSTANCE instance;
    LocalSettingsFileStore local;
    settings::IFileStore& files;
    IslandNotificationPreferences notificationPreferences;
    inbox::Owner reminderHistory{inbox::lens_inbox_create(),inbox::lens_inbox_drop};
    std::shared_ptr<const std::vector<IslandHistoryEntry>> reminderHistoryView;
    IslandWindow::ReadMarkers historyRead=std::make_shared<std::set<std::uint64_t>>();
    IslandToolsPreferences toolsPreferences;
    IslandReminderScheduler reminderScheduler;
    IslandBatteryReminder batteryReminder;
    std::uint64_t batteryNoticeId = 0;
    IslandNotificationReceiver notificationReceiver;
    CodexNotices codexNotices;
    RemoteIslandMessageReceiver remoteMessageReceiver;
    struct PendingNotification { IslandNotification notice; std::uint64_t expires=0; bool deferredLogged=false; };
    std::deque<PendingNotification> pendingNotifications;
    std::optional<RemoteIslandMessage> pendingRemoteMessage;
    std::string lastNotificationRuntime;
    NotificationReceiverState lastReceiverState;
    bool notificationsEnabled=false,redactedWhileLocked=false;
    inbox::Sources sources{};
    std::string lastRemoteMessageId;
    static constexpr UINT NotificationWakeMessage=WM_APP+0x362;
    static constexpr UINT_PTR OffWorkTimer=1;
    HWND notificationWakeWindow=nullptr;
    WPARAM notificationWakeCookie=0;
    std::uint64_t offWorkTimerDue=0;
    widget::Limits limits{260,48,220,44,560,220};
    widget::PreferencesStore store;
    widget::Preferences prefs;
    widget::LoadState load = widget::LoadState::Fresh;
    dynamic_island::Model model;
    std::shared_ptr<IslandToolsData> tools;
    HWND toolsWakeWindow=nullptr;
    bool toolsWatching=false,toolsVisible=false,toolsApplying=false,toolsUpdatePending=false;
    std::uint64_t toolsRevision=0;
    std::string toolsError;
    IslandWindow window;
    std::unique_ptr<const WindowProjection,decltype(&lens_island_views_drop)> mirrors{
        lens_island_views_new(),&lens_island_views_drop};
    std::vector<IslandMonitor> screens;
    ULONGLONG screensChecked=0;
    std::string error;
    IslandDisplay display;
    int lastCountdownNoticeDay=0;
    std::unique_ptr<IslandPreviewRenderer> previewRenderer;
    bool stopped = false, english = false;
    bool weatherRequested = false, previewActive = false;
    island_playback::Session playback{};
    std::atomic<bool> analysisVisible{false};
    void RefreshAnalysisVisibility(){
        bool visible=false;
        EachWindow([&](auto& target){visible=visible||window_layer::ContentVisible(target.Handle());});
        analysisVisible.store(visible,std::memory_order_relaxed);
    }
    std::string expectedTrack;
    Impl(HINSTANCE module, DynamicIslandSessionOptions o, settings::IFileStore* f)
        : options(std::move(o)), instance(module), files(f?*f:local), notificationPreferences(files,options.preferencesPath),
          toolsPreferences(files,options.preferencesPath),
          store(files,limits), prefs(widget::Defaults(limits)),
          window(module,[this](dynamic_island::Action action){Action(action);},options.notificationAllowed,
              options.editWidget) {
        const auto path=std::filesystem::u8path(options.preferencesPath);
        tools=std::make_shared<IslandToolsData>(!f&&path.is_absolute()?std::filesystem::path(path.wstring()+L".tools"):std::filesystem::path{});
        const auto& toolSettings=toolsPreferences.Snapshot();
        tools->ApplyPreferences(toolSettings.clipboardEnabled,toolSettings.stashEnabled,static_cast<std::size_t>(toolSettings.clipboardLimit));
        toolsError=toolsPreferences.Error();
        tools->onChanged=[this]{ToolsChanged();};
        LoadHistory();
        LoadRemoteMessageState();
        SyncHistory();
        window.SetToolsData(tools);
        window.SetSeekHandler(options.seek);
        AttachCompactStyle(window);
        window.SetTodoSource(options.todos);
        const auto loaded=store.Load(options.preferencesPath);prefs=loaded.value;load=loaded.state;
        prefs.locked = true;
        screens=ReadScreens();
        LoadDisplay();
        BindLegacyScreen();
    }
    std::vector<IslandMonitor> ReadScreens() const {
        return options.monitors?options.monitors():ConnectedIslandMonitors();
    }
    std::wstring ScreenIdentity(int screen) const {
        if(screen<=0||screen>static_cast<int>(screens.size()))return {};
        return DisplayMonitorIdentity(screens[static_cast<std::size_t>(screen-1)]);
    }
    void BindLegacyScreen() {
        const auto slot=island_display::Select(screens,display);
        if(slot.bind)display.screenIdentity=DisplayMonitorIdentity(screens[slot.first]);
    }
    template<class F> void VisitWindows(IslandWindow* first,F action) const {
        struct Context { F& apply;std::exception_ptr failure; } ctx{action,{}};
        lens_island_views_visit(mirrors.get(),first,&ctx,[](void* data,IslandWindow* target) noexcept {
            auto& state=*static_cast<Context*>(data);
            try{state.apply(*target);return true;}
            catch(...){state.failure=std::current_exception();return false;}
        });
        if(ctx.failure)std::rethrow_exception(ctx.failure);
    }
    template<class F> void EachWindow(F action){VisitWindows(&window,std::move(action));}
    std::string HistoryPath() const {
        const auto& path = options.preferencesPath;
        if (path.empty()) return {};
        const auto suffix = path.rfind(".json");
        return suffix != std::string::npos && suffix + 5 == path.size()
            ? path.substr(0, suffix) + "-reminder-history.json" : path + ".reminder-history.json";
    }
    std::string RemoteMessageStatePath() const {
        const auto& path=options.preferencesPath;
        if(path.empty())return {};
        const auto suffix=path.rfind(".json");
        return suffix!=std::string::npos&&suffix+5==path.size()
            ? path.substr(0,suffix)+"-island-message.json" : path+".island-message.json";
    }
    void LoadRemoteMessageState() {
        const auto path=RemoteMessageStatePath();
        std::string bytes;
        if(path.empty()||!files.ReadBounded(path,512,bytes))return;
        const auto document=nlohmann::json::parse(bytes,nullptr,false);
        if(document.is_object()&&document.value("version",nlohmann::json{})==1&&
            document.contains("id")&&document["id"].is_string()){
            const auto id=document["id"].get<std::string>();
            if(id.size()<=96)lastRemoteMessageId=id;
        }
    }
    void SaveRemoteMessageState(std::string_view id) {
        const auto path=RemoteMessageStatePath();
        if(path.empty()||id.empty()||id.size()>96)return;
        const auto bytes=nlohmann::json{{"version",1},{"id",id}}.dump();
        if(files.Write(path,bytes))lastRemoteMessageId=std::string(id);
    }
    void LoadHistory() {
        const auto path = HistoryPath();
        std::string bytes;
        if (path.empty() || !files.ReadBounded(path, MaxHistoryBytes, bytes)) return;
        if(inbox::lens_inbox_load(reminderHistory.get(),inbox::Borrow(bytes),
            [](std::int64_t time)noexcept{return !HistoryTime(time).empty();}))SaveHistory();
    }
    bool WriteHistory(const std::string& bytes) {
        const auto path=HistoryPath();
        if(path.empty())return false;
        if(island_settings::Replace(files,path,bytes,MaxHistoryBytes))return true;
        diag::Log("island-notifications","reminder history save failed");
        return false;
    }
    void SaveHistory(){
        std::string bytes;
        inbox::lens_inbox_encode(reminderHistory.get(),island_settings::Write(bytes));
        WriteHistory(bytes);
    }
    bool OpenHistoryEntry(std::uint64_t id) {
        if(stopped||!reminderHistory)return false;
        using Action=inbox::Action;
        const auto target=inbox::lens_inbox_open(reminderHistory.get(),id,static_cast<bool>(options.todos.openTask));
        std::function<void()> launch;
        switch(target.action){
        case Action::App:return notificationReceiver.OpenApp(target.key.String(),NotificationOpenOrigin::History);
        case Action::Task:options.todos.openTask(target.key.String());return true;
        case Action::Calendar:launch=options.todos.openCalendar;break;
        case Action::Pomodoro:launch=options.openPomodoroSettings;break;
        case Action::Battery:launch=options.openPerformanceSettings;break;
        case Action::Countdown:launch=options.openCountdownSettings;break;
        case Action::Weather:launch=options.openWeatherSettings;break;
        case Action::Reminder:launch=options.openReminderSettings;break;
        default:return false;
        }
        if(!launch)return false;
        launch();
        return true;
    }
    void DeleteHistoryEntry(std::uint64_t id) {
        if(stopped||!reminderHistory)return;
        if(!inbox::lens_inbox_delete(reminderHistory.get(),id,this,[](void* ctx,inbox::Bytes bytes)noexcept{
            try{return static_cast<Impl*>(ctx)->WriteHistory(bytes.String());}catch(...){return false;}
        }))return;
        historyRead->erase(id);
        SyncHistory();
    }
    std::array<int,3> MessageLimits()const{
        const auto& p=notificationPreferences.Snapshot();
        return {p.historyWeChatLimit,p.historyQQLimit,p.historyAILimit};
    }
    void AttachCompactStyle(IslandWindow& target) {
        target.SetCompactStyleHandler([this](IslandFace face,IslandTimeFont font){
            if(display.face==face&&display.timeFont==font)return;
            auto next=display;
            next.face=face;
            next.timeFont=font;
            if(CommitDisplay(next))Paint();
            Notify();
        });
    }
    void AttachHistory(IslandWindow& target) {
        target.SetHistorySource(reminderHistoryView,
            [this](std::uint64_t id) { return OpenHistoryEntry(id); },
            [this](std::uint64_t id) { DeleteHistoryEntry(id); },historyRead,MessageLimits());
    }
    void SyncHistory() {
        if(!reminderHistory)return;
        auto rows=std::make_shared<std::vector<IslandHistoryEntry>>();
        struct Projection {IslandWindow::ReadMarkers& read;std::vector<IslandHistoryEntry>& rows;};
        Projection projection{historyRead,*rows};
        const auto limitsForMessages=MessageLimits();
        inbox::lens_inbox_view(reminderHistory.get(),limitsForMessages.data(),english,&projection,
            [](void* ctx,std::uint64_t id)noexcept{static_cast<Projection*>(ctx)->read->erase(id);},
            [](void* ctx,const inbox::Row* row)noexcept{
                static_cast<Projection*>(ctx)->rows.push_back({inbox::Copy(row->name),inbox::Copy(row->title),
                    inbox::Copy(row->body),HistoryTime(row->time),false,row->id,row->kind.String(),
                    inbox::Copy(row->thread),row->time,inbox::Copy(row->app)});
            });
        reminderHistoryView=std::move(rows);
        EachWindow([&](auto& target){AttachHistory(target);});
    }
    std::function<void()> RecordWhenShown(std::string_view kind,std::wstring_view title,std::wstring_view body,
                                         std::string_view taskId={},std::string_view eventId={},
                                         std::wstring_view conversation={},std::wstring_view appName={}){
        if(!reminderHistory)return {};
        const inbox::Input input{inbox::Borrow(kind),inbox::Borrow(taskId),inbox::Borrow(eventId),
            inbox::View(title),inbox::View(body),inbox::View(conversation),inbox::View(appName)};
        auto* prepared=inbox::lens_inbox_prepare(reminderHistory.get(),&input);
        if(!prepared)return {};
        auto callback=std::shared_ptr<inbox::Prepared>(prepared,inbox::lens_inbox_release);
        return [this,callback]{
            if(stopped||!reminderHistory)return;
            const auto now=std::chrono::duration_cast<std::chrono::seconds>(
                std::chrono::system_clock::now().time_since_epoch()).count();
            const auto change=inbox::lens_inbox_shown(reminderHistory.get(),callback.get(),sources,now);
            if(!change.id)return;
            historyRead->erase(change.id);
            SyncHistory();
            if(change.save&&reminderHistory)SaveHistory();
        };
    }
    bool PresentNotification(IslandNotification notice) {
        if(!MessageKind(notice.icon))notice.shown=RecordWhenShown(notice.icon,notice.title,notice.body);
        bool accepted = false;
        EachWindow([&](auto& target) { accepted = target.ShowNotification(notice) || accepted; });
        return accepted;
    }
    bool Expanded() const {
        bool expanded=window.Expanded();
        if(!expanded)VisitWindows(nullptr,[&](const auto& mirror){expanded=expanded||mirror.Expanded();});
        return expanded;
    }
    static IslandDisplay ReleasedDisplay(IslandDisplay value) {
        island_display::Release(value);
        return value;
    }
    void StopWindows(bool cancel=true) {
        analysisVisible=false;lens_island_views_stop(mirrors.get(),cancel);window.Stop();
    }
    template<class F> std::string_view ApplyDisplay(island_display::Operation mode,bool enabled,F run) {
        const auto failure=island_display::Commit(mirrors.get(),mode,enabled,[&](auto step){
            return !stopped&&run(step);
        });
        // A second failure during restore must not leave a mixed layout live.
        if(failure=="rollback")StopWindows();
        return failure;
    }
    IslandWindow* MakeMirror(std::uint64_t ticket) {
        auto mirror=std::make_unique<IslandWindow>(instance,[this,ticket](dynamic_island::Action action){
            // Only the primary polls media. Old actions must not reach a
            // replacement display occupying the same slot after hot plug.
            if(action==dynamic_island::Action::Tick)return;
            if(auto* source=lens_island_views_find(mirrors.get(),ticket))Action(action,source->Handle());
        },options.notificationAllowed,options.editWidget);
        mirror->SetToolsData(tools);
        mirror->SetSeekHandler(options.seek);
        AttachCompactStyle(*mirror);
        AttachHistory(*mirror);
        mirror->SetTodoSource(options.todos);
        return mirror.release();
    }
    bool ProjectDisplay(const widget::Preferences& next,const IslandDisplay& value) {
        if(stopped)return false;
        if(!next.enabled){StopWindows(false);return true;}
        struct Context {
            Impl* session;
            std::vector<IslandMonitor> targets;
            widget::Preferences prefs;
            IslandDisplay released;
        } state{this,screens,next,ReleasedDisplay(value)};
        const auto ok=lens_island_views_project(mirrors.get(),&window,island_display::Screens(state.targets),
            value.screen,island_display::View(value.screenIdentity),&state,
            [](void* data,std::uint64_t ticket) noexcept -> IslandWindow* {
                try{return static_cast<Context*>(data)->session->MakeMirror(ticket);}
                catch(...){return nullptr;}
            },
            [](IslandWindow* mirror) noexcept {delete mirror;},
            [](void* data,IslandWindow* target,std::size_t index,ApplyPhase phase) noexcept {
                const auto& frame=*static_cast<Context*>(data);
                if(frame.session->stopped)return false;
                try{
                    if(phase==ApplyPhase::Monitor){target->SetMonitor(frame.targets.at(index));return true;}
                    if(phase==ApplyPhase::Display)return target->SetDisplay(frame.released);
                    return target->Start(frame.prefs,frame.released);
                }catch(...){return false;}
            });
        if(ok)RefreshAnalysisVisibility();
        return ok;
    }
    void RefreshScreens() {
        screensChecked=GetTickCount64();
        auto current=ReadScreens();
        if(current.empty()||current==screens)return;
        const auto previous=screens;screens=std::move(current);
        const auto failure=ApplyDisplay(island_display::Operation::Refresh,prefs.enabled,
            [&](island_display::Step step) {
                if(step==island_display::Step::Restore)screens=previous;
                return ProjectDisplay(prefs,display);
            });
        if(!failure.empty())error=failure;
        else BindLegacyScreen();
        RefreshWeather();Paint();Notify();
    }
    // Display options live beside the shared widget preferences, whose format
    // other widgets use; missing or unreadable files keep the defaults.
    std::string DisplayPath()const {
        auto path=options.preferencesPath;
        if(path.empty())return {};
        const auto dot=path.rfind(".json");
        return dot!=std::string::npos&&dot+5==path.size()?path.substr(0,dot)+"-display.json":path+".display";
    }
    void LoadDisplay() {
        std::string input;const auto path=DisplayPath();
        if(!path.empty()&&files.Exists(path)&&files.ReadBounded(path,8192,input))
            island_display::Load(input,display,lastCountdownNoticeDay);
    }
    bool SaveDisplay(const IslandDisplay& next) {
        const auto path=DisplayPath();if(path.empty())return true;
        const auto text=island_display::Encode(next,island_display::Format::File,lastCountdownNoticeDay);
        return island_settings::Replace(files,path,text,8192);
    }
    bool CommitDisplay(const IslandDisplay& next) {
        if(stopped)return false;
        // Apply first: a failed window rebuild must leave the saved file untouched.
        const auto previous=display;
        const auto failure=ApplyDisplay(island_display::Operation::Display,prefs.enabled,
            [&](island_display::Step step) {
                if(step==island_display::Step::Save)return SaveDisplay(next);
                return ProjectDisplay(prefs,step==island_display::Step::Restore?previous:next);
            });
        if(!failure.empty()){error=failure;Paint();return false;}
        display=next;SyncWeatherConsumer(prefs.enabled);RefreshWeather();error.clear();return true;
    }
    void SyncWeatherConsumer(bool enabled) {
        const auto& notifications=notificationPreferences.Snapshot();
        const bool wanted=island_display::lens_island_weather_active(enabled,island_display::Layout(display),
            notifications.weatherSevere,notifications.weatherRain,notifications.weatherTemperatureDrop);
        if(wanted==weatherRequested)return;
        weatherRequested=wanted;
        if(options.weatherActive)options.weatherActive(wanted);
    }
    std::uint64_t Now()const {return options.monotonicMillis?options.monotonicMillis():GetTickCount64();}
    IslandReminderTick NotificationContext() const {
        if(options.notificationContext)return options.notificationContext();
        IslandReminderTick tick;tick.nowMs=Now();tick.english=english;
        SYSTEMTIME localTime{};GetLocalTime(&localTime);
        tick.minuteOfDay=localTime.wHour*60+localTime.wMinute;
        tick.secondOfMinute=localTime.wSecond;
        tick.localDay=calendar::DaysSinceUnixEpoch({localTime.wYear,localTime.wMonth,localTime.wDay});
        LASTINPUTINFO input{sizeof(input)};
        if(GetLastInputInfo(&input))tick.idleMs=static_cast<DWORD>(GetTickCount()-input.dwTime);
        else tick.locked=true;
        const auto desktop=OpenInputDesktop(0,FALSE,DESKTOP_READOBJECTS);
        wchar_t name[80]{};DWORD bytes=0;
        if(!desktop)tick.locked=true;
        else {tick.locked=tick.locked||!GetUserObjectInformationW(desktop,UOI_NAME,name,sizeof(name),&bytes)||_wcsicmp(name,L"Default")!=0;CloseDesktop(desktop);}
        tick.weather=options.weather?options.weather():dynamic_island::Weather{};
        tick.weatherRevision=options.weatherUpdatedAt?options.weatherUpdatedAt():0;
        const auto utc=std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::system_clock::now().time_since_epoch()).count();
        if(tick.weatherRevision&&utc>=0&&tick.weatherRevision<=static_cast<std::uint64_t>(utc))tick.weatherAgeMs=static_cast<std::uint64_t>(utc)-tick.weatherRevision;
        return tick;
    }
    std::string NotificationRuntime(const IslandReminderTick& context,std::wstring_view base={}) const {
        const auto& p=notificationPreferences.Snapshot();
        const auto receiver=notificationReceiver.Snapshot();
        const inbox::Runtime runtime{inbox::Snapshot(receiver),context.weatherAgeMs,ReceiverOptions(notificationsEnabled,p),
            p.waterEnabled||p.standEnabled||p.sleepEnabled||p.offWorkEnabled,p.weatherSevere||p.weatherRain||p.weatherTemperatureDrop,
            context.weather.available,context.weather.failed,notificationsEnabled&&p.codexTasks&&codexNotices.Ready(),
            receiver.qqRealtime,receiver.summaryAvailable};
        std::string encoded;
        inbox::lens_notice_runtime(&runtime,inbox::View(base),island_settings::Write(encoded));
        return encoded;
    }
    std::wstring NotificationsState(std::wstring_view base={}) const {
        const auto text=base.empty()?notificationPreferences.State():std::wstring(base);
        const auto encoded=NotificationRuntime(NotificationContext(),text);
        return {encoded.begin(),encoded.end()};
    }
    static std::wstring ClipDetail(const IslandClip& clip) {
        std::wstring detail;
        if(clip.kind==IslandClip::Kind::Files){
            for(const auto& path:clip.files){
                if(!detail.empty())detail+=L"\n";
                detail+=path;
                if(detail.size()>IslandTextLimit){detail.resize(IslandTextLimit);break;}
            }
        }else if(clip.kind==IslandClip::Kind::Image){
            detail=std::to_wstring(clip.imageWidth)+L" \u00d7 "+std::to_wstring(clip.imageHeight);
        }
        return detail;
    }
    // Native HWND only. The leading '@' is impossible in a JSON message from
    // WebView2. Never touch the OS clipboard, original file or image loader.
    std::optional<std::wstring> ClipPreview(island_session::Command request) const {
        nlohmann::json out{{"version",1},{"type","island-clip-preview"},{"id",std::to_string(request.id)},
            {"revision",toolsRevision},{"requestId",request.request},{"kind","missing"}};
        if(request.op==island_session::Op::Preview)if(const auto clip=tools->FindClip(request.id)){
            const bool image=clip->kind==IslandClip::Kind::Image;
            out["kind"]=image?"image":clip->kind==IslandClip::Kind::Files?"files":"text";
            out["text"]=text::Utf8(clip->kind==IslandClip::Kind::Text?clip->text:ClipDetail(*clip));
            if(image&&clip->thumbnail){
                const auto& thumb=*clip->thumbnail;
                if(thumb.width&&thumb.width<=64&&thumb.height&&thumb.height<=64&&
                   thumb.pixels.size()==static_cast<std::size_t>(thumb.width)*thumb.height){
                    out["width"]=thumb.width;out["height"]=thumb.height;out["pixels"]=thumb.pixels;
                }
            }
        }
        const auto encoded=out.dump(-1,' ',true);return L"@"+std::wstring(encoded.begin(),encoded.end());
    }
    std::wstring ToolsState(const char* result="snapshot",bool saved=false,bool includeItems=true) const {
        using Json=nlohmann::json;
        Json items=Json::array();
        const auto& p=toolsPreferences.Snapshot();
        if(includeItems&&p.clipboardEnabled)for(const auto& clip:tools->history){
            if(!clip)continue;
            const char* kind=clip->kind==IslandClip::Kind::Files?"files":clip->kind==IslandClip::Kind::Image?"image":"text";
            const auto detail=ClipDetail(*clip);
            items.push_back({{"id",std::to_string(clip->id)},{"kind",kind},
                {"label",text::Utf8(IslandClipLabel(*clip,english))},
                {"text",clip->kind==IslandClip::Kind::Text?text::Utf8(clip->text):std::string{}},
                {"detail",text::Utf8(detail)}});
        }
        const Json state{{"version",1},{"type","island-tools-state"},
            {"preferences",{{"clipboardEnabled",p.clipboardEnabled},{"stashEnabled",p.stashEnabled},{"clipboardLimit",p.clipboardLimit}}},
            {"revision",toolsRevision},{"items",std::move(items)},{"stashCount",tools->files.size()},
            {"result",result},{"saved",saved},{"error",toolsError}};
        const auto encoded=state.dump(-1,' ',true);return {encoded.begin(),encoded.end()};
    }
    static LRESULT CALLBACK ToolsWakeProcedure(HWND hwnd,UINT message,WPARAM wparam,LPARAM lparam){
        if(message==WM_NCCREATE){
            const auto create=reinterpret_cast<CREATESTRUCTW*>(lparam);
            SetWindowLongPtrW(hwnd,GWLP_USERDATA,reinterpret_cast<LONG_PTR>(create->lpCreateParams));
        }
        const auto self=reinterpret_cast<Impl*>(GetWindowLongPtrW(hwnd,GWLP_USERDATA));
        if(message==WM_TIMER&&wparam==1){
            KillTimer(hwnd,1);
            if(self){
                self->toolsUpdatePending=false;
                if(!self->stopped&&self->toolsWatching&&self->toolsVisible&&self->options.notify)
                    self->options.notify(self->ToolsState());
            }
            return 0;
        }
        if(message==WM_NCDESTROY)SetWindowLongPtrW(hwnd,GWLP_USERDATA,0);
        return DefWindowProcW(hwnd,message,wparam,lparam);
    }
    bool EnsureToolsWake(){
        if(toolsWakeWindow)return true;
        WNDCLASSW type{};type.hInstance=instance;type.lpfnWndProc=ToolsWakeProcedure;
        type.lpszClassName=L"LumeIslandToolsDispatch";
        if(!RegisterClassW(&type)&&GetLastError()!=ERROR_CLASS_ALREADY_EXISTS)return false;
        toolsWakeWindow=CreateWindowExW(0,type.lpszClassName,L"",0,0,0,0,0,HWND_MESSAGE,nullptr,instance,this);
        return toolsWakeWindow!=nullptr;
    }
    void ClearToolsWake(){
        if(toolsWakeWindow)DestroyWindow(toolsWakeWindow);
        toolsWakeWindow=nullptr;toolsUpdatePending=false;
    }
    void ToolsChanged(){
        ++toolsRevision;
        if(stopped||toolsApplying||!toolsWatching||!toolsVisible||toolsUpdatePending||!EnsureToolsWake())return;
        // The native model reports UI-thread mutations. A single timer folds
        // bursts of clipboard changes into one snapshot only while requested.
        toolsUpdatePending=SetTimer(toolsWakeWindow,1,80,nullptr)!=0;
    }
    void SetToolsVisible(bool visible){
        toolsVisible=visible&&!stopped;
        if(!toolsVisible){toolsWatching=false;ClearToolsWake();}
    }
    std::optional<std::wstring> HandleTools(std::wstring_view raw){
        if(stopped)return {};
        using island_session::Op;
        const auto command=island_session::lens_island_tool_command(island_session::View(raw),toolsVisible,
            toolsPreferences.Snapshot().clipboardEnabled,toolsRevision);
        constexpr const char* results[]={"snapshot","applied","copied","removed"};
        const auto result=results[command.result];
        switch(command.op){
        case Op::Ignore:return {};
        case Op::Preview:case Op::Missing:return ClipPreview(command);
        case Op::Invalid:++toolsRevision;toolsError="invalid";return ToolsState(result,false);
        case Op::Snapshot:return ToolsState();
        case Op::Watch:
            toolsWatching=command.value!=0;
            if(toolsWatching&&toolsVisible)EnsureToolsWake();else ClearToolsWake();
            return ToolsState("snapshot",false,toolsWatching);
        case Op::Clipboard:case Op::Stash:case Op::Limit:{
            auto next=toolsPreferences.Snapshot();
            if(command.op==Op::Clipboard)next.clipboardEnabled=command.value!=0;
            else if(command.op==Op::Stash)next.stashEnabled=command.value!=0;
            else next.clipboardLimit=static_cast<int>(command.value);
            ++toolsRevision;
            if(!toolsPreferences.Commit(next)){toolsError=toolsPreferences.Error();return ToolsState(result,false);}
            toolsError.clear();toolsApplying=true;
            tools->ApplyPreferences(next.clipboardEnabled,next.stashEnabled,static_cast<std::size_t>(next.clipboardLimit));
            EachWindow([](auto& target){target.RefreshTools();});toolsApplying=false;
            return ToolsState(result,true);
        }
        case Op::Copy:case Op::Remove:break;
        }
        const auto id=command.id;
        ++toolsRevision;
        const auto clip=tools->FindClip(id);
        if(!clip){toolsError="missing";return ToolsState(result,false);}
        toolsError.clear();
        if(command.op==Op::Copy){
            const bool temporary=!toolsWakeWindow;
            const auto owner=window.Handle()?window.Handle():EnsureToolsWake()?toolsWakeWindow:nullptr;
            const bool copied=owner&&WriteIslandClipboard(owner,*clip);
            if(copied)tools->selfCopySequence=GetClipboardSequenceNumber();else toolsError="clipboard";
            if(temporary&&(!toolsWatching||!toolsVisible))ClearToolsWake();
            return ToolsState(result,false);
        }
        toolsApplying=true;const bool removed=tools->RemoveClip(id);
        EachWindow([](auto& target){target.RefreshTools();});toolsApplying=false;
        if(!removed)toolsError="missing";
        return ToolsState(result,removed);
    }
    void NotifyNotificationRuntime(const IslandReminderTick& tick){
        const auto encoded=NotificationRuntime(tick);
        if(encoded==lastNotificationRuntime)return;
        lastNotificationRuntime=encoded;
        const auto runtime=nlohmann::json::parse(encoded);
        diag::Log("island-notifications","runtime enabled="+std::string(notificationsEnabled?"true":"false")+
            " qq="+runtime["qq"].get<std::string>()+" wechat="+runtime["wechat"].get<std::string>()+
            " ai="+runtime["ai"].get<std::string>()+" wechatList="+(runtime["summaryAvailable"]==true?"ready":"off-or-waiting")+
            " qqMode="+(runtime["qqRealtime"].get<bool>()?std::string("events"):std::string("polling")));
        if(options.notify)options.notify(NotificationsState());
    }
    void ClearNotifications(){pendingNotifications.clear();EachWindow([](auto& target){target.ClearNotifications();});}
    static LRESULT CALLBACK NotificationWakeProcedure(HWND hwnd,UINT message,WPARAM wparam,LPARAM lparam){
        if(message==WM_NCCREATE){
            const auto create=reinterpret_cast<CREATESTRUCTW*>(lparam);
            SetWindowLongPtrW(hwnd,GWLP_USERDATA,reinterpret_cast<LONG_PTR>(create->lpCreateParams));
        }
        const auto self=reinterpret_cast<Impl*>(GetWindowLongPtrW(hwnd,GWLP_USERDATA));
        if(message==NotificationWakeMessage){
            if(self&&wparam==self->notificationWakeCookie)self->PollNotifications();
            return 0;
        }
        if(message==WM_TIMER&&wparam==OffWorkTimer){
            if(self){KillTimer(hwnd,OffWorkTimer);self->offWorkTimerDue=0;self->PollNotifications();}
            return 0;
        }
        if(message==WM_NCDESTROY)SetWindowLongPtrW(hwnd,GWLP_USERDATA,0);
        return DefWindowProcW(hwnd,message,wparam,lparam);
    }
    void SyncNotificationWake(bool enabled){
        if(!enabled){
            notificationReceiver.SetWakeTarget(nullptr,0,0);
            remoteMessageReceiver.SetWakeTarget(nullptr,0,0);
            if(notificationWakeWindow)DestroyWindow(notificationWakeWindow);
            notificationWakeWindow=nullptr;notificationWakeCookie=0;
            offWorkTimerDue=0;
            return;
        }
        if(notificationWakeWindow){
            notificationReceiver.SetWakeTarget(notificationWakeWindow,NotificationWakeMessage,notificationWakeCookie);
            remoteMessageReceiver.SetWakeTarget(notificationWakeWindow,NotificationWakeMessage,notificationWakeCookie);
            return;
        }
        WNDCLASSW type{};type.hInstance=instance;type.lpfnWndProc=NotificationWakeProcedure;
        type.lpszClassName=L"LumeIslandNotificationDispatch";
        if(!RegisterClassW(&type)&&GetLastError()!=ERROR_CLASS_ALREADY_EXISTS)return;
        static std::atomic<WPARAM> nextCookie{1};
        notificationWakeCookie=nextCookie.fetch_add(1,std::memory_order_relaxed);
        notificationWakeWindow=CreateWindowExW(0,type.lpszClassName,L"",0,0,0,0,0,HWND_MESSAGE,nullptr,instance,this);
        if(notificationWakeWindow){
            notificationReceiver.SetWakeTarget(notificationWakeWindow,NotificationWakeMessage,notificationWakeCookie);
            remoteMessageReceiver.SetWakeTarget(notificationWakeWindow,NotificationWakeMessage,notificationWakeCookie);
        }
        // The regular island tick remains a fallback if the dispatcher cannot
        // be created. The receiver never invokes session code on its worker.
    }
    void ScheduleOffWorkTimer(){
        if(!notificationWakeWindow)return;
        const auto& p=notificationPreferences.Snapshot();
        if(!notificationsEnabled||!p.offWorkEnabled||p.offWorkStyle!="countdown"||options.notificationContext){
            KillTimer(notificationWakeWindow,OffWorkTimer);offWorkTimerDue=0;return;
        }
        SYSTEMTIME clockTime{};GetLocalTime(&clockTime);
        const auto current=((clockTime.wHour*60u+clockTime.wMinute)*60u+clockTime.wSecond)*1000u+clockTime.wMilliseconds;
        const auto now=Now();
        const auto time=text::Wide(p.offWorkTime);
        const auto delay=island_session::lens_island_off_work(island_session::View(time),current,now,offWorkTimerDue);
        if(!delay){KillTimer(notificationWakeWindow,OffWorkTimer);offWorkTimerDue=0;return;}
        if(delay==std::numeric_limits<unsigned>::max())return;
        const auto due=now+delay;
        if(SetTimer(notificationWakeWindow,OffWorkTimer,delay,nullptr))offWorkTimerDue=due;
        else offWorkTimerDue=0;
    }
    void ForgetMessages(inbox::Forget forget){
        const auto [qq,wechat,ai]=forget;
        if(!qq&&!wechat&&!ai)return;
        const inbox::Sources affected{qq,wechat,ai,false,false,false};
        pendingNotifications.erase(std::remove_if(pendingNotifications.begin(),pendingNotifications.end(),
            [&](const auto& entry){return inbox::lens_notice_active(affected,inbox::Borrow(entry.notice.icon));}),
            pendingNotifications.end());
        const bool changed=inbox::lens_inbox_forget(reminderHistory.get(),forget);
        EachWindow([&](auto& target){target.ClearMessageNotifications(qq,wechat,ai);});
        if(changed)SyncHistory();
    }
    void ReceiveMessage(ReceivedIslandNotification message){
        const auto source=message.source;
        if(redactedWhileLocked||!inbox::lens_notice_active(sources,inbox::Borrow(source)))return;
        ReceivedIslandNotification formatted;
        const bool available=inbox::lens_notice_format(inbox::Borrow(source),inbox::Borrow(message.id),
            inbox::View(message.title),inbox::View(message.body),sources.preview,english,inbox::Write(formatted));
        // Only log availability, never message text or identity.
        if(sources.preview)diag::Log("island-receiver",source+(available?" preview=available":" preview=missing"));
        if(auto record=RecordWhenShown(source,formatted.title,formatted.body,{},message.id,message.conversation,message.app))record();
        IslandNotification notice{std::move(message.id),std::move(formatted.title),std::move(formatted.body),{},source,source};
        if(sources.preview&&source=="ai")notice.app=std::move(message.app);
        if(source!="ai")notice.activate=[this,source]{notificationReceiver.OpenApp(source);};
        QueueNotification(std::move(notice));
    }
    void DrainMessages(const IslandNotificationSettings& p){
        const auto selected=ReceiverOptions(true,p);
        for(auto& message:notificationReceiver.Drain()){
            if(inbox::lens_notice_selected(&selected,inbox::Borrow(message.source)))ReceiveMessage(std::move(message));
        }
        if(p.codexTasks)for(auto& message:codexNotices.Drain())ReceiveMessage(std::move(message));
    }
    void SyncNotifications(bool enabled,bool clear=false){
        notificationsEnabled=enabled;
        const auto& p=notificationPreferences.Snapshot();
        const bool remoteMessages=enabled&&options.remoteMessagesEnabled;
        remoteMessageReceiver.Configure(remoteMessages);
        auto receiver=ReceiverOptions(enabled,p);
        const auto plan=inbox::lens_notice_sync(sources,&receiver,p.codexTasks,
            p.offWorkEnabled&&p.offWorkStyle=="countdown",remoteMessages,clear);
        SyncNotificationWake(plan.wake);
        if(plan.drain&&!NotificationContext().locked)DrainMessages(p);
        ForgetMessages(plan.forget);
        sources=plan.sources;
        if(plan.stopTasks)codexNotices.Configure(false);
        receiver.wechatSummaries=sources.summaries;
        notificationReceiver.Configure(receiver);
        if(!enabled)ClearNotifications();
        else if(plan.clearReminders){
            pendingNotifications.erase(std::remove_if(pendingNotifications.begin(),pendingNotifications.end(),
                [](const auto& entry){return !MessageKind(entry.notice.icon);}),pendingNotifications.end());
        }
        if(enabled){PollNotifications();return;}
        auto configured=p;
        configured.waterEnabled=configured.standEnabled=configured.sleepEnabled=configured.offWorkEnabled=false;
        configured.weatherSevere=configured.weatherRain=configured.weatherTemperatureDrop=false;
        const auto tick=NotificationContext();
        reminderScheduler.Tick(configured,tick);
        NotifyNotificationRuntime(tick);
    }
    void QueueNotification(IslandNotification notice,std::uint64_t lifetimeMs=120000){
        island_session::Queue q{};
        q.message=MessageKind(notice.icon);q.immediate=notice.immediate;
        for(const auto& item:pendingNotifications){
            const auto& pending=item.notice;
            if(q.count>=std::size(q.rows))return;
            q.rows[q.count++]={pending.id==notice.id,!notice.coalesceKey.empty()&&pending.coalesceKey==notice.coalesceKey,
                MessageKind(pending.icon),pending.immediate};
        }
        const auto plan=island_session::lens_island_enqueue(&q,Now(),lifetimeMs);
        // Keep callback ownership on the UI thread. Erase backwards to retain
        // the original indices of entries selected by the Rust scheduler.
        for(unsigned i=q.count;i>0;--i)if(plan.remove&(1u<<(i-1)))
            pendingNotifications.erase(pendingNotifications.begin()+(i-1));
        if(!plan.accept)return;
        if(plan.front)pendingNotifications.push_front({std::move(notice),plan.expiry});
        else pendingNotifications.push_back({std::move(notice),plan.expiry});
    }
    void SyncMessagePrivacy(const NotificationReceiverState& receiverState,bool locked){
        const auto previous=inbox::Snapshot(lastReceiverState),next=inbox::Snapshot(receiverState);
        const auto forget=inbox::lens_notice_privacy(sources,&previous,&next,locked&&!redactedWhileLocked);
        redactedWhileLocked=locked;
        ForgetMessages(forget);
        lastReceiverState=receiverState;
    }
    void PollNotifications(){
        if(stopped)return;
        const auto& p=notificationPreferences.Snapshot();
        if(!notificationsEnabled)return;
        ScheduleOffWorkTimer();
        auto tick=NotificationContext();
        codexNotices.Configure(sources.tasks&&!tick.locked,p.messagePreview);
        SyncMessagePrivacy(notificationReceiver.Snapshot(),tick.locked);
        for(auto& reminder:reminderScheduler.Tick(p,tick)){
            const auto style=inbox::lens_notice_reminder(static_cast<unsigned>(reminder.kind),inbox::Borrow(reminder.style));
            IslandNotification notice{std::move(reminder.id),std::move(reminder.title),std::move(reminder.body),{},style.icon.String()};
            notice.immediate=style.immediate;
            notice.durationMs=style.duration;
            if(style.immediate){
                auto voice=std::make_shared<ReminderVoice>();voice->playback=options.reminderVoice;voice->level=options.reminderVoiceLevel;
                voice->position=options.reminderVoicePosition;
                notice.presented=[voice](bool visible){voice->Present(visible);};
                notice.audioLevel=[voice]{return voice->Level();};
                notice.audioPlaying=[voice]{return voice->Playing();};
                notice.voiceCaption=[voice,language=english]{return voice->Caption(language);};
            }
            QueueNotification(std::move(notice));
        }
        for(auto& message:remoteMessageReceiver.Drain()){
            if(message.id!=lastRemoteMessageId)pendingRemoteMessage=std::move(message);
        }
        if(pendingRemoteMessage){
            const auto unixNow=std::chrono::duration_cast<std::chrono::seconds>(
                std::chrono::system_clock::now().time_since_epoch()).count();
            if(pendingRemoteMessage->expiresAt<=unixNow)pendingRemoteMessage.reset();
            else if(!tick.locked){
                const auto id="lume-message:"+pendingRemoteMessage->id;
                const bool queued=std::any_of(pendingNotifications.begin(),pendingNotifications.end(),
                    [&](const auto& pending){return pending.notice.id==id;});
                if(!queued){
                    const auto title=lume::text::Wide(pendingRemoteMessage->title);
                    const auto body=lume::text::Wide(pendingRemoteMessage->body);
                    if(title.empty()||body.empty())pendingRemoteMessage.reset();
                    else {
                        const auto secondsLeft=static_cast<std::uint64_t>(pendingRemoteMessage->expiresAt-unixNow);
                        const auto lifetimeMs=std::min<std::uint64_t>(secondsLeft*1000,30ull*24*60*60*1000);
                        IslandNotification notice{id,title,body,{},"lume","lume-message"};
                        notice.durationMs=12000;
                        QueueNotification(std::move(notice),lifetimeMs);
                    }
                }
            }
        }
        DrainMessages(p);
        const auto now=Now();
        while(!pendingNotifications.empty()&&pendingNotifications.front().expires<=now){
            diag::Log("island-notifications","expired type="+pendingNotifications.front().notice.icon);
            pendingNotifications.pop_front();
        }
        if(tick.locked)ClearNotifications();
        else if(!pendingNotifications.empty()){
            const bool shown=PresentNotification(pendingNotifications.front().notice);
            if(shown){
                const auto& notice=pendingNotifications.front().notice;
                if(notice.icon=="lume"&&notice.id.rfind("lume-message:",0)==0){
                    const auto acceptedId=notice.id.substr(13);
                    SaveRemoteMessageState(acceptedId);
                    if(pendingRemoteMessage&&pendingRemoteMessage->id==acceptedId)pendingRemoteMessage.reset();
                }
                diag::Log("island-notifications","accepted type="+pendingNotifications.front().notice.icon);pendingNotifications.pop_front();
            }
            else if(pendingNotifications.front().notice.immediate){
                diag::Log("island-notifications","timed-voice-skipped type="+pendingNotifications.front().notice.icon);
                pendingNotifications.pop_front();
            }
            else if(!pendingNotifications.front().deferredLogged){
                pendingNotifications.front().deferredLogged=true;
                diag::Log("island-notifications","deferred type="+pendingNotifications.front().notice.icon);
            }
        }
        else if(island_display::lens_island_countdown_due(&display,tick.localDay,lastCountdownNoticeDay,
            island_display::Layout(display))){
            ReceivedIslandNotification text;
            inbox::lens_notice_countdown_text(inbox::Borrow(display.countdownTitle),english,inbox::Write(text));
            IslandNotification notice{"countdown-"+std::to_string(display.countdownDate),
                std::move(text.title),std::move(text.body),{},"countdown"};
            const bool shown=PresentNotification(std::move(notice));
            if(shown){lastCountdownNoticeDay=display.countdownDate;SaveDisplay(display);}
        }
        // Do not wake Bluetooth and HID workers for a popup hidden during games.
        if (!window_layer::balancedIdle && !tick.locked && options.batterySnapshot) {
            batteryReminder.Poll(now, options.batterySnapshot, [this](const IslandBattery& row, bool critical) {
                ReceivedIslandNotification text;
                const auto duration=inbox::lens_notice_battery_text(inbox::View(row.name),row.percent,critical,english,inbox::Write(text));
                IslandNotification notice{"battery-"+std::to_string(++batteryNoticeId),
                    std::move(text.title),std::move(text.body),{},"battery"};
                notice.durationMs=duration;
                return PresentNotification(std::move(notice));
            });
        }
        if(!window_layer::balancedIdle || toolsVisible)NotifyNotificationRuntime(tick);
    }
    std::optional<std::wstring> HandleNotifications(std::wstring_view raw){
        if(stopped)return {};
        using Op=IslandNotificationChange::Op;
        IslandNotificationChange plan;
        auto reply=notificationPreferences.Handle(raw,&plan,notificationsEnabled);
        if(!reply)return {};
        if(plan.op==Op::Authorize)notificationReceiver.RequestAccess(true);
        if(plan.op==Op::Settings)ShellExecuteW(nullptr,L"open",L"ms-settings:privacy-notifications",nullptr,nullptr,SW_SHOWNORMAL);
        if(plan.cancel)EachWindow([](auto& target){target.CancelOffWorkCountdown();});
        if(plan.trim)SyncHistory();
        if(plan.sync){
            SyncNotifications(prefs.enabled,true);
            SyncWeatherConsumer(prefs.enabled);
        }
        return NotificationsState(*reply);
    }
    std::wstring State(bool applied=false,bool saved=false)const {
        const island_display::State state{island_settings::Borrow(display.countdownTitle),island_settings::Borrow(error),
            island_display::View(display.screenIdentity),island_display::Layout(display),model.RemainingSeconds(),load,
            prefs.enabled,window.Handle()!=nullptr,prefs.locked,Expanded(),model.Focusing(),model.Finished(),applied,saved};
        std::wstring out;
        island_display::lens_island_display_state(&display,island_display::Screens(screens),&state,island_display::Response(out));
        return out;
    }
    void Notify() {if(!stopped&&options.notify)options.notify(State());}
    void Paint() {
        SYSTEMTIME time{};GetLocalTime(&time);
        wchar_t clock[16]{},date[96]{};
        swprintf_s(clock,L"%02u:%02u",time.wHour,time.wMinute);
        GetDateFormatEx(english?L"en-US":L"zh-CN",DATE_LONGDATE,&time,nullptr,date,96,nullptr);
        IslandPresentation view{model.Playback(),clock,date,model.RemainingSeconds(),model.Focusing(),model.Finished(),english};
        VisitWindows(nullptr,[&](auto& mirror){mirror.Update(view);});
        window.Update(std::move(view));
    }
    bool Runtime(const widget::Preferences& next) {
        if(!ProjectDisplay(next,display))return false;
        SyncWeatherConsumer(next.enabled);
        RefreshWeather();Paint();return true;
    }
    void RefreshWeather() {
        if(stopped)return;
        const auto weather=options.weather?options.weather():dynamic_island::Weather{};
        EachWindow([&](auto& target){target.SetWeather(weather);});
    }
    void UpdateMedia(dynamic_island::Media media,bool external) {
        if(stopped)return;
        const auto plan=island_playback::lens_island_update_media(&playback,GetTickCount64(),
            island_settings::Borrow(expectedTrack),island_playback::Read(media),external);
        if(!plan.emit)return;
        if(!playback.waiting)expectedTrack.clear();
        if(plan.clear)media={};
        media.playing=plan.playing;
        if(model.Update(std::move(media))||plan.paint)Paint();
    }
    bool Commit(widget::Preferences next) {
        if(stopped)return false;
        next.locked = true;
        next.placed = false;
        const auto previous=prefs;
        const auto failure=ApplyDisplay(island_display::Operation::Widget,prefs.enabled,
            [&](island_display::Step step) {
                if(step==island_display::Step::Save)return store.Save(options.preferencesPath,next);
                return Runtime(step==island_display::Step::Restore?previous:next);
            });
        if(!failure.empty()){error=failure;return false;}
        prefs=next;load=widget::LoadState::Loaded;error.clear();
        SyncNotifications(prefs.enabled,true);
        if(!prefs.enabled)model.CancelFocus();
        return true;
    }
    bool Restore() {
        if(stopped)return false;
        const bool active=window.Handle()!=nullptr;
        const auto failure=ApplyDisplay(island_display::Operation::Startup,prefs.enabled,[&](auto step){
            if(step==island_display::Step::Restore&&!active){StopWindows(false);return true;}
            return Runtime(prefs);
        });
        if(failure.empty())SyncNotifications(prefs.enabled);
        return failure.empty();
    }
    void Action(dynamic_island::Action action,HWND source=nullptr) {
        if(stopped)return;
        using dynamic_island::Action;
        switch(action) {
        case Action::ExpansionChanged:RefreshWeather();Notify();return;
        case Action::Tick:{
            RefreshAnalysisVisibility();
            PollNotifications();
            const bool focusChanged=model.Tick(Now());
            // Reuse the active monitor inventory during a game. The normal tick
            // reconciles hot-plug changes on return without querying the GPU each second.
            if (!window_layer::balancedIdle) RefreshScreens();
            else if (!analysisVisible.load(std::memory_order_relaxed)) return;
            if(focusChanged)Paint();
            if(island_playback::lens_island_poll_external(&playback,analysisVisible.load(std::memory_order_relaxed),
                model.Playback().available,static_cast<bool>(options.externalMedia)))
                UpdateMedia(options.externalMedia().value_or(dynamic_island::Media{}),true);
            return;
        }
        case Action::Settings:if(options.openSettings)options.openSettings();return;
        case Action::NotificationSettings:if(options.openReminderSettings)options.openReminderSettings();return;
        case Action::WeatherSettings:if(options.openWeatherSettings)options.openWeatherSettings();return;
        case Action::PerformanceSettings:if(options.openPerformanceSettings)options.openPerformanceSettings();return;
        case Action::Close:{auto next=prefs;next.enabled=false;Commit(next);Notify();return;}
        case Action::MaterialNone:case Action::MaterialLiquid:case Action::MaterialFrosted:case Action::MaterialAcrylic:{
            auto value=display;
            const auto command=island_display::lens_island_material(action,&island_display::Commands,&value);
            const auto request=materialSelection;
            if(request){request(command,source?source:window.Handle());return;}
            if(CommitDisplay(value))Paint();
            Notify();return;
        }
        case Action::Reset:{if(const auto reply=HandlePage(ui::PageCommand::IslandReset);reply&&options.notify)options.notify(*reply);return;}
        case Action::Focus:case Action::CancelFocus:
            if(!island_display::lens_island_focus_visible(prefs.enabled,island_display::Layout(display)))return;
            if(action==Action::Focus)model.StartFocus(Now());else model.CancelFocus();Paint();Notify();return;
        default:{
            if(!prefs.enabled)return;
            const auto& current=model.Playback();
            const auto plan=island_session::lens_island_playback_port({action,playback.external,current.available,
                current.app=="LumaDesk:caption",current.app=="LumaDesk:preview",
                static_cast<bool>(options.mediaCommand),static_cast<bool>(options.control),
                static_cast<bool>(options.externalRequestPlaying),static_cast<bool>(options.externalSetPlaying)});
            const bool play=!current.playing;
            using island_session::Port;
            switch(plan.port){
            case Port::Ignore:return;
            case Port::Command:options.mediaCommand(action,current);return;
            case Port::Control:options.control(action,current);break;
            case Port::Request:
                if(auto updated=options.externalRequestPlaying(model.Playback(),play);
                    updated&&island_playback::lens_island_confirm_media(&playback,
                        island_playback::Read(model.Playback()),island_playback::Read(*updated))){
                    expectedTrack.clear();
                    model.Update(std::move(*updated));Paint();
                }
                return;
            case Port::Set:options.externalSetPlaying(play);break;
            case Port::External:if(options.externalControl)options.externalControl(action);break;
            }
            if(plan.optimistic){
                expectedTrack=model.Playback().id;
                island_playback::lens_island_expect(&playback,GetTickCount64(),model.Playback().session,play);
                auto media=model.Playback();media.playing=play;model.Update(std::move(media));Paint();
            }
            return;
        }
        }
    }
    std::optional<std::wstring> HandlePage(ui::PageCommand command) {
        if(stopped)return {};
        using island_display::Call;
        auto changed=display;
        const auto plan=island_display::Apply(command,changed,prefs.enabled);
        switch(plan.call){
        case Call::Ignore:return {};
        case Call::Reject:return State(true,false);
        case Call::Ready:RefreshScreens();return State();
        case Call::Stop:ReleasePreview();return std::wstring{};
        case Call::Preview:{
            if(GetTickCount64()-screensChecked>=1000)RefreshScreens();
            const bool expanded=plan.value;
            previewActive=true;SyncWeatherConsumer(prefs.enabled);
            RefreshWeather();
            if(!previewRenderer)previewRenderer=std::make_unique<IslandPreviewRenderer>();
            const auto foreground=window.Preview(ReleasedDisplay(display),expanded,1.f/30);
            const auto frame=previewRenderer->Render(foreground,ReleasedDisplay(display),options.previewWallpaper?options.previewWallpaper():std::wstring{});
            const auto image=IslandPreviewRenderer::JpegDataUrl(frame);
            const auto sample=window.ReadCompactSample();
            const island_display::Preview view{island_settings::Borrow(image),island_display::Layout(display),
                frame.width,frame.height,expanded,foreground.animating};
            std::wstring out;
            island_display::lens_island_display_preview(&display,&view,&sample,island_display::Response(out));
            return out;
        }
        case Call::Enable:case Call::Lock:{
            auto next=prefs;
            if(plan.call==Call::Enable)next.enabled=plan.value;
            else next.locked=true;
            return State(true,Commit(next));
        }
        case Call::Expand:
            EachWindow([&](auto& target){target.Expand(plan.value);});return State(true);
        case Call::Focus:
            Action(plan.value?dynamic_island::Action::Focus:dynamic_island::Action::CancelFocus);return State(true);
        case Call::Popup:{
            const auto failure=ApplyDisplay(island_display::Operation::Popup,prefs.enabled,
                [&](island_display::Step){return SaveDisplay(changed);});
            if(!failure.empty()){error=failure;return State(true,false);}
            display.autoPopupEnabled=changed.autoPopupEnabled;
            EachWindow([enabled=changed.autoPopupEnabled](auto& target){target.SetAutoPopupEnabled(enabled);});
            load=widget::LoadState::Loaded;error.clear();return State(true,true);
        }
        case Call::Screen:{
            const int screen=changed.screen;
            const auto identity=ScreenIdentity(screen);
            RefreshScreens();
            if(!island_display::lens_island_screen_valid(island_display::Screens(screens),screen,island_display::View(identity))){
                error="screen";return State(true,false);
            }
            changed.screenIdentity=identity;
            break;
        }
        case Call::Save:break;
        }
        const bool saved=CommitDisplay(changed);
        if(saved){
            load=widget::LoadState::Loaded;
            if(plan.cancel)model.CancelFocus();
            Paint();
        }
        return State(true,saved);
    }
    void Open() {if(stopped)return;auto next=prefs;next.enabled=true;if(Commit(next))EachWindow([](auto& target){target.Expand(true);});Notify();}
    void ReleasePreview(){previewRenderer.reset();window.ReleasePreview();previewActive=false;SyncWeatherConsumer(prefs.enabled);}
    void Shutdown() {if(stopped)return;stopped=true;tools->onChanged={};SetToolsVisible(false);ClearNotifications();
        sources={};
        codexNotices.Shutdown();
        reminderHistory.reset();reminderHistoryView.reset();EachWindow([](auto& target){target.SetHistorySource({});});
        notificationReceiver.SetWakeTarget(nullptr,0,0);remoteMessageReceiver.SetWakeTarget(nullptr,0,0);notificationReceiver.Shutdown();remoteMessageReceiver.Shutdown();SyncNotificationWake(false);notificationsEnabled=false;ReleasePreview();EachWindow([](auto& target){target.SetTodoSource({});});StopWindows();SyncWeatherConsumer(false);model.CancelFocus();options.notify={};options.control={};options.openSettings={};options.editWidget={};options.weatherActive={};}
    ~Impl(){Shutdown();}
};
DynamicIslandSession::DynamicIslandSession(HINSTANCE instance,DynamicIslandSessionOptions options,settings::IFileStore* files)
    : impl_(std::make_unique<Impl>(instance,std::move(options),files)) {}
DynamicIslandSession::~DynamicIslandSession()=default;
bool DynamicIslandSession::Restore(){const bool ok=impl_->Restore();if(!ok&&!impl_->stopped)impl_->error="runtime";return ok;}
void DynamicIslandSession::SetMaterialSelectionHandler(MaterialSelectionHandler handler){impl_->materialSelection=std::move(handler);}
void DynamicIslandSession::Open(){impl_->Open();}
std::optional<std::wstring> DynamicIslandSession::HandlePage(ui::PageCommand command){return impl_->HandlePage(command);}
std::optional<std::wstring> DynamicIslandSession::HandleNotifications(std::wstring_view message){
    return impl_->HandleNotifications(message);
}
std::optional<std::wstring> DynamicIslandSession::HandleTools(std::wstring_view message){return impl_->HandleTools(message);}
void DynamicIslandSession::SetToolsVisible(bool visible){impl_->SetToolsVisible(visible);}
std::wstring DynamicIslandSession::NotificationsState()const{return impl_->NotificationsState();}
void DynamicIslandSession::PollNotifications(){impl_->PollNotifications();}
std::wstring DynamicIslandSession::State()const{return impl_->State();}
void DynamicIslandSession::Update(dynamic_island::Media media){
    impl_->UpdateMedia(std::move(media),false);
}
void DynamicIslandSession::UpdateExternal(dynamic_island::Media media){impl_->UpdateMedia(std::move(media),true);}
void DynamicIslandSession::SetEnglish(bool english){
    const bool changed=impl_->english!=english;
    impl_->english=english;
    if(!impl_->stopped){
        if(changed)impl_->SyncHistory();
        impl_->Paint();
    }
}
void DynamicIslandSession::Shutdown(){impl_->Shutdown();}
bool DynamicIslandSession::ShowNotice(const std::string& id,const std::wstring& title,const std::wstring& time){
    if(impl_->stopped||!impl_->prefs.enabled)return false;
    const auto record=impl_->RecordWhenShown("todo",title,time,id);
    bool shown=false;
    impl_->EachWindow([&](auto& target){shown=target.ShowNotice(id,title,time,record)||shown;});
    return shown;
}
void DynamicIslandSession::RecordTodoReminder(const std::wstring& title, const std::wstring& time, const std::string& taskId) {
    const auto record = impl_->RecordWhenShown("todo", title, time, taskId);
    if (record) record();
}
void DynamicIslandSession::RecordPomodoroReminder(pomodoro::Phase phase) {
    const wchar_t* title = phase == pomodoro::Phase::Focus
        ? (impl_->english ? L"Focus session complete" : L"专注结束")
        : (impl_->english ? L"Break complete" : L"休息结束");
    const auto record = impl_->RecordWhenShown("pomodoro", title, {});
    if (record) record();
}
void DynamicIslandSession::RefreshTodos(){if(!impl_->stopped)impl_->EachWindow([](auto& target){target.RefreshTodos();});}
void DynamicIslandSession::RefreshWeather(){impl_->RefreshWeather();}
IslandCountdownSettings DynamicIslandSession::CountdownSettings()const{
    const auto& display=impl_->display;
    return {display.countdownTitle,display.countdownDate,display.countdownReminder,display.countdownStyle,
        display.countdownTextColor,display.countdownBackgroundColor,display.countdownSolidColor,
        display.countdownTextAlpha,display.countdownBackgroundAlpha,display.countdownSolidAlpha,display.countdownCountUp};
}
bool DynamicIslandSession::SaveCountdownSettings(IslandCountdownSettings settings){
    if(impl_->stopped)return false;
    auto next=impl_->display;next.countdownTitle=std::move(settings.title);next.countdownDate=settings.date;
    next.countdownCountUp=settings.countUp;
    next.countdownReminder=settings.reminder;
    next.countdownTextColor=settings.textColor;next.countdownBackgroundColor=settings.backgroundColor;
    next.countdownSolidColor=settings.solidColor;
    next.countdownTextAlpha=settings.textAlpha;next.countdownBackgroundAlpha=settings.backgroundAlpha;
    next.countdownSolidAlpha=settings.solidAlpha;
    if(!island_display::lens_island_countdown_valid(&next,next.countdownTitle.size())||!impl_->CommitDisplay(next))return false;
    impl_->load=widget::LoadState::Loaded;impl_->Paint();impl_->Notify();return true;
}
void DynamicIslandSession::ReleasePreview(){impl_->ReleasePreview();}
bool DynamicIslandSession::Running()const{return impl_->window.Handle()!=nullptr;}
bool DynamicIslandSession::HideFullscreen()const{return impl_->display.hideFullscreen;}
bool DynamicIslandSession::AnalysisActive()const{return impl_->analysisVisible.load(std::memory_order_relaxed);}
HWND DynamicIslandSession::Handle()const{return impl_->window.Handle();}
const widget::Preferences& DynamicIslandSession::Snapshot()const{return impl_->prefs;}
}
