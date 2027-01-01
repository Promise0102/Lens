#include "core/ui/clock_page_state.h"
#include "core/widget/widget_bridge.h"
namespace lume::ui {
using widget::bridge::Str;
using widget::bridge::Text;
extern "C" bool lens_clock_page(PageCommand,clock::Action*);
struct Wide {const wchar_t* data;std::size_t len;};
struct Output {std::wstring* ctx;void (*put)(std::wstring*,Wide);};
extern "C" void lens_clock_state(const clock::Appearance*,clock::Style,bool,bool,Str,Output);
std::optional<clock::Action> ClockActionForPage(PageCommand command){
    clock::Action action{};
    if(!lens_clock_page(command,&action))return {};
    return action;
}
std::wstring ClockPageState(const clock::ClockController& controller){
    const auto& c=controller.Snapshot();
    std::wstring text;
    lens_clock_state(&c.Active(),clock::ParseStyle(c.style),c.enabled,controller.Running(),Text(controller.Error()),
        {&text,[](std::wstring* out,Wide value) noexcept {
            try{out->assign(value.data,value.len);}catch(...){}
        }});
    return text;
}
}
