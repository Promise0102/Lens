#include "apps/shell/weather_session.h"
#include "platform/windows/local_settings_file_store.h"
#include "platform/windows/weather/weather_backend.h"
#include "platform/windows/weather/weather_view.h"
#include "platform/windows/weather/weather_tooltip.h"
#include "platform/windows/widget_ui/native_widget_window.h"
#include "platform/windows/widget_ui/LumeWidgetMenu.h"
#include "core/weather/weather_settings_bridge.h"
#include "platform/windows/weather/weather_reading.h"
#include <shellapi.h>
#include <optional>
#include <string>
#include <atomic>
#include <filesystem>
#include <utility>

namespace lume::shell {
using namespace platform::windows;
namespace {
WeatherBackendFactory DefaultBackend(const std::string& path,const weather::Clock& clock){
    std::filesystem::path directory;
    if(!path.empty())directory=std::filesystem::u8path(path).parent_path();
    return [directory,clock]{
        WeatherBackendOptions options;options.clock=clock;
        if(!directory.empty())options.cache=LocalWeatherCache(directory);
        return CreateWeatherBackend(std::move(options));
    };
}
// Whether Windows lets desktop apps use location (the settings the page links
// to): device-wide switch, the user's switch and "let desktop apps access".
const char* SystemLocationAccess(){
    const auto read=[](HKEY root,const wchar_t* path)->std::optional<std::wstring>{
        wchar_t value[16]{};DWORD size=sizeof(value);
        if(RegGetValueW(root,path,L"Value",RRF_RT_REG_SZ,nullptr,value,&size)!=ERROR_SUCCESS)return {};
        return std::wstring(value);
    };
    constexpr wchar_t store[]=L"Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\location";
    constexpr wchar_t desktop[]=L"Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\location\\NonPackaged";
    const auto device=read(HKEY_LOCAL_MACHINE,store),user=read(HKEY_CURRENT_USER,store),apps=read(HKEY_CURRENT_USER,desktop);
    if((device&&*device==L"Deny")||(user&&*user==L"Deny")||(apps&&*apps==L"Deny"))return "off";
    if(!device&&!user&&!apps)return "unknown";
    return "on";
}
namespace abi=weather::bridge;
using Window=widget::Preferences;
struct Hooks {
    void* ctx;
    void (*stop)(void*);
    bool (*configure)(void*,const Window*,abi::Str,bool);
    bool (*start)(void*,abi::Str);
    bool (*placementFailed)(void*);
    void (*bounds)(void*,Window*);
    bool (*save)(void*,const abi::Settings*);
    abi::Target committed;
};
struct Info {
    weather_port::Status status;
    WidgetMaterialState material;
    bool running,applied,saved;
    abi::Str access;
};
enum class Source { Page, Native, City, Style };
enum class Reply { Ignore, State, Saved, Failed, Refresh, LocationSettings, Settings, Create, Material };
struct Input { Source source; int command; abi::Str city; bool choose; };
static_assert(int(ui::PageCommand::WeatherEnable)==54 && int(ui::PageCommand::WeatherStyle4)==75);
static_assert(int(ui::PageCommand::WeatherMaterialNone)==5897957 && int(ui::PageCommand::WeatherSearchCityFirst)==5897964);
static_assert(int(ui::PageCommand::WeatherScaleFirst)==5906188 && int(WidgetAction::Acrylic)==11);
extern "C" {
void* lens_weather_session_new(const abi::Settings*,widget::LoadState);
void lens_weather_session_free(void*);
void lens_weather_session_state(const void*,const Info*,const abi::Data*,abi::Sink);
bool lens_weather_session_restore(void*,const Hooks*);
int lens_weather_session_shared(void*,const Hooks*,bool);
bool lens_weather_session_ready(const void*);
bool lens_weather_session_refresh(const void*,bool);
bool lens_weather_session_stop(void*);
Reply lens_weather_session_event(void*,const Hooks*,const Input*,const Window*,ui::PageCommand*);
}
void* CreateWeatherSession(const weather::LoadedPreferences& loaded) {
    const auto p=abi::Borrow(loaded.value);
    return lens_weather_session_new(&p,loaded.state);
}
}
struct WeatherSession::Impl {
    Impl(HINSTANCE instance,std::string path,Notify notify,std::function<void()> settings,
         settings::IFileStore* files,WeatherBackendFactory factory,weather::Clock clock):
        instance(instance),path(std::move(path)),notify(std::move(notify)),openSettings(std::move(settings)),
        store(files?*files:localFiles),loaded(store.Load(this->path)),prefs(loaded.value),
        runtimeCity(prefs.city),session(CreateWeatherSession(loaded),lens_weather_session_free),
        window(instance,L"Lens 天气",weather::WindowLimits,WithMenu(lume::platform::windows::WithGlassScope(WidgetWindowPorts{
            [this](WidgetCanvas& canvas,float w,float h){DrawWeather(canvas,w,h,reading,runtimeCity,prefs.style);tooltip.Resize(w,h,prefs.style);},
            [this](WidgetAction action,const auto& bounds){Native(action,bounds);},
            [this]{Updated();},
            [this]{if(Ready()&&this->notify)this->notify(State(),false);},
            [this](HWND,UINT message,WPARAM w,LPARAM)->std::optional<LRESULT>{
                if(Ready()&&message==WM_KEYDOWN&&w==VK_F5){Refresh();return 0;}
                return {};
            },
            {},
            {},
            true
        },lume::platform::windows::glass_scope::Weather))),
        worker(factory?std::move(factory):DefaultBackend(this->path,clock?clock:weather::Clock{WeatherNow}),
            [this]{
                const auto hwnd=target.load();
                if(hwnd&&!pending.exchange(true)&&!PostMessageW(hwnd,NativeWidgetWindow::UpdateMessage,0,0))pending=false;
            },clock?std::move(clock):weather::Clock{WeatherNow}){}
    ~Impl(){Shutdown();}
    bool Ready()const{return lens_weather_session_ready(session.get());}
    std::wstring State(bool applied=false,bool saved=false)const{
        const weather_port::Reading value(reading);
        const Info info{value.status,window.MaterialState(),Running(),applied,saved,abi::Text(SystemLocationAccess())};
        std::string text;
        lens_weather_session_state(session.get(),&info,value.View(),abi::To(text));
        return WeatherText(text);
    }
    bool Running()const{return window.Handle()!=nullptr&&worker.Running();}
    static LRESULT CALLBACK Dispatch(HWND hwnd,UINT message,WPARAM w,LPARAM l){
        auto* self=reinterpret_cast<Impl*>(GetWindowLongPtrW(hwnd,GWLP_USERDATA));
        if(message==WM_NCCREATE){
            self=static_cast<Impl*>(reinterpret_cast<CREATESTRUCTW*>(l)->lpCreateParams);
            SetWindowLongPtrW(hwnd,GWLP_USERDATA,reinterpret_cast<LONG_PTR>(self));
        }
        if(self&&message==NativeWidgetWindow::UpdateMessage){self->Updated();return 0;}
        return DefWindowProcW(hwnd,message,w,l);
    }
    bool EnsureReceiver(){
        if(receiver)return true;
        WNDCLASSEXW cls{};cls.cbSize=sizeof(cls);cls.hInstance=instance;cls.lpfnWndProc=Dispatch;
        cls.lpszClassName=L"LumeWeatherDataReceiver";
        if(!RegisterClassExW(&cls)&&GetLastError()!=ERROR_CLASS_ALREADY_EXISTS)return false;
        receiver=CreateWindowExW(0,cls.lpszClassName,L"",0,0,0,0,0,HWND_MESSAGE,nullptr,instance,this);
        return receiver!=nullptr;
    }
    void StopWidget(){tooltip.Stop();window.Stop();}
    void StopRuntime(){
        target=nullptr;worker.Stop();pending=false;
        const auto hwnd=receiver;MSG message{};
        if(hwnd)while(PeekMessageW(&message,hwnd,NativeWidgetWindow::UpdateMessage,NativeWidgetWindow::UpdateMessage,PM_REMOVE)){}
        reading={};StopWidget();
        if(receiver){DestroyWindow(receiver);receiver=nullptr;}
    }
    Hooks Ports() {
        return {this,
            [](void* ctx) noexcept {static_cast<Impl*>(ctx)->StopRuntime();},
            [](void* ctx,const Window* w,abi::Str city,bool active) noexcept {
                auto& self=*static_cast<Impl*>(ctx);
                try {
                    if(self.runtimeCity!=city.View()||!self.worker.Running()) {
                        self.reading={};self.reading.loading=active;self.runtimeCity=city.View();
                    }
                    if(!w->enabled&&active)self.StopWidget();
                    if(!self.window.Configure(*w))return false;
                    if(w->enabled) {
                        if(!self.window.Start())return false;
                        if(self.tooltip.Attach(self.window.Handle()))self.tooltip.Update(self.reading);
                    }
                    return true;
                } catch (...) {return false;}
            },
            [](void* ctx,abi::Str city) noexcept {
                auto& self=*static_cast<Impl*>(ctx);
                try {
                    if(!self.EnsureReceiver())return false;
                    self.target=self.receiver;
                    return self.worker.Start(city.Copy());
                } catch (...) {return false;}
            },
            [](void* ctx) noexcept {return static_cast<Impl*>(ctx)->window.PlacementFailed();},
            [](void* ctx,Window* w) noexcept {*w=static_cast<Impl*>(ctx)->window.PreferredBounds();},
            [](void* ctx,const abi::Settings* p) noexcept {
                auto& self=*static_cast<Impl*>(ctx);
                try {return self.store.Save(self.path,{p->window,p->city.Copy(),p->style});}
                catch (...) {return false;}
            },abi::To(prefs)};
    }
    bool SetSharedConsumer(bool active) {
        const auto io=Ports();
        const int result=lens_weather_session_shared(session.get(),&io,active);
        if(result==2&&notify)notify(State(),false);
        return result!=0;
    }
    bool Restore() {
        const auto io=Ports();
        return lens_weather_session_restore(session.get(),&io);
    }
    void Refresh(){
        if(!lens_weather_session_refresh(session.get(),window.Handle()!=nullptr))return;
        if(!worker.Running()&&!worker.Start(runtimeCity))return;
        worker.Refresh();Updated();
    }
    Reply Event(Source source,int command,const Window* bounds=nullptr,std::string_view city={}) {
        const auto io=Ports();
        const Input input{source,command,abi::Text(city),bool(materialSelection)};
        auto material=ui::PageCommand::Invalid;
        const auto reply=lens_weather_session_event(session.get(),&io,&input,bounds,&material);
        switch(reply) {
        case Reply::Saved:case Reply::Failed:{
            const bool saved=reply==Reply::Saved;
            if(saved&&window.Handle())window.Paint();
            const bool applied=source==Source::City&&saved;
            if(source!=Source::Page&&notify)notify(State(applied,applied),!saved);
            break;
        }
        case Reply::Material:if(const auto request=materialSelection)request(material,window.Handle());break;
        case Reply::Create:if(const auto another=create)another();break;
        case Reply::Settings:if(openSettings)openSettings();break;
        case Reply::Refresh:Refresh();break;
        case Reply::LocationSettings:
            ShellExecuteW(nullptr,L"open",L"ms-settings:privacy-location",nullptr,nullptr,SW_SHOWNORMAL);break;
        case Reply::Ignore:case Reply::State:break;
        }
        return reply;
    }
    std::optional<std::wstring> HandlePage(ui::PageCommand command){
        const auto reply=Event(Source::Page,static_cast<int>(command));
        if(reply==Reply::Ignore)return {};
        return State(reply==Reply::Saved||reply==Reply::Failed,reply==Reply::Saved);
    }
    WidgetWindowPorts WithMenu(WidgetWindowPorts ports){
        ports.menu=[this](HWND owner,POINT point,const widget::Preferences& appearance){
            return LumeWidgetMenu::ShowWeather(owner,point,prefs.style,appearance.frosted,appearance.locked,create?L"新建天气":nullptr,appearance.transparent,true,appearance.acrylic,prefs.city);
        };
        ports.command=[this](UINT command,const widget::Preferences&){
            if(const auto city=LumeWidgetMenu::WeatherLocationFromCommand(command))
                Event(Source::City,0,nullptr,*city);
            else if(command>=LumeWidgetMenu::WeatherStyleCommand)
                Event(Source::Style,static_cast<int>(command-LumeWidgetMenu::WeatherStyleCommand));
        };
        return ports;
    }
    void Native(WidgetAction action,const Window& bounds){
        Event(Source::Native,static_cast<int>(action),&bounds);
    }
    void Updated(){
        pending=false;if(!receiver)return;
        reading=worker.Latest();
        if(reading.snapshot&&reading.snapshot->cityId!=runtimeCity)reading.snapshot.reset();
        tooltip.Update(reading);window.Paint();if(Ready()&&notify)notify(State(),false);
    }
    void Shutdown(){if(lens_weather_session_stop(session.get()))StopRuntime();}
    HINSTANCE instance;HWND receiver=nullptr;
    std::string path;Notify notify;std::function<void()> openSettings;MaterialSelectionHandler materialSelection;
    std::function<void()> create;
    LocalSettingsFileStore localFiles;weather::PreferencesStore store;
    weather::LoadedPreferences loaded;weather::Preferences prefs;
    std::string runtimeCity;WeatherReading reading;
    std::unique_ptr<void,void(*)(void*)> session;
    std::atomic<HWND> target{nullptr};std::atomic<bool> pending{false};
    WeatherTooltip tooltip;NativeWidgetWindow window;WeatherWorker worker;
};
WeatherSession::WeatherSession(HINSTANCE instance,std::string path,Notify notify,std::function<void()> settings,
    settings::IFileStore* files,WeatherBackendFactory factory,weather::Clock clock):
    impl_(std::make_unique<Impl>(instance,std::move(path),std::move(notify),std::move(settings),files,std::move(factory),std::move(clock))){}
WeatherSession::~WeatherSession()=default;
bool WeatherSession::Restore(){return impl_->Restore();}
void WeatherSession::SetMaterialSelectionHandler(MaterialSelectionHandler handler){impl_->materialSelection=std::move(handler);}
void WeatherSession::SetCreateHandler(std::function<void()> handler){impl_->create=std::move(handler);}
void WeatherSession::SetGlassScope(uint32_t scope){impl_->window.SetGlassScope(scope);}
bool WeatherSession::SetSharedConsumer(bool active){return impl_->SetSharedConsumer(active);}
std::optional<std::wstring> WeatherSession::HandlePage(ui::PageCommand command){return impl_->HandlePage(command);}
std::wstring WeatherSession::State()const{return impl_->State();}
void WeatherSession::Shutdown(){impl_->Shutdown();}
bool WeatherSession::Running()const{return impl_->Running();}
HWND WeatherSession::Handle()const{return impl_->window.Handle();}
const weather::Preferences& WeatherSession::Snapshot()const{return impl_->prefs;}
WeatherReading WeatherSession::Reading()const{return impl_->reading;}
}
