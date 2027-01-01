#include "platform/windows/organizer/organizer_view.h"
#include "platform/windows/organizer/organizer_motion.h"
#include "platform/windows/organizer/organizer_text.h"

namespace lume::platform::windows {
namespace {
using organizer::ffi::View;
using organizer::ffi::Span;
using Wide=View<wchar_t>;
Wide Borrow(const std::wstring& text){return {text.data(),text.size()};}
struct Panel {
    Wide title;
    View<Wide> tabs;
    View<std::size_t> order;
    std::size_t count,active,lifted;
    float width,height,scroll,tabScroll,unfold;
    int scale,spacing;
    bool collapsed,list,search,names,filtered;
};
struct Layout {
    WidgetRect title,header,strip,viewport,input;
    float maxScroll,maxTabScroll;
    bool collapsed;
};
struct Scene {
    std::size_t hover,selected,hotTab,dropTab,insert,count;
    View<std::size_t> selection;
    View<OrganizerMotionCell> cells;
    View<WidgetRect> slots;
    Wide query;
    WidgetRect marquee;
    float feedback;
    bool external,marqueeActive,animated,merge,drop,titleEdit,searchEdit,inbox;
};
enum class Operation:unsigned { Round,Line,Clip,Pop,Image,Measure,MeasureWrap,Text,Wrap,Caption };
struct Draw {
    Operation op;
    WidgetRect area;
    unsigned color;
    float alpha,size;
    unsigned weight,flags;
    std::size_t index;
    Wide text;
};
struct Canvas {
    void* context;
    float (*send)(void*,const Draw*) noexcept;
    Wide (*name)(void*,std::size_t) noexcept;
};
static_assert(sizeof(Panel)==112&&sizeof(Layout)==92&&sizeof(OrganizerCell)==24&&sizeof(OrganizerHit)==16);
static_assert(sizeof(Scene)==144&&sizeof(Draw)==64&&sizeof(LumeMaterialPanel)==20);
static_assert(static_cast<unsigned>(OrganizerHit::Kind::Header)==5&&sizeof(wchar_t)==2);
extern "C" {
float lens_organizer_tab_width(Wide) noexcept;
Layout lens_organizer_layout(const Panel*,OrganizerCell*,WidgetRect*) noexcept;
LumeMaterialPanel lens_organizer_search_panel(WidgetRect,bool,float,bool) noexcept;
OrganizerHit lens_organizer_hit(const Panel*,float,float) noexcept;
void lens_organizer_draw(const Canvas*,const Panel*,const Scene*) noexcept;
void lens_organizer_ghost(const Canvas*,const OrganizerGhost*,Wide,int,std::size_t) noexcept;
void lens_organizer_label(const Canvas*,Wide,float) noexcept;
}
struct Input {
    std::wstring title;
    std::vector<Wide> tabs;
    Panel panel;
    Input(float width,float height,const organizer::Collection& collection,const OrganizerViewState& view)
        :title(OrganizerWide(collection.title)){
        tabs.reserve(view.tabs.size());
        for(const auto& name:view.tabs)tabs.push_back(Borrow(name));
        panel={Borrow(title),Span(tabs),Span(view.filtered?view.visible:view.order),
            collection.items.size(),view.activeTab,view.liftedTab.value_or(SIZE_MAX),
            width,height,view.scroll,view.tabScroll,view.unfold,collection.iconScale,collection.iconSpacing,
            collection.mode==organizer::Mode::Collapsed&&!view.temporaryExpanded&&!view.folding,
            collection.layout==organizer::Layout::List,view.searchOpen,collection.showNames,view.filtered};
    }
};
// All descriptors are valid only during the synchronous Rust scene call.
// Labels and cached bitmaps are requested only for items intersecting the clip.
struct Adapter {
    WidgetCanvas& canvas;
    const organizer::Collection* collection;
    const OrganizerImage* images;
    std::shared_ptr<const WidgetBitmap> ghost;
    OrganizerCaption caption;
    std::wstring scratch;
    Canvas sink{this,Send,Name};
    explicit Adapter(WidgetCanvas& target,const organizer::Collection* source=nullptr,const OrganizerImage* icons=nullptr)
        :canvas(target),collection(source),images(icons){}
    static Wide Name(void* context,std::size_t index) noexcept {
        auto& self=*static_cast<Adapter*>(context);
        try {
            if(self.collection&&index<self.collection->items.size()){
                self.scratch=OrganizerWide(self.collection->items[index].name);
                return Borrow(self.scratch);
            }
        } catch (...) {}
        return {};
    }
    static float Send(void* context,const Draw* cmd) noexcept {
        auto& self=*static_cast<Adapter*>(context);
        auto& c=self.canvas;
        const auto& d=*cmd;
        const auto& r=d.area;
        try {
            switch(d.op){
            case Operation::Round:c.Rounded(r,d.size,d.color,d.alpha);return 1;
            case Operation::Line:c.Line(r.x,r.y,r.width,r.height,d.color,d.alpha,d.size);return 1;
            case Operation::Clip:return c.PushClip(r)?1.f:0.f;
            case Operation::Pop:c.PopClip();return 1;
            case Operation::Image:{
                if(self.ghost)return c.ImageBitmap(self.ghost,r,d.alpha)?1.f:0.f;
                if(!self.collection||d.index>=self.collection->items.size())return 0;
                const auto& item=self.collection->items[d.index];
                if(self.images&&*self.images&&c.ImageBitmap((*self.images)(item),r))return 1;
                return item.kind==organizer::ItemKind::Folder?-1.f:0.f;
            }
            default:break;
            }
            std::wstring text=d.text.len?std::wstring(d.text.data,d.text.len):std::wstring{};
            const auto weight=static_cast<WidgetTextWeight>(d.weight);
            const auto align=(d.flags&1)?WidgetTextAlign::Center:WidgetTextAlign::Left;
            switch(d.op){
            case Operation::Measure:return c.MeasureText(text,d.size,weight);
            case Operation::MeasureWrap:return c.MeasureWrappedText(text,r.width,d.size,weight,align);
            case Operation::Text:c.Text(text,r,d.size,d.color,d.alpha,weight,align);return 1;
            case Operation::Wrap:c.WrappedText(text,r,d.size,d.color,d.alpha,weight,align,(d.flags&2)!=0);return 1;
            case Operation::Caption:((d.flags&2)?self.caption.second:self.caption.first)=std::move(text);return 1;
            default:break;
            }
        }catch(...){}
        return 0;
    }
};
}
bool RenderOrganizerGhost(WidgetBitmap& bitmap,const OrganizerGhost& frame,unsigned dpi,
    const std::shared_ptr<const WidgetBitmap>& icon,const std::wstring& title,int hint,std::size_t count){
    static_assert(sizeof(OrganizerGhost)==36);
    WidgetCanvas canvas;
    if(!canvas.Begin(frame.width,frame.height,dpi?dpi:96))return false;
    Adapter adapter(canvas);
    adapter.ghost=icon;
    lens_organizer_ghost(&adapter.sink,&frame,Borrow(title),hint,count);
    return canvas.Finish(bitmap);
}
OrganizerCaption OrganizerLabel(WidgetCanvas& canvas,std::wstring text,float width){
    Adapter adapter(canvas);
    lens_organizer_label(&adapter.sink,Borrow(text),width);
    return std::move(adapter.caption);
}
float OrganizerTabWidth(const std::wstring& name){return lens_organizer_tab_width(Borrow(name));}
OrganizerLayout LayoutOrganizer(float width,float height,const organizer::Collection& collection,const OrganizerViewState& view){
    Input input(width,height,collection,view);
    const auto& p=input.panel;
    OrganizerLayout result;
    if(!p.collapsed)result.cells.resize(p.filtered||p.order.len?p.order.len:p.count);
    if(p.tabs.len>1)result.tabs.resize(p.tabs.len);
    const auto frame=lens_organizer_layout(&p,result.cells.data(),result.tabs.data());
    result.title=frame.title;result.header=frame.header;result.tabStrip=frame.strip;
    result.viewport=frame.viewport;result.searchInput=frame.input;
    result.maxScroll=frame.maxScroll;result.maxTabScroll=frame.maxTabScroll;
    result.collapsed=frame.collapsed;
    return result;
}
std::vector<LumeMaterialPanel> OrganizerSearchPanels(const OrganizerLayout& layout,const OrganizerViewState& view){
    const auto panel=lens_organizer_search_panel(layout.searchInput,layout.collapsed,view.unfold,view.searchOpen);
    if(panel.height<=0)return {};
    return {panel};
}
void DrawOrganizer(WidgetCanvas& canvas,float width,float height,const organizer::Collection& collection,
    std::optional<std::size_t> hover,const OrganizerImage& image,const OrganizerViewState& view,const OrganizerMotionFrame* motion){
    Input input(width,height,collection,view);
    const auto query=OrganizerWide(view.query);
    const Scene scene{hover.value_or(SIZE_MAX),view.selected.value_or(SIZE_MAX),
        view.hoverTab.value_or(SIZE_MAX),view.dropTab.value_or(SIZE_MAX),view.tabInsert.value_or(SIZE_MAX),
        motion?motion->count:0,Span(view.selection),motion?Span(motion->cells):View<OrganizerMotionCell>{},
        motion?Span(motion->slots):View<WidgetRect>{},Borrow(query),
        motion&&motion->marquee?*motion->marquee:WidgetRect{},motion?motion->feedback:0.f,
        motion&&motion->external,motion&&motion->marquee,motion!=nullptr,view.mergeTarget,view.dropTarget,
        view.titleEditing,view.searchEditing,collection.id==organizer::NewEntriesDefaultCollectionId||
        collection.title==organizer::NewEntriesFallbackTitle};
    Adapter adapter(canvas,&collection,&image);
    lens_organizer_draw(&adapter.sink,&input.panel,&scene);
}
OrganizerHit HitOrganizer(float width,float height,const organizer::Collection& collection,float x,float y,const OrganizerViewState& view){
    Input input(width,height,collection,view);
    return lens_organizer_hit(&input.panel,x,y);
}
}
