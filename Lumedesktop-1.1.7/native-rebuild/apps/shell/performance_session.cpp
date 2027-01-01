#include "apps/shell/performance_session.h"
#include "apps/shell/widget_panel.h"
#include "core/performance/performance_wire.h"
#include "platform/windows/performance/performance_view.h"
#include "platform/windows/widget_ui/LumeWidgetMenu.h"
#include "platform/windows/widget_ui/LumeWidgetColorPicker.h"
#include "platform/windows/widget_ui/resource.h"

namespace lume::shell {
using namespace platform::windows;
namespace {
constexpr widget::Limits Limits{400,190,kPerformanceMinimumSquare,152,720,720};
using widget_panel::Panel;
struct Timed { performance::wire::Sample sample; std::uint64_t millis; };
static_assert(sizeof(Timed)==64 && sizeof(PerformanceLook)==12);
static_assert(LumeWidgetMenu::PerformanceStyleCommand==1450 && kPerformanceStyles==3);
extern "C" {
bool lens_panel_busy(const Panel*);
PerformanceLook lens_panel_look(const Panel*);
bool lens_panel_sample(const Panel*,Timed*,bool*);
void lens_panel_color(const Panel*,unsigned,BYTE,widget_paint::Writer);
void lens_panel_visible(const Panel*,bool);
void lens_panel_menu(const Panel*,UINT);
void lens_panel_update(const Panel*);
}
}
struct PerformanceSession::Impl : widget_panel::Owner {
    NativeWidgetWindow window;
    Impl(HINSTANCE instance,std::string path,Notify callback,std::function<void()> settings,settings::IFileStore* files)
        :Owner(std::move(callback),std::move(settings)),window(instance,L"Lens 性能",Limits,Ports()){
        Bind(window,path,files);
    }
    ~Impl(){Release();}
    std::optional<performance::Snapshot> Sample(bool& failed)const{
        Timed timed{};
        if(!handle||!lens_panel_sample(handle,&timed,&failed))return {};
        using performance::wire::Value;
        const auto& s=timed.sample;
        return performance::Snapshot{Value(s.cpu),Value(s.memory),Value(s.gpu),Value(s.download),
            Value(s.upload),s.used,s.total,timed.millis};
    }
    WidgetWindowPorts Ports(){
        auto ports=Common();
        ports.draw=[this](WidgetCanvas& c,float w,float h){
            if(!handle)return;
            bool failed{};
            const auto sample=Sample(failed);
            DrawPerformance(c,w,h,sample,failed,1.f,lens_panel_look(handle));
        };
        ports.update=[this]{if(handle)lens_panel_update(handle);};
        ports.contentVisibilityChanged=[this](bool visible){if(handle)lens_panel_visible(handle,visible);};
        ports.glassScope=glass_scope::Performance;
        ports.menu=[this](HWND owner,POINT point,const widget::Preferences& p){
            return LumeWidgetMenu::ShowPerformance(owner,point,lens_panel_look(handle).style,p.frosted,
                p.locked,create?L"新建性能":nullptr,p.transparent,true,p.acrylic);
        };
        ports.command=[this](UINT cmd,const widget::Preferences&){if(handle)lens_panel_menu(handle,cmd);};
        return ports;
    }
    std::wstring EditColor(HWND owner){
        if(lens_panel_busy(handle)||!owner||!IsWindow(owner))return State();
        const auto look=lens_panel_look(handle);
        LumeWidgetColor color{static_cast<BYTE>((look.color>>16)&255),static_cast<BYTE>((look.color>>8)&255),
                              static_cast<BYTE>(look.color&255),static_cast<BYTE>(look.alpha)};
        if(!LumeWidgetColorPicker::Show(owner,color,RGB(255,255,255)))return State();
        std::wstring result;
        lens_panel_color(handle,(color.red<<16)|(color.green<<8)|color.blue,color.alpha,widget_paint::To(&result));
        return result;
    }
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
const widget::Preferences& PerformanceSession::Snapshot()const{return impl_->Snapshot();}
std::optional<performance::Snapshot> PerformanceSession::Sample()const{bool failed{};return impl_->Sample(failed);}
}
