#include "apps/shell/almanac_session.h"
#include "apps/shell/widget_session_common.h"
#include "core/widget/widget_preferences_store.h"
#include "platform/windows/local_settings_file_store.h"
#include "platform/windows/almanac/almanac_view.h"
#include "platform/windows/widget_ui/native_widget_window.h"
#include <windowsx.h>
#include <algorithm>
#include <limits>
#include <utility>
namespace lume::shell {
using namespace platform::windows;
namespace {
constexpr widget::Limits Limits{400,190,320,152,720,720};
constexpr UINT_PTR DateTimer=0xA11;
SYSTEMTIME LocalNow(){SYSTEMTIME value{};GetLocalTime(&value);return value;}
}
struct AlmanacSession::Impl {
    Impl(HINSTANCE instance,std::string path,Notify notify,std::function<void()> settings,
         settings::IFileStore* files,Now now):
        path(std::move(path)),notify(std::move(notify)),openSettings(std::move(settings)),
        now(now?std::move(now):Now{LocalNow}),
        store(files?*files:localFiles,Limits),loaded(store.Load(this->path)),prefs(loaded.value),
        window(instance,L"Lens 黄历",Limits,lume::platform::windows::WithCreate(lume::platform::windows::WithGlassScope(WidgetWindowPorts{
            [this](WidgetCanvas& c,float w,float h){view.Draw(c,w,h);},
            [this](WidgetAction a,const auto& bounds){Native(a,bounds);},
            {},
            [this]{if(!stopped&&!applying&&this->notify)this->notify(State(),false);},
            [this](HWND h,UINT m,WPARAM w,LPARAM l){return Event(h,m,w,l);},
            [this](float w,float h){return view.Panels(w,h);}
        },lume::platform::windows::glass_scope::Almanac),L"新建黄历")){}
    ~Impl(){Shutdown();}
    std::wstring State(bool applied=false,bool saved=false)const {
        return widget_session::StateJson({"almanac",prefs.enabled,Running(),prefs.locked,widget_session::Material(prefs),window.MaterialState(),loaded.state,error,prefs.width,prefs.height,applied,saved});
    }
    bool Running()const{return window.Handle()!=nullptr&&timer;}
    // Re-evaluate local civil time at least hourly, including DST changes. No
    // worker or per-second polling; repeated checks leave the view untouched.
    bool CheckDate(){
        const auto time=now();
        const auto revision=view.Revision();
        view.SetDate({time.wYear,time.wMonth,time.wDay});
        const auto delay=widget_session::lens_widget_midnight(time.wHour,time.wMinute,time.wSecond,time.wMilliseconds);
        timer=SetTimer(window.Handle(),DateTimer,delay,nullptr)!=0;
        if(view.Revision()!=revision)window.Paint();
        return timer;
    }
    void StopRuntime(){
        if(const auto hwnd=window.Handle())KillTimer(hwnd,DateTimer);
        timer=false;focused=-1;window.Stop();view=AlmanacView{};
    }
    bool Runtime(const widget::Preferences& value){
        if(!value.enabled){StopRuntime();return window.Configure(value);}
        // Have real data ready for the first paint, before showing the window.
        const auto time=now();view.SetDate({time.wYear,time.wMonth,time.wDay});
        if(!window.Configure(value)||!window.Start())return false;
        if(!CheckDate()){StopRuntime();return false;}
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
        return widget_session::Apply(window,prefs,next,Limits,loaded.state,applying,error,true,
            [this](const auto& p,bool){return Runtime(p);},[this](const auto& p){return store.Save(path,p);});
    }
    std::optional<std::wstring> HandlePage(ui::PageCommand command){
        if(stopped||applying)return {};
        if(command==ui::PageCommand::Ready)return State();
        auto next=prefs;
        if(!widget_session::Page("almanac",command,next,Limits))return {};
        const bool saved=Apply(next);return State(true,saved);
    }
    void Native(WidgetAction action,const widget::Preferences& bounds){
        if(stopped||applying)return;
        if(action==WidgetAction::Create){if(const auto another=create)another();return;}
        const auto request=materialSelection;
        const auto material=widget_session::Selection("almanac",action);
        if(request&&material!=ui::PageCommand::Invalid){request(material,window.Handle());return;}
        if(action==WidgetAction::Settings){if(openSettings)openSettings();return;}
        const auto next=widget_session::ActionPreferences(action,prefs,bounds,Limits,false);
        if(!next)return;
        const bool ok=Apply(*next);if(notify)notify(State(),!ok);
    }
    std::optional<LRESULT> Event(HWND hwnd,UINT message,WPARAM w,LPARAM l){
        if(stopped)return {};
        if(message==WM_TIMER&&w!=DateTimer)return {};
        if(message==WM_TIMECHANGE||message==WM_SETTINGCHANGE||message==WM_POWERBROADCAST||message==WM_TIMER){
            if(timer&&!CheckDate()){
                error=L"runtime";if(notify)notify(State(),false);  // A timer, not the user: never pop up.
            }
            return message==WM_POWERBROADCAST?TRUE:0;
        }
        if(message==WM_KILLFOCUS){focused=-1;view.Focus(-1);window.Paint();return 0;}
        if(message==WM_LBUTTONDOWN||message==WM_MOUSEWHEEL||message==WM_MOUSEHWHEEL){
            POINT point{GET_X_LPARAM(l),GET_Y_LPARAM(l)};
            if(message!=WM_LBUTTONDOWN)ScreenToClient(hwnd,&point);
            const auto dpi=GetDpiForWindow(hwnd);const float scale=96.f/(dpi?dpi:96);
            const int row=view.ActivityAt(point.x*scale,point.y*scale);
            if(row<0)return {};
            if(message==WM_LBUTTONDOWN){
                focused=row;view.Focus(row);SetFocus(hwnd);window.Paint();
            }else{
                float delta{};
                widget_session::lens_widget_scroll_input(true,message,0,GET_WHEEL_DELTA_WPARAM(w),0,&delta);
                if(view.Scroll(row,delta))window.Paint();
            }
            return 0;
        }
        if(message==WM_KEYDOWN&&focused>=0){
            float delta{};
            const int mode=widget_session::lens_widget_scroll_input(true,message,static_cast<unsigned>(w),0,0,&delta);
            if(!mode)return {};
            if(view.Scroll(focused,delta,mode==2))window.Paint();
            return 0;
        }
        return {};
    }
    void Shutdown(){if(stopped)return;stopped=true;StopRuntime();}
    std::string path;Notify notify;std::function<void()> openSettings;Now now;MaterialSelectionHandler materialSelection;
    std::function<void()> create;
    LocalSettingsFileStore localFiles;widget::PreferencesStore store;widget::LoadedPreferences loaded;widget::Preferences prefs;
    AlmanacView view;bool stopped=false,applying=false,timer=false;int focused=-1;std::wstring error;
    NativeWidgetWindow window;
};
AlmanacSession::AlmanacSession(HINSTANCE instance,std::string path,Notify notify,std::function<void()> settings,settings::IFileStore* files,Now now):
    impl_(std::make_unique<Impl>(instance,std::move(path),std::move(notify),std::move(settings),files,std::move(now))){}
AlmanacSession::~AlmanacSession()=default;
bool AlmanacSession::Restore(){return impl_->Restore();}
void AlmanacSession::SetMaterialSelectionHandler(MaterialSelectionHandler handler){impl_->materialSelection=std::move(handler);}
void AlmanacSession::SetCreateHandler(std::function<void()> handler){impl_->create=std::move(handler);}
void AlmanacSession::SetGlassScope(uint32_t scope){impl_->window.SetGlassScope(scope);}
std::optional<std::wstring> AlmanacSession::HandlePage(ui::PageCommand command){return impl_->HandlePage(command);}
std::wstring AlmanacSession::State()const{return impl_->State();}
void AlmanacSession::Shutdown(){impl_->Shutdown();}
bool AlmanacSession::Running()const{return impl_->Running();}
HWND AlmanacSession::Handle()const{return impl_->window.Handle();}
const widget::Preferences& AlmanacSession::Snapshot()const{return impl_->prefs;}
calendar::Date AlmanacSession::DisplayedDate()const{return impl_->view.Date();}
unsigned AlmanacSession::DataRevision()const{return impl_->view.Revision();}
}
