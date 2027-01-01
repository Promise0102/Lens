#include "platform/windows/calendar/calendar_draw.h"
#include "platform/windows/calendar/calendar_month_picker.h"
#include "platform/windows/material/acrylic_background.h"
#include "platform/windows/widget_ui/window_layer_policy.h"
#include <utility>
namespace lume::platform::windows {
namespace {
struct Host {
    std::function<void(int,int)> select;
    std::function<void(bool)> closed;
    std::uint32_t scope;
    std::unique_ptr<WidgetCanvas> canvas;
    WidgetBitmap bitmap;
};
struct Config {
    Host* host;
    void (*free)(Host*);
    void (*closed)(Host*,bool);
    void (*select)(Host*,int,int);
    void (*popup)(HWND,HWND);
    void (*forget)(HWND);
    const std::uint32_t* (*background)(Host*,HWND,unsigned,unsigned,unsigned);
    HINSTANCE instance;
    HWND owner;
    calendar_draw::Palette palette;
    calendar::Date selected,today;
    float x,y;
    unsigned dpi;
    bool opaque;
};
static_assert(sizeof(Config)==152);
const std::uint32_t* Backdrop(Host* host,HWND w,unsigned width,unsigned height,unsigned dpi){
    if(!host->canvas)host->canvas=std::make_unique<WidgetCanvas>();
    auto& bitmap=host->bitmap;
    const auto dip=96.f/dpi;
    const WidgetRect bounds{0,0,width*dip,height*dip};
    if(!host->canvas->Begin(bounds.width,bounds.height,dpi))return nullptr;
    PaintAcrylic(*host->canvas,w,host->scope,bounds,8.f,nullptr,0,dpi);
    if(!host->canvas->Finish(bitmap)||bitmap.width!=width||bitmap.height!=height||
       bitmap.pixels.size()!=static_cast<std::size_t>(width)*height)return nullptr;
    return bitmap.pixels.data();
}
extern "C" {
const void* lens_month_new(const Config*);
bool lens_month_open(const void*);
void lens_month_free(const void*);
void lens_month_close(const void*,bool);
void lens_month_material(const void*,bool);
HWND lens_month_window(const void*,int*,int*,bool*);
}
}
CalendarMonthPicker::~CalendarMonthPicker(){lens_month_free(picker_);}
bool CalendarMonthPicker::Open(HINSTANCE instance,HWND owner,CalendarRect screen,unsigned dpi,const calendar::Preferences& p,
    calendar::Date selected,calendar::Date today,std::function<void(int,int)> select,std::function<void(bool)> closed,bool ready,uint32_t scope){
    Close();
    lens_month_free(std::exchange(picker_,nullptr));
    const Config cfg{
        new Host{std::move(select),std::move(closed),scope,{},{}},
        [](Host* h){delete h;},
        [](Host* h,bool restore){try{if(h->closed)h->closed(restore);}catch(...){}},
        [](Host* h,int year,int month){try{if(h->select)h->select(year,month);}catch(...){}},
        [](HWND w,HWND parent){window_layer::Register(w,window_layer::Kind::Popup,parent);},
        ForgetAcrylicWindow,Backdrop,instance,owner,
        {screen.width,screen.height,p.MaterialChoice(),calendar_draw::Color(p.TextColor()),
            calendar_draw::Color(p.HighlightColor()),calendar_draw::Color(p.PanelColor()),ready},
        selected,today,screen.x,screen.y,dpi,opaque_
    };
    picker_=lens_month_new(&cfg);
    return lens_month_open(picker_);
}
void CalendarMonthPicker::Close(bool restore){lens_month_close(picker_,restore);}
void CalendarMonthPicker::SetMaterialReady(bool ready){lens_month_material(picker_,ready);}
HWND CalendarMonthPicker::Handle() const{return lens_month_window(picker_,nullptr,nullptr,nullptr);}
int CalendarMonthPicker::DraftYear() const{int year=2026;lens_month_window(picker_,&year,nullptr,nullptr);return year;}
int CalendarMonthPicker::FocusedMonth() const{int month=1;lens_month_window(picker_,nullptr,&month,nullptr);return month;}
bool CalendarMonthPicker::MaterialReady() const{bool ready=false;lens_month_window(picker_,nullptr,nullptr,&ready);return ready;}
}
