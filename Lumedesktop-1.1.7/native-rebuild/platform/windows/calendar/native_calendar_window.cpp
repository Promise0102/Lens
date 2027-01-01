#include "platform/windows/calendar/native_calendar_window.h"
#include "platform/windows/material/acrylic_background.h"
#include "platform/windows/widget_ui/StdAfx.h"
#include "platform/windows/widget_ui/LumeWidgetMenu.h"
#include "platform/windows/widget_ui/LumeWidgetColorPicker.h"
#include "platform/windows/widget_ui/desktop_level.h"
#include <algorithm>
#include <utility>

namespace lume::platform::windows {
namespace {
using Window=NativeCalendarWindow;
struct List {
    CalendarRect area,list,grid;
    float minZoom,scroll,maximum,day,upcoming;
    std::array<float,42> cells;
    const CalendarAgendaRow* rows;
    std::size_t count;
};
struct Frame {std::uint32_t* data;std::size_t count;unsigned width,height;};
struct Glass {
    unsigned frosted,light,pressed,reduced;
    float contactX,contactY,corner;
    unsigned count;
    LumeMaterialPanel panels[3];
};
static_assert(sizeof(CalendarSurface)==24 && sizeof(List)==256 && sizeof(Frame)==24 && sizeof(Glass)==92);
struct Host {
    Window* context;
    HINSTANCE instance;
    CalendarSurface* fields;
    calendar::Preferences* prefs;
    calendar::CalendarModel* model;
    CalendarLayout* layout;
    CalendarNavigation* nav;

    bool (*attach)(HWND);
    void (*place)(HWND);
    void (*changing)(LPARAM);
    void (*select)(HWND);
    void (*forget)(HWND);
    bool (*visible)(HWND);
    bool (*deferRender)(HWND,bool);
    void (*wallpaper)();
    void (*refreshTime)(Window*);
    void (*today)(Window*,calendar::Date*);
    void (*read)(Window*);
    bool (*clock)(Window*);
    void (*cancelEdit)(Window*);
    void (*openTask)(Window*);
    void (*requested)(Window*);
    void (*item)(Window*,int);
    void (*list)(Window*,List*);
    HWND (*picker)(Window*);
    void (*hidePicker)(Window*,bool);
    void (*showPicker)(Window*,CalendarRect,bool);
    void (*tips)(Window*,int);
    void (*dispose)(Window*);
    bool (*initialize)(Window*);
    bool (*render)(Window*,const calendar::Preferences*,unsigned,bool,bool);
    void (*bitmap)(Window*,Frame*);
    const std::uint32_t* (*background)(Window*,float);
    bool (*ready)(Window*);
    void (*glass)(Window*,const Glass*);
    void (*changed)(Window*);
    void (*dispatch)(Window*,const calendar::Action*);
    void (*settings)(Window*);
    UINT (*menu)(HWND,POINT,int,bool,int);
    bool (*color)(HWND,calendar::Rgba*,COLORREF);
    UINT visibility;
};
static_assert(sizeof(Host)==328 && sizeof(calendar::Action)==24 && sizeof(calendar::Preferences)==400);
extern "C" {
const void* lens_desktop_calendar_new(const Host*);
void lens_desktop_calendar_free(const void*);
bool lens_desktop_calendar_start(const void*,bool);
void lens_desktop_calendar_stop(const void*);
bool lens_desktop_calendar_configure(const void*,const calendar::Preferences*,bool,bool);
bool lens_desktop_calendar_paint(const void*);
void lens_desktop_calendar_arm(const void*);
bool lens_desktop_calendar_bounds(const void*,bool,calendar::Profile*);
void lens_desktop_calendar_selected(const void*,int,int);
void lens_desktop_calendar_closed(const void*,bool);
}
UINT Menu(HWND owner,POINT cursor,int material,bool locked,int theme){
    Gdiplus::GdiplusStartupInput input;
    ULONG_PTR token=0;
    if(Gdiplus::GdiplusStartup(&token,&input,nullptr)!=Gdiplus::Ok)return 0;
    const auto id=LumeWidgetMenu::ShowActions(owner,cursor,false,false,false,false,
        material==1,true,locked,true,theme,material==2,L"新建日历",material==3,true,true,material==4);
    Gdiplus::GdiplusShutdown(token);
    return id;
}
bool Color(HWND owner,calendar::Rgba* current,COLORREF fallback){
    LumeWidgetColor c{static_cast<BYTE>(current->rgb>>16),static_cast<BYTE>(current->rgb>>8),static_cast<BYTE>(current->rgb),static_cast<BYTE>(current->alpha)};
    if(!LumeWidgetColorPicker::Show(owner,c,fallback))return false;
    *current={(c.red<<16)|(c.green<<8)|c.blue,c.alpha};
    return true;
}
static_assert(LumeWidgetMenu::CreateCommand==1460 && LumeWidgetMenu::AcrylicCommand==1461 && LumeWidgetMenu::CalendarSquareCommand==1470);
calendar::Date Today(){SYSTEMTIME t{};GetLocalTime(&t);return {t.wYear,t.wMonth,t.wDay};}
}
NativeCalendarWindow::NativeCalendarWindow(HINSTANCE instance,std::function<void(calendar::Action)> handler,
    std::function<void()> settings,std::function<calendar::Date()> todayProvider)
    :instance_(instance),handler_(std::move(handler)),onOpenSettings_(std::move(settings)),
     todayProvider_(todayProvider?std::move(todayProvider):Today),model_(todayProvider_()){CreateShell();}
NativeCalendarWindow::~NativeCalendarWindow(){*alive_=false;lens_desktop_calendar_free(shell_);}
bool NativeCalendarWindow::Configure(const calendar::Preferences& p,bool preserve,bool explicitBounds){
    return lens_desktop_calendar_configure(shell_,&p,preserve,explicitBounds);
}
bool NativeCalendarWindow::Start(bool preserve){return lens_desktop_calendar_start(shell_,preserve);}
void NativeCalendarWindow::Stop(){lens_desktop_calendar_stop(shell_);}
bool NativeCalendarWindow::Paint(){return lens_desktop_calendar_paint(shell_);}
void NativeCalendarWindow::ArmAgendaTimer(){lens_desktop_calendar_arm(shell_);}
calendar::Profile NativeCalendarWindow::CurrentBounds() const {
    calendar::Profile p;
    lens_desktop_calendar_bounds(shell_,false,&p);
    return p;
}
std::optional<calendar::Profile> NativeCalendarWindow::ConfirmedBounds() const {
    calendar::Profile p;
    if(lens_desktop_calendar_bounds(shell_,true,&p))return p;
    return {};
}
void NativeCalendarWindow::SetWeather(CalendarWeather weather){
    weather_=std::move(weather);
    if(window_&&preferences_.theme==calendar::Theme::Island)Paint();
}
void NativeCalendarWindow::CreateShell(){
    const Host host{
        this,instance_,this,&preferences_,&model_,&layout_,&view_,
        [](HWND w){return window_layer::Register(w,window_layer::Kind::Desktop);},
        [](HWND w){desktop_level::Place(w,true);},
        desktop_level::Changing,desktop_level::Select,
        [](HWND w){desktop_level::Forget(w);ForgetAcrylicWindow(w);},
        [](HWND w){return window_layer::ContentVisible(w);},
        [](HWND w,bool placement){
            return window_layer::RenderPaused(w)||
                (!placement&&(window_layer::ContentOccluded(w)||window_layer::Suppressed(w)));
        },
        InvalidateAcrylicWallpaper,
        [](Window* w){if(auto refresh=w->todoPort_.refreshTime)refresh();},
        [](Window* w,calendar::Date* out){const auto today=w->todayProvider_;*out=today();},
        [](Window* w){w->ReadTodos();},
        [](Window* w){return w->RefreshTodoClock();},
        [](Window* w){w->CancelTodoEditor();},
        [](Window* w){w->OpenTodo();},
        [](Window* w){w->OpenRequestedTodo();},
        [](Window* w,int item){w->AgendaAction(item);},
        [](Window* w,List* out){
            const auto& a=w->agenda_;
            *out={a.area,a.list,a.heading,a.minZoom,a.scroll,a.maxScroll,a.dayMaxScroll,a.upcomingMaxScroll,
                  a.cellMaxScroll,a.rows.data(),a.rows.size()};
        },
        [](Window* w){return w->picker_.Handle();},
        [](Window* w,bool restore){w->picker_.Close(restore);},
        [](Window* w,CalendarRect rect,bool opaque){
            const auto alive=w->alive_;
            w->picker_.SetOpaque(opaque);
            w->picker_.Open(w->instance_,w->window_,rect,w->dpi_,w->preferences_,w->model_.BrowseAnchor(),w->model_.Today(),
                [w,alive](int y,int m){if(*alive)lens_desktop_calendar_selected(w->shell_,y,m);},
                [w,alive](bool restore){if(*alive)lens_desktop_calendar_closed(w->shell_,restore);},
                w->material_.State()==WidgetMaterialState::Ready,w->glassScope_);
        },
        [](Window* w,int op){
            if(op==0)w->dayTooltip_.Stop();
            else if(op==1)w->dayTooltip_.Hide();
            else if(w->dayTooltip_.Attach(w->window_))w->dayTooltip_.Update(w->model_,w->layout_,w->dpi_,w->view_.pickerVisible);
        },
        [](Window* w){
            w->renderer_.reset();w->bitmap_={};w->view_={};w->acrylicCanvas_.reset();w->acrylicBackground_={};
            w->todos_.Update({});w->agenda_={};w->pendingTodoId_.clear();
        },
        [](Window* w){
            w->renderer_=std::make_unique<CalendarRenderer>();
            return w->renderer_->Initialize();
        },
        [](Window* w,const calendar::Preferences* prefs,unsigned edges,bool ready,bool picker){
            if(!w->renderer_)return false;
            w->view_.pickerVisible=picker;
            auto frame=w->view_;
            frame.alignedEdges=edges;frame.glassScope=w->glassScope_;frame.weather=w->weather_;
            frame.materialReady=ready;frame.todos=&w->todos_;frame.time=w->todoPort_.time;
            w->picker_.SetMaterialReady(ready);
            return w->renderer_->Render(*prefs,w->model_,w->dpi_,w->bitmap_,frame,&w->layout_,&w->agenda_);
        },
        [](Window* w,Frame* out){
            auto& b=w->bitmap_;*out={b.pixels.data(),b.pixels.size(),b.width,b.height};
        },
        [](Window* w,float radius)->const std::uint32_t*{
            if(radius<0.f){
                if(w->acrylicCanvas_)ForgetAcrylicWindow(w->window_);
                w->acrylicCanvas_.reset();w->acrylicBackground_={};return nullptr;
            }
            if(!w->acrylicCanvas_)w->acrylicCanvas_=std::make_unique<WidgetCanvas>();
            auto& canvas=*w->acrylicCanvas_;
            auto& b=w->acrylicBackground_;
            const auto& f=w->bitmap_;
            const auto dip=96.f/w->dpi_;
            const WidgetRect bounds{0,0,f.width*dip,f.height*dip};
            if(!canvas.Begin(bounds.width,bounds.height,w->dpi_))return nullptr;
            PaintAcrylic(canvas,w->window_,w->glassScope_,bounds,radius,nullptr,0,w->dpi_);
            if(!canvas.Finish(b)||b.width!=f.width||b.height!=f.height||b.pixels.size()!=f.pixels.size())return nullptr;
            return b.pixels.data();
        },
        [](Window* w){return w->material_.State()==WidgetMaterialState::Ready;},
        [](Window* w,const Glass* g){
            auto& runtime=w->material_;
            if(!g){if(runtime.State()!=WidgetMaterialState::Detached)runtime.Detach();return;}
            LumeMaterialParameters p{};p.size=sizeof(p);p.owner=w->window_;p.studioScope=w->glassScope_;p.opticalProfile=1;
            p.frosted=g->frosted;p.lightForeground=g->light;p.pressed=g->pressed;p.reducedMotion=g->reduced;
            p.contactX=g->contactX;p.contactY=g->contactY;p.cornerRadius=g->corner;p.panelCount=g->count;
            std::copy_n(g->panels,g->count,p.panels);
            if(runtime.State()==WidgetMaterialState::Detached)runtime.Attach(p);else runtime.Update(p);
        },
        [](Window* w){if(auto callback=w->onMaterialChanged_)callback();},
        [](Window* w,const calendar::Action* action){if(auto callback=w->handler_)callback(*action);},
        [](Window* w){if(auto callback=w->onOpenSettings_)callback();},
        Menu,Color,window_layer::ContentVisibilityMessage()
    };
    shell_=lens_desktop_calendar_new(&host);
}
} // namespace lume::platform::windows
