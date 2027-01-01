#pragma once
#include "platform/windows/dock/dock_native.h"
#include "platform/windows/widget_ui/widget_canvas.h"
#include <array>

// Synchronous Direct2D adapter. Rust owns brush choices, geometry and layers.
// Image slots hold native shared_ptrs for the duration of one Rust paint call.
namespace lume::platform::windows::dock_native {
using Wide=View<wchar_t>;
inline Wide WideText(const std::wstring& s) {return {s.data(),s.size()};}
enum class Primitive:unsigned {Round,Ellipse,Line,Ring,Dashed,Bitmap,Frame,Text,Measure,Bind};
struct Command {
    Primitive op;
    WidgetRect area;
    unsigned color;
    float alpha,size,extra;
    unsigned slot;
    Wide text;
};
struct Sink {
    void* context;
    float (*send)(void*,const Command*) noexcept;
};
struct Paint {
    WidgetCanvas& canvas;
    using Images=std::array<std::shared_ptr<const WidgetBitmap>,4>;
    Images images{};
    std::vector<Images> banks;
    const Images* current=&images;
    Sink sink{this,Submit};
    explicit Paint(WidgetCanvas& target):canvas(target){}
    Paint(const Paint&)=delete;
    Paint& operator=(const Paint&)=delete;
    static float Submit(void* context,const Command* command) noexcept {
        auto& self=*static_cast<Paint*>(context);
        auto& c=self.canvas;
        const auto& d=*command;
        const auto& r=d.area;
        try {
            switch(d.op) {
            case Primitive::Round: c.Rounded(r,d.size,d.color,d.alpha); break;
            case Primitive::Ellipse: c.Ellipse(r,d.color,d.alpha); break;
            case Primitive::Line: c.Line(r.x,r.y,r.width,r.height,d.color,d.alpha,d.size); break;
            case Primitive::Ring: c.AnnularSector(r.x,r.y,r.width,r.height,0,360,d.color,d.alpha); break;
            case Primitive::Dashed: c.DashedRounded(r,d.size,d.color,d.alpha,d.extra); break;
            case Primitive::Bind:
                if (d.slot>=self.banks.size()) return 0;
                self.current=&self.banks[d.slot]; break;
            case Primitive::Bitmap:
            case Primitive::Frame:
                if (d.slot>=4 || !(*self.current)[d.slot]) return 0;
                if (d.op==Primitive::Bitmap) c.ImageBitmap((*self.current)[d.slot],r,d.alpha,d.size);
                else c.ImageFrame((*self.current)[d.slot],r,d.alpha);
                return 1;
            case Primitive::Text:
            case Primitive::Measure: {
                auto text=d.text.len?std::wstring(d.text.data,d.text.len):std::wstring{};
                if (d.op==Primitive::Measure) return c.MeasureText(text,d.size);
                c.Text(text,r,d.size,d.color,d.alpha,false,d.slot?WidgetTextAlign::Center:WidgetTextAlign::Left);
                break;
            }
            }
        } catch (...) {return 0;}
        return 1;
    }
};
struct Gallery {
    float width,height,w,h;
    std::size_t cols,pageSize,pages,page,begin,count;
};
struct Card { WidgetRect bounds,close,caption,image; };
struct Panel {
    Grid grid;
    WidgetRect panel,title;
    Wide heading,typed,query;
    float scale,alpha,radius;
    int page,pages;
    LaunchpadWindow::HitKind hover;
    bool collection,compact,renaming,renameTile,showField,showMax,maximized,empty,composing;
};
struct Launch;
struct LauncherEntry {
    dock::ffi::Text path;
    Wide name;
    unsigned count;
    bool collection,dragged,target,renaming;
};
static_assert(sizeof(LauncherEntry)==4*sizeof(std::size_t)+8);
static_assert(offsetof(Panel,scale)==192+6*sizeof(std::size_t));
static_assert(offsetof(Command,text)==40 && sizeof(Wide)==2*sizeof(std::size_t));
extern "C" {
void lens_dock_ghost(const Sink*,WidgetRect,Wide,bool,bool,bool) noexcept;
Card lens_dock_card(const Sink*,const Gallery*,std::size_t,bool,bool,float) noexcept;
WidgetRect lens_dock_card_image(const Sink*,const Card*,Wide,int,int) noexcept;
void lens_launchpad_scene(Launch*,const Sink*,Panel*,View<LauncherEntry>,int,float,float,bool) noexcept;
}
}
