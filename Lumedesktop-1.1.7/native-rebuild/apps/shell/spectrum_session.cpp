#include "apps/shell/spectrum_session.h"
#include "apps/shell/widget_session_common.h"
#include "apps/shell/picker_graphics.h"
#include "platform/windows/local_settings_file_store.h"
#include "platform/windows/spectrum/spectrum_capture.h"
#include <memory>
#include "platform/windows/widget_ui/native_widget_window.h"
#include "platform/windows/widget_ui/LumeWidgetColorPicker.h"
#include "platform/windows/widget_ui/LumeWidgetPositionEditor.h"
#include "platform/windows/widget_ui/LumeWidgetMenu.h"
#include "platform/windows/widget_ui/resource.h"
#include <objidl.h>
#include <gdiplus.h>
#include <algorithm>
#include <atomic>
#include <chrono>
#include <utility>
namespace lume::shell {
using namespace platform::windows;
using spectrum::WindowLimits;
extern "C" void lens_spectrum_extra(const spectrum::Preferences*,widget_paint::Writer);
extern "C" bool lens_spectrum_menu(spectrum::Preferences*,unsigned,const widget::Preferences*);
extern "C" void lens_spectrum_center(widget::Preferences*,const RECT*,const RECT*,bool);
extern "C" bool lens_spectrum_page(spectrum::Preferences*,int);
namespace {
struct Display;
struct Levels{const float* data;std::size_t count;};
extern "C" {
Display* lens_spectrum_display_new();
void lens_spectrum_display_drop(Display*);
void lens_spectrum_display_clear(Display*);
void lens_spectrum_display_frame(Display*,Levels,Levels,unsigned,std::int64_t);
void lens_spectrum_display_paint(Display*,const spectrum::Preferences*,const widget_paint::Canvas*,float,float);
void lens_spectrum_hit(const spectrum::Preferences*,float,float,WidgetRect*);
bool lens_spectrum_native(spectrum::Preferences*,WidgetAction,const widget::Preferences*);
}
}
struct SpectrumSession::Impl{
    Impl(HINSTANCE instance,std::string path,Notify notify,std::function<void()> settings,settings::IFileStore* files):
        path(std::move(path)),notify(std::move(notify)),openSettings(std::move(settings)),
        store(files?*files:localFiles),loaded(store.Load(this->path)),prefs(loaded.value),
        window(instance,L"Lens 音频频谱",WindowLimits,Ports()),capture([this]{
            const auto hwnd=target.load();
            if(hwnd&&!pending.exchange(true)&&!PostMessageW(hwnd,NativeWidgetWindow::UpdateMessage,0,0))pending=false;
        }){}
    ~Impl(){Shutdown();}
    WidgetWindowPorts Ports(){
        WidgetWindowPorts ports{
            [this](WidgetCanvas& c,float w,float h){Draw(c,w,h);},
            [this](WidgetAction a,const auto& bounds){Native(a,bounds);},
            [this]{Updated();},
            [this]{if(!stopped&&!applying&&this->notify)this->notify(State(),false);}
        };
        // The spectrum sits below the Dock and other widgets and stays visually bare.
        ports.glass=false;ports.hoverPane=false;ports.bottom=true;ports.showCloseButton=false;
        ports.hitShape=[this](float w,float h){
            WidgetRect area{};
            lens_spectrum_hit(&prefs,w,h,&area);
            return std::vector<WidgetRect>{area};
        };
        ports.event=[this](HWND,UINT message,WPARAM,LPARAM l)->std::optional<LRESULT>{
            if(message!=WM_SETCURSOR||prefs.window.locked||LOWORD(l)!=HTCLIENT)return {};
            SetCursor(LoadCursorW(nullptr,IDC_SIZEALL));
            return TRUE;
        };
        ports.menu=[this](HWND owner,POINT point,const widget::Preferences& bounds){
            Gdiplus::GdiplusStartupInput input;ULONG_PTR token=0;
            if(Gdiplus::GdiplusStartup(&token,&input,nullptr)!=Gdiplus::Ok)return 0u;
            // The size submenu lists 50..300% in steps of ten.
            const int percent=(spectrum::ScalePercent(bounds)+5)/10*10;
            const auto result=LumeWidgetMenu::ShowSpectrum(owner,point,static_cast<int>(prefs.style),percent,prefs.window.locked,
                                                           bounds.x,bounds.y,create?L"新建频谱":nullptr);
            Gdiplus::GdiplusShutdown(token);return result;
        };
        ports.command=[this](UINT command,const widget::Preferences& bounds){MenuCommand(command,bounds);};
        ports.contentVisibilityChanged=[this](bool visible){
            capture.SetActive(visible);
            if(!visible)lens_spectrum_display_clear(display.get());
        };
        return ports;
    }
    std::wstring State(bool applied=false,bool saved=false)const{
        const auto& w=prefs.window;
        std::wstring extra;lens_spectrum_extra(&prefs,widget_paint::To(&extra));
        return widget_session::StateJson({"spectrum",w.enabled,Running(),w.locked,"none",window.MaterialState(),
            loaded.state,error,w.width,w.height,applied,saved},extra);
    }
    // The settings page's 组件颜色: the one colour 样式二 is drawn in.
    std::wstring EditColor(HWND owner){
        if(stopped||applying||!owner||!IsWindow(owner))return State();
        PickerGraphics graphics;
        const auto& b=prefs.blocks;
        LumeWidgetColor color{static_cast<BYTE>((b.color>>16)&255),static_cast<BYTE>((b.color>>8)&255),
                              static_cast<BYTE>(b.color&255),static_cast<BYTE>(b.alpha)};
        if(!graphics.Ready()||!LumeWidgetColorPicker::Show(owner,color,RGB(255,255,255))||stopped)return State();
        auto next=prefs;next.blocks.color=(color.red<<16)|(color.green<<8)|color.blue;next.blocks.alpha=color.alpha;
        const bool saved=Apply(next);return State(true,saved);
    }
    bool Running()const{return window.Handle()!=nullptr&&capture.Running();}
    void Draw(WidgetCanvas& canvas,float w,float h){
        const auto port=widget_paint::Port(canvas);
        lens_spectrum_display_paint(display.get(),&prefs,&port,w,h);
    }
    void StopRuntime(){
        target=nullptr;capture.Stop();pending=false;lens_spectrum_display_clear(display.get());
        const auto hwnd=window.Handle();MSG message{};
        if(hwnd)while(PeekMessageW(&message,hwnd,NativeWidgetWindow::UpdateMessage,NativeWidgetWindow::UpdateMessage,PM_REMOVE)){}
        window.Stop();
    }
    bool Runtime(const spectrum::Preferences& value){
        if(!value.window.enabled){StopRuntime();return window.Configure(value.window);}
        if(!window.Configure(value.window)||!window.Start())return false;
        target=window.Handle();
        if(!capture.Start()){StopRuntime();return false;}
        return true;
    }
    bool Restore(){
        if(stopped)return false;
        applying=true;const bool ok=Runtime(prefs);applying=false;
        if(!ok){const bool layer=window.PlacementFailed();StopRuntime();error=layer?L"layer":L"runtime";}
        return ok;
    }
    bool Apply(spectrum::Preferences next){
        if(stopped||applying)return false;
        const auto previous=prefs;
        const bool ok=widget_session::Apply(window,prefs.window,next.window,WindowLimits,loaded.state,applying,error,false,
            [&](const auto&,bool rollback){prefs=rollback?previous:next;return Runtime(prefs);},
            [&](const auto& w){next.window=w;return store.Save(path,next);});
        if(ok)window.Paint();
        return ok;
    }
    std::optional<std::wstring> HandlePage(ui::PageCommand command){
        using ui::PageCommand;
        if(stopped||applying)return {};
        if(command==PageCommand::Ready)return State();
        auto next=prefs;
        if(!lens_spectrum_page(&next,static_cast<int>(command)))return {};
        const bool saved=Apply(next);return State(true,saved);
    }
    void Native(WidgetAction action,const widget::Preferences& bounds){
        if(stopped||applying)return;
        if(action==WidgetAction::Create){if(const auto another=create)another();return;}
        if(action==WidgetAction::Settings){if(openSettings)openSettings();return;}
        auto next=prefs;
        if(!lens_spectrum_native(&next,action,&bounds))return;
        const bool ok=Apply(next);if(notify)notify(State(),!ok);
    }
    void MenuCommand(UINT command,const widget::Preferences& bounds){
        if(stopped||applying)return;
        auto next=prefs;
        if(command==IDM_LUME_WIDGET_POSITION){
            int x=bounds.x,y=bounds.y;
            const auto owner=window.Handle();
            if(!owner||!LumeWidgetPositionEditor::Show(owner,x,y)||stopped||!window.Handle())return;
            next.window=bounds;next.window.x=x;next.window.y=y;next.window.placed=true;
        }
        else if(command==IDM_LUME_WIDGET_CENTER||command==IDM_LUME_WIDGET_CENTER_HORIZONTAL){
            const auto owner=window.Handle();RECT current{};
            if(!owner||!GetWindowRect(owner,&current))return;
            MONITORINFO monitor{};monitor.cbSize=sizeof(monitor);
            if(!GetMonitorInfoW(MonitorFromWindow(owner,MONITOR_DEFAULTTONEAREST),&monitor))return;
            next.window=bounds;
            lens_spectrum_center(&next.window,&current,&monitor.rcWork,command==IDM_LUME_WIDGET_CENTER);
        }
        else if(!lens_spectrum_menu(&next,command,&bounds))return;
        const bool ok=Apply(next);if(notify)notify(State(),!ok);
    }
    void Updated(){
        pending=false;if(stopped||!window.ContentVisible())return;
        using namespace std::chrono;
        const auto micros=duration_cast<microseconds>(steady_clock::now().time_since_epoch()).count();
        const auto frame=capture.Latest();
        lens_spectrum_display_frame(display.get(),{frame.left.data(),frame.left.size()},
            {frame.right.data(),frame.right.size()},frame.sampleRate,micros);
        window.Paint();
    }
    void Shutdown(){if(stopped)return;stopped=true;StopRuntime();}
    std::string path;Notify notify;std::function<void()> openSettings;
    std::function<void()> create;
    LocalSettingsFileStore localFiles;spectrum::PreferencesStore store;spectrum::LoadedPreferences loaded;spectrum::Preferences prefs;
    std::unique_ptr<Display,decltype(&lens_spectrum_display_drop)> display{
        lens_spectrum_display_new(),&lens_spectrum_display_drop};
    bool stopped=false,applying=false;std::wstring error;
    std::atomic<HWND> target{nullptr};std::atomic<bool> pending{false};
    NativeWidgetWindow window;SpectrumCapture capture;
};
SpectrumSession::SpectrumSession(HINSTANCE instance,std::string path,Notify notify,std::function<void()> settings,settings::IFileStore* files):
    impl_(std::make_unique<Impl>(instance,std::move(path),std::move(notify),std::move(settings),files)){}
SpectrumSession::~SpectrumSession()=default;
bool SpectrumSession::Restore(){return impl_->Restore();}
std::optional<std::wstring> SpectrumSession::HandlePage(ui::PageCommand command){return impl_->HandlePage(command);}
std::wstring SpectrumSession::EditColor(HWND owner){return impl_->EditColor(owner);}
void SpectrumSession::SetCreateHandler(std::function<void()> handler){impl_->create=std::move(handler);}
std::wstring SpectrumSession::State()const{return impl_->State();}
void SpectrumSession::Shutdown(){impl_->Shutdown();}
bool SpectrumSession::Running()const{return impl_->Running();}
HWND SpectrumSession::Handle()const{return impl_->window.Handle();}
const spectrum::Preferences& SpectrumSession::Snapshot()const{return impl_->prefs;}
}
