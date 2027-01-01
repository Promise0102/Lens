#include "platform/windows/widget_ui/native_widget_window.h"
#include "platform/windows/material/acrylic_background.h"
#include "platform/windows/widget_ui/LumeWidgetMenu.h"
#include "platform/windows/widget_ui/desktop_level.h"
#include "platform/windows/widget_ui/widget_corner.h"
#include <algorithm>
#include <utility>

namespace lume::platform::windows {
namespace {
using Preferences=widget::Preferences;
struct Adapter {
    std::wstring title;
    WidgetWindowPorts ports;
    WidgetMaterialRuntime material;
};
struct Glass {
    unsigned scope,frosted,optical,pressed,reduced;
    float x,y,radius;
    unsigned inset;
    float opacity;
    unsigned overrideLens;
    WidgetRect lens;
};
struct Host {
    Adapter* data;
    HINSTANCE instance;
    const wchar_t* title;
    widget::Limits limits;
    unsigned scope,layerMessage,visibilityMessage,cornerMessage;
    bool bottom,shelf,files,close,glass,hover,split,customMenu;
    void (*dispose)(Adapter*);
    bool (*registerLayer)(HWND,HWND);
    void (*place)(HWND,bool);
    bool (*placing)(HWND);
    bool (*suppressed)(HWND);
    bool (*visible)(HWND);
    bool (*renderPaused)(HWND);
    void (*changing)(LPARAM);
    void (*select)(HWND);
    void (*forget)(HWND);
    void (*clearAcrylic)(HWND);
    void (*wallpaper)();
    bool (*monitor)(Adapter*,HMONITOR,MONITORINFO*);
    void (*action)(Adapter*,WidgetAction,const Preferences*);
    void (*update)(Adapter*);
    void (*changed)(Adapter*);
    void (*visibility)(Adapter*,bool);
    bool (*event)(Adapter*,HWND,UINT,WPARAM,LPARAM,LRESULT*);
    bool (*interactive)(Adapter*,float,float);
    unsigned (*menu)(Adapter*,HWND,POINT,const Preferences*);
    void (*command)(Adapter*,UINT,const Preferences*);
    float (*radius)(Adapter*,UINT,float,float);
    UINT (*inset)(Adapter*,float,float);
    bool (*reveal)(Adapter*,float,float,WidgetRect*);
    void (*acrylic)(RustWidgetCanvas*,HWND,UINT,WidgetRect,float);
    void (*draw)(Adapter*,RustWidgetCanvas*,float,float);
    void (*hitMask)(Adapter*,float,float,void*,void(*)(void*,WidgetRect));
    void (*material)(Adapter*,HWND,const Glass*,float,float);
    WidgetMaterialState (*state)(Adapter*);
};
static_assert(sizeof(Glass)==60&&sizeof(Host)==312&&offsetof(Host,dispose)==80);
static_assert(sizeof(Preferences)==32&&sizeof(widget::Limits)==28);
static_assert(LumeWidgetMenu::CreateCommand==1460&&LumeWidgetMenu::AcrylicCommand==1461);
static_assert(LumeMaterialStatusChangedMessage==WM_APP+0x5a0&&LumeAcrylicChangedMessage==WM_APP+0x6b2);
static_assert(NativeWidgetWindow::UpdateMessage==WM_APP+0x620);

extern "C" {
const void* lens_widget_host_new(const Host*);
void lens_widget_host_free(const void*);
bool lens_widget_host_start(const void*);
bool lens_widget_host_configure(const void*,const Preferences*);
void lens_widget_host_stop(const void*);
bool lens_widget_host_paint(const void*);
void lens_widget_host_scope(const void*,unsigned);
bool lens_widget_host_visible(const void*);
bool lens_widget_host_failed(const void*);
HWND lens_widget_host_hwnd(const void*);
WidgetMaterialState lens_widget_host_material(const void*);
Preferences lens_widget_host_bounds(const void*,bool);
bool lens_widget_host_placement(const void*,const Preferences*,RECT*);
}

void Apply(Adapter* a,HWND owner,const Glass* g,float width,float height) {
    auto& material=a->material;
    if(!g){material.Detach();return;}
    LumeMaterialParameters p{};p.size=sizeof(p);p.owner=owner;
    p.frosted=g->frosted;p.opticalProfile=g->optical;p.lightForeground=1;
    p.opacityEnabled=1;p.opacity=g->opacity;p.pressed=g->pressed;p.reducedMotion=g->reduced;
    p.contactX=g->x;p.contactY=g->y;p.studioScope=g->scope;p.cornerRadius=g->radius;
    p.bottomInset=g->inset;p.lensOverride=g->overrideLens;
    p.lensX=g->lens.x;p.lensY=g->lens.y;p.lensWidth=g->lens.width;p.lensHeight=g->lens.height;
    if(a->ports.panels){
        const auto panels=a->ports.panels(width,height);
        p.panelCount=static_cast<UINT>(std::min<std::size_t>(panels.size(),std::size(p.panels)));
        std::copy_n(panels.begin(),p.panelCount,p.panels);
        if(!IsWindow(owner))return;
    }
    if(material.State()==WidgetMaterialState::Detached)material.Attach(p);
    else material.Update(p);
}
UINT ShowMenu(Adapter* a,HWND owner,POINT at,const Preferences* prefs){
    const auto& ports=a->ports;
    if(ports.menu)return ports.menu(owner,at,*prefs);
    return LumeWidgetMenu::ShowActions(owner,at,ports.canRefresh,false,false,false,prefs->frosted,
        ports.glass,prefs->locked,false,0,false,ports.createLabel.empty()?nullptr:ports.createLabel.c_str(),
        prefs->transparent,ports.supportsNoMaterial,ports.glass,prefs->acrylic);
}
Host Bind(Adapter* adapter,HINSTANCE instance,widget::Limits limits){
    const auto& p=adapter->ports;
    Host h{};
    h.data=adapter;h.instance=instance;h.title=adapter->title.c_str();
    h.limits=limits;h.scope=p.glassScope;
    h.layerMessage=desktop_level::Message();h.visibilityMessage=window_layer::ContentVisibilityMessage();
    h.cornerMessage=widget_corner::Message();
    h.bottom=p.bottom;h.shelf=p.shelf;h.files=p.canDropFiles;h.close=p.showCloseButton;
    h.glass=p.glass;h.hover=p.hoverPane;h.split=bool(p.hitShape);h.customMenu=bool(p.menu);
    h.dispose=[](Adapter* a){delete a;};
    h.registerLayer=[](HWND w,HWND owner){return window_layer::Register(w,window_layer::Kind::Desktop,owner);};
    h.place=[](HWND w,bool show){desktop_level::Place(w,show);};
    h.placing=[](HWND w){return desktop_level::placingWindow==w;};
    h.suppressed=[](HWND w){return window_layer::Suppressed(w);};
    h.visible=[](HWND w){return window_layer::ContentVisible(w);};
    h.renderPaused=[](HWND w){return window_layer::RenderPaused(w);};
    h.changing=desktop_level::Changing;h.select=desktop_level::Select;h.forget=desktop_level::Forget;
    h.clearAcrylic=ForgetAcrylicWindow;h.wallpaper=InvalidateAcrylicWallpaper;
    if(p.monitorInfo)h.monitor=[](Adapter* a,HMONITOR m,MONITORINFO* info){return a->ports.monitorInfo(m,*info);};
    if(p.action)h.action=[](Adapter* a,WidgetAction what,const Preferences* prefs){a->ports.action(what,*prefs);};
    if(p.update)h.update=[](Adapter* a){a->ports.update();};
    if(p.materialChanged)h.changed=[](Adapter* a){a->ports.materialChanged();};
    if(p.contentVisibilityChanged)h.visibility=[](Adapter* a,bool value){a->ports.contentVisibilityChanged(value);};
    if(p.event)h.event=[](Adapter* a,HWND w,UINT msg,WPARAM wp,LPARAM lp,LRESULT* out){
        const auto result=a->ports.event(w,msg,wp,lp);
        if(result)*out=*result;
        return result.has_value();
    };
    if(p.interactiveAt)h.interactive=[](Adapter* a,float x,float y){return a->ports.interactiveAt(x,y);};
    h.menu=ShowMenu;
    if(p.command)h.command=[](Adapter* a,UINT id,const Preferences* prefs){a->ports.command(id,*prefs);};
    h.radius=[](Adapter* a,UINT scope,float w,float height){
        return a->ports.cornerRadius?a->ports.cornerRadius(w,height):widget_corner::PanelRadius(scope,w,height);
    };
    if(p.materialBottomInset)h.inset=[](Adapter* a,float w,float height){return a->ports.materialBottomInset(w,height);};
    if(p.revealBounds)h.reveal=[](Adapter* a,float w,float height,WidgetRect* out){
        const auto rect=a->ports.revealBounds(w,height);
        if(rect)*out=*rect;
        return rect.has_value();
    };
    h.acrylic=[](RustWidgetCanvas* c,HWND w,UINT scope,WidgetRect rect,float radius){
        WidgetCanvasView view(c);PaintAcrylic(view.canvas,w,scope,rect,radius);
    };
    if(p.draw)h.draw=[](Adapter* a,RustWidgetCanvas* c,float w,float height){
        WidgetCanvasView view(c);a->ports.draw(view.canvas,w,height);
    };
    if(p.hitShape)h.hitMask=[](Adapter* a,float w,float height,void* ctx,void (*append)(void*,WidgetRect)){
        for(const auto& r:a->ports.hitShape(w,height))append(ctx,r);
    };
    h.material=Apply;
    h.state=[](Adapter* a){return a->material.State();};
    return h;
}
}

NativeWidgetWindow::NativeWidgetWindow(HINSTANCE instance,std::wstring title,widget::Limits limits,WidgetWindowPorts ports){
    auto adapter=std::make_unique<Adapter>();
    adapter->title=std::move(title);adapter->ports=std::move(ports);
    const auto h=Bind(adapter.get(),instance,limits);
    state_=lens_widget_host_new(&h);
    adapter.release();
}
NativeWidgetWindow::~NativeWidgetWindow(){lens_widget_host_free(state_);}
bool NativeWidgetWindow::Configure(const widget::Preferences& p){return lens_widget_host_configure(state_,&p);}
bool NativeWidgetWindow::Start(){return lens_widget_host_start(state_);}
void NativeWidgetWindow::Stop(){lens_widget_host_stop(state_);}
bool NativeWidgetWindow::Paint(){return lens_widget_host_paint(state_);}
bool NativeWidgetWindow::ContentVisible()const{return lens_widget_host_visible(state_);}
void NativeWidgetWindow::SetGlassScope(uint32_t scope){lens_widget_host_scope(state_,scope);}
bool NativeWidgetWindow::PlacementFailed()const{return lens_widget_host_failed(state_);}
HWND NativeWidgetWindow::Handle()const{return lens_widget_host_hwnd(state_);}
widget::Preferences NativeWidgetWindow::Bounds()const{return lens_widget_host_bounds(state_,false);}
std::optional<RECT> NativeWidgetWindow::PlacementFor(const widget::Preferences& p)const{
    RECT r{};if(!lens_widget_host_placement(state_,&p,&r))return std::nullopt;
    return r;
}
widget::Preferences NativeWidgetWindow::PreferredBounds()const{return lens_widget_host_bounds(state_,true);}
WidgetMaterialState NativeWidgetWindow::MaterialState()const{return lens_widget_host_material(state_);}
}
