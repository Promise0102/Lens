#include "platform/windows/performance/performance_view.h"
#include "platform/windows/widget_ui/widget_paint.h"
#include "core/performance/performance_wire.h"
namespace lume::platform::windows {
using namespace performance::wire;
extern "C" void lens_performance_label(int,double,std::uint64_t,std::uint64_t,widget_paint::Writer);
extern "C" void lens_performance_draw(const widget_paint::Panel*,float,float,const Sample*,bool,bool,float,const PerformanceLook*);
std::wstring PerformancePercent(std::optional<double> value){
    std::wstring s;lens_performance_label(0,value.value_or(Missing),0,0,widget_paint::To(&s));return s;
}
std::wstring PerformanceSpeed(std::optional<double> value){
    std::wstring s;lens_performance_label(1,value.value_or(Missing),0,0,widget_paint::To(&s));return s;
}
std::wstring PerformanceMemory(const performance::Snapshot& value){
    std::wstring s;lens_performance_label(2,0,value.usedMemory,value.totalMemory,widget_paint::To(&s));return s;
}
void DrawPerformance(WidgetCanvas& c,float w,float h,const std::optional<performance::Snapshot>& value,bool failed,float alpha,const PerformanceLook& look){
    const auto canvas=widget_paint::Surface(c);
    const auto sample=value?Borrow(*value):Sample{};
    lens_performance_draw(&canvas,w,h,&sample,value.has_value(),failed,alpha,&look);
}
}
