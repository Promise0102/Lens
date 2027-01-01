#include "platform/windows/almanac/almanac_view.h"
#include "platform/windows/widget_ui/widget_paint.h"
#include "platform/windows/text_util.h"
#include "core/widget/widget_bridge.h"
namespace lume::platform::windows {
using namespace widget_paint;
using widget::bridge::Str;
struct Words {const Str* data;std::size_t size;};
extern "C" {
void lens_almanac_join(Words,Writer);
void lens_almanac_panels(float,float,LumeMaterialPanel*);
int lens_almanac_hit(const AlmanacLayout*,float,float);
bool lens_almanac_scroll(AlmanacLayout*,int,float,bool);
void lens_almanac_draw(const Panel*,float,float,AlmanacLayout*,const Wide*,bool);
}
void AlmanacView::SetDate(calendar::Date date){
    if(date==date_&&revision_)return;
    date_=date;day_=almanac::Lookup(date);layout_.offsets={};layout_.maximum={};++revision_;
    if(!day_)return;
    lunar_=text::Wide(day_->lunarDate);year_=text::Wide(day_->year);cycle_=text::Wide(day_->cycle);
    for(unsigned i=0;i<2;++i){
        std::vector<Str> values;
        for(auto a:i?day_->ji:day_->yi)values.push_back(widget::bridge::Text(a));
        lens_almanac_join({values.data(),values.size()},To(&activities_[i]));
    }
}
std::vector<LumeMaterialPanel> AlmanacView::Panels(float w,float h)const{
    std::vector<LumeMaterialPanel> panels(2);lens_almanac_panels(w,h,panels.data());return panels;
}
void AlmanacView::Draw(WidgetCanvas& c,float w,float h){
    const auto canvas=Surface(c);
    const Wide lines[]={Borrow(lunar_),Borrow(year_),Borrow(cycle_),Borrow(activities_[0]),Borrow(activities_[1])};
    lens_almanac_draw(&canvas,w,h,&layout_,lines,Available());
}
int AlmanacView::ActivityAt(float x,float y)const{return lens_almanac_hit(&layout_,x,y);}
bool AlmanacView::Scroll(int row,float value,bool absolute){return lens_almanac_scroll(&layout_,row,value,absolute);}
}
