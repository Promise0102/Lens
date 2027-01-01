#pragma once
#include "platform/windows/calendar/calendar_layout.h"
#include "core/calendar/calendar_model.h"
#include "core/calendar/calendar_settings.h"
#include "platform/windows/calendar/calendar_todo_view.h"
#include <cstdint>
#include <memory>
#include <vector>
namespace lume::platform::windows {
struct CalendarBitmap { unsigned width=0,height=0; std::vector<std::uint32_t> pixels; };
struct CalendarWeather {
    bool available=false,failed=false,isDay=true,hasRange=false;
    int temperature=0,low=0,high=0,code=0;
    std::wstring condition;
};
// Plain input state shared with lens-core. The frame renderer borrows a copy.
struct CalendarNavigation {
    int mode=0,focus=-1,agendaFocus=-1,count=0;
    bool todoAvailable=false;
    float agendaScroll=0,boardScroll=-1,boardDayScroll=0,boardUpcomingScroll=0,boardZoom=1;
    std::array<float,42> cellScroll{};
    int hover=-1,pressedNavigation=-1;
    unsigned alignedEdges=0;
    bool keyboardFocus=false,agendaOpen=false;
};
static_assert(sizeof(CalendarNavigation)==224);
struct CalendarRenderState : CalendarNavigation {
    CalendarWeather weather;
    bool pickerVisible=false,materialReady=false;
    uint32_t glassScope=3;

    const CalendarTodoView* todos=nullptr;
    const todo::ILocalTimePort* time=nullptr;
    todo::Millis now=0;
    std::wstring todoStatus;
};
struct CalendarPickerRenderState { int year=2026,month=1,focus=3; bool editing=false; std::wstring draft; calendar::Date selected,today; std::size_t caret=0; bool selectAll=false,materialReady=false,opaque=false; };
// Shared Segoe UI / YaHei UI foreground. WidgetMaterialRuntime composes native
// glass underneath; this bitmap also remains usable when capture is unavailable.
// Top-down premultiplied BGRA is suitable for UpdateLayeredWindow.
class CalendarRenderer final {
public:
    CalendarRenderer();
    ~CalendarRenderer();
    bool Initialize();
    bool Render(const calendar::Preferences&,const calendar::CalendarModel&,unsigned dpi,CalendarBitmap&,const CalendarRenderState& state={},CalendarLayout* layout=nullptr,CalendarAgendaLayout* agenda=nullptr);
    bool RenderPicker(const calendar::Preferences&,const CalendarPickerRenderState&,float width,float height,unsigned dpi,CalendarBitmap&);
private:
    struct State;
    std::unique_ptr<State> state_;
};
} // namespace lume::platform::windows
