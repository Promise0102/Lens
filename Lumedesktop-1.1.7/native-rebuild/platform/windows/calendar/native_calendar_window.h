#pragma once
#include "core/calendar/calendar_controller.h"
#include "platform/windows/calendar/calendar_month_picker.h"
#include "platform/windows/calendar/calendar_snap.h"
#include "platform/windows/calendar/todo_sheet_window.h"
#include "platform/windows/calendar/calendar_day_tooltip.h"
#include "platform/windows/material/widget_material_runtime.h"
#include "platform/windows/widget_ui/widget_canvas.h"
#include <windows.h>
#include <functional>
#include <memory>
namespace lume::platform::windows {
// Current values read by the C++ calendar service adapters. All native
// decisions and mutations of these fields belong to the Rust window.
struct CalendarSurface {
    HWND window_=nullptr;
    unsigned dpi_=96,glassScope_=3;
    bool stopping_=false,initialPending_=false,dpiPending_=false;
};
class NativeCalendarWindow final : private CalendarSurface {
public:
    NativeCalendarWindow(HINSTANCE,std::function<void(calendar::Action)>,std::function<void()> onOpenSettings,std::function<calendar::Date()> todayProvider={});
    ~NativeCalendarWindow();
    NativeCalendarWindow(const NativeCalendarWindow&)=delete;
    NativeCalendarWindow& operator=(const NativeCalendarWindow&)=delete;
    bool Configure(const calendar::Preferences&,bool preservePosition=false,bool explicitBounds=false);
    bool Start(bool preservePosition=false);
    void Stop();
    void SetGlassScope(uint32_t scope){if(glassScope_==scope)return;glassScope_=scope;if(window_)Paint();}
    HWND Handle() const {return window_;}
    bool IsRunning() const {return window_!=nullptr;}
    WidgetMaterialState MaterialState() const {
        return window_&&preferences_.MaterialChoice()==calendar::Material::Acrylic
            ? WidgetMaterialState::Ready : material_.State();
    }
    LumeMaterialStatus MaterialStatus() const {return material_.Status();}
    void SetMaterialChanged(std::function<void()> callback){onMaterialChanged_=std::move(callback);}
    const calendar::CalendarModel& Model() const {return model_;}
    const CalendarLayout& Layout() const {return layout_;}
    CalendarMonthPicker& Picker(){return picker_;}
    void BindTodos(CalendarTodoPort);
    void CancelTodoEditor();
    void RefreshTodos();
    void SetWeather(CalendarWeather);
    bool OpenTodoById(const std::string& id);
    bool AgendaOpen() const {return view_.agendaOpen;}
    const CalendarAgendaLayout& AgendaLayout() const {return agenda_;}
    TodoSheetWindow& TodoEditor(){return todoEditor_;}
    calendar::Profile CurrentBounds() const;
    std::optional<calendar::Profile> ConfirmedBounds() const;
private:
    const void* shell_=nullptr;
    void CreateShell();
    bool Paint();
    void OpenTodo(std::optional<std::size_t> task={});
    void OpenRequestedTodo();
    static constexpr UINT kOpenTodo=WM_APP+0x583;
    std::string pendingTodoId_;
    todo::CommandResult SubmitTodo(const todo::Command&);
    void AgendaAction(int);
    void ArmAgendaTimer();
    bool RefreshTodoClock();
    void ReadTodos();
    HINSTANCE instance_;
    std::function<void(calendar::Action)> handler_;
    std::function<void()> onOpenSettings_;
    std::function<calendar::Date()> todayProvider_;
    calendar::Preferences preferences_;
    calendar::CalendarModel model_;
    std::unique_ptr<CalendarRenderer> renderer_;
    CalendarBitmap bitmap_;
    CalendarLayout layout_;
    std::unique_ptr<WidgetCanvas> acrylicCanvas_;
    WidgetBitmap acrylicBackground_;
    WidgetMaterialRuntime material_;
    std::function<void()> onMaterialChanged_;
    CalendarMonthPicker picker_;
    CalendarRenderState view_;
    CalendarWeather weather_;
    CalendarDayTooltip dayTooltip_;
    CalendarTodoPort todoPort_;
    CalendarTodoView todos_;
    CalendarAgendaLayout agenda_;
    TodoSheetWindow todoEditor_;
    bool todoBusy_=false;
    bool AgendaPane() const {return preferences_.theme==calendar::Theme::Spacious||preferences_.theme==calendar::Theme::Split;}
    std::shared_ptr<bool> alive_=std::make_shared<bool>(true);
};
}
