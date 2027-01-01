#include "platform/windows/pomodoro/pomodoro_view.h"
#include "platform/windows/widget_ui/widget_paint.h"
#include <array>
namespace lume::platform::windows {
using namespace widget_paint;
extern "C" {
void lens_pomodoro_time(std::int64_t,Writer);
void lens_pomodoro_phase(pomodoro::Phase,Writer);
void lens_pomodoro_buttons(float,float,int,PomodoroButton*);
void lens_pomodoro_draw(const Panel*,float,float,const pomodoro::Snapshot*,const PomodoroLook*,PomodoroControl,PomodoroControl);
}
std::wstring PomodoroTime(std::int64_t ms){std::wstring value;lens_pomodoro_time(ms,To(&value));return value;}
const wchar_t* PomodoroPhaseName(pomodoro::Phase phase){
    static const auto names=[]{
        std::array<std::wstring,3> values{};
        for(unsigned i=0;i<3;++i)lens_pomodoro_phase(static_cast<pomodoro::Phase>(i),To(&values[i]));
        return values;
    }();
    return names[std::min(2u,static_cast<unsigned>(phase))].c_str();
}
std::vector<PomodoroButton> PomodoroButtons(float w,float h,int style){
    std::vector<PomodoroButton> buttons(2);lens_pomodoro_buttons(w,h,style,buttons.data());return buttons;
}
void DrawPomodoro(WidgetCanvas& c,float w,float h,const pomodoro::Snapshot& s,const PomodoroLook& look,
                  PomodoroControl hover,PomodoroControl pressed){
    const auto surface=Surface(c);lens_pomodoro_draw(&surface,w,h,&s,&look,hover,pressed);
}
}
