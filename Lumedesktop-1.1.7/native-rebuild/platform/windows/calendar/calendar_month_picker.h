#pragma once
#include "platform/windows/calendar/calendar_renderer.h"
#include "platform/windows/widget_ui/widget_canvas.h"
#include <windows.h>
#include <functional>
namespace lume::platform::windows {
class CalendarMonthPicker final {
public:
    CalendarMonthPicker()=default;
    ~CalendarMonthPicker();
    CalendarMonthPicker(const CalendarMonthPicker&)=delete;
    CalendarMonthPicker& operator=(const CalendarMonthPicker&)=delete;
    bool Open(HINSTANCE,HWND owner,CalendarRect screenRect,unsigned dpi,const calendar::Preferences&,calendar::Date selected,calendar::Date today,std::function<void(int,int)> select,std::function<void(bool)> closed,bool materialReady=false,uint32_t glassScope=3);
    void Close(bool restoreFocus=false);
    void SetMaterialReady(bool ready);
    // Before Open: the picker reaches past its calendar and paints its own panel.
    void SetOpaque(bool opaque) { opaque_=opaque; }
    HWND Handle() const;
    bool IsOpen() const {return Handle()!=nullptr;}
    int DraftYear() const;
    int FocusedMonth() const;
    bool MaterialReady() const;
private:
    const void* picker_=nullptr;
    bool opaque_=false;
};
}
