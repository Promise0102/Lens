#pragma once
#include "core/calendar/calendar_model.h"
#include "core/calendar/lunar_calendar.h"
#include "platform/windows/calendar/calendar_layout.h"
#include "platform/windows/widget_ui/window_layer_policy.h"
#include <windows.h>

namespace lume::platform::windows {
namespace calendar_tips {
using Append=void(*)(void*,const char*,std::size_t,int);
using Lookup=void(*)(calendar::Date,void*,Append);
extern "C" {
const void* lens_day_tip_new(HWND,void(*)(HWND,HWND),Lookup);
bool lens_day_tip_owned(const void*,HWND);
void lens_day_tip_update(const void*,const calendar::CalendarModel*,const CalendarLayout*,unsigned,bool);
void lens_day_tip_hide(const void*);
void lens_day_tip_free(const void*);
}
// The immutable lunar and official holiday tables are shared with countdown.
inline void Read(calendar::Date date,void* text,Append append){
    const auto detail=calendar::LookupLunar(date);
    const auto part=[&](std::string_view s,int holiday=0){if(!s.empty())append(text,s.data(),s.size(),holiday);};
    part(detail.lunarDate);
    for(auto festival:detail.festivals)part(festival);
    part(detail.solarTerm);
    if(detail.holiday)part(detail.holiday->name,detail.holiday->work?1:2);
}
}
class CalendarDayTooltip final {
public:
    ~CalendarDayTooltip(){Stop();}
    CalendarDayTooltip()=default;
    CalendarDayTooltip(const CalendarDayTooltip&)=delete;
    CalendarDayTooltip& operator=(const CalendarDayTooltip&)=delete;
    bool Attach(HWND owner){
        if(calendar_tips::lens_day_tip_owned(tips_,owner))return true;
        Stop();
        tips_=calendar_tips::lens_day_tip_new(owner,[](HWND w,HWND parent){
            window_layer::Register(w,window_layer::Kind::Popup,parent);
        },calendar_tips::Read);
        return tips_!=nullptr;
    }
    void Update(const calendar::CalendarModel& model,const CalendarLayout& layout,unsigned dpi,bool pickerVisible){
        calendar_tips::lens_day_tip_update(tips_,&model,&layout,dpi,pickerVisible);
    }
    void Hide(){calendar_tips::lens_day_tip_hide(tips_);}
    void Stop(){auto* old=tips_;tips_=nullptr;calendar_tips::lens_day_tip_free(old);}
private:
    const void* tips_=nullptr;
};
}
