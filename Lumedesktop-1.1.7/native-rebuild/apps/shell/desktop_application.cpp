#include "apps/shell/desktop_application.h"
#include "platform/windows/text_util.h"
#include "platform/windows/lume_window_ids.h"
#include "platform/windows/ui_stall_trace.h"
#include "apps/shell/bongo_cat_session.h"
#include "apps/shell/calendar_session.h"
#include "platform/windows/music_desktop_controls.h"
#include "platform/windows/calendar/todo_sheet_window.h"
#include "platform/windows/control_center/control_center_window.h"
#include "core/todo/todo_time.h"
#include "apps/shell/performance_session.h"
#include "apps/shell/mifi_session.h"
#include "apps/shell/control_center_appearance.h"
#include "apps/shell/pomodoro_session.h"
#include "apps/shell/countdown_session.h"
#include "apps/shell/moments_session.h"
#include "apps/shell/balanced_game_policy.h"
#include "apps/shell/render_rules.h"
#include "apps/shell/render_audio.h"
#include "apps/shell/spectrum_session.h"
#include "apps/shell/resource_snapshot.h"
#include "apps/shell/almanac_session.h"
#include "apps/shell/today_todo_session.h"
#include "apps/shell/weather_session.h"
#include "platform/windows/weather/weather_view.h"
#include "apps/shell/organizer_session.h"
#include "apps/shell/desktop_icons_session.h"
#include "apps/shell/taskbar_session.h"
#include "apps/shell/minimize_animation_session.h"
#include "apps/shell/music_preferences_session.h"
#include "apps/shell/music_library_coordinator.h"
#include "apps/shell/notes_session.h"
#include "core/settings/json_settings_codec.h"
#include "core/settings/settings_store.h"
#include "vendor/nlohmann/json.hpp"
#include "core/application_settings/application_settings.h"
#include "platform/windows/diagnostics/runtime_log.h"
#include "apps/shell/island_adapter.h"
#include "apps/shell/island_media_adapter.h"
#include "apps/shell/island_playback.h"
#include "platform/windows/dynamic_island/playback_wake.h"
#include "platform/windows/dynamic_island/system_media_filter.h"
#include "apps/shell/material_capture_permission.h"
#include "apps/shell/material_capture_permission_session.h"
#include "apps/shell/todo_board.h"
#include "apps/shell/glass_settings_session.h"
#include "apps/shell/external_lyrics.h"
#include "apps/shell/lyrics_overlay_session.h"
#include "apps/shell/netease_visible_lyrics.h"
#include "apps/shell/netease_local_playback.h"
#include "apps/shell/caption_clock.h"
#include "apps/shell/system_glass_session.h"
#include "apps/shell/home_backdrop_session.h"
#include "apps/shell/link_session.h"
#include "platform/windows/dynamic_island/island_link.h"
#include "platform/windows/dynamic_island/reset_radar.h"
#include "apps/shell/netease_local_lyrics.h"
#include "core/ui/clock_page_state.h"
#include "core/ui/system_feature_page_commands.h"
#include "core/ui/music_library_protocol.h"
#include "platform/windows/clock_runtime.h"
#include "platform/windows/local_settings_file_store.h"
#include "platform/windows/manager_window.h"
#include "platform/windows/reminder/local_reminder_runtime.h"
#include "platform/windows/music_system_fonts.h"
#include "platform/windows/widget_ui/desktop_level.h"
#include "platform/windows/widget_ui/LumeWidgetPositionEditor.h"
#include "apps/shell/widget_instances.h"
#include "apps/shell/clock_session.h"
#include <objbase.h>
#include <array>
#include <filesystem>
#include <deque>
#include <set>
#include <atomic>
#include <chrono>
#include <cmath>
#include <fstream>
#include <iterator>
#include <optional>
#include <thread>
#include <shellapi.h>
#include <shlobj.h>
#include <utility>
#include <type_traits>

namespace lume::shell {
using namespace platform::windows;
namespace {
using lume::text::Utf8;
using lume::text::Wide;
std::string UserSettingsPath(const DesktopApplicationOptions& options,const wchar_t* leaf) {
    const auto& data=options.applicationSettings.dataDirectory;
    if(data.empty())return {};
    return (std::filesystem::u8path(data)/leaf).u8string();
}
// The page can select a known section only. Neither the target executable
// nor arbitrary command line text can be supplied by a web page.
void OpenMiFi(HWND parent, const std::wstring& page) {
    if (page!=L"open" && page!=L"widget" && page!=L"monitor" && page!=L"advanced" && page!=L"sms" && page!=L"traffic") return;
    std::wstring path(32768,L'\0');
    const DWORD size=GetModuleFileNameW(nullptr,path.data(),static_cast<DWORD>(path.size()));
    if (!size || size>=path.size()) return;
    path.resize(size);
    const auto directory=std::filesystem::path(path).parent_path()/L"WiFi";
    const auto exe=directory/L"WiFi.exe";
    std::wstring line=L"\""+exe.wstring()+L"\"";
    if (page!=L"open") line+=L" --"+page;
    STARTUPINFOW startup{};
    startup.cb=sizeof(startup);
    PROCESS_INFORMATION child{};
    if (!CreateProcessW(exe.c_str(),line.data(),nullptr,nullptr,FALSE,0,nullptr,directory.c_str(),&startup,&child)) {
        if (page!=L"widget") MessageBoxW(parent,L"无法打开 WiFi 小窗。请保留 WiFi 文件夹，并将整个压缩包解压后再启动。",L"Lens",MB_ICONWARNING|MB_OK);
        return;
    }
    CloseHandle(child.hThread);
    CloseHandle(child.hProcess);
}
TaskbarPaths TaskbarConfiguration(const DesktopApplicationOptions& options) {
    auto paths=options.taskbarPaths;
    if(options.verification)paths.allowSystemEffects=false;
    return paths;
}
MinimizeAnimationScope AnimationScope(const DesktopApplicationOptions& options) {
    if(!options.verification)return {};
    auto scope=options.verificationMinimizeScope;
    // An omitted verification fixture must never install desktop-wide hooks.
    if(!scope.threadId){scope.threadId=GetCurrentThreadId();scope.processId=GetCurrentProcessId();}
    return scope;
}
ApplicationSettingsOptions SettingsOptions(const DesktopApplicationOptions& options) {
    auto settings=options.applicationSettings;settings.verification=options.verification;return settings;
}
MusicSessionOptions MusicOptions(const DesktopApplicationOptions& options,
                                 std::function<void()> wake) {
    auto music = options.music;
    if (!music.wake) music.wake = std::move(wake);
    return music;
}
MusicProviderAccountOptions MusicAccountOptions(const DesktopApplicationOptions& options,
                                                std::function<void()> wake) {
    if(!options.verification||!options.verificationBuiltInMusic)return {};
    auto accounts = options.musicAccounts;
    accounts.verification = options.verification;
    accounts.wake = std::move(wake);
    return accounts;
}
MusicBackgroundSessionOptions MusicBackgroundOptions(const DesktopApplicationOptions& options,
                                                      std::function<void()> wake) {
    if(!options.verification||!options.verificationBuiltInMusic)return {};
    auto background = options.musicBackground;
    background.verification = options.verification;
    background.initiallyVisible = false;
    background.wake = std::move(wake);
    return background;
}
MusicFontAssetSessionOptions MusicFontOptions(const DesktopApplicationOptions& options,
                                             std::function<std::vector<std::string>()> selected) {
    if(!options.verification||!options.verificationBuiltInMusic)return {};
    auto fonts=options.musicFonts;
    fonts.verification=options.verification;
    if(!fonts.selectedFamilies)fonts.selectedFamilies=std::move(selected);
    return fonts;
}
}
struct DesktopApplication::State {
    bool BuiltInMusicEnabled()const{return options.verification&&options.verificationBuiltInMusic;}
    void DrainMaterialCapturePermission() {
        const auto result=materialPermission.Drain();
        if(View().exiting||!result)return;
        if(result->native)DispatchNativeMaterial(*result->native,true);
        else Dispatch(result->command,true,result->target);
    }
    void DispatchNativeMaterial(NativeMaterialRequest request,bool permissionChecked=false){
        if(View().exiting)return;
        if(!permissionChecked&&materialPermission.Defer(request,thread,options.verification))return;
        if(request.target==NativeMaterialTarget::Note){
            if(const auto message=notes.HandleMaterialSelection(request))Post(*message);
        } else if(request.target==NativeMaterialTarget::MusicDesktop){
            if(const auto message=musicDesktop.HandleMaterialSelection(request))Post(*message);
            // An added music widget answers for its own window; the page shows the first only.
            else for(auto& extra:musicDesktopExtras)if(extra&&extra->HandleMaterialSelection(request))break;
        }
        Wake();
    }
    // Both desktop entry points use the same editor and TodoSession.
    void OpenIslandTodoEditor(const std::string& id,calendar::Date day,HWND sourceWindow=nullptr){
        if(View().exiting||!todos)return;
        if(islandEditor.IsOpen()){SetForegroundWindow(islandEditor.Handle());return;}
        const auto snapshot=todos->Read();
        if(!snapshot.writable)return;
        const auto& time=todos->Time();const auto now=WindowsLocalTime::NowMillis();
        todo::Command seed;seed.scope=snapshot.scope;std::optional<todo::TaskView> existing;
        if(!id.empty()){
            const auto found=std::find_if(snapshot.tasks.begin(),snapshot.tasks.end(),[&](const auto& t){return t.id==id&&!t.deletedAt;});
            if(found==snapshot.tasks.end())return;
            existing=*found;seed.id=found->id;seed.type=todo::CommandType::Update;
        } else {
            seed.patch.schedule=todo::DefaultSchedule(day,now,time);
            if(!seed.patch.schedule)return;
        }
        OpenIslandSheet(std::move(seed),std::move(existing),now,sourceWindow,TodoSheetWindow::Mode::Task,
            [this](const todo::Command& command){
                todo::CommandResult result;result.error=todo::Error::ReadOnly;
                if(View().exiting||!todos)return result;
                return todos->Dispatch(command);
            });
    }
    void OpenIslandSheet(todo::Command seed,std::optional<todo::TaskView> existing,todo::Millis now,
                         HWND sourceWindow,TodoSheetWindow::Mode mode,TodoSheetWindow::Save save,
                         std::optional<TodoSheetWindow::CountdownAppearance> countdownAppearance={}){
        HWND owner=sourceWindow;
        if(!owner&&mode==TodoSheetWindow::Mode::Task)owner=dynamicIsland.Handle();
        RECT anchor{};
        if(!IsWindow(owner)||!GetWindowRect(owner,&anchor))return;
        const unsigned dpi=GetDpiForWindow(owner);
        calendar::Preferences appearance;appearance.ActiveAppearance().material=calendar::Material::FrostedGlass;
        islandEditor.Open(instance,owner,anchor,dpi,appearance,todos->Time(),
            std::move(seed),now,std::move(existing),std::move(save),{},WindowsLocalTime::NowMillis,mode,countdownAppearance);
    }
    void OpenIslandCountdownEditor(HWND owner){
        if(View().exiting||!todos)return;
        if(islandEditor.IsOpen()){SetForegroundWindow(islandEditor.Handle());return;}
        const auto& time=todos->Time();const auto now=WindowsLocalTime::NowMillis();
        const auto current=dynamicIsland.CountdownSettings();
        const auto localNow=time.ToLocal(now);
        const auto date=current.date>0?calendar::AddDays({1970,1,1},current.date):
            (localNow?std::optional<calendar::Date>{localNow->date}:std::nullopt);
        if(!date)return;
        const auto schedule=todo::DefaultSchedule(*date,now,time);if(!schedule)return;
        todo::TaskView existing;existing.id="lume-countdown";existing.title=current.title;existing.schedule=*schedule;existing.day=*date;
        if(current.reminder){existing.reminder.kind=todo::ReminderKind::Relative;existing.reminder.leadMilliseconds=0;}
        todo::Command seed;seed.type=todo::CommandType::Update;seed.id=existing.id;
        std::optional<TodoSheetWindow::CountdownAppearance> appearance;
        const bool solid=current.style==IslandCountdownStyle::Violet;
        appearance.emplace();
        appearance->singleColor=solid;appearance->textColor=current.textColor;
        appearance->backgroundColor=solid?current.solidColor:current.backgroundColor;
        appearance->textAlpha=current.textAlpha;appearance->backgroundAlpha=solid?current.solidAlpha:current.backgroundAlpha;
        appearance->countUp=current.countUp;
        OpenIslandSheet(std::move(seed),std::move(existing),now,owner,TodoSheetWindow::Mode::Countdown,
            [this,date](const todo::Command& command){
                todo::CommandResult result;
                result.error=todo::Error::WriteFailed;
                if(View().exiting||command.type!=todo::CommandType::Update)return result;
                auto next=dynamicIsland.CountdownSettings();
                if(command.patch.title)next.title=*command.patch.title;
                auto target=*date;
                if(command.patch.schedule){
                    const auto local=todos->Time().ToLocal(command.patch.schedule->startAt);
                    if(!local){result.error=todo::Error::InvalidTime;return result;}
                    target=local->date;
                }
                next.date=calendar::DaysSinceUnixEpoch(target);
                if(next.date<=0){result.error=todo::Error::InvalidTime;return result;}
                if(command.patch.reminder)next.reminder=command.patch.reminder->kind!=todo::ReminderKind::None;
                if(const auto colors=islandEditor.CountdownColors()){
                    next.countUp=colors->countUp;
                    if(colors->singleColor){next.solidColor=colors->backgroundColor;next.solidAlpha=colors->backgroundAlpha;}
                    else{next.textColor=colors->textColor;next.backgroundColor=colors->backgroundColor;
                        next.textAlpha=colors->textAlpha;next.backgroundAlpha=colors->backgroundAlpha;}
                }
                if(dynamicIsland.SaveCountdownSettings(std::move(next))){
                    result.ok=result.committed=result.changed=true;result.error=todo::Error::None;
                }
                return result;
            },appearance);
    }
    // The countdown widget's title and date, in the editor the island's countdown uses.
    void OpenCountdownWidgetEditor(HWND owner,const countdown::Event& current,std::function<bool(std::string,int)> save){
        if(View().exiting||!todos)return;
        if(islandEditor.IsOpen()){SetForegroundWindow(islandEditor.Handle());return;}
        const auto& time=todos->Time();const auto now=WindowsLocalTime::NowMillis();
        const auto localNow=time.ToLocal(now);
        const auto date=current.date>0?calendar::AddDays({1970,1,1},current.date):
            (localNow?std::optional<calendar::Date>{localNow->date}:std::nullopt);
        if(!date)return;
        const auto schedule=todo::DefaultSchedule(*date,now,time);if(!schedule)return;
        todo::TaskView existing;existing.id="lume-countdown-widget";existing.title=current.title;existing.schedule=*schedule;existing.day=*date;
        todo::Command seed;seed.type=todo::CommandType::Update;seed.id=existing.id;
        OpenIslandSheet(std::move(seed),std::move(existing),now,owner,TodoSheetWindow::Mode::Countdown,
            [this,date,title=current.title,save=std::move(save)](const todo::Command& command){
                todo::CommandResult result;
                result.error=todo::Error::WriteFailed;
                if(View().exiting||command.type!=todo::CommandType::Update)return result;
                auto text=command.patch.title?*command.patch.title:title;
                // The widget keeps a short title: cut at a character boundary.
                if(text.size()>countdown::kTitleLimit){
                    std::size_t end=countdown::kTitleLimit;
                    while(end>0&&(static_cast<unsigned char>(text[end])&0xc0)==0x80)--end;
                    text.resize(end);
                }
                auto target=*date;
                if(command.patch.schedule){
                    const auto local=todos->Time().ToLocal(command.patch.schedule->startAt);
                    if(!local){result.error=todo::Error::InvalidTime;return result;}
                    target=local->date;
                }
                const int days=calendar::DaysSinceUnixEpoch(target);
                if(days<=0){result.error=todo::Error::InvalidTime;return result;}
                if(save(std::move(text),days)){result.ok=result.committed=result.changed=true;result.error=todo::Error::None;}
                return result;
            });
    }
    // Music from another player, for its minimized window in the Dock.
    std::optional<NowPlaying> NowPlayingCover() {
        const auto media=systemMedia.Snapshot();
        if(!media||media->app.empty()||media->artwork.empty())return std::nullopt;
        if(media->artwork!=dockCoverKey){dockCoverKey=media->artwork;dockCover=platform::windows::DecodeMediaArtwork(dockCoverKey);}
        if(!dockCover)return std::nullopt;
        return NowPlaying{media->app,dockCover};
    }
    std::optional<dynamic_island::Media> RequestExternalPlaying(
        const dynamic_island::Media& media, bool playing) {
        if(View().exiting||!media.available)return std::nullopt;
        if(media.app=="LumaDesk:caption"){
            if(!islandLyrics.LocalPlayer())return std::nullopt;
            auto updated=islandToggle.RequestLocal(localPlayback,media,playing,GetTickCount64());
            if(updated){SyncExternalMusicTimer();Wake();}
            return updated;
        }
        auto updated=systemMedia.SetPlaying(media.session,media.id,playing);
        if(!updated)return std::nullopt;
        if(islandLyrics.LocalPlayer()&&SystemMediaSession::IsNetease(media.app)){
            islandToggle.Begin(media,playing,GetTickCount64());
            SyncExternalMusicTimer();
        }else islandToggle.Clear();
        const auto plan=PlanIslandLyrics(&*updated);
        if(plan.attach)AttachIslandLyrics(*updated,plan);
        FeedMusicWidgets(BuiltInMusicEnabled()?music.Snapshot():music::MusicSnapshot{});
        Wake();
        return updated;
    }
    DynamicIslandSessionOptions IslandOptions() {
        DynamicIslandSessionOptions value;
        value.preferencesPath=options.dynamicIslandPreferencesPath;
        value.notify=[this](const std::wstring& message){if(!View().exiting){SyncExternalMusicTimer();Post(message);Wake();}};
        value.control=[this](dynamic_island::Action action,const dynamic_island::Media& media){
            if(!BuiltInMusicEnabled())return;
            const auto snapshot=music.Snapshot();
            const auto target=island_playback::lens_island_player_action(action,View().exiting,snapshot.current.has_value(),
                snapshot.current&&snapshot.session==media.session&&snapshot.current->id==media.id);
            if(target==ui::MusicAction::Snapshot)return;
            ui::MusicPageCommand command;command.session=media.session;command.id=media.id;command.action=target;
            musicCommands.push_back(command);Wake();
        };
        if(!options.verification) {
            value.batterySnapshot=platform::windows::ReadIslandBatterySnapshot;
            // One shared UI timer owns both shell snapshots and caption updates.
            // A second island poll could overwrite an in-flight local line.
            value.externalControl=[this](dynamic_island::Action action){systemMedia.Control(action);};
            value.mediaCommand=[this](dynamic_island::Action action,const dynamic_island::Media& media){
                using island_playback::Target;
                const auto plan=island_playback::lens_island_control(island_playback::Read(media),action,false,View().exiting);
                if(plan.target==Target::Local)localPlayback.Control(action,media);
                if(plan.target==Target::Repeat)systemMedia.Repeat(media.session,media.id,plan.repeat);
                if(plan.target==Target::Skip)systemMedia.Control(action,media.session,media.id);
            };
            value.seek=[this](const dynamic_island::Media& media,double seconds){
                using island_playback::Target;
                const auto plan=island_playback::lens_island_control(island_playback::Read(media),
                    dynamic_island::Action::Toggle,true,View().exiting);
                if(plan.target==Target::Local)localPlayback.Seek(media,seconds);
                if(plan.target==Target::Seek)systemMedia.Seek(media.session,media.id,seconds);
            };
            value.externalRequestPlaying=[this](const dynamic_island::Media& media,bool playing){
                return RequestExternalPlaying(media,playing);
            };
        }
        value.openSettings=[this]{Open(ManagerPage::DynamicIsland);};
        value.openReminderSettings=[this]{
            if(View().exiting)return;
            Open(ManagerPage::DynamicIsland,"notifications");
        };
        value.openPomodoroSettings=[this]{Open(ManagerPage::Pomodoro);};
        value.openCountdownSettings=[this]{
            if(View().exiting)return;
            const auto island=dynamicIsland.Handle();
            OpenIslandCountdownEditor(IsWindow(island)?island:window.Handle());
        };
        value.editWidget=[this](dynamic_island::ExpandedWidget widget,HWND owner){
            if(widget==dynamic_island::ExpandedWidget::Countdown){OpenIslandCountdownEditor(owner);return;}
            Open(ManagerPage::DynamicIsland,dynamic_island::ExpandedWidgetIds[static_cast<std::size_t>(widget)]);
        };
        value.previewWallpaper=[] {
            wchar_t executable[32768]{};
            const auto length=GetModuleFileNameW(nullptr,executable,32768);
            if(!length||length>=32768)return std::wstring{};
            return (std::filesystem::path(executable).parent_path()/L"ui/assets/island-preview/forest.jpg").wstring();
        };
        // Same store as the calendar and today todo widgets: reads go to it on
        // demand and toggles dispatch through it, so every view stays in sync.
        value.todos.forDay=[this](calendar::Date day){return View().exiting?std::vector<platform::windows::IslandTodo>{}:islandTodos.ForDay(day);};
        value.todos.find=[this](const std::string& id)->std::optional<platform::windows::IslandTodo>{if(View().exiting)return std::nullopt;return islandTodos.Find(id);};
        value.todos.hasTodos=[this](calendar::Date day){return !View().exiting&&islandTodos.HasTodos(day);};
        value.todos.toggle=[this](const platform::windows::IslandTodo& row){if(!View().exiting)islandTodos.Toggle(row);};
        value.todos.openCalendar=[this]{if(!View().exiting)Open(ManagerPage::Calendar);};
        value.todos.openTask=[this](const std::string& id){if(!View().exiting&&!calendar->OpenTodo(id))Open(ManagerPage::Calendar);};
        value.todos.writable=[this]{return !View().exiting&&todos&&todos->Read().writable;};
        value.todos.edit=[this](const std::string& id,calendar::Date day){OpenIslandTodoEditor(id,day);};
        value.todos.remove=[this](const platform::windows::IslandTodo& row){if(!View().exiting)islandTodos.Remove(row);};
        // Weather page: a bounded projection of the weather component's current
        // reading. Reads are on demand, so the island adds no fetching of its own.
        value.weather=[this]{return View().exiting?dynamic_island::Weather{}:IslandWeather(weather->Reading());};
        value.weatherUpdatedAt=[this]{
            const auto reading=weather->Reading();
            if(View().exiting||!reading.snapshot)return std::uint64_t{0};
            const auto& data=*reading.snapshot;const auto observed=std::min(data.updatedAt,data.validAt);
            return observed>0?static_cast<std::uint64_t>(observed):std::uint64_t{0};
        };
        value.openWeatherSettings=[this]{if(!View().exiting)Open(ManagerPage::Weather);};
        value.openPerformanceSettings=[this]{if(!View().exiting)Open(ManagerPage::Performance);};
        value.weatherActive=[this](bool active){islandWeatherConsumer=active;SyncWeatherConsumers();};
        return value;
    }
    void CalendarWeatherChanged() {
        bool active=false;
        calendar.ForEach([&](CalendarSession& session){active=active||session.WeatherRequested();});
        calendarWeatherConsumer=active;SyncWeatherConsumers();if(active)RefreshCalendarWeather();
    }
    void SyncWeatherConsumers() {
        if(!View().exiting)weather->SetSharedConsumer(islandWeatherConsumer||calendarWeatherConsumer);
    }
    void RefreshCalendarWeather() {
        if(View().exiting||!calendarWeatherConsumer)return;
        const auto shared=IslandWeather(weather->Reading());
        platform::windows::CalendarWeather value;
        value.available=shared.available;value.failed=shared.failed;value.isDay=shared.isDay;
        value.hasRange=shared.hasRange;value.temperature=shared.temperature;
        value.low=shared.low;value.high=shared.high;value.code=shared.code;value.condition=shared.condition;
        calendar.ForEach([&](CalendarSession& session){session.SetWeather(value);});
    }
    State(HINSTANCE instance,DesktopApplicationOptions options):instance(instance),options(std::move(options)),
        preferences(store.Load(this->options.clockPreferencesPath)),
        clock(this->options.clockPreferencesPath,ui::PageCommand::ClockInstanceFirst,ui::PageCommand::ClockEnable,
            [this](const std::wstring& message,bool attention){
                if(View().exiting)return;
                Post(message);if(attention)Open(ManagerPage::Clock);Wake();},
            [this,instance](std::string path,ClockSession::Notify notify){
                const auto open=[this,file=path]{if(!View().exiting){clock.Show(file);Open(ManagerPage::Clock);}};
                // The first time widget lives in the application's settings
                // file; an added one keeps a settings file of its own.
                if(path==this->options.clockPreferencesPath)
                    return std::make_unique<ClockSession>(instance,preferences.clock,[this](const settings::ClockSettings& value){
                        auto next=preferences;next.clock=value;
                        if(!store.Save(this->options.clockPreferencesPath,next))return false;
                        preferences=std::move(next);return true;
                    },std::move(notify),open);
                auto own=std::make_shared<settings::SettingsSnapshot>(store.Load(path));
                return std::make_unique<ClockSession>(instance,own->clock,[this,path,own](const settings::ClockSettings& value){
                    auto next=*own;next.clock=value;
                    if(!store.Save(path,next))return false;
                    *own=std::move(next);return true;
                },std::move(notify),open);},
            [](const ClockSession& session){return session.Snapshot().enabled;}),todos(std::make_shared<TodoSession>(this->options.calendarPreferencesPath)),
        calendar(this->options.calendarPreferencesPath,ui::PageCommand::CalendarInstanceFirst,ui::PageCommand::CalendarEnable,
            [this](const std::wstring& message,bool attention){Post(message);if(remindersStarted)reminders.UpdateAppearance(Appearance());if(attention)Open(ManagerPage::Calendar);Wake();},
            [this,instance](std::string path,CalendarSession::Notify notify){
                auto open=[this,file=path]{calendar.Show(file);Open(ManagerPage::Calendar);};
                auto session=std::make_unique<CalendarSession>(instance,std::move(path),std::move(notify),std::move(open),todos);
                // Any calendar on 样式四 keeps the shared weather reading alive.
                session->SetWeatherConsumer([this](bool){CalendarWeatherChanged();});
                return session;},
            [](const CalendarSession& session){return session.Snapshot().enabled;}),
        todayTodo(instance,this->options.todayTodoPreferencesPath,
            Notifier(),
            [this]{Open(ManagerPage::TodayTodo);},todos->Port(),nullptr,
            [this](const std::string& id,calendar::Date day,HWND owner){OpenIslandTodoEditor(id,day,owner);}),
        mifi(instance,(std::filesystem::u8path(this->options.performancePreferencesPath).parent_path()/L"mifi-preferences.json").u8string(),
            Poster(),[this](std::wstring page){if(!View().exiting&&!this->options.verification)OpenMiFi(window.Handle(),page);}),
        performance(this->options.performancePreferencesPath,ui::PageCommand::PerformanceInstanceFirst,ui::PageCommand::PerformanceEnable,
            Notifier(ManagerPage::Performance),
            [this,instance](std::string path,PerformanceSession::Notify notify){
                // 打开设置 on a widget shows that widget's settings.
                auto open=[this,file=path]{performance.Show(file);Open(ManagerPage::Performance);};
                return std::make_unique<PerformanceSession>(instance,std::move(path),std::move(notify),std::move(open));},
            [](const PerformanceSession& session){return session.Snapshot().enabled;}),
        pomodoro(this->options.pomodoroPreferencesPath,ui::PageCommand::PomodoroInstanceFirst,ui::PageCommand::PomodoroEnable,
            Notifier(ManagerPage::Pomodoro),
            [this,instance](std::string path,PomodoroSession::Notify notify){
                auto open=[this,file=path]{pomodoro.Show(file);Open(ManagerPage::Pomodoro);};
                auto session=std::make_unique<PomodoroSession>(instance,std::move(path),std::move(notify),std::move(open));
                session->SetCompletionHandler([this](pomodoro::Phase phase){
                    if(!View().exiting)dynamicIsland.RecordPomodoroReminder(phase);
                });
                return session;
            },
            [](const PomodoroSession& session){return session.Snapshot().enabled;}),
        countdown(this->options.countdownPreferencesPath,ui::PageCommand::CountdownInstanceFirst,ui::PageCommand::CountdownEnable,
            Notifier(ManagerPage::Countdown),
            [this,instance](std::string path,CountdownSession::Notify notify){
                auto open=[this,file=path]{countdown.Show(file);Open(ManagerPage::Countdown);};
                auto session=std::make_unique<CountdownSession>(instance,std::move(path),std::move(notify),std::move(open));
                session->SetEditor([this](HWND owner,const countdown::Event& current,std::function<bool(std::string,int)> save){
                    OpenCountdownWidgetEditor(owner,current,std::move(save));});
                return session;},
            [](const CountdownSession& session){return session.Snapshot().enabled;}),
        moments(this->options.momentsPreferencesPath,ui::PageCommand::MomentsInstanceFirst,ui::PageCommand::MomentsEnable,
            Notifier(ManagerPage::Moments),
            [this,instance](std::string path,MomentsSession::Notify notify){
                auto open=[this,file=path]{moments.Show(file);Open(ManagerPage::Moments);};
                return std::make_unique<MomentsSession>(instance,std::move(path),std::move(notify),std::move(open));},
            [](const MomentsSession& session){return session.Snapshot().enabled;}),
        spectrum(this->options.spectrumPreferencesPath,ui::PageCommand::SpectrumInstanceFirst,ui::PageCommand::SpectrumEnable,
            Notifier(ManagerPage::Spectrum),
            [this,instance](std::string path,SpectrumSession::Notify notify){
                // 打开设置 on a widget shows that widget's settings.
                auto open=[this,file=path]{spectrum.Show(file);Open(ManagerPage::Spectrum);};
                return std::make_unique<SpectrumSession>(instance,std::move(path),std::move(notify),std::move(open));},
            [](const SpectrumSession& session){return session.Snapshot().window.enabled;}),
        almanac(this->options.almanacPreferencesPath,ui::PageCommand::AlmanacInstanceFirst,ui::PageCommand::AlmanacEnable,
            Notifier(ManagerPage::Almanac),
            [this,instance](std::string path,AlmanacSession::Notify notify){
                // 打开设置 on a widget shows that widget's settings.
                auto open=[this,file=path]{almanac.Show(file);Open(ManagerPage::Almanac);};
                return std::make_unique<AlmanacSession>(instance,std::move(path),std::move(notify),std::move(open));},
            [](const AlmanacSession& session){return session.Snapshot().enabled;}),
        weather(this->options.weatherPreferencesPath,ui::PageCommand::WeatherInstanceFirst,ui::PageCommand::WeatherEnable,
            [this](const std::wstring& message,bool attention){Post(message);if(attention)Open(ManagerPage::Weather);dynamicIsland.RefreshWeather();RefreshCalendarWeather();Wake();},
            [this,instance](std::string path,WeatherSession::Notify notify){
                // 打开设置 on a widget shows that widget's settings.
                auto open=[this,file=path]{weather.Show(file);Open(ManagerPage::Weather);};
                return std::make_unique<WeatherSession>(instance,std::move(path),std::move(notify),std::move(open));},
            [](const WeatherSession& session){return session.Snapshot().window.enabled;}),
        organizer(instance,this->options.organizerPreferencesPath,
            Notifier(ManagerPage::Organizer),
            [this]{Open(ManagerPage::Organizer);},nullptr,{},{},!this->options.verification),
        radial(instance,[this]{auto value=this->options.radial;value.verification=this->options.verification;return value;}(),
            Notifier(ManagerPage::Radial),
            [this](bool shortcut){Open(ManagerPage::Radial,shortcut?"shortcut":"");}),
        controlCenterAppearance(this->options.dock.preferencesPath),
        dock(instance,[this]{auto value=this->options.dock;value.verification=this->options.verification;
                value.animationScope=AnimationScope(this->options);
                value.managerWindow=[this]{return window.Handle();};
                if(!value.nowPlaying)value.nowPlaying=[this]{return NowPlayingCover();};return value;}(),
            Notifier(ManagerPage::Dock),
            [this]{Open(ManagerPage::Home);},[this]{Open(ManagerPage::Dock);},[this]{return View().visible;}),
        systemMedia(),
        systemGlass(UserSettingsPath(this->options,L"system-glass.json"),this->options.verification,[this]{Wake();}),
        homeBackdrop(UserSettingsPath(this->options,L"home-backdrop.json")),
        link([this]{Wake();},this->options.verification),
        islandLyrics(UserSettingsPath(this->options,L"lyrics-overlay.json")),
        lyricsDirectory(UserSettingsPath(this->options,L"Lyrics")),
        localLyrics(lyricsDirectory),
        dynamicIsland(instance, IslandOptions()),
        desktopIcons(instance,this->options.desktopIconsPreferencesPath,
            Notifier(ManagerPage::Icons),
            nullptr,this->options.verification&&this->options.verificationDesktopIcons?
                this->options.verificationDesktopIcons:FindDesktopIconsTargets),
        taskbar(instance,TaskbarConfiguration(this->options),
            Notifier(ManagerPage::Taskbar),
            nullptr,this->options.verification?this->options.verificationTaskbar:TaskbarRuntime::PortFactory{}),
        minimize(instance,this->options.minimizePreferencesPath,
            Notifier(ManagerPage::MinimizeAnimation),
            nullptr,AnimationScope(this->options)),
        applicationSettings(instance,SettingsOptions(this->options),
            [this](const std::wstring& message){
                if(!applicationSettings.HasWork()) {
                    const auto settings=applicationSettings.Preferences();
                    window.SetInterfaceScale(settings.interfaceScale);
                    SetGamePreferences(settings);
                }
                Post(message);
                if(!View().exiting){dynamicIsland.SetEnglish(applicationSettings.Preferences().language=="en");lume::platform::windows::TodoSheetWindow::SetEnglish(applicationSettings.Preferences().language=="en");lume::platform::windows::ControlCenterWindow::SetEnglish(applicationSettings.Preferences().language=="en");Wake();}
            },
            // No playback worker runs here. The settings callback still
            // applies the shared game policy and updates the interface.
            [](const application_settings::Preferences::PerformanceSettings&) { return true; }),
        musicBackground(MusicBackgroundOptions(this->options,[this]{Wake();}),files),
        music(PlaybackOptions()),
        musicAccounts(MusicAccountOptions(this->options,[this]{Wake();})),
        musicOnline(OnlineOptions()),
        musicLibrary(LibraryOptions()),
        appInstance(instance),
        musicDesktop(instance,DesktopMusicOptions(),
            [this](const ui::MusicPageCommand& command){MusicDesktopCommand(command);},[this]{Open(ManagerPage::MusicDesktop);}),
        notes(instance,NotesSessionOptions{this->options.notesPath,this->options.notesWidgetPath,this->options.verification,nullptr,
            Poster()}),
        musicPreferences(BuiltInMusicEnabled()?std::filesystem::u8path(this->options.musicPreferencesPath):std::filesystem::path{},files),
        musicFonts(MusicFontOptions(this->options,[this]{return SelectedFontFamilies();})),
        reminders(instance,files,todos->BaseDirectory().empty()?std::string{}:todos->BaseDirectory()+"/local/reminder-ledger.json",
            LocalReminderPorts{[this]{return todos->Read();},&todos->Time(),WindowsLocalTime::NowMillis,
                [this]{todos->RefreshTime();},[this](const std::string& id){return !View().exiting&&calendar->OpenTodo(id);},
                [this]{ReminderStatus();Wake();},
                this->options.verification ? this->options.verificationReminderAllowed : std::function<bool()>{},
                // With the dynamic island on, reminders appear in it instead of the popup.
                [this](const ReminderNotice& notice){return !View().exiting&&dynamicIsland.ShowNotice(notice.taskId,notice.title,notice.time);},
                [this](const ReminderNotice& notice){if(!View().exiting)dynamicIsland.RecordTodoReminder(notice.title,notice.time,notice.taskId);}}) {
        todos->SetChanged([this]{
            if(View().exiting)return;
            islandTodos.Changed();
            calendar.ForEach([](CalendarSession& session){session.RefreshTodos();});todayTodo.Refresh();dynamicIsland.RefreshTodos();
            if(remindersStarted)reminders.Refresh();
            if(View().ready&&View().visible)Post(todoBoard.State());
        });
        if(BuiltInMusicEnabled())window.ConfigureMusicDrop([this](std::vector<std::wstring> paths){
            if(!this->options.musicLibrary.root.empty()) {
                if(!musicLibrary.Import(std::move(paths)))musicLibraryCoordinator.Failure("busy");
            }
            else if(this->options.verification)music.ImportLocalFiles(std::move(paths));
        });
        if(BuiltInMusicEnabled())window.ConfigureMusicFonts(musicFonts.AssetDirectory().wstring(),
            [this](std::wstring_view filename){return musicFonts.AssetSize(filename);});
        window.SetInterfaceScale(applicationSettings.Preferences().interfaceScale);
        systemMedia.SetWake(playbackWake);
        localPlayback.SetWake(playbackWake);
        window.ConfigureThreadWake(lume::window_ids::ShellWakeMessage,[this]{
            lens_desktop_drain(driver.get());
            if(playbackWake->Take()&&!View().exiting){
                FeedIslandLyrics();
                SyncExternalMusicTimer();
            }
        });
        window.ConfigureApplicationCommands([this](std::wstring_view message){
            if(View().exiting)return;
            // Native-only envelopes go directly to their owning parsers. The
            // browser lane supplies JSON and remains limited to 8192 units.
            if(message.substr(0,2)==L"@{"){
                if(message.size()<=1024)if(const auto reply=dynamicIsland.HandleTools(message))window.Post(*reply);
                return;
            }
            if(message.size()>8192){
                if(message.size()<=262144&&message.front()==L'{')
                    if(const auto reply=todoBoard.Handle(message))Post(*reply);
                return;
            }
            if(const auto result=link.HandleMessage(message,window.Handle())){
                RefreshIslandLink();
                window.Post(*result);
                return;
            }
            if(HandleLyricMessage(message))return;
            if(const auto reply=organizer.HandleWindowMessage(message)){Post(*reply);Wake();return;}
            if(const auto result=systemGlass.HandleMessage(message)){Post(*result);return;}
            if(const auto result=homeBackdrop.HandleMessage(message)){
                window.SetBackgroundMaterial(homeBackdrop.VisibleMaterial());
                Post(*result);return;
            }
            if(const auto result=mifi.HandleMessage(message)){Post(*result);Wake();return;}
            const bool lensTray = UseLensTrayPanel();
            if(const auto result=controlCenterAppearance.HandleMessage(message)){
                if(lensTray && !UseLensTrayPanel()) dock.InvalidateTrayCache();
                Post(*result);Wake();return;
            }
            if(const auto result=bongoCat.HandleMessage(message)){Post(*result);Wake();return;}
            if(const auto result=dock.HandleMiddleCommand(message)){Post(*result);Wake();return;}
            if(const auto command=ui::ParseApplicationSettingsPageJson(message)) {
                if(command->action==ui::ApplicationSettingsAction::PreviewInterfaceScale) {
                    window.SetInterfaceScale(command->scalePercent);
                    return;
                }
                if(const auto reply=applicationSettings.HandlePage(*command,window.Handle()))Post(*reply);
            } else if(const auto rename=ui::ParseOrganizerRenamePageJson(message)) {
                if(const auto reply=organizer.RenameFromPage(*rename)){Post(*reply);Wake();}
            } else if(const auto notificationReply=dynamicIsland.HandleNotifications(message)){
                Post(*notificationReply);
            }
            else if(const auto toolsReply=dynamicIsland.HandleTools(message))Post(*toolsReply);
            else if(const auto glassReply=glassSettings.Handle(message))Post(*glassReply);
            else if(const auto boardReply=todoBoard.Handle(message))Post(*boardReply);
            else if(const auto replies=NotesReply(message)) {
                for(const auto& reply:*replies)Post(reply);
            }
            else if(const auto reply=musicDesktop.HandleMessage(std::wstring(message))) {
                if(!reply->empty())Post(*reply);
            }
            else if(BuiltInMusicEnabled())HandleBuiltInMusicMessage(message);
        });
        const MaterialSelectionHandler selectMaterial=[this](ui::PageCommand command,HWND source){Dispatch(command,false,source);};
        mifi.SetGlassResetHandler([this]{
            const bool ok=glassSettings.Reset("mifi") && glassSettings.Flush();
            if(!View().exiting)Post(glassSettings.State());
            return ok;
        });
        const NativeMaterialSelectionHandler selectNativeMaterial=[this](NativeMaterialRequest request){DispatchNativeMaterial(std::move(request));};
        notes.SetMaterialSelectionHandler(selectNativeMaterial);
        musicDesktop.SetMaterialSelectionHandler(selectNativeMaterial);
        calendar.SetMaterialSelectionHandler(selectMaterial);
        calendar.SetOwner([this]{return window.Handle();});
        // Each widget has its own glass settings and corner radius; the page
        // edits those of the widget it shows.
        {
            namespace scope=lume::platform::windows::glass_scope;
            const auto reset=[this](uint32_t which){glassSettings.ResetScope(which);glassSettings.Flush();};
            const auto changed=[this]{if(!View().exiting)Post(glassSettings.State());};
            weather.SetGlassKind(scope::Weather,reset,changed);
            performance.SetGlassKind(scope::Performance,reset,changed);
            almanac.SetGlassKind(scope::Almanac,reset,changed);
            calendar.SetGlassKind(scope::Calendar,reset,changed);
            clock.SetGlassKind(scope::Clock,reset,changed);
            pomodoro.SetGlassKind(scope::Pomodoro,reset,changed);
            countdown.SetGlassKind(scope::Countdown,reset,changed);
            moments.SetGlassKind(scope::Moments,reset,changed);
            todayTodo.SetGlassHandlers([this](uint32_t from,uint32_t to){
                glassSettings.CopyScope(from,to);glassSettings.Flush();
            },changed);
            // An organizer window that gets a scope of its own starts with the
            // organizer's settings, so nothing changes until it is tuned.
            organizer.SetGlassHandlers([this](uint32_t which){glassSettings.CopyScope(scope::Organizer,which);glassSettings.Flush();},changed);
            glassSettings.SetResolver([this](uint32_t kind){
                return kind==scope::Weather?weather.SelectedGlassScope():kind==scope::Performance?performance.SelectedGlassScope():
                    kind==scope::Almanac?almanac.SelectedGlassScope():kind==scope::Calendar?calendar.SelectedGlassScope():
                    kind==scope::Clock?clock.SelectedGlassScope():kind==scope::Pomodoro?pomodoro.SelectedGlassScope():
                    kind==scope::Countdown?countdown.SelectedGlassScope():kind==scope::Moments?moments.SelectedGlassScope():
                    kind==scope::TodayTodo?todayTodo.SelectedGlassScope():kind==scope::Organizer?organizer.SelectedGlassScope():kind;
            });
        }
        clock.SetOwner([this]{return window.Handle();});
        performance.SetMaterialSelectionHandler(selectMaterial);
        pomodoro.SetMaterialSelectionHandler(selectMaterial);
        countdown.SetMaterialSelectionHandler(selectMaterial);
        countdown.SetOwner([this]{return window.Handle();});
        moments.SetMaterialSelectionHandler(selectMaterial);
        moments.SetOwner([this]{return window.Handle();});
        almanac.SetMaterialSelectionHandler(selectMaterial);
        weather.SetMaterialSelectionHandler(selectMaterial);
        todayTodo.SetMaterialSelectionHandler(selectMaterial);
        organizer.SetMaterialSelectionHandler(selectMaterial);
        dock.SetMaterialSelectionHandler(selectMaterial);
        dynamicIsland.SetMaterialSelectionHandler(selectMaterial);
        radial.SetMaterialSelectionHandler(selectMaterial);
        window.ConfigureVisibility([this](bool visible){lens_desktop_visibility(driver.get(),visible);});
    }
    MusicSessionOptions PlaybackOptions() {
        if(!BuiltInMusicEnabled())return {};
        auto value=MusicOptions(options,[this]{Wake();});
        value.analysisActive=[this]{ return dynamicIsland.AnalysisActive(); };
        if(!value.resolveSource && !value.resolveAudioSource)value.resolveAudioSource=[this](const auto& track,auto quality,const auto& cancelled){
            return musicOnline.ResolveAudioSource(track,quality,cancelled);
        };
        if(!value.readOnlineLyrics)value.readOnlineLyrics=[this](const auto& track,const auto& cancelled){
            return musicOnline.LoadLyrics(track,cancelled);
        };
        return value;
    }
    void HideBuiltInMusic() {
        musicAccounts.CancelActive();
        musicOnline.Cancel();
        musicLibrary.SetVisible(false);
        musicFonts.Cancel();
        musicBackground.CancelActive();
        musicBackground.SetVisible(false);
    }
    void HandleBuiltInMusicMessage(std::wstring_view message) {
        if(const auto providerCommand=ParseMusicProviderAccountCommand(message)) {
            Post(musicAccounts.HandlePage(*providerCommand));
            musicOnline.AccountsChanged();
        } else if(const auto onlineCommand=ParseMusicOnlineCommand(message)) {
            Post(musicOnline.HandlePage(*onlineCommand));
        } else if(const auto libraryCommand=ui::ParseMusicLibraryCommand(message)) {
            musicLibraryCoordinator.Command(*libraryCommand);
        } else if(const auto systemFontsReply=music::fonts::HandleMusicSystemFonts(message)) {
            Post(*systemFontsReply);
        } else if(const auto fontReply=musicFonts.HandleMessage(message,window.Handle())) {
            Post(*fontReply);
        } else if(const auto backgroundCommand=ui::ParseMusicBackgroundPageJson(message)) {
            Post(musicBackground.HandlePage(*backgroundCommand,window.Handle()));
        } else if(const auto preferencesCommand=ui::ParseMusicPreferencesPageJson(message)) {
            Post(musicPreferences.HandlePage(*preferencesCommand));
        } else if(const auto musicCommand=ui::ParseMusicPageJson(message)) {
            if(musicCommand->action==ui::MusicAction::Close ||
               (musicCommand->action==ui::MusicAction::Visibility&&!musicCommand->flag)) {
                HideBuiltInMusic();
            } else if(musicCommand->action==ui::MusicAction::Open ||
                      (musicCommand->action==ui::MusicAction::Visibility&&musicCommand->flag)) {
                musicBackground.SetVisible(true);
                musicLibrary.SetVisible(true);
                Post(musicBackground.State());
            }
            musicCommands.push_back(*musicCommand);
            Wake();
        }
    }
    std::optional<std::vector<std::wstring>> NotesReply(std::wstring_view message) {
        if(!options.notesVisible)return {};
        return notes.HandleMessage(std::wstring(message));
    }
    std::optional<std::wstring> RadialReply(ui::PageCommand command) {
        if(!options.radialVisible)return {};
        return radial.HandlePage(command);
    }
    MusicOnlineOptions OnlineOptions() {
        if(!BuiltInMusicEnabled())return {};
        auto value=options.musicOnline;
        value.verification=options.verification;
        if(!value.acquire)value.acquire=[this](auto provider){return musicAccounts.AcquireCredentials(provider);};
        if(!value.current)value.current=[this](const auto& lease){return musicAccounts.IsCurrent(lease);};
        value.wake=[this]{Wake();};
        value.play=[this](std::vector<music::Track> tracks,std::string id,std::string action){
            if(action=="play")music.PlayTracks(std::move(tracks),std::move(id));
            else music.EnqueueTracks(std::move(tracks),action=="insertNext");
            Wake();
        };
        return value;
    }
    MusicLibraryWorkerOptions LibraryOptions() {
        if(!BuiltInMusicEnabled())return {};
        auto value=options.musicLibrary;
        value.wake=[this]{Wake();};
        return value;
    }
    MusicDesktopSessionOptions DesktopMusicOptions() {
        auto value=options.musicDesktop;
        value.verification=options.verification;
        // Only an internal player would publish its own media session.
        // Reading and controlling another player's session is independent.
        value.mediaControls=value.mediaControls&&BuiltInMusicEnabled();
        value.notify=[this](const auto& state){if(!View().exiting){SyncExternalMusicTimer();Post(state);}};
        value.wake=[this]{Wake();};
        value.create=[this]{CreateMusicDesktop();};
        return value;
    }
    // The session number of another program's music in a music widget; Lume's
    // own sessions count up from one.
    static constexpr std::uint64_t kExternalMusicSession=0xFFFFFFFFFFFFFF00ull;
    bool MusicWidgetOnDesktop()const{
        if(musicDesktop.Enabled())return true;
        for(const auto& extra:musicDesktopExtras)if(extra&&extra->Enabled())return true;
        return false;
    }
    // What another player is playing, as the music widget's snapshot; nothing
    // while Lume has a track of its own or no other player is active.
    std::optional<music::MusicSnapshot> ExternalMusic(const music::MusicSnapshot& own){
        if(own.current||options.verification||!MusicWidgetOnDesktop())return std::nullopt;
        auto media=systemMedia.Snapshot();
        const auto plan=island_playback::lens_island_media_widget(island_playback::Read(media));
        if(!plan.available)return std::nullopt;
        music::Track track;
        track.id=media->id;track.title=Utf8(media->title);track.artist=Utf8(media->artist);
        track.duration=plan.duration;
        music::MusicSnapshot shown;
        // The queue supplies skip availability only. Do not duplicate a
        // potentially multi-megabyte image in it on every position tick.
        shown.session=kExternalMusicSession;shown.queue.push_back(track);
        track.artwork=std::move(media->artwork);
        shown.current=std::move(track);
        shown.playing=media->playing;shown.status=plan.status;shown.position=plan.position;
        return shown;
    }
    void FeedMusicWidgets(const music::MusicSnapshot& own){
        if(!BuiltInMusicEnabled()&&!MusicWidgetOnDesktop())return;
        const auto other=ExternalMusic(own);
        const auto& shown=other?*other:own;
        if(musicDesktop.Enabled()||BuiltInMusicEnabled())musicDesktop.Update(shown,other.has_value());
        for(auto& extra:musicDesktopExtras)if(extra&&extra->Enabled())extra->Update(shown,other.has_value());
    }
    void DropIslandSources(bool keepPlayer=false){
        localLyrics.Clear();visibleLyrics.Clear();onlineLyrics.Clear();captionClock.Clear();
        if(!keepPlayer){localPlayback.Clear();islandToggle.Clear();}
        captionKey.clear();captionArtist.clear();captionTitle.clear();
        fastLyrics=false;
    }
    void Source(std::string_view value,bool notify=true){
        if(islandLyrics.SetSource(value)&&notify&&View().ready&&View().foreground&&!View().exiting)
            Post(LyricState());
    }
    std::wstring LyricState(std::string_view error={})const{
        return islandLyrics.State(error);
    }
    island_playback::Feed PlanIslandLyrics(const dynamic_island::Media* media) const {
        const bool netease=media&&SystemMediaSession::IsNetease(media->app);
        const bool player=media&&!netease&&system_media::LyricPlayer(Wide(media->app));
        return island_playback::lens_island_feed(media?island_playback::Read(*media):island_playback::Track{},
            netease,player,islandLyrics.Enabled(),islandLyrics.LocalPlayer(),islandLyrics.Online(),
            island_settings::Borrow(captionKey),island_playback::View(captionTitle),island_playback::View(captionArtist));
    }
    void AttachIslandLyrics(dynamic_island::Media& media,const island_playback::Feed& plan){
        if(plan.clear){
            visibleLyrics.Clear();localLyrics.Clear();onlineLyrics.Clear();captionClock.Clear();
            captionKey=media.id;captionTitle=media.title;captionArtist=media.artist;
        }
        islandLyrics.Style(media);
        auto cues=localLyrics.Lookup(media);
        const auto lookup=island_playback::lens_island_lookup(bool(cues),localLyrics.Pending(),
            islandLyrics.Online(),media.positionKnown);
        media.localLyricsMissing=lookup.missing;
        auto state=lookup.source;
        if(lookup.lookup){
            state=island_settings::Borrow(onlineLyrics.Apply(media));
            cues=onlineLyrics.Matched();
        }else onlineLyrics.Clear(islandLyrics.Online());
        const auto timing=island_playback::lens_island_timing(island_playback::Read(media),
            plan.netease,islandLyrics.LocalPlayer(),bool(cues),lookup.lookup);
        if(timing.useDuration)media.duration=onlineLyrics.Duration();
        std::wstring caption;
        if(timing.visible){
            if(auto line=visibleLyrics.Snapshot())caption=std::move(*line);
        }else visibleLyrics.Clear();
        if(timing.fromLog)media.estimatedPosition=false;
        captionClock.Apply(media,std::move(cues),std::move(caption),GetTickCount64());
        const auto source=island_playback::lens_island_caption_source(island_playback::Read(media),timing.fromLog,state);
        media.estimatedPosition=source.estimated;
        Source(source.label.View());
    }
    void FeedIslandLyrics(){
        if(options.verification||View().exiting||!dynamicIsland.Running())return;
        if(auto demo=islandLyrics.Preview(GetTickCount64())){
            islandToggle.Clear();
            Source("preview");fastLyrics=true;
            dynamicIsland.UpdateExternal(std::move(*demo));return;
        }
        auto media=systemMedia.Snapshot();
        if(islandLyrics.LocalPlayer()){
            const bool systemNcm=media&&media->available&&SystemMediaSession::IsNetease(media->app);
            auto delivery=NeteaseLocalPlayback::Delivery::Sent;
            auto local=localPlayback.Snapshot(View().idle,&delivery);
            islandToggle.Merge(media,std::move(local),systemNcm,delivery,GetTickCount64());
        }else {localPlayback.Clear();islandToggle.Clear();}
        const auto plan=PlanIslandLyrics(media?&*media:nullptr);
        fastLyrics=plan.fast;
        if(plan.attach)AttachIslandLyrics(*media,plan);
        else if(plan.enabled){
            if(plan.clear)DropIslandSources(true);
            std::optional<std::wstring> line;
            if(plan.visible)line=visibleLyrics.Snapshot();
            else visibleLyrics.Clear();
            if(line){
                media=islandLyrics.Live(std::move(*line));fastLyrics=true;Source("live");
            }else Source("waiting");
        }else Source("off");
        if(plan.cover)onlineLyrics.ApplyCover(*media);
        std::string transition;
        island_playback::lens_island_media_summary(island_playback::Read(media),&lastMediaState,
            island_settings::Write(transition));
        if(!transition.empty())platform::windows::diag::Log("island-media",transition);
        dynamicIsland.UpdateExternal(media?std::move(*media):dynamic_island::Media{});
    }
    bool OpenLyricsDirectory() {
        if(options.verification||lyricsDirectory.empty())return false;
        const auto path=std::filesystem::u8path(lyricsDirectory);
        std::error_code ec;
        std::filesystem::create_directories(path,ec);
        if(ec||!std::filesystem::is_directory(path,ec))return false;
        localLyrics.Clear();
        return reinterpret_cast<INT_PTR>(ShellExecuteW(window.Handle(),L"open",path.c_str(),nullptr,nullptr,SW_SHOWNORMAL))>32;
    }
    bool HandleLyricMessage(std::wstring_view raw) {
        const auto plan=islandLyrics.HandleMessage(raw,dynamicIsland.Running());
        if(!plan.handled)return false;
        if(plan.folder){Post(LyricState(OpenLyricsDirectory()?"":"folder"));return true;}
        if(plan.clearOnline)onlineLyrics.Clear();
        if(plan.inactive){Post(LyricState(plan.missingIsland?"island":""));return true;}
        if(plan.dropSources)DropIslandSources(islandLyrics.LocalPlayer());
        if(plan.clearReaders){
            localPlayback.Clear();islandToggle.Clear();visibleLyrics.Clear();captionClock.Clear();
        }
        if(plan.refresh)FeedIslandLyrics();
        SyncExternalMusicTimer();Post(LyricState());return true;
    }
    inline static State* externalMusicOwner=nullptr;
    UINT_PTR externalMusicTimer=0;
    UINT externalMusicPeriod=0;
    ULONGLONG nextWidgetRefresh=0;
    void SyncExternalMusicTimer(){
        if(externalMusicOwner!=this||options.verification)return;
        const auto poll=island_playback::lens_island_media_poll({View().exiting,dynamicIsland.Running(),
            View().idle,dynamicIsland.HideFullscreen(),islandLyrics.Fullscreen(),MusicWidgetOnDesktop(),fastLyrics,
            islandToggle.Pending()});
        radar::Enable(poll.island);
        if(!poll.island){
            islandLyrics.StopPreview();DropIslandSources();Source("off",false);
        }
        const UINT period=poll.period;
        if(poll.island&&period)playbackWake->Enable(thread.load(),lume::window_ids::ShellWakeMessage);
        else playbackWake->Enable(0,0);
        if(externalMusicTimer&&externalMusicPeriod==period)return;
        if(externalMusicTimer){KillTimer(nullptr,externalMusicTimer);externalMusicTimer=0;}
        externalMusicPeriod=period;
        if(period)externalMusicTimer=SetTimer(nullptr,0,period,&ExternalMusicTick);
    }
    static void CALLBACK ExternalMusicTick(HWND,UINT,UINT_PTR timer,DWORD){
        auto* self=externalMusicOwner;
        if(!self||self->View().exiting||self->externalMusicTimer!=timer)return;
        self->FeedIslandLyrics();
        self->SyncExternalMusicTimer();
        const auto now=GetTickCount64();
        if(!island_playback::lens_island_widget_refresh(self->View().idle,self->MusicWidgetOnDesktop(),
            now,&self->nextWidgetRefresh))return;
        const auto own=self->BuiltInMusicEnabled()?self->music.Snapshot():music::MusicSnapshot{};
        if(!own.current)self->FeedMusicWidgets(own);
    }
    void MusicDesktopCommand(const ui::MusicPageCommand& command){
        if(command.session==kExternalMusicSession){
            if(View().exiting)return;
            // The widget shows another player: its buttons work that player.
            const auto media=systemMedia.Snapshot();
            const auto target=island_playback::lens_island_widget_action(command.action,
                media&&media->available,media&&media->id==command.id);
            if(target==ui::MusicAction::Toggle){
                if(auto updated=RequestExternalPlaying(*media,!media->playing))
                    dynamicIsland.UpdateExternal(std::move(*updated));
            }
            else if(target==ui::MusicAction::Previous)systemMedia.Control(dynamic_island::Action::Previous,media->session,media->id);
            else if(target==ui::MusicAction::Next)systemMedia.Control(dynamic_island::Action::Next,media->session,media->id);
            return;
        }
        if(!BuiltInMusicEnabled())return;
        const auto current=music.Snapshot();
        if(View().exiting||command.session!=current.session||!current.current||command.id!=current.current->id)return;
        musicCommands.push_back(command);Wake();
    }
    // The music widgets added with 新建音乐. Each keeps its own preferences in
    // "<music widget path>.instance-<n>.json"; the page knows the first only.
    std::string MusicDesktopExtraPath(std::size_t index)const{
        return options.musicDesktop.path+".instance-"+std::to_string(index+1)+".json";
    }
    std::unique_ptr<MusicDesktopSession> MakeMusicDesktopExtra(std::size_t index){
        auto value=DesktopMusicOptions();
        value.path=MusicDesktopExtraPath(index);
        value.glassScope=lume::platform::windows::glass_scope::ForInstance(
            lume::platform::windows::glass_scope::Music,static_cast<std::uint32_t>(index+1));
        value.mediaControls=false;
        value.notify=[this](const auto&){if(!View().exiting)SyncExternalMusicTimer();};
        auto session=std::make_unique<MusicDesktopSession>(appInstance,std::move(value),
            [this](const ui::MusicPageCommand& command){MusicDesktopCommand(command);},[this]{Open(ManagerPage::MusicDesktop);});
        session->SetMaterialSelectionHandler([this](NativeMaterialRequest request){DispatchNativeMaterial(std::move(request));});
        return session;
    }
    void RestoreMusicDesktopExtras(){
        if(options.musicDesktop.path.empty())return;
        std::error_code error;
        for(std::size_t index=0;index<musicDesktopExtras.size();++index){
            if(musicDesktopExtras[index]){musicDesktopExtras[index]->Restore();continue;}
            if(!std::filesystem::exists(std::filesystem::u8path(MusicDesktopExtraPath(index)),error))continue;
            auto session=MakeMusicDesktopExtra(index);
            session->Restore();
            // A closed widget's file stays until its slot is reused.
            if(session->Enabled()){
                musicDesktopExtras[index]=std::move(session);
                SyncExternalMusicTimer();
                FeedMusicWidgets(BuiltInMusicEnabled()?music.Snapshot():music::MusicSnapshot{});
            }
        }
    }
    void CreateMusicDesktop(){
        if(View().exiting||options.musicDesktop.path.empty())return;
        for(std::size_t index=0;index<musicDesktopExtras.size();++index){
            if(musicDesktopExtras[index]&&musicDesktopExtras[index]->Enabled())continue;
            // The free slot starts from the defaults: its file goes, with the
            // backup the store would otherwise recover from.
            musicDesktopExtras[index].reset();
            std::error_code error;
            const auto file=std::filesystem::u8path(MusicDesktopExtraPath(index));
            const auto name=file.filename().wstring();
            std::vector<std::filesystem::path> stale;
            for(std::filesystem::directory_iterator entry(file.parent_path(),error),end;!error&&entry!=end;entry.increment(error))
                if(entry->path().filename().wstring().rfind(name,0)==0)stale.push_back(entry->path());
            for(const auto& path:stale)std::filesystem::remove_all(path,error);
            auto session=MakeMusicDesktopExtra(index);
            session->Restore();
            session->HandleMessage(L"{\"version\":1,\"scope\":\"music-desktop\",\"action\":\"setEnabled\",\"value\":true}");
            if(session->Enabled()){
                musicDesktopExtras[index]=std::move(session);
                SyncExternalMusicTimer();
                FeedMusicWidgets(BuiltInMusicEnabled()?music.Snapshot():music::MusicSnapshot{});
            }
            Wake();
            return;
        }
    }
    std::vector<std::string> SelectedFontFamilies() {
        std::vector<std::string> result;
        const auto current=nlohmann::json::parse(musicPreferences.State());
        result.push_back(current.at("preferences").at("fontFamily").get<std::string>());
        // Deletion must preserve both durable preference generations.
        for(const auto& suffix:{std::string{},std::string{".bak"}}) {
            const auto path=options.musicPreferencesPath+suffix;
            if(options.musicPreferencesPath.empty())continue;
            std::error_code statusError;
            const auto status=std::filesystem::symlink_status(std::filesystem::u8path(path),statusError);
            if(statusError==std::errc::no_such_file_or_directory)continue;
            if(statusError || status.type()!=std::filesystem::file_type::regular)
                throw std::runtime_error("font references unavailable");
            std::string bytes;
            if(!files.ReadBounded(path,music::kMusicPreferencesMaxBytes,bytes))throw std::runtime_error("font references unavailable");
            const auto record=music::detail::ParseMusicPreferencesJson(bytes);
            music::MusicPreferences value;
            if(!music::DecodeMusicPreferences(record.at("preferences"),value))throw std::runtime_error("font references invalid");
            result.push_back(value.fontFamily);
        }
        return result;
    }
    // Every session callback that only forwards a state message to the page.
    std::function<void(const std::wstring&)> Poster(){return [this](const std::wstring& message){Post(message);Wake();};}
    // The same, and on attention brings the manager up on page.
    std::function<void(const std::wstring&,bool)> Notifier(std::optional<ManagerPage> page={}){
        return [this,page](const std::wstring& message,bool attention){Post(message);if(attention&&page)Open(*page);Wake();};
    }
    ~State(){
        playbackWake->Enable(0,0);
        todos->SetChanged({});
        // Includes construction without Run and failed stops from the first pass.
        lens_desktop_shutdown(driver.get());
    }
    LensDesktopView View() const { return lens_desktop_view(driver.get()); }
    template<class T>
    static bool Stop(T& target) {
        if constexpr(std::is_same_v<decltype(target.Shutdown()),bool>)return target.Shutdown();
        else {target.Shutdown();return true;}
    }
    template<class T,class Active>
    bool Component(T& target,LensOperation op,Active active){
        switch(op){
        case LensOperation::Restore:target.Restore();break;
        case LensOperation::Stop:return Stop(target);
        case LensOperation::Active:return active();
        case LensOperation::Publish:Post(target.State());break;
        }
        return true;
    }
    // Each operation runs on the thread that owns the native component.
    int Service(LensService id,LensOperation op) {
        using S=LensService;
        using O=LensOperation;
        switch(id) {
        case S::Clock:return Component(clock,op,[this]{return clock->Running();});
        case S::Calendar:return Component(calendar,op,[this]{return calendar->Running();});
        case S::Performance:return Component(performance,op,[this]{return performance.Handle()!=nullptr;});
        case S::Mifi:return Component(mifi,op,[this]{return mifi.Handle()!=nullptr;});
        case S::SystemGlass:return Component(systemGlass,op,[this]{return systemGlass.Enabled();});
        case S::Spectrum:return Component(spectrum,op,[this]{return spectrum.Handle()!=nullptr;});
        case S::Pomodoro:return Component(pomodoro,op,[this]{return pomodoro.Handle()!=nullptr;});
        case S::Countdown:return Component(countdown,op,[this]{return countdown.Handle()!=nullptr;});
        case S::Moments:return Component(moments,op,[this]{return moments.Handle()!=nullptr;});
        case S::Almanac:return Component(almanac,op,[this]{return almanac.Handle()!=nullptr;});
        case S::TodayTodo:return Component(todayTodo,op,[this]{return todayTodo.Handle()!=nullptr;});
        case S::Weather:return Component(weather,op,[this]{return weather.Handle()!=nullptr;});
        case S::Organizer:return Component(organizer,op,[this]{return organizer.Running();});
        case S::Icons:return Component(desktopIcons,op,[this]{return desktopIcons.Running()||desktopIcons.HasRecovery();});
        case S::Taskbar:return Component(taskbar,op,[this]{return taskbar.HasWork()||(taskbar.Preferences().enabled&&taskbar.Preferences().transparentTaskbar);});
        case S::Minimize:return Component(minimize,op,[this]{return minimize.Running();});
        case S::Radial:return Component(radial,op,[this]{return radial.Running();});
        case S::Dock:return Component(dock,op,[this]{return dock.Running()||dock.Snapshot().enabled||dock.MiddleEnabled();});
        case S::Notes:return Component(notes,op,[this]{return notes.Active();});
        case S::Settings:return Component(applicationSettings,op,[this]{return applicationSettings.HasWork();});
        case S::MusicBackground:return Component(musicBackground,op,[this]{return musicBackground.HasWork();});
        case S::HomeBackdrop:
            if(op==O::Restore)homeBackdrop.Restore();else Post(homeBackdrop.State());
            break;
        case S::Link:
            if(op==O::Active)return link.Enabled()||link.PasteEnabled();
            if(op==O::Publish)window.Post(link.State());
            if(op==O::Restore){
                link.Restore(UserSettingsPath(options,L"link-preferences.json"));
                ConfigureIslandLink([this]{return link.Devices();},
                    [this](const std::string& device,const std::vector<std::wstring>& paths){
                        return !View().exiting&&link.Send(device,paths);
                    },[this]{return !View().exiting&&link.DropReady();});
            }
            if(op==O::Stop){
                if(!options.verification)ConfigureIslandLink();
                link.Shutdown();
            }
            break;
        case S::IslandLyrics:
            if(op==O::Active)return dynamicIsland.Running()&&(islandLyrics.Enabled()||islandLyrics.LocalPlayer());
            if(op==O::Restore)islandLyrics.Restore();
            if(op==O::Publish)Post(LyricState());
            if(op==O::Stop){islandLyrics.Shutdown();DropIslandSources();}
            break;
        case S::BongoCat:
            if(op==O::Active)return bongoCat.Running();
            if(op==O::Publish)Post(bongoCat.State());
            if(op==O::Stop)return Stop(bongoCat);
            if(op==O::Restore){
                std::wstring path(32768,L'\0');
                const auto n=GetModuleFileNameW(nullptr,path.data(),static_cast<DWORD>(path.size()));
                if(!n||n>=path.size())break;
                path.resize(n);
                bongoCat.Restore(std::filesystem::path(path).parent_path(),
                    std::filesystem::u8path(options.applicationSettings.dataDirectory),options.verification);
            }
            break;
        case S::Island:
            if(op==O::Restore){
                const bool english=applicationSettings.Preferences().language=="en";
                dynamicIsland.SetEnglish(english);TodoSheetWindow::SetEnglish(english);ControlCenterWindow::SetEnglish(english);
                dynamicIsland.Restore();
                if(!options.verification)radar::Start(UserSettingsPath(options,L"reset-radar.json"),dynamicIsland.Running());
            }
            if(op==O::Stop){if(!options.verification)radar::Stop();dynamicIsland.Shutdown();}
            if(op==O::Active)return dynamicIsland.Running();
            if(op==O::Publish)Post(dynamicIsland.State());
            break;
        case S::MusicDesktop:
            if(op==O::Restore){musicDesktop.Restore();RestoreMusicDesktopExtras();}
            if(op==O::Stop){for(auto& extra:musicDesktopExtras)if(extra)extra->Shutdown();musicDesktop.Shutdown();}
            if(op==O::Active)return musicDesktop.Running();
            if(op==O::Publish)Post(musicDesktop.State());
            break;
        case S::Material:materialPermission.Cancel();break;
        case S::MusicLibrary:
            if(op==O::Active)return musicLibrary.HasWork();
            if(op==O::Restore)musicLibrary.Restore();
            if(op==O::Publish)musicLibrary.Page();
            if(op==O::Stop)return Stop(musicLibrary);
            break;
        case S::MusicFonts:return Stop(musicFonts);
        case S::SaveQueue:musicLibraryCoordinator.SaveQueue(music.Snapshot());break;
        case S::Music:
            if(op==O::Active)return music.HasWork();
            if(op==O::Stop)return Stop(music);
            Post(music.State());break;
        case S::MusicOnline:return op==O::Active?musicOnline.HasWork():Stop(musicOnline);
        case S::MusicAccounts:
            if(op==O::Active)return musicAccounts.HasWork();
            if(op==O::Stop)return Stop(musicAccounts);
            Post(musicAccounts.State());break;
        case S::Flush:applicationSettings.FlushPreferences();glassSettings.Flush();break;
        case S::Join:applicationSettings.JoinShutdown();break;
        case S::Reminders:
            if(op==O::Active)return reminders.HasWork();
            if(op==O::Stop)return Stop(reminders);
            ReminderStatus();break;
        case S::ControlCenter:Post(controlCenterAppearance.State());break;
        case S::DockMiddle:Post(dock.MiddleState());break;
        case S::Notifications:Post(dynamicIsland.NotificationsState());break;
        case S::Glass:Post(glassSettings.State());break;
        case S::MusicPreferences:Post(musicPreferences.State());break;
        }
        return true;
    }
    ReminderAppearance Appearance()const{
        const auto& p=calendar->Snapshot();ReminderAppearance out;
        const auto color=[](calendar::Rgba value){return RGB((value.rgb>>16)&255,(value.rgb>>8)&255,value.rgb&255);};
        out.foreground=color(p.TextColor());out.accent=color(p.HighlightColor());
        if(calendar.Handle())GetWindowRect(calendar.Handle(),&out.anchor);
        return out;
    }
    void ReminderStatus(){
        if(!View().ready||View().exiting)return;
        Post(reminders.Error()==LocalReminderError::None
            ?L"{\"version\":1,\"type\":\"reminder-status\",\"available\":true}"
            :L"{\"version\":1,\"type\":\"reminder-status\",\"available\":false}");
    }
    void Wake(){
        const auto target=thread.load();
        if(target)PostThreadMessageW(target,lume::window_ids::ShellWakeMessage,0,0);
    }
    void Post(const std::wstring& message){
        if(!lens_desktop_post(driver.get(),message.data(),message.size()))return;
        window.Post(message);
        const auto observer=options.onMessage;
        if(options.verification&&observer)observer(message);
    }
    void SetGamePreferences(const application_settings::Preferences& prefs) {
        gamePolicy.Configure(prefs);
        environment.Configure(prefs.performanceSettings);
        audioActivity.Enable(!options.verification && environment.audio!=game::Scope::Keep);
        window_layer::Refresh();
    }
    bool ObserveGame(const window_layer::Context& state) {
        if(View().exiting)return false;
        const auto windowRule=gamePolicy.Select(state,GetTickCount64());
        const auto audio=environment.audio!=game::Scope::Keep && !state.captureOverlay ?
            audioActivity.Displays():std::vector<RECT>{};
        const bool checkBattery=environment.battery!=game::Scope::Keep && !options.verification;
        SYSTEM_POWER_STATUS power{};
        const bool battery=checkBattery&&GetSystemPowerStatus(&power)&&power.ACLineStatus==0&&
            power.BatteryFlag!=255&&!(power.BatteryFlag&128);
        RECT fallback{};
        if(IsRectEmpty(&state.display) && (windowRule.scope==game::Scope::Monitor ||
             (battery&&environment.battery==game::Scope::Monitor) || !audio.empty())){
            MONITORINFO info{sizeof(info)};
            if(GetMonitorInfoW(MonitorFromPoint(POINT{},MONITOR_DEFAULTTOPRIMARY),&info))fallback=info.rcMonitor;
        }
        window_layer::renderPlan=render::Resolve(state,windowRule,environment,battery,
            window_layer::displayAsleep,audio,fallback);
        // A per-monitor pause never suspends the desktop-wide services.
        const bool idle=window_layer::renderPlan.hideAll;
        if(state.captureOverlay&&!captureReported){
            // One non-identifying diagnostic per launch, no image, app or window data.
            captureReported=true;
            lume::platform::windows::diag::Log("window-policy","selector detected; desktop rendering retained");
        }
        // Keep a manager visible on another screen usable. Only suspend a
        // covered manager, and wake it immediately on Alt+Tab.
        const HWND manager=window.Handle();
        RECT bounds{},front{};
        const bool covered=gamePolicy.InFront() && manager && IsWindowVisible(manager) &&
            GetWindowRect(manager,&bounds) && GetWindowRect(state.foreground,&front) && window_layer::Covers(front,bounds);
        lens_desktop_game(driver.get(),idle,covered);
        return idle;
    }
    void Open(ManagerPage page,std::string_view section={}){
        lens_desktop_open(driver.get(),static_cast<std::uint32_t>(page),section.data(),section.size());
    }
    void Dispatch(ui::PageCommand command,bool permissionChecked=false,HWND source=nullptr){
        if(View().exiting)return;
        if(!permissionChecked&&materialPermission.Defer(command,source?source:window.Handle(),thread,options.verification,source))return;
        if(source&&(command==ui::PageCommand::TodayTodoLiquidGlass||command==ui::PageCommand::TodayTodoFrostedGlass||command==ui::PageCommand::TodayTodoAcrylic||command==ui::PageCommand::TodayTodoSolid||command==ui::PageCommand::TodayTodoMaterialNone)){
            if(const auto message=todayTodo.HandleMaterialSelection(command,source)){Post(*message);Wake();}
            return;
        }
        if(command==ui::PageCommand::Ready){
            lens_desktop_ready(driver.get());
            return;
        }
        if(command==ui::PageCommand::PerformanceResourceSnapshot) {
            Post(resources::EncodeResourceSnapshot(resources::SampleProcessTree(GetCurrentProcessId())));
            return;
        }
        using C = ui::PageCommand;
        using Route = ui::PageRoute;
        // The page and native menus use the same destination. Keep HWNDs,
        // picker dialogs and post-apply notifications on the owning thread.
        std::optional<std::wstring> reply;
        const auto route = ui::lens_page_route(command);
        switch (route) {
        case Route::Clock: reply=clock.HandlePage(command,source); break;
        case Route::Pomodoro:
            if(command==C::PomodoroColor){pomodoro.Selected().EditColor(window.Handle());reply=pomodoro.State();}
            else reply=pomodoro.HandlePage(command,source);
            break;
        case Route::Countdown: reply=countdown.HandlePage(command,source); break;
        case Route::Moments: reply=moments.HandlePage(command,source); break;
        case Route::Calendar: reply=calendar.HandlePage(command,source); break;
        case Route::Performance:
            if(command==C::PerformanceColor){performance.Selected().EditColor(window.Handle());reply=performance.State();}
            else reply=performance.HandlePage(command,source);
            break;
        case Route::Spectrum:
            if(command==C::SpectrumColor){spectrum.Selected().EditColor(window.Handle());reply=spectrum.State();}
            else reply=spectrum.HandlePage(command,source);
            break;
        case Route::TodayTodo:
            if(command==C::TodayTodoColor)reply=todayTodo.EditColor(window.Handle());
            else reply=todayTodo.HandlePage(command);
            break;
        case Route::Almanac: reply=almanac.HandlePage(command,source); break;
        case Route::Weather: reply=weather.HandlePage(command,source); break;
        case Route::Organizer: reply=organizer.HandlePage(command); break;
        case Route::Radial: reply=RadialReply(command); break;
        case Route::Dock: reply=dock.HandlePage(command); break;
        case Route::Island: reply=dynamicIsland.HandlePage(command); break;
        case Route::Icons: reply=desktopIcons.HandlePage(command); break;
        case Route::Taskbar:
            if(const auto next=ui::TaskbarPreferencesForPage(command,taskbar.Preferences())) {
                taskbar.Apply(*next);
                reply=taskbar.State();
            }
            break;
        case Route::Minimize:
            if(options.minimizeVisible) {
                if(const auto next=ui::MinimizePreferencesForPage(command,minimize.Preferences())) {
                    minimize.Apply(*next);
                    Wake();
                }
            }
            return;
        case Route::Window: return;
        }
        if(!reply)return;
        if(route==Route::Island)SyncExternalMusicTimer();
        Post(*reply);
        if(route==Route::Calendar)reminders.UpdateAppearance(Appearance());
        if(route==Route::Weather){dynamicIsland.RefreshWeather();RefreshCalendarWeather();}
        Wake();
    }
    void Slow(const MSG& message,double start,double duration) noexcept {
        ui_stall::Record(message,start,duration);
    }
    int Command(LensCommand action,std::uintptr_t arg,std::size_t len){
        using C=LensCommand;
        switch(action){
        case C::Attach:
            thread=static_cast<DWORD>(arg);
            externalMusicOwner=this;
            break;
        case C::Watch:
            SetGamePreferences(applicationSettings.Preferences());
            window_layer::balancedPolicy=[this](const auto& context){return ObserveGame(context);};
            desktopLevel=std::make_unique<desktop_level::Watcher>();
            desktopLevel->Start(instance,false);
            break;
        case C::Observe:
            lume::platform::windows::window_layer::observer=[](HWND window, auto kind, bool hidden){
                DWORD pid=0;const auto& state=lume::platform::windows::window_layer::context;
                GetWindowThreadProcessId(state.foreground,&pid);
                lume::platform::windows::diag::Log("window-policy", "role="+std::to_string(static_cast<int>(kind))+
                    (hidden?" suppressed":" restored")+" foregroundPid="+std::to_string(pid)+
                    " protectedDisplays="+std::to_string(state.allDisplays?-1:static_cast<int>(state.fullscreen.size()))+
                    " topmost="+std::to_string((GetWindowLongPtrW(window,GWL_EXSTYLE)&WS_EX_TOPMOST)!=0)+
                    " visible="+std::to_string(IsWindowVisible(window)!=FALSE));
            };
            break;
        case C::Backdrop:window.SetBackgroundMaterial(homeBackdrop.VisibleMaterial());break;
        case C::ResumeLink:
            (void)link.HandleMessage(LR"({"version":1,"scope":"link","action":"enable"})");
            RefreshIslandLink();
            break;
        case C::MusicTimer:SyncExternalMusicTimer();return externalMusicTimer!=0;
        case C::StartReminders:reminders.UpdateAppearance(Appearance());remindersStarted=true;reminders.Start();break;
        case C::CreateTray: {
            tray=std::make_unique<ApplicationTray>();
            std::function<void()> invalidate;
            if(!options.verification) invalidate=[this]{dock.InvalidateTrayCache();};
            const bool created=tray->Create(instance,[this](TrayAction selected){
                lens_desktop_tray(driver.get(),static_cast<std::uint32_t>(selected));
            },{},std::move(invalidate));
            // Preserve ordinary tray operation even if its cache cannot be safely invalidated.
            if(!options.verification && !tray->CanWatchTrayCache()) dock.DisableTrayCache();
            return created;
        }
        case C::LogPath:
            if(const auto directory=diag::Directory();!directory.empty())
                ui_stall::SetLogPath((directory/L"launchpad-frames.log").wstring());
            break;
        case C::Detach:window_layer::balancedPolicy={};audioActivity.Enable(false);todos->SetChanged({});break;
        case C::DestroyTray:tray.reset();break;
        case C::Unwatch:window_layer::observer={};desktopLevel.reset();break;
        case C::StopTimer:
            playbackWake->Enable(0,0);
            thread=0;
            if(externalMusicTimer)KillTimer(nullptr,externalMusicTimer);
            externalMusicOwner=nullptr;
            break;
        case C::RefreshDock:dock.Refresh();break;
        case C::Scale:window.SetInterfaceScale(applicationSettings.Preferences().interfaceScale);break;
        case C::RunManager:return window.Run(instance,[this](ui::PageCommand command){
            Dispatch(command);return std::wstring{};
        },options.verification,options.readyScript);
        case C::ClosePlayer:{
            ui::MusicPageCommand closeMusic;
            closeMusic.action=ui::MusicAction::Close;
            music.HandlePage(closeMusic);
            break;
        }
        case C::HidePlayer:HideBuiltInMusic();break;
        case C::Tools:dynamicIsland.SetToolsVisible(arg!=0);break;
        case C::PreviewOff:dynamicIsland.ReleasePreview();break;
        case C::CancelRadial:radial.CancelCapture();break;
        case C::CancelEditor:calendar.ForEach([](CalendarSession& item){item.CancelEditor();});break;
        case C::CancelPermission:materialPermission.Cancel();break;
        case C::StopReminders:reminders.Shutdown();break;
        case C::HasWindow:return window.Handle()!=nullptr;
        case C::RequestClose:window.RequestClose();break;
        case C::Present:window.Present();break;
        case C::PageReady:return window.PageReady();
        case C::PostNavigation:Post(Wide({reinterpret_cast<const char*>(arg),len}));break;
        case C::Wake:Wake();break;
        case C::GlassChanged:return systemGlass.Changed();
        case C::PublishGlass:Post(systemGlass.State());break;
        case C::PasteCount:
            if(const auto count=link.TakePasteCount())
                window.Post(L"{\"version\":1,\"type\":\"clipboard-count\",\"count\":"+std::to_wstring(*count)+L"}");
            break;
        case C::DrainLink:
            if(link.Enabled())if(const auto latest=link.Drain()){
                RefreshIslandLink();
                if(arg)window.Post(*latest);
            }
            break;
        case C::SetIdle:dock.SetGameIdle(arg!=0);break;
        case C::DropSources:DropIslandSources();break;
        case C::FeedLyrics:FeedIslandLyrics();break;
        case C::Covered:window.SetGameCovered(arg!=0);break;
        case C::DrainMaterial:DrainMaterialCapturePermission();break;
        case C::FeedWidgets:FeedMusicWidgets({});break;
        case C::PlayerCommand:{
            if(musicCommands.empty())return 0;
            const auto command=musicCommands.front();musicCommands.pop_front();
            if(const auto state=music.HandlePage(command))Post(*state);
            return 1;
        }
        case C::PlayerDrain:{
            if(const auto state=music.DrainNotification())Post(*state);
            if(const auto state=musicAccounts.DrainNotification()){
                Post(*state);musicOnline.AccountsChanged();
            }
            if(const auto state=musicOnline.DrainNotification())Post(*state);
            musicLibraryCoordinator.Process(musicLibrary.Drain());
            const auto snapshot=music.Snapshot();
            if(arg!=0) {
                FeedMusicWidgets(snapshot);
                dynamicIsland.Update(islandMediaAdapter.Project(snapshot,dynamicIsland.Snapshot().enabled));
            }
            musicLibraryCoordinator.SaveQueue(snapshot);
            for(const auto& state:musicBackground.Drain())Post(state);
            break;
        }
        case C::Trace:diag::Log("state",{reinterpret_cast<const char*>(arg),len});break;
        }
        return 0;
    }
    HINSTANCE instance;
    DesktopApplicationOptions options;
    // Both the wake target and the borrowed Rust session outlive all workers.
    std::atomic<DWORD> thread{0};
    std::shared_ptr<PlaybackWake> playbackWake=std::make_shared<PlaybackWake>();
    std::unique_ptr<LensDesktop,decltype(&lens_desktop_free)> driver{
        lens_desktop_new(BindLensDesktop(this),{
            options.verification, options.startHidden, options.radialVisible, options.notesVisible,
            options.minimizeVisible, options.verificationBuiltInMusic, !options.musicDesktop.path.empty(),
            !options.musicLibrary.root.empty(), !options.musicPreferencesPath.empty()
        }),lens_desktop_free};
    // Before every session: their windows attach with these settings.
    GlassSettingsSession glassSettings{options.glassSettingsPath};
    LocalSettingsFileStore files;
    settings::JsonSettingsCodec codec;
    settings::SettingsStore store{files,codec};
    settings::SettingsSnapshot preferences;
    WidgetInstances<ClockSession> clock;
    std::shared_ptr<TodoSession> todos;
    WidgetInstances<CalendarSession> calendar;
    TodayTodoSession todayTodo;
    MifiSession mifi;
    WidgetInstances<PerformanceSession> performance;
    WidgetInstances<PomodoroSession> pomodoro;
    WidgetInstances<CountdownSession> countdown;
    WidgetInstances<MomentsSession> moments;
    WidgetInstances<SpectrumSession> spectrum;
    WidgetInstances<AlmanacSession> almanac;
    WidgetInstances<WeatherSession> weather;
    OrganizerSession organizer;
    RadialSession radial;
    ControlCenterAppearance controlCenterAppearance;
    DockSession dock;
    BongoCatSession bongoCat;
    platform::windows::SystemMediaSession systemMedia;
    SystemGlassSession systemGlass;
    HomeBackdropSession homeBackdrop;
    LinkSession link;
    IslandLyrics islandLyrics;
    ExternalLyrics onlineLyrics;
    CaptionClock captionClock;
    const std::string lyricsDirectory;
    unsigned lastMediaState=~0u;
    NeteaseLocalLyrics localLyrics;
    NeteaseVisibleLyrics visibleLyrics;
    NeteaseLocalPlayback localPlayback;
    island_playback::Toggle islandToggle;
    std::string captionKey;
    std::wstring captionArtist,captionTitle;
    bool fastLyrics=false;
    std::string dockCoverKey;
    std::shared_ptr<const platform::windows::WidgetBitmap> dockCover;
    DynamicIslandSession dynamicIsland;
    lume::platform::windows::MusicCoverResolver islandCovers{[this]{Wake();}};
    IslandMediaAdapter islandMediaAdapter{
        [this](const music::Track& track){return islandCovers.Resolve(track);},
        [this]{return music.CurrentLyrics();},LyricCuesOf};
    lume::platform::windows::TodoSheetWindow islandEditor;
    IslandTodoAdapter islandTodos{todos};
    // One protocol for every page that shows the shared to-do board.
    TodoBoard todoBoard{todos.get(),[this](const std::string& id,calendar::Date day){OpenIslandTodoEditor(id,day);}};
    DesktopIconsSession desktopIcons;
    TaskbarSession taskbar;
    MinimizeAnimationSession minimize;
    ApplicationSettingsSession applicationSettings;
    MusicBackgroundSession musicBackground;
    MusicSession music;
    MusicProviderAccountSession musicAccounts;
    MusicOnlineSession musicOnline;
    MusicLibraryWorker musicLibrary;
    HINSTANCE appInstance;
    MusicDesktopSession musicDesktop;
    std::array<std::unique_ptr<MusicDesktopSession>,15> musicDesktopExtras;
    NotesSession notes;
    MusicLibraryCoordinator musicLibraryCoordinator{
        !options.musicLibrary.root.empty(),
        {
            [this](bool visible){musicLibrary.SetVisible(visible);},
            [this](std::size_t offset,std::size_t limit){return musicLibrary.Page(offset,limit);},
            [this](std::string id){return musicLibrary.Remove(std::move(id));},
            [this](std::string id,MusicLibraryPlaybackAction action){return musicLibrary.Play(std::move(id),action);},
            [this](const music::MusicSnapshot& snapshot){return musicLibrary.SaveQueue(snapshot);}
        },
        {
            [this]{return music.Snapshot().session;},
            [this](const music::MusicSnapshot& snapshot){music.RestoreQueue(snapshot,true);},
            [this](std::vector<music::Track> tracks,std::string id){music.PlayTracks(std::move(tracks),std::move(id),true);},
            [this](std::vector<music::Track> tracks,bool insertNext){music.EnqueueTracks(std::move(tracks),insertNext,true);}
        },[this](const std::wstring& state){Post(state);}};
    MusicPreferencesSession musicPreferences;
    MusicFontAssetSession musicFonts;
    std::deque<ui::MusicPageCommand> musicCommands;
    LocalReminderRuntime reminders;
    ManagerWindow window;
    std::unique_ptr<ApplicationTray> tray;
    std::unique_ptr<desktop_level::Watcher> desktopLevel;
    MaterialCapturePermissionSession materialPermission;
    BalancedGamePolicy gamePolicy;
    render::Environment environment;
    RenderAudio audioActivity;
    bool captureReported=false;
    bool remindersStarted=false;
    bool islandWeatherConsumer=false,calendarWeatherConsumer=false;
};
DesktopApplication::DesktopApplication(HINSTANCE instance,DesktopApplicationOptions options):state_(std::make_unique<State>(instance,std::move(options))){}
DesktopApplication::~DesktopApplication()=default;
int DesktopApplication::Run(){return lens_desktop_run(state_->driver.get());}
void DesktopApplication::Dispatch(ui::PageCommand command){state_->Dispatch(command);}
void DesktopApplication::Open(ManagerPage page){state_->Open(page);}
void DesktopApplication::CloseManager(){lens_desktop_close(state_->driver.get());}
void DesktopApplication::Exit(){lens_desktop_exit(state_->driver.get());}
void DesktopApplication::OnTray(TrayAction action){lens_desktop_tray(state_->driver.get(),static_cast<std::uint32_t>(action));}
bool DesktopApplication::ClockRunning()const{return state_->clock->Running();}
bool DesktopApplication::CalendarRunning()const{return state_->calendar->Running();}
HWND DesktopApplication::CalendarHandle()const{return state_->calendar.Handle();}
HWND DesktopApplication::ManagerHandle()const{return state_->window.Handle();}
bool DesktopApplication::ManagerReady()const{return state_->View().ready&&state_->window.Handle();}
}
extern "C" LensOwnedDesktop lens_native_create_desktop(HINSTANCE instance,LensStartup startup) noexcept try {
    const bool hidden=startup.hidden;
    lume::shell::DesktopApplicationOptions options;
    // Before anything resolves a data path: honour a folder chosen in Settings.
    std::string dataMoveError;
    lume::platform::windows::ApplyPendingDataMove(dataMoveError);
    if(const auto dataRoot=lume::platform::windows::GetUserDataRootPath();!dataRoot.empty())
        lume::platform::windows::diag::Initialize(std::filesystem::u8path(dataRoot)/L"Diagnostics");
    if(!dataMoveError.empty())lume::platform::windows::diag::Log("app","data directory: "+dataMoveError);
    lume::platform::windows::diag::Log("app",std::string("Lens ")+lume::application_settings::CurrentVersion+" started"+
        (hidden?" at sign-in (tray only)":"")+", pid "+std::to_string(GetCurrentProcessId()));
    options.startHidden=hidden;
    options.radialVisible=startup.radial;
    options.notesVisible=startup.notes;
    options.minimizeVisible=startup.minimize;
    options.applicationSettings.preferencesPath=lume::platform::windows::GetApplicationSettingsPath();
    // The settings page only displays these; resolved here so the session stays
    // free of platform dependencies.
    options.applicationSettings.dataDirectory=lume::platform::windows::GetUserDataRootPath();
    options.applicationSettings.pendingDataDirectory=lume::platform::windows::PendingDataDirectory();
    options.applicationSettings.dataDirectoryError=dataMoveError;
    options.applicationSettings.setDataDirectory=lume::platform::windows::SetDataDirectoryChoice;
    if(!options.applicationSettings.preferencesPath.empty())
        options.glassSettingsPath=(std::filesystem::u8path(options.applicationSettings.preferencesPath).parent_path()/L"glass-settings.json").u8string();
    options.clockPreferencesPath=lume::platform::windows::GetUiPreferencesPath();
    options.calendarPreferencesPath=lume::platform::windows::GetCalendarPreferencesPath();
    options.performancePreferencesPath=lume::platform::windows::GetPerformancePreferencesPath();
    options.pomodoroPreferencesPath=lume::platform::windows::GetPomodoroPreferencesPath();
    options.countdownPreferencesPath=lume::platform::windows::GetCountdownPreferencesPath();
    options.momentsPreferencesPath=lume::platform::windows::GetMomentsPreferencesPath();
    options.spectrumPreferencesPath=lume::platform::windows::GetSpectrumPreferencesPath();
    options.almanacPreferencesPath=lume::platform::windows::GetAlmanacPreferencesPath();
    options.todayTodoPreferencesPath=lume::platform::windows::GetTodayTodoPreferencesPath();
    options.weatherPreferencesPath=lume::platform::windows::GetWeatherPreferencesPath();
    options.organizerPreferencesPath=lume::platform::windows::GetOrganizerPreferencesPath();
    options.radial.preferencesPath=lume::platform::windows::GetRadialPreferencesPath();
    options.dock.preferencesPath=lume::platform::windows::GetDockPreferencesPath();
    options.dynamicIslandPreferencesPath=lume::platform::windows::GetDynamicIslandPreferencesPath();
    options.desktopIconsPreferencesPath=lume::platform::windows::GetDesktopIconsPreferencesPath();
    options.taskbarPaths.stateFile=lume::platform::windows::GetTaskbarPreferencesPath();
    if(!options.taskbarPaths.stateFile.empty())
        options.taskbarPaths.cacheRoot=std::filesystem::u8path(options.taskbarPaths.stateFile).parent_path()/L"native-taskbar-runtime";
    std::wstring executable(32768,L'\0');
    const auto executableLength=GetModuleFileNameW(nullptr,executable.data(),static_cast<DWORD>(executable.size()));
    if(executableLength&&executableLength<executable.size()) {
        executable.resize(executableLength);
        options.taskbarPaths.payloadRoot=std::filesystem::path(executable).parent_path()/L"taskbar-runtime";
    }
    options.taskbarPaths.allowSystemEffects=true;
    options.minimizePreferencesPath=lume::platform::windows::GetMinimizePreferencesPath();
    const auto dataRoot=lume::platform::windows::GetUserDataRootPath();
    if(!dataRoot.empty()) {
        const auto directory=std::filesystem::u8path(dataRoot);
        options.musicDesktop.path=(directory/L"music-widget.json").u8string();
        options.notesPath=(directory/L"notes.json").u8string();
        options.notesWidgetPath=(directory/L"notes-widget.json").u8string();
    }
    auto app=std::make_unique<lume::shell::DesktopApplication>(instance,std::move(options));
    auto* session=app->state_->driver.get();
    return {session,app.release(),[](void* owner,int result) noexcept {
        delete static_cast<lume::shell::DesktopApplication*>(owner);
        try {lume::platform::windows::diag::Log("app","exited, code "+std::to_string(result));}
        catch(...) {}
    }};
} catch(...) {
    return {};
}
