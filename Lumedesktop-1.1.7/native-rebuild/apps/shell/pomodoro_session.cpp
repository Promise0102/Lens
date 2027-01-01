#include "apps/shell/pomodoro_session.h"
#include "apps/shell/picker_graphics.h"
#include "apps/shell/widget_shell.h"
#include "platform/windows/widget_ui/window_layer_policy.h"
#include "platform/windows/material/glass_scope.h"
#include "platform/windows/pomodoro/pomodoro_view.h"
#include "platform/windows/widget_ui/LumeWidgetColorPicker.h"
#include "platform/windows/widget_ui/LumeWidgetMenu.h"
#include "core/calendar/calendar_date.h"
#include <windowsx.h>
#include <utility>
namespace lume::shell {
using namespace platform::windows;
extern "C" PomodoroControl lens_pomodoro_hit(float,float,int,float,float);
namespace {
constexpr UINT_PTR kTick=0x7101;
// What is kept beside the window preferences.
struct Stored {
    pomodoro::Settings settings;
    PomodoroLook look;
    int completed=0,day=0;  // The day's finished sessions and which day that is.
};
struct Model {
    Stored stored;
    pomodoro::detail::TimerState timer;
    std::int64_t shown=-1;
    PomodoroControl hover=PomodoroControl::None,pressed=PomodoroControl::None;
};
static_assert(sizeof(Model)==128);
using namespace widget::bridge;
extern "C" {
void lens_pomodoro_load(Model*,const Files*,Str,calendar::Date);
void lens_pomodoro_extra(const Model*,widget_paint::Writer);
int lens_pomodoro_edit(Model*,const Files*,Str,int,std::int64_t,calendar::Date,bool,unsigned,int);
int lens_pomodoro_event(Model*,unsigned,PomodoroControl);
}
calendar::Date Today(){
    SYSTEMTIME time{};GetLocalTime(&time);
    return {time.wYear,time.wMonth,time.wDay};
}
const std::vector<std::wstring> kStyleNames{L"样式一",L"样式二"};
}
struct PomodoroSession::Impl{
    Impl(HINSTANCE instance,std::string path,Notify notify,std::function<void()> settings,settings::IFileStore* files):
        shell(instance,std::move(path),std::move(notify),std::move(settings),files,Ports()),
        filePath(shell.Path().empty()?std::string{}:shell.Path()+".timer"),filesPort(Port(shell.Files())){
        lens_pomodoro_load(&model,&filesPort,Text(filePath),Today());
    }
    WidgetShellPorts Ports(){
        WidgetShellPorts ports;
        ports.type="pomodoro";ports.windowTitle=L"Lens 番茄钟";
        ports.draw=[this](WidgetCanvas& canvas,float w,float h){width=w;height=h;DrawPomodoro(canvas,w,h,model.timer.snapshot,stored.look,model.hover,model.pressed);};
        ports.menu=[this](HWND owner,POINT point,const widget::Preferences& prefs,bool canCreate){
            // The timer is worked from the widget's buttons and the settings
            // page; the menu has only what every widget's menu has.
            return LumeWidgetMenu::ShowPanel(owner,point,{},L"番茄钟样式",kStyleNames,stored.look.style,prefs.frosted,prefs.locked,
                canCreate?L"新建番茄钟":nullptr,prefs.transparent,true,prefs.acrylic);
        };
        ports.command=[this](UINT command){
            if(command>=LumeWidgetMenu::PanelStyleCommand&&command<LumeWidgetMenu::PanelStyleCommand+kPomodoroStyles){
                const int code=static_cast<int>(ui::PageCommand::PomodoroStyleFirst)+static_cast<int>(command-LumeWidgetMenu::PanelStyleCommand);
                shell.Notify_(Edit(code)<=0);
            }
        };
        ports.square=[this]{return PomodoroIsSquare(stored.look.style);};
        ports.interactiveAt=[this](float x,float y){return At(x,y)!=PomodoroControl::None;};
        ports.event=[this](HWND hwnd,UINT message,WPARAM w,LPARAM l){return Event(hwnd,message,w,l);};
        // Keep completions and sound live, but skip sub-second animation ticks behind other windows.
        ports.visible=[this](bool visible){
            if(const HWND hwnd=shell.Handle())SetTimer(hwnd,kTick,visible?250:1000,nullptr);
        };
        ports.running=[this](bool on){
            if(const HWND hwnd=shell.Handle()){
                if(on)SetTimer(hwnd,kTick,platform::windows::window_layer::ContentVisible(hwnd)?250:1000,nullptr);
                else KillTimer(hwnd,kTick);
            }
            if(!on)Edit(-2);
        };
        ports.extra=[this]{std::wstring text;lens_pomodoro_extra(&model,widget_paint::To(&text));return text;};
        ports.resetOwn=[this]{return Edit(static_cast<int>(ui::PageCommand::PomodoroReset))>0;};
        return ports;
    }
    PomodoroControl At(float x,float y)const{
        return lens_pomodoro_hit(width,height,stored.look.style,x,y);
    }
    std::optional<LRESULT> Event(HWND hwnd,UINT message,WPARAM w,LPARAM l){
        if(message==WM_TIMER){if(w!=kTick)return {};Tick();return 0;}
        if(message!=WM_LBUTTONDOWN&&message!=WM_LBUTTONUP&&message!=WM_MOUSEMOVE&&message!=WM_MOUSELEAVE&&
           message!=WM_CAPTURECHANGED&&message!=WM_LBUTTONDBLCLK)return {};
        const float scale=96.f/static_cast<float>(std::max(48u,GetDpiForWindow(hwnd)));
        const auto over=message==WM_MOUSELEAVE||message==WM_CAPTURECHANGED?PomodoroControl::None:
            At(static_cast<float>(GET_X_LPARAM(l))*scale,static_cast<float>(GET_Y_LPARAM(l))*scale);
        const auto effects=lens_pomodoro_event(&model,message,over);
        if(effects&2)SetCapture(hwnd);
        if((effects&4)&&GetCapture()==hwnd)ReleaseCapture();
        if(effects&1)shell.Paint();
        if(effects>>4)Edit(effects>>4);
        if(effects&8)return 0;
        return {};
    }
    int Edit(int code,unsigned rgb=0,int alpha=0){
        const auto previous=model.timer.snapshot.phase;
        const int result=lens_pomodoro_edit(&model,&filesPort,Text(filePath),code,now(),Today(),shell.Running(),rgb,alpha);
        if(result==-1)shell.SetError(L"save");
        if(result<=0)return result;
        if(code>3)shell.SetError({});
        if((result&16)&&MessageBeep(MB_ICONINFORMATION)&&onCompletion)onCompletion(previous);
        if((result&4)&&!shell.Refit())return -1;
        if(result&2)shell.Paint();
        if(result&8)shell.Notify_();
        return result;
    }
    void Tick(){Edit(-1);}
    std::optional<std::wstring> HandlePage(ui::PageCommand command){
        if(shell.Busy())return {};
        if(command==ui::PageCommand::Ready||command==ui::PageCommand::PomodoroReset||command==ui::PageCommand::PomodoroColor)
            return shell.HandlePage(command);
        const auto id=static_cast<int>(command);
        if(id<=3)return {};
        const auto result=Edit(id);
        if(!result)return shell.HandlePage(command);
        if(result==-2)return shell.State();
        return shell.State(true,result>0);
    }
    std::wstring EditColor(HWND owner){
        if(shell.Busy()||!owner||!IsWindow(owner))return shell.State();
        PickerGraphics graphics;
        LumeWidgetColor color{static_cast<BYTE>((stored.look.color>>16)&255),static_cast<BYTE>((stored.look.color>>8)&255),
                              static_cast<BYTE>(stored.look.color&255),static_cast<BYTE>(stored.look.alpha)};
        if(!graphics.Ready()||!LumeWidgetColorPicker::Show(owner,color,RGB(255,255,255))||shell.Busy())return shell.State();
        const unsigned rgb=(color.red<<16)|(color.green<<8)|color.blue;
        const int code=static_cast<int>(ui::PageCommand::PomodoroColor);
        return shell.State(true,Edit(code,rgb,color.alpha)>0);
    }
    std::function<std::int64_t()> now=[]{return static_cast<std::int64_t>(GetTickCount64());};
    std::function<void(pomodoro::Phase)> onCompletion;
    float width=400,height=190;
    Model model{};
    Stored& stored=model.stored;
    WidgetShell shell;
    std::string filePath;
    Files filesPort;
};
PomodoroSession::PomodoroSession(HINSTANCE instance,std::string path,Notify notify,std::function<void()> settings,settings::IFileStore* files):
    impl_(std::make_unique<Impl>(instance,std::move(path),std::move(notify),std::move(settings),files)){}
// The window goes first: stopping it reaches back into the timer.
PomodoroSession::~PomodoroSession(){impl_->shell.Shutdown();}
bool PomodoroSession::Restore(){return impl_->shell.Restore();}
void PomodoroSession::SetMaterialSelectionHandler(MaterialSelectionHandler handler){impl_->shell.SetMaterialSelectionHandler(std::move(handler));}
void PomodoroSession::SetCreateHandler(std::function<void()> handler){impl_->shell.SetCreateHandler(std::move(handler));}
void PomodoroSession::SetCompletionHandler(std::function<void(pomodoro::Phase)> handler){
    impl_->onCompletion=std::move(handler);
}
void PomodoroSession::SetGlassScope(uint32_t scope){impl_->shell.SetGlassScope(scope);}
std::optional<std::wstring> PomodoroSession::HandlePage(ui::PageCommand command){return impl_->HandlePage(command);}
std::wstring PomodoroSession::EditColor(HWND owner){return impl_->EditColor(owner);}
std::wstring PomodoroSession::State()const{return impl_->shell.State();}
void PomodoroSession::Shutdown(){impl_->shell.Shutdown();}
bool PomodoroSession::Running()const{return impl_->shell.Running();}
HWND PomodoroSession::Handle()const{return impl_->shell.Handle();}
const widget::Preferences& PomodoroSession::Snapshot()const{return impl_->shell.Preferences();}
pomodoro::Snapshot PomodoroSession::Timer()const{return impl_->model.timer.snapshot;}
void PomodoroSession::SetClockForTest(std::function<std::int64_t()> clock){if(clock)impl_->now=std::move(clock);}
void PomodoroSession::TickForTest(){impl_->Tick();}
}
