#pragma once
#include "platform/windows/calendar/calendar_draw.h"
#include "platform/windows/calendar/calendar_todo_form_layout.h"
namespace lume::platform::windows::calendar_draw {
// A single direct-write/GDI+ command adapter for both task editors and pickers.
struct Painter {
    HDC dc;
    unsigned dpi;
    static float Send(void*,const Command*);
    Canvas Target(){return {this,Send};}
};
struct Button {
    Span title;
    float width,height;
    unsigned state;
    int id;
};
inline unsigned Rgb(COLORREF value) {
    return value==CLR_INVALID?0xffffffffU:static_cast<unsigned>(RGB(GetBValue(value),GetGValue(value),GetRValue(value)));
}
extern "C" {
void lens_calendar_button(const Canvas*,const Button*,int,unsigned,unsigned,unsigned,bool,bool,bool,int) noexcept;
}
static_assert(sizeof(Button)==32);
}
