#pragma once
#include "core/dynamic_island/island_ffi.h"
#include "core/dynamic_island/expanded_widgets.h"
#include "platform/windows/widget_ui/widget_canvas.h"

namespace lume::platform::windows::island_paint {
using dynamic_island::ffi::Text;
using dynamic_island::ffi::View;
enum class Op : unsigned { Round,Ellipse,Line,Arc,Polygon,Push,Pop,Text,Fold,Measure,Image,Frame,Wrapped,MeasureWrap,Resource,Offset,Dashed,Scale };
struct Command {
    Op op;
    WidgetRect area;
    unsigned color;
    float alpha,size,a,b;
    WidgetTextWeight weight;
    WidgetTextAlign align;
    WidgetTypeface face;
    const void* data;
    std::size_t length;
};
struct Canvas {
    WidgetCanvas* context;
    float (*draw)(WidgetCanvas*,const Command*) noexcept;
};
static_assert(sizeof(Command)==72 && offsetof(Command,data)==56 && sizeof(Canvas)==16);

// Borrow strings, coordinates and bitmap references for this primitive only.
// The canvas owns DirectWrite format and raster caches shared by other widgets.
inline Canvas Paint(WidgetCanvas& canvas) {
    return {&canvas, [](WidgetCanvas* target,const Command* request) noexcept -> float {
        auto& c=*target;
        const auto& d=*request;
        const auto r=d.area;
        switch(d.op){
        case Op::Round:c.Rounded(r,d.size,d.color,d.alpha);break;
        case Op::Dashed:c.DashedRounded(r,d.size,d.color,d.alpha,d.a);break;
        case Op::Ellipse:c.Ellipse(r,d.color,d.alpha);break;
        case Op::Line:c.Line(r.x,r.y,r.width,r.height,d.color,d.alpha,d.size);break;
        case Op::Arc:c.AnnularSector(r.x,r.y,r.width,r.height,d.a,d.b,d.color,d.alpha);break;
        case Op::Polygon:{
            const auto points=static_cast<const float*>(d.data);
            c.Polygon(std::vector<float>(points,points+d.length),d.color,d.alpha,d.size);
            break;
        }
        case Op::Push:return c.PushClip(r)?1.f:0.f;
        case Op::Pop:c.PopClip();break;
        case Op::Resource:c.ImageResource(d.color,r);break;
        case Op::Offset:c.Offset(d.a,d.b);break;
        case Op::Scale:c.Scale(d.a);break;
        case Op::Text:case Op::Fold:case Op::Measure:case Op::Wrapped:case Op::MeasureWrap:{
            const std::wstring text(static_cast<const wchar_t*>(d.data),d.length);
            if(d.op==Op::MeasureWrap)return c.MeasureWrappedText(text,d.a,d.size,d.weight);
            if(d.op==Op::Wrapped){c.WrappedText(text,r,d.size,d.color,d.alpha,d.weight,d.align);break;}
            if(d.op==Op::Measure)return c.MeasureText(text,d.size,d.weight);
            if(d.op==Op::Fold)c.FoldText(text,r,d.size,d.a,d.b,d.color,d.alpha,d.weight,d.align);
            else if(d.face==WidgetTypeface::Serif)c.SerifText(text,r,d.size,d.color,d.alpha,d.weight,d.align);
            else c.TypefaceText(text,r,d.size,d.color,d.alpha,d.weight,d.align,d.face);
            break;
        }
        case Op::Image:return c.ImageBitmap(*static_cast<const std::shared_ptr<const WidgetBitmap>*>(d.data),r,d.alpha,d.size)?1.f:0.f;
        case Op::Frame:return c.ImageFrame(*static_cast<const std::shared_ptr<WidgetBitmap>*>(d.data),r,d.alpha)?1.f:0.f;
        }
        return 1.f;
    }};
}
inline const void* Image(const std::shared_ptr<const WidgetBitmap>& image) { return image?&image:nullptr; }
struct Workspace { float width,height,scale,centered,maxHeight,nextX; bool almanac; };
static_assert(sizeof(Workspace)==28 && sizeof(dynamic_island::ExpandedWidget)==4);
struct Slot {WidgetRect area;int id;};
struct CardMap {Slot slots[5];unsigned count;float scale,shift;bool almanac;};
struct Deck {
    void* ctx;
    void (*draw)(void*,dynamic_island::ExpandedWidget,WidgetRect,float,float) noexcept;
    const dynamic_island::ExpandedWidget* ids;
    std::size_t count;
    Workspace row;
    float width,alpha,slide;
    bool english;
};
static_assert(sizeof(CardMap)==116&&sizeof(Deck)==80&&sizeof(Slot)==20);
extern "C" {
Workspace lens_island_workspace(const dynamic_island::ExpandedWidget*,std::size_t count,bool almanac,
                                float available,float liveWidth,unsigned dpi) noexcept;
CardMap lens_island_cards(Canvas,const Deck*) noexcept;
bool lens_island_over_todos(const CardMap*,float x,float y) noexcept;
int lens_island_card_hit(const CardMap*,const Slot*,std::size_t,float x,float y,bool edit,bool away) noexcept;
int lens_island_reminder_hit(const WidgetRect*,std::size_t,float x,float y) noexcept;
}

struct Tabs { unsigned page; bool clipboard,files,history,reminders; };
struct Navigation { Tabs tabs; float hot[6],from,fade,alpha; bool unread; };
static_assert(sizeof(Tabs)==8 && sizeof(Navigation)==48);
extern "C" {
unsigned lens_island_page(Tabs,int step) noexcept;
int lens_island_direction(Tabs,unsigned next) noexcept;
int lens_island_tab_hit(Tabs,float x,float y) noexcept;
void lens_island_dots(Canvas,Tabs,float width,float height,float alpha) noexcept;
float lens_island_navigation(Canvas,Navigation) noexcept;
float lens_island_surface(Canvas,float width,float height,float radius,bool attached,bool translucent) noexcept;
void lens_island_copy(Canvas,float width,float height,float feedback,bool english) noexcept;
}
} // namespace lume::platform::windows::island_paint
