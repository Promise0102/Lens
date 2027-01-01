#include "apps/shell/performance_session.h"
#include "apps/shell/widget_session_common.h"
#include "apps/shell/picker_graphics.h"
#include "core/widget/widget_preferences_store.h"
#include "platform/windows/local_settings_file_store.h"
#include "platform/windows/performance/performance_monitor.h"
#include "platform/windows/performance/performance_view.h"
#include "platform/windows/widget_ui/native_widget_window.h"
#include "platform/windows/widget_ui/LumeWidgetMenu.h"
#include "platform/windows/widget_ui/LumeWidgetColorPicker.h"
#include "platform/windows/widget_ui/resource.h"
#include "core/widget/widget_bridge.h"
#include <atomic>
#include <utility>
namespace lume::shell {
using namespace platform::windows;
namespace {
// The strip every rectangular widget starts with (weather, almanac, music).
// The minimum stays small enough for saved square and strip layouts.
constexpr widget::Limits Limits{400,190,kPerformanceMinimumSquare,152,720,720};
using namespace widget::bridge;
extern "C" void lens_performance_unify(widget::Preferences*);
extern "C" void lens_performance_load(const Files*,Str,PerformanceLook*);
extern "C" bool lens_performance_save(const Files*,Str,const PerformanceLook*);
extern "C" void lens_performance_extra(const PerformanceLook*,widget_paint::Writer);
extern "C" int lens_performance_style(ui::PageCommand);
widget::Preferences Fitted(widget::Preferences value,int style){
    return widget_session::Fit(value,Limits,PerformanceIsSquare(style));
}
widget::LoadedPreferences Unified(widget::LoadedPreferences loaded){
    lens_performance_unify(&loaded.value);return loaded;
}
PerformanceLook LoadLook(settings::IFileStore& files,const std::string& path){
    PerformanceLook look;const auto io=Port(files);
    lens_performance_load(&io,Text(path),&look);return look;
}
bool SaveLook(settings::IFileStore& files,const std::string& path,const PerformanceLook& look){
    const auto io=Port(files);return lens_performance_save(&io,Text(path),&look);
}
}
struct PerformanceSession::Impl{
    Impl(HINSTANCE instance,std::string path,Notify notify,std::function<void()> settings,settings::IFileStore* files):
        path(std::move(path)),notify(std::move(notify)),openSettings(std::move(settings)),
        store(files?*files:localFiles,Limits),loaded(Unified(store.Load(this->path))),prefs(loaded.value),
        lookFiles(files?*files:localFiles),lookPath(this->path.empty()?std::string{}:this->path+".look"),look(LoadLook(lookFiles,lookPath)),
        window(instance,L"Lens 性能",Limits,Ports()),monitor([this]{
            const auto hwnd=target.load();
            if(hwnd&&!pending.exchange(true)&&!PostMessageW(hwnd,NativeWidgetWindow::UpdateMessage,0,0))pending=false;
        }){}
    WidgetWindowPorts Ports(){
        WidgetWindowPorts ports{
            [this](WidgetCanvas& c,float w,float h){DrawPerformance(c,w,h,sample,sampleFailed,1.f,look);},
            [this](WidgetAction a,const auto& bounds){Native(a,bounds);},
            [this]{Updated();},
            [this]{if(!stopped&&!applying&&this->notify)this->notify(State(),false);}
        };
        ports.contentVisibilityChanged=[this](bool visible){monitor.SetActive(visible);};
        ports.glassScope=lume::platform::windows::glass_scope::Performance;
        ports.menu=[this](HWND owner,POINT point,const widget::Preferences& appearance){
            return LumeWidgetMenu::ShowPerformance(owner,point,look.style,appearance.frosted,appearance.locked,create?L"新建性能":nullptr,appearance.transparent,true,appearance.acrylic);
        };
        ports.command=[this](UINT command,const widget::Preferences&){MenuCommand(command);};
        return ports;
    }
    ~Impl(){Shutdown();}
    std::wstring State(bool applied=false,bool saved=false)const{
        std::wstring extra;lens_performance_extra(&look,widget_paint::To(&extra));
        return widget_session::StateJson({"performance",prefs.enabled,Running(),prefs.locked,widget_session::Material(prefs),
            window.MaterialState(),loaded.state,error,prefs.width,prefs.height,applied,saved},extra);
    }
    // A look that cannot be saved is not shown either, so what is on screen
    // is what the next start brings.
    bool ApplyLook(const PerformanceLook& next){
        if(!SaveLook(lookFiles,lookPath,next)){error=L"save";return false;}
        look=next;error.clear();if(window.Handle())window.Paint();return true;
    }
    std::wstring EditColor(HWND owner){
        if(stopped||applying||!owner||!IsWindow(owner))return State();
        PickerGraphics graphics;
        LumeWidgetColor color{static_cast<BYTE>((look.color>>16)&255),static_cast<BYTE>((look.color>>8)&255),
                              static_cast<BYTE>(look.color&255),static_cast<BYTE>(look.alpha)};
        if(!graphics.Ready()||!LumeWidgetColorPicker::Show(owner,color,RGB(255,255,255))||stopped)return State();
        auto next=look;next.color=(color.red<<16)|(color.green<<8)|color.blue;next.alpha=color.alpha;
        const bool saved=ApplyLook(next);return State(true,saved);
    }
    bool Running()const{return window.Handle()!=nullptr&&monitor.Running();}
    void StopRuntime(){
        target=nullptr;monitor.Stop();pending=false;sample.reset();sampleFailed=false;
        const auto hwnd=window.Handle();MSG message{};
        if(hwnd)while(PeekMessageW(&message,hwnd,NativeWidgetWindow::UpdateMessage,NativeWidgetWindow::UpdateMessage,PM_REMOVE)){}
        window.Stop();
    }
    bool Runtime(const widget::Preferences& value){
        if(!value.enabled){StopRuntime();return window.Configure(value);}
        if(!window.Configure(value)||!window.Start())return false;
        target=window.Handle();
        if(!monitor.Start()){StopRuntime();return false;}
        return true;
    }
    bool Restore(){
        if(stopped)return false;
        applying=true;const bool ok=Runtime(prefs);applying=false;
        if(!ok){const bool layer=window.PlacementFailed();StopRuntime();error=layer?L"layer":L"runtime";}
        return ok;
    }
    bool Apply(widget::Preferences next){
        if(stopped||applying)return false;
        return widget_session::Apply(window,prefs,next,Limits,loaded.state,applying,error,false,
            [this](const auto& p,bool){return Runtime(p);},[this](const auto& p){return store.Save(path,p);});
    }
    std::optional<std::wstring> HandlePage(ui::PageCommand command){
        if(stopped||applying)return {};
        if(command==ui::PageCommand::Ready)return State();
        if(const auto style=lens_performance_style(command))return State(true,ApplyStyle(style));
        auto next=prefs;
        if(!widget_session::Page("performance",command,next,Limits,PerformanceIsSquare(look.style)))return {};
        // Restore defaults keeps the style in use and puts its colour back.
        bool saved=Apply(next);
        if(command==ui::PageCommand::PerformanceReset){auto plain=PerformanceLook{};plain.style=look.style;saved=ApplyLook(plain)&&saved;}
        return State(true,saved);
    }
    void Native(WidgetAction action,const widget::Preferences& bounds){
        if(stopped||applying)return;
        if(action==WidgetAction::Create){if(const auto another=create)another();return;}
        const auto request=materialSelection;
        const auto material=widget_session::Selection("performance",action);
        if(request&&material!=ui::PageCommand::Invalid){request(material,window.Handle());return;}
        if(action==WidgetAction::Settings){if(openSettings)openSettings();return;}
        const auto next=widget_session::ActionPreferences(action,prefs,bounds,Limits,false);
        if(!next)return;
        const bool ok=Apply(action==WidgetAction::Reset?Fitted(*next,look.style):*next);if(notify)notify(State(),!ok);
    }
    // A style and the window size that goes with it.
    bool ApplyStyle(int style){
        if(style==look.style)return true;
        auto next=look;next.style=style;
        const bool changesShape=PerformanceIsSquare(style)!=PerformanceIsSquare(look.style);
        if(!ApplyLook(next))return false;
        return !changesShape||Apply(Fitted(prefs,style));
    }
    // 性能样式 from the right-click menu; the colour is on the settings page.
    void MenuCommand(UINT command){
        if(stopped||applying)return;
        if(command<LumeWidgetMenu::PerformanceStyleCommand||command>=LumeWidgetMenu::PerformanceStyleCommand+kPerformanceStyles)return;
        const bool ok=ApplyStyle(static_cast<int>(command-LumeWidgetMenu::PerformanceStyleCommand)+1);if(notify)notify(State(),!ok);
    }
    void Updated(){
        pending=false;if(stopped||!window.ContentVisible())return;
        sample=monitor.Latest();const bool failed=!sample;
        const bool changed=failed!=sampleFailed;sampleFailed=failed;
        window.Paint();if(changed&&notify)notify(State(),false);
    }
    void Shutdown(){if(stopped)return;stopped=true;StopRuntime();}
    std::string path;Notify notify;std::function<void()> openSettings;MaterialSelectionHandler materialSelection;
    std::function<void()> create;
    LocalSettingsFileStore localFiles;widget::PreferencesStore store;widget::LoadedPreferences loaded;widget::Preferences prefs;
    settings::IFileStore& lookFiles;std::string lookPath;PerformanceLook look;
    std::optional<performance::Snapshot> sample;bool sampleFailed=false,stopped=false,applying=false;std::wstring error;
    std::atomic<HWND> target{nullptr};std::atomic<bool> pending{false};
    NativeWidgetWindow window;PerformanceMonitor monitor;
};
PerformanceSession::PerformanceSession(HINSTANCE instance,std::string path,Notify notify,std::function<void()> settings,settings::IFileStore* files):
    impl_(std::make_unique<Impl>(instance,std::move(path),std::move(notify),std::move(settings),files)){}
PerformanceSession::~PerformanceSession()=default;
bool PerformanceSession::Restore(){return impl_->Restore();}
void PerformanceSession::SetMaterialSelectionHandler(MaterialSelectionHandler handler){impl_->materialSelection=std::move(handler);}
void PerformanceSession::SetCreateHandler(std::function<void()> handler){impl_->create=std::move(handler);}
void PerformanceSession::SetGlassScope(uint32_t scope){impl_->window.SetGlassScope(scope);}
std::optional<std::wstring> PerformanceSession::HandlePage(ui::PageCommand command){return impl_->HandlePage(command);}
std::wstring PerformanceSession::EditColor(HWND owner){return impl_->EditColor(owner);}
std::wstring PerformanceSession::State()const{return impl_->State();}
void PerformanceSession::Shutdown(){impl_->Shutdown();}
bool PerformanceSession::Running()const{return impl_->Running();}
HWND PerformanceSession::Handle()const{return impl_->window.Handle();}
const widget::Preferences& PerformanceSession::Snapshot()const{return impl_->prefs;}
std::optional<performance::Snapshot> PerformanceSession::Sample()const{return impl_->sample;}
}
