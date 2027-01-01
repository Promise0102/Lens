#include "apps/shell/countdown_session.h"
#include "apps/shell/picker_graphics.h"
#include "apps/shell/widget_shell.h"
#include "platform/windows/countdown/countdown_view.h"
#include "platform/windows/widget_ui/LumeWidgetColorPicker.h"
#include "platform/windows/widget_ui/LumeWidgetMenu.h"
#include "core/widget/widget_bridge.h"
#include <utility>
namespace lume::shell {
using namespace platform::windows;
namespace {
constexpr UINT_PTR kTick=0x7102;
struct Stored { countdown::Event event; CountdownLook look; };
using namespace widget::bridge;
struct EventData {countdown::Preset preset;Str title;int date;bool yearly,up;CountdownLook look;};
struct Target {Stored* ctx;bool (*put)(Stored*,const EventData*);};
using Lunar=decltype(&calendar::LunarDateMatches);
extern "C" {
void lens_countdown_load(const Files*,Str,Target);
void lens_countdown_extra(const EventData*,calendar::Date,Lunar,widget_paint::Writer);
int lens_countdown_edit(const EventData*,const Files*,Str,int,calendar::Date,Lunar,Target);
}
Target Output(Stored& s){
    return {&s,[](Stored* out,const EventData* p) noexcept {
        try{
            *out={{p->preset,p->title.Copy(),p->date,p->yearly,p->up},p->look};
            return true;
        }catch(...){return false;}
    }};
}
EventData Input(const Stored& s){
    const auto& e=s.event;
    return {e.preset,Text(e.title),e.date,e.yearly,e.countUp,s.look};
}
calendar::Date LocalToday(){SYSTEMTIME now{};GetLocalTime(&now);return {now.wYear,now.wMonth,now.wDay};}
const std::vector<std::wstring> kStyleNames{L"样式一",L"样式二",L"样式三"};
}
struct CountdownSession::Impl{
    Impl(HINSTANCE instance,std::string path,Notify notify,std::function<void()> settings,settings::IFileStore* files):
        shell(instance,std::move(path),std::move(notify),std::move(settings),files,Ports()),
        filePath(shell.Path().empty()?std::string{}:shell.Path()+".event"),filesPort(Port(shell.Files())){
        lens_countdown_load(&filesPort,Text(filePath),Output(stored));
    }
    WidgetShellPorts Ports(){
        WidgetShellPorts ports;
        ports.type="countdown";ports.windowTitle=L"Lens 倒数日";
        ports.draw=[this](WidgetCanvas& canvas,float w,float h){
            shownDay=today();DrawCountdown(canvas,w,h,countdown::Read(stored.event,shownDay),stored.look);
        };
        ports.menu=[this](HWND owner,POINT point,const widget::Preferences& prefs,bool canCreate){
            // The event is edited on the settings page.
            return LumeWidgetMenu::ShowPanel(owner,point,{},L"倒数日样式",kStyleNames,
                stored.look.style,prefs.frosted,prefs.locked,canCreate?L"新建倒数日":nullptr,prefs.transparent,true,prefs.acrylic);
        };
        ports.command=[this](UINT command){
            if(command>=LumeWidgetMenu::PanelStyleCommand&&command<LumeWidgetMenu::PanelStyleCommand+kCountdownStyles){
                const int code=static_cast<int>(ui::PageCommand::CountdownStyleFirst)+static_cast<int>(command-LumeWidgetMenu::PanelStyleCommand);
                shell.Notify_(Apply(code,stored)<=0);
            }
        };
        ports.square=[this]{return CountdownIsSquare(stored.look.style);};
        ports.event=[this](HWND,UINT message,WPARAM w,LPARAM)->std::optional<LRESULT>{
            // Midnight, a clock change or a wake from sleep: the count is of days.
            if(message==WM_TIMER&&w!=kTick)return {};
            if(message==WM_TIMER||message==WM_TIMECHANGE||message==WM_POWERBROADCAST){
                if(!(today()==shownDay)){shell.Paint();shell.Notify_();}
                return message==WM_TIMER?std::optional<LRESULT>{0}:std::nullopt;
            }
            return {};
        };
        ports.running=[this](bool on){
            if(const HWND hwnd=shell.Handle()){if(on)SetTimer(hwnd,kTick,30000,nullptr);else KillTimer(hwnd,kTick);}
        };
        ports.extra=[this]{
            const auto data=Input(stored);std::wstring extra;
            lens_countdown_extra(&data,today(),calendar::LunarDateMatches,widget_paint::To(&extra));return extra;
        };
        ports.resetOwn=[this]{return Apply(static_cast<int>(ui::PageCommand::CountdownReset),stored)>0;};
        return ports;
    }
    int Apply(int code,const Stored& candidate){
        Stored next;
        const auto data=Input(candidate);
        const auto effect=lens_countdown_edit(&data,&filesPort,Text(filePath),code,today(),calendar::LunarDateMatches,Output(next));
        if(effect<0)shell.SetError(L"save");
        if(effect<=1)return effect;
        stored=std::move(next);shell.SetError({});
        if((effect&4)&&!shell.Refit())return -1;
        if(effect&2)shell.Paint();
        return effect;
    }
    // The title and date editor; what it saves makes the event a custom one.
    void Edit(HWND owner){
        if(shell.Busy()||!editor||!owner||!IsWindow(owner))return;
        auto current=stored.event;
        // A holiday opens on its own title and next date, ready to be changed.
        const auto reading=countdown::Read(current,today());
        current.title=reading.title;if(reading.set)current.date=calendar::DaysSinceUnixEpoch(reading.target);
        editor(owner,current,[this](std::string title,int date){
            if(shell.Busy())return false;
            auto event=stored.event;event.preset=countdown::Preset::Custom;
            if(title.size()>countdown::kTitleLimit)return false;
            event.title=std::move(title);event.date=date;
            const bool saved=Apply(static_cast<int>(ui::PageCommand::CountdownEdit),{event,stored.look})>0;
            shell.Notify_(!saved);return saved;
        });
    }
    std::optional<std::wstring> Pick(HWND owner,bool accent){
        if(shell.Busy()||!owner||!IsWindow(owner))return shell.State();
        PickerGraphics graphics;
        int& rgb=accent?stored.look.accent:stored.look.color;int& alpha=accent?stored.look.accentAlpha:stored.look.alpha;
        LumeWidgetColor color{static_cast<BYTE>((rgb>>16)&255),static_cast<BYTE>((rgb>>8)&255),static_cast<BYTE>(rgb&255),static_cast<BYTE>(alpha)};
        if(!graphics.Ready()||!LumeWidgetColorPicker::Show(owner,color,RGB(255,255,255))||shell.Busy())return shell.State();
        auto next=stored;
        (accent?next.look.accent:next.look.color)=(color.red<<16)|(color.green<<8)|color.blue;
        (accent?next.look.accentAlpha:next.look.alpha)=color.alpha;
        const auto code=accent?ui::PageCommand::CountdownAccent:ui::PageCommand::CountdownColor;
        return shell.State(true,Apply(static_cast<int>(code),next)>0);
    }
    std::optional<std::wstring> HandlePage(ui::PageCommand command,HWND owner){
        using C=ui::PageCommand;
        if(shell.Busy())return {};
        if(command==C::CountdownColor)return Pick(owner,false);
        if(command==C::CountdownAccent)return Pick(owner,true);
        if(command==C::CountdownEdit){Edit(owner);return shell.State();}
        if(command==C::CountdownReset)return shell.HandlePage(command);
        const auto result=Apply(static_cast<int>(command),stored);
        return result?shell.State(true,result>0):shell.HandlePage(command);
    }
    std::function<calendar::Date()> today=&LocalToday;
    calendar::Date shownDay{};
    Editor editor;
    WidgetShell shell;
    std::string filePath;Files filesPort;Stored stored;
};
CountdownSession::CountdownSession(HINSTANCE instance,std::string path,Notify notify,std::function<void()> settings,settings::IFileStore* files):
    impl_(std::make_unique<Impl>(instance,std::move(path),std::move(notify),std::move(settings),files)){}
CountdownSession::~CountdownSession(){impl_->shell.Shutdown();}
bool CountdownSession::Restore(){return impl_->shell.Restore();}
void CountdownSession::SetMaterialSelectionHandler(MaterialSelectionHandler handler){impl_->shell.SetMaterialSelectionHandler(std::move(handler));}
void CountdownSession::SetCreateHandler(std::function<void()> handler){impl_->shell.SetCreateHandler(std::move(handler));}
void CountdownSession::SetGlassScope(uint32_t scope){impl_->shell.SetGlassScope(scope);}
void CountdownSession::SetEditor(Editor editor){impl_->editor=std::move(editor);}
std::optional<std::wstring> CountdownSession::HandlePage(ui::PageCommand command,HWND owner){return impl_->HandlePage(command,owner);}
std::wstring CountdownSession::State()const{return impl_->shell.State();}
void CountdownSession::Shutdown(){impl_->shell.Shutdown();}
bool CountdownSession::Running()const{return impl_->shell.Running();}
HWND CountdownSession::Handle()const{return impl_->shell.Handle();}
const widget::Preferences& CountdownSession::Snapshot()const{return impl_->shell.Preferences();}
const countdown::Event& CountdownSession::Event()const{return impl_->stored.event;}
void CountdownSession::SetTodayForTest(std::function<calendar::Date()> day){if(day)impl_->today=std::move(day);}
}
