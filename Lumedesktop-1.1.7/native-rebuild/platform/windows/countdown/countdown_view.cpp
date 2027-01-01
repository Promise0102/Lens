#include "platform/windows/countdown/countdown_view.h"
#include "platform/windows/widget_ui/widget_paint.h"
#include "core/widget/widget_bridge.h"
namespace lume::platform::windows {
using namespace widget_paint;
extern "C" {
void lens_countdown_lead(const countdown::Metrics*,Writer);
void lens_countdown_date(calendar::Date,Writer);
void lens_countdown_draw(const Canvas*,float,float,const countdown::Metrics*,widget::bridge::Str,const CountdownLook*);
}
std::wstring CountdownLead(const countdown::Reading& r){std::wstring s;lens_countdown_lead(&r,To(&s));return s;}
std::wstring CountdownDate(calendar::Date d){std::wstring s;lens_countdown_date(d,To(&s));return s;}
void DrawCountdown(WidgetCanvas& c,float w,float h,const countdown::Reading& r,const CountdownLook& look){
    const auto port=Port(c);lens_countdown_draw(&port,w,h,&r,widget::bridge::Text(r.title),&look);
}
}
