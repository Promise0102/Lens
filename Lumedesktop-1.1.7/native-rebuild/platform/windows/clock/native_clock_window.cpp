#include "platform/windows/clock/native_clock_window.h"
#include "platform/windows/material/acrylic_background.h"
#include "platform/windows/widget_ui/widget_corner.h"
#include "platform/windows/widget_ui/LumeWidgetMenu.h"
#include "platform/windows/widget_ui/LumeWidgetColorPicker.h"
#include "platform/windows/widget_ui/LumeWidgetPositionEditor.h"
#include "platform/windows/widget_ui/desktop_level.h"
#include "platform/windows/widget_ui/resource.h"
#include <utility>

namespace lume::platform::windows {
namespace {
struct Adapter {
    std::function<void(clock::Action)> handler;
    WidgetMaterialRuntime material;
};
struct Host {
    Adapter* data;
    HINSTANCE instance;
    unsigned layerMessage,visibilityMessage,cornerMessage;
    bool hasHandler;
    void (*dispose)(Adapter*);
    void (*clear)(Adapter*);
    void (*action)(Adapter*,const clock::Action*);
    bool (*registerLayer)(HWND);
    void (*place)(HWND,bool);
    bool (*deferRender)(HWND,bool);
    bool (*visible)(HWND);
    void (*changing)(LPARAM);
    void (*select)(HWND);
    void (*forget)(HWND);
    void (*hide)(HWND);
    void (*clearAcrylic)(HWND);
    void (*wallpaper)();
    float (*radius)(unsigned);
    void (*acrylic)(RustWidgetCanvas*,HWND,unsigned,WidgetRect,float,const POINT*,unsigned);
    bool (*attached)(Adapter*);
    void (*detach)(Adapter*);
    void (*material)(Adapter*,HWND,bool,unsigned,float,bool,bool);
    UINT (*menu)(HWND,POINT,const clock::Appearance*,clock::Style,int);
    bool (*position)(HWND,int*,int*);
    bool (*color)(HWND,LumeWidgetColor*);
};
static_assert(sizeof(clock::Appearance)==40&&sizeof(clock::Action)==24&&sizeof(LumeWidgetColor)==4);
static_assert(sizeof(Host)==200&&offsetof(Host,dispose)==32);
static_assert(IDM_LUME_WIDGET_COLOR==4108&&IDM_LUME_WIDGET_POSITION==4111&&
    IDM_LUME_WIDGET_CENTER==4110&&IDM_LUME_WIDGET_CENTER_HORIZONTAL==4112);
static_assert(LumeMaterialStatusChangedMessage==WM_APP+0x5a0&&LumeAcrylicChangedMessage==WM_APP+0x6b2);
extern "C" {
const void* lens_clock_host_new(const Host*,const clock::Appearance*);
void lens_clock_host_free(const void*);
bool lens_clock_host_configure(const void*,clock::Style,const clock::Appearance*);
bool lens_clock_host_start(const void*);
void lens_clock_host_stop(const void*);
void lens_clock_host_suspend(const void*);
void lens_clock_host_resume(const void*);
void lens_clock_host_dispose(const void*);
void lens_clock_host_scope(const void*,unsigned);
void lens_clock_host_center(const void*,bool);
HWND lens_clock_host_hwnd(const void*);
bool lens_clock_host_running(const void*);
}
}
NativeClockWindow::NativeClockWindow(HINSTANCE instance,std::function<void(clock::Action)> handler) {
    Host h{};
    auto data=std::make_unique<Adapter>();
    data->handler=std::move(handler);
    h.data=data.get();h.instance=instance;h.hasHandler=bool(data->handler);
    h.layerMessage=desktop_level::Message();h.visibilityMessage=window_layer::ContentVisibilityMessage();
    h.cornerMessage=widget_corner::Message();
    h.dispose=[](Adapter* a){delete a;};
    h.clear=[](Adapter* a){a->handler={};};
    h.action=[](Adapter* a,const clock::Action* value){
        // An accepted action may dispose the last C++ owner synchronously.
        if(auto callback=a->handler)callback(*value);
    };
    h.registerLayer=[](HWND w){return window_layer::Register(w,window_layer::Kind::Desktop);};
    h.place=[](HWND w,bool show){desktop_level::Place(w,show);};
    h.deferRender=[](HWND w,bool placement){
        return window_layer::RenderPaused(w)||
            (!placement&&(window_layer::ContentOccluded(w)||window_layer::Suppressed(w)));
    };
    h.visible=window_layer::ContentVisible;h.changing=desktop_level::Changing;
    h.select=desktop_level::Select;h.forget=desktop_level::Forget;h.hide=window_layer::WantHidden;
    h.clearAcrylic=ForgetAcrylicWindow;h.wallpaper=InvalidateAcrylicWallpaper;
    h.radius=[](unsigned scope){return widget_corner::Resolve(scope,-1);};
    h.acrylic=[](RustWidgetCanvas* c,HWND w,unsigned scope,WidgetRect rect,float radius,const POINT* origin,unsigned dpi){
        WidgetCanvasView view(c);PaintAcrylic(view.canvas,w,scope,rect,radius,origin,0,dpi);
    };
    h.attached=[](Adapter* a){return a->material.State()!=WidgetMaterialState::Detached;};
    h.detach=[](Adapter* a){a->material.Detach();};
    h.material=[](Adapter* a,HWND owner,bool frosted,unsigned scope,float radius,bool reduced,bool attached){
        LumeMaterialParameters p{};p.size=sizeof(p);p.owner=owner;
        p.frosted=frosted;p.opticalProfile=frosted?1u:6u;
        p.lightForeground=1;p.studioScope=scope;p.cornerRadius=radius;p.reducedMotion=reduced;
        p.contactX=-.62f;p.contactY=-.85f;
        if(attached)a->material.Update(p);else a->material.Attach(p);
    };
    h.menu=[](HWND w,POINT at,const clock::Appearance* look,clock::Style style,int percent){
        return LumeWidgetMenu::Show(w,at,look->x,look->y,percent,look->locked,static_cast<int>(style),look->material,true);
    };
    h.position=[](HWND w,int* x,int* y){return LumeWidgetPositionEditor::Show(w,*x,*y);};
    h.color=[](HWND w,LumeWidgetColor* color){return LumeWidgetColorPicker::Show(w,*color);};
    const clock::Appearance defaults;
    controller_=lens_clock_host_new(&h,&defaults);
    data.release();
}
NativeClockWindow::~NativeClockWindow(){lens_clock_host_free(controller_);}
bool NativeClockWindow::Configure(clock::Style style,const clock::Appearance& appearance){
    return lens_clock_host_configure(controller_,style,&appearance);
}
bool NativeClockWindow::Start(){return lens_clock_host_start(controller_);}
void NativeClockWindow::Stop(){lens_clock_host_stop(controller_);}
void NativeClockWindow::Suspend(){lens_clock_host_suspend(controller_);}
void NativeClockWindow::Resume(){lens_clock_host_resume(controller_);}
void NativeClockWindow::Dispose(){lens_clock_host_dispose(controller_);}
HWND NativeClockWindow::Handle() const{return lens_clock_host_hwnd(controller_);}
bool NativeClockWindow::IsRunning() const{return lens_clock_host_running(controller_);}
void NativeClockWindow::SetGlassScope(std::uint32_t scope){lens_clock_host_scope(controller_,scope);}
void NativeClockWindow::Center(){lens_clock_host_center(controller_,false);}
void NativeClockWindow::CenterHorizontally(){lens_clock_host_center(controller_,true);}
} // namespace lume::platform::windows
