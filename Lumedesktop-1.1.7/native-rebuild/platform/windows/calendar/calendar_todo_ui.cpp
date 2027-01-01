#include "platform/windows/calendar/calendar_editor_draw.h"
#include "platform/windows/calendar/calendar_todo_ui.h"
#include "platform/windows/widget_ui/window_layer_policy.h"
#include "platform/windows/text_util.h"
#include "platform/windows/widget_ui/ui_font.h"
#include "platform/windows/widget_ui/direct_write_edit.h"
#include "platform/windows/calendar/calendar_css_shadow.h"
#include "platform/windows/rounded_window_surface.h"
#include "platform/windows/material/widget_material_runtime.h"
#include <objidl.h>
#include <gdiplus.h>
#include <dwmapi.h>
#include <algorithm>
#include <cmath>
#include <cstdint>
namespace lume::platform::windows::todo_ui {
static_assert(LumeMaterialStatusChangedMessage==WM_APP+0x5a0);
static_assert(KeyMessage==WM_APP+530 && FocusMessage==WM_APP+531 && MouseMessage==WM_APP+540 && SurfaceChangedMessage==WM_APP+541);
NativeSurface BorrowSurface(Surface& surface) {
    return {&surface,surface.font,direct_write_edit::Attach,
        [](void* s,HWND w,bool opaque,float radius,bool popover) {
            if(opaque)static_cast<Surface*>(s)->AttachOpaque(w,radius);
            else static_cast<Surface*>(s)->Attach(w,popover);
        },
        [](void* s,HWND focus){static_cast<Surface*>(s)->Show(focus);},
        [](void* s){static_cast<Surface*>(s)->Refresh();},
        [](void* s,HDC dc,RECT r){static_cast<Surface*>(s)->Background(dc,r);},
        [](void* s,HDC dc,HWND control){return static_cast<Surface*>(s)->Color(dc,control);},
        [](void* s,const DRAWITEMSTRUCT* item,bool selected,COLORREF color,int appearance,bool today,bool muted,int size){
            static_cast<Surface*>(s)->Button(*item,selected,color,static_cast<Surface::Appearance>(appearance),today,muted,size);
        },
        [](HWND w,HWND owner){window_layer::Register(w,window_layer::Kind::Popup,owner);},
        [](HWND w,float radius){ConfigureRoundedWindow(w,radius);},
        surface.foreground};
}
static_assert(sizeof(NativeSurface)==96 && sizeof(NativePanel)==136);
NativePanel BorrowPanel(Surface& surface,MakeSurface make) {
    return {BorrowSurface(surface),make,
        [](Surface* s){delete s;},
        [](HWND w,HWND owner){window_layer::Register(w,window_layer::Kind::Editor,owner);},
        [](Surface* s,HDC dc,RECT r){s->Clear(dc,r);},
        [](Surface* s){return s->Capturing();}
    };
}
struct LayerConfig {
    void* context;
    void (*metrics)(void*,unsigned*,COLORREF*);
    bool (*attach)(void*,HWND,HWND,bool,bool);
    void (*detach)(void*);
    int (*status)(void*);
    void (*registerPopup)(HWND,HWND);
    void (*roundWindow)(HWND,float);
    void (*clearMargins)(HWND);
    decltype(&lens_calendar_composite) composite;
    decltype(&lens_calendar_shadow) shadow;
    float radius;
    bool opaque,popover;
};
static_assert(sizeof(LayerConfig)==88);
extern "C" {
bool lens_todo_composing(HWND);
HWND lens_todo_add(HWND,HWND,HFONT,const wchar_t*,const wchar_t*,int,DWORD,bool (*)(HWND));
bool lens_todo_number(HWND,int,int,int*);
void lens_todo_focus(const HWND*,std::size_t,HWND,bool);
float lens_todo_paint(const calendar_draw::Painter*,const calendar_draw::Command*);
void lens_todo_rounded(HDC,RECT,float,COLORREF,COLORREF,BYTE,BYTE);
LRESULT lens_todo_color(HDC,HWND,COLORREF,HBRUSH,bool,COLORREF);
const void* lens_todo_layer_new(const LayerConfig*,HWND);
void lens_todo_layer_attach(const void*);
void lens_todo_layer_free(const void*);
void lens_todo_layer_request(const void*);
void lens_todo_layer_show(const void*,HWND);
int lens_todo_layer_matte(const void*);
}
namespace {
COLORREF Rgb(int rgb){return RGB((rgb>>16)&255,(rgb>>8)&255,rgb&255);}
}
// The Rust layer holds the HWND presentation state. Its callbacks borrow the
// material lease and native window policies only while this adapter is alive.
struct Surface::MaterialLayer {
    Surface& surface;
    WidgetMaterialRuntime runtime;
    const void* layer=nullptr;
    explicit MaterialLayer(Surface& value):surface(value){}
    ~MaterialLayer(){lens_todo_layer_free(layer);}
    static bool AttachRuntime(void* raw,HWND window,HWND anchor,bool light,bool reduced) {
        auto& self=*static_cast<MaterialLayer*>(raw);
        LumeMaterialParameters p{};p.size=sizeof(p);p.owner=window;p.sceneAnchor=anchor;
        p.frosted=self.surface.preferences_.MaterialChoice()!=calendar::Material::LiquidGlass;
        p.opticalProfile=1;p.cornerRadius=8.f;p.studioScope=glass_scope::Calendar;
        p.lightForeground=light;p.reducedMotion=reduced;
        return self.runtime.Attach(p);
    }
    void Attach(HWND window) {
        const LayerConfig config{this,
            [](void* raw,unsigned* dpi,COLORREF* foreground){
                auto& s=static_cast<MaterialLayer*>(raw)->surface;
                *dpi=s.dpi;*foreground=s.foreground;
            },
            AttachRuntime,
            [](void* raw){static_cast<MaterialLayer*>(raw)->runtime.Detach();},
            [](void* raw){
                auto& source=static_cast<MaterialLayer*>(raw)->runtime;
                return source.State()==WidgetMaterialState::Ready?1:(source.Status().failed?-1:0);
            },
            [](HWND shadow,HWND owner){window_layer::Register(shadow,window_layer::Kind::Popup,owner);},
            [](HWND w,float radius){ConfigureRoundedWindow(w,radius);},
            [](HWND w){const MARGINS margins{};DwmExtendFrameIntoClientArea(w,&margins);},
            lens_calendar_composite,lens_calendar_shadow,surface.opaqueRadius_,surface.opaque_,surface.popoverShadow_};
        layer=lens_todo_layer_new(&config,window);
        lens_todo_layer_attach(layer);
    }
};
int Px(float x,unsigned dpi) noexcept{return static_cast<int>(std::lround(x*static_cast<float>(dpi)/96.f));}
std::wstring Wide(const std::string &x) { return lume::text::Wide(x); }
std::string Utf8(const std::wstring &x) { return lume::text::Utf8(x); }
std::wstring Text(HWND w) {
    const int n=GetWindowTextLengthW(w);
    std::wstring text(static_cast<std::size_t>(n)+1,0);
    GetWindowTextW(w,text.data(),n+1);
    text.resize(static_cast<std::size_t>(n));
    return text;
}
bool Number(HWND w,int minimum,int maximum,int &out){return lens_todo_number(w,minimum,maximum,&out);}
bool Composing(HWND w){return lens_todo_composing(w);}
void Move(HWND w,CalendarRect r,unsigned dpi){MoveWindow(w,Px(r.x,dpi),Px(r.y,dpi),Px(r.width,dpi),Px(r.height,dpi),TRUE);}
void Fence(const std::vector<HWND>& items,HWND current,bool backwards){
    lens_todo_focus(items.data(),items.size(),current,backwards);
}
Surface::Surface(unsigned d,const calendar::Preferences &p):dpi(d),foreground(Rgb(p.TextColor().rgb)),accent(Rgb(p.HighlightColor().rgb)),preferences_(p){
    Gdiplus::GdiplusStartupInput input;Gdiplus::GdiplusStartup(&graphicsToken_,&input,nullptr);
    // The native EDIT keeps input semantics and font metrics. Its visible text
    // is painted by the DirectWrite adapter, including the glass matte passes.
    font=CreateFontW(-Px(13,d),0,0,0,FW_NORMAL,FALSE,FALSE,FALSE,DEFAULT_CHARSET,OUT_DEFAULT_PRECIS,CLIP_DEFAULT_PRECIS,ANTIALIASED_QUALITY,DEFAULT_PITCH,ui_font::Family(L"日程"));
    background=CreateSolidBrush(RGB(31,33,38));editBackground=CreateSolidBrush(RGB(28,30,34));
}
Surface::~Surface(){material_.reset();if(font)DeleteObject(font);if(background)DeleteObject(background);if(editBackground)DeleteObject(editBackground);if(graphicsToken_)Gdiplus::GdiplusShutdown(graphicsToken_);}
void Surface::Attach(HWND window,bool popoverShadow){popoverShadow_=popoverShadow;material_=std::make_unique<MaterialLayer>(*this);material_->Attach(window);}
void Surface::AttachOpaque(HWND window,float radius){opaque_=true;opaqueRadius_=std::max(0.f,radius);material_=std::make_unique<MaterialLayer>(*this);material_->Attach(window);}
void Surface::Show(HWND initialFocus){if(material_)lens_todo_layer_show(material_->layer,initialFocus);}
void Surface::Refresh(){if(material_)lens_todo_layer_request(material_->layer);}
int Surface::Matte() const {return material_?lens_todo_layer_matte(material_->layer):-1;}
bool Surface::Capturing() const {return Matte()>=0;}
void Surface::Clear(HDC dc,RECT rect) const {
    const auto matte=Matte();
    FillRect(dc,&rect,matte>=0&&!opaque_?static_cast<HBRUSH>(GetStockObject(matte?WHITE_BRUSH:BLACK_BRUSH)):background);
}
HWND Surface::Add(HWND parent,HWND target,const wchar_t *kind,const wchar_t *text,int id,DWORD style){
    return lens_todo_add(parent,target,font,kind,text,id,style,direct_write_edit::Attach);
}
void Surface::Background(HDC dc,RECT r) const {
    if(Capturing()){Clear(dc,r);lens_todo_rounded(dc,r,16.f*dpi/96.f,CLR_INVALID,RGB(255,255,255),255,61);return;}
    RoundedWindowPaint buffer(dc,r.right,r.bottom);
    FillRect(buffer.Dc(),&r,background);
    lens_todo_rounded(buffer.Dc(),r,16.f*dpi/96.f,CLR_INVALID,RGB(75,78,84),255,255);
    buffer.Present(8.f*dpi/96.f);
}
void Surface::Label(HDC dc,const std::wstring& text,CalendarRect r,unsigned align,int size) const {
    calendar_draw::Painter painter{dc,dpi};
    const auto value=Utf8(text);
    const calendar_draw::Command label{5,r,{calendar_draw::Rgb(foreground),1.f},static_cast<float>(size),0,
        size>=18?FW_SEMIBOLD:FW_NORMAL,align==DT_CENTER?1:align==DT_RIGHT?4:0,calendar_draw::Span(value)};
    calendar_draw::Painter::Send(&painter,&label);
}
void Surface::Button(const DRAWITEMSTRUCT &item,bool selected,COLORREF swatch,Appearance appearance,
                     bool today,bool muted,int fontSize) const{
    Clear(item.hDC,item.rcItem);
    calendar_draw::Painter painter{item.hDC,dpi};
    const auto canvas=painter.Target();
    const auto title=Utf8(Text(item.hwndItem));
    const auto scale=96.f/dpi;
    const calendar_draw::Button button{calendar_draw::Span(title),(item.rcItem.right-item.rcItem.left)*scale,
        (item.rcItem.bottom-item.rcItem.top)*scale,item.itemState,static_cast<int>(item.CtlID)};
    calendar_draw::lens_calendar_button(&canvas,&button,static_cast<int>(appearance),calendar_draw::Rgb(foreground),
        calendar_draw::Rgb(accent),calendar_draw::Rgb(swatch),selected,today,muted,fontSize);
}
LRESULT Surface::Color(HDC dc,HWND control) const{
    const auto matte=Matte();
    return lens_todo_color(dc,control,foreground,editBackground,matte>=0&&!opaque_,static_cast<COLORREF>(matte));
}
}

namespace lume::platform::windows::calendar_draw {
float Painter::Send(void* raw,const Command* cmd) {
    return todo_ui::lens_todo_paint(static_cast<Painter*>(raw),cmd);
}
}
