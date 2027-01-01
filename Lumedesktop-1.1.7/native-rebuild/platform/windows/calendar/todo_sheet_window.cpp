#include "platform/windows/calendar/todo_sheet_window.h"
#include "core/todo/task_port.h"
#include "platform/windows/calendar/calendar_todo_ui.h"
#include "platform/windows/rounded_window_surface.h"
#include "platform/windows/widget_ui/LumeWidgetColorPicker.h"
#include "platform/windows/widget_ui/window_layer_policy.h"
#include <utility>

namespace lume::platform::windows {
namespace {
using Colors = TodoSheetWindow::CountdownAppearance;
struct Host {
    todo_ui::Surface surface;
    todo::Scope scope;
    std::string id;
    TodoSheetWindow::Save save;
    TodoSheetWindow::Closed closed;
    TodoSheetWindow::Now now;
    todo::Millis opened;
};
struct Config {
    todo_ui::NativePanel panel;
    Host* host;
    void (*free)(Host*);
    void (*closed)(Host*);
    bool (*now)(Host*,todo::Millis*);
    int (*send)(Host*,todo::CommandType,const todo::bridge::Edit*);
    bool (*color)(HWND,unsigned*,unsigned*,COLORREF);
    void (*scale)(Host*,unsigned);
    HINSTANCE instance;
    HWND owner;
    RECT bounds;
    unsigned dpi;
    bool countdown;
    Colors appearance;
};
static_assert(sizeof(Config)==256 && sizeof(Colors)==24);
extern "C" {
void lens_sheet_language(bool);
void* lens_calendar_sheet_seed(todo::bridge::Port,todo::Millis,const todo::Schedule*,const todo::bridge::View*);
const void* lens_sheet_new(const Config*,void*);
bool lens_sheet_open(const void*);
void lens_sheet_free(const void*,bool,bool);
HWND lens_sheet_handle(const void*);
bool lens_sheet_appearance(const void*,Colors*);
bool lens_sheet_receive(HWND,const char*,std::size_t);
}
int Send(Host* host,todo::CommandType kind,const todo::bridge::Edit* patch){
    try{
        todo::Command cmd;
        cmd.scope=host->scope;
        cmd.id=host->id;
        cmd.type=kind;
        patch->Apply(cmd.patch);
        const auto result=host->save(cmd);
        return result.ok?0:result.error==todo::Error::None?-1:static_cast<int>(result.error);
    } catch(...){return -1;}
}
bool Pick(HWND window,unsigned* rgb,unsigned* alpha,COLORREF fallback){
    LumeWidgetColor color{static_cast<BYTE>(*rgb>>16),static_cast<BYTE>(*rgb>>8),static_cast<BYTE>(*rgb),static_cast<BYTE>(*alpha)};
    if(!LumeWidgetColorPicker::Show(window,color,fallback))return false;
    *rgb=(color.red<<16)|(color.green<<8)|color.blue;
    *alpha=color.alpha;
    return true;
}
todo_ui::NativePanel Panel(todo_ui::Surface& s){
    s.foreground=RGB(241,241,242);
    s.accent=RGB(91,123,234);
    DeleteObject(s.background);
    DeleteObject(s.editBackground);
    s.background=CreateSolidBrush(RGB(28,28,32));
    s.editBackground=CreateSolidBrush(RGB(38,38,43));
    auto panel=todo_ui::BorrowPanel(s,[](void*,unsigned dpi){
        calendar::Preferences prefs;
        prefs.ActiveAppearance().textColor.rgb=0xffffff;
        prefs.ActiveAppearance().material=calendar::Material::Solid;
        return todo_ui::BorrowSurface(*new todo_ui::Surface(dpi,prefs));
    });
    panel.registerEditor=[](HWND window,HWND owner){window_layer::Register(window,window_layer::Kind::ExplicitTool,owner);};
    panel.surface.roundWindow=[](HWND window,float radius){ConfigureRoundedWindow(window,radius,true);};
    return panel;
}
}
struct TodoSheetWindow::Impl {
    const void* handle=nullptr;
    ~Impl(){lens_sheet_free(handle,false,false);}
};
TodoSheetWindow::TodoSheetWindow()=default;
TodoSheetWindow::~TodoSheetWindow()=default;
void TodoSheetWindow::SetEnglish(bool value){lens_sheet_language(value);}
bool TodoSheetWindow::Open(HINSTANCE instance,HWND owner,RECT bounds,unsigned dpi,const calendar::Preferences&,
    const todo::ILocalTimePort& time,todo::Command seed,todo::Millis now,std::optional<todo::TaskView> existing,
    Save save,Closed closed,Now provider,Mode mode,std::optional<CountdownAppearance> colors) {
    if(IsOpen()){SetForegroundWindow(Handle());return true;}
    if(!IsWindow(owner)||!dpi||!save||bounds.right<=bounds.left||bounds.bottom<=bounds.top||
        (seed.type==todo::CommandType::Update&&!existing)||(seed.type==todo::CommandType::Add&&!seed.patch.schedule)||
        (mode==Mode::Countdown&&!existing))return false;
    std::vector<todo::bridge::Step> steps;
    std::optional<todo::bridge::View> view;
    if(existing)view.emplace(*existing,steps);
    impl_=std::make_shared<Impl>();
    calendar::Preferences prefs;
    prefs.ActiveAppearance().textColor.rgb=0xffffff;
    auto* host=new Host{todo_ui::Surface(dpi,prefs),std::move(seed.scope),existing?existing->id:std::string{},
        std::move(save),std::move(closed),std::move(provider),now};
    const Config cfg{
        Panel(host->surface),host,[](Host* h){delete h;},
        [](Host* h){try{if(auto cb=std::move(h->closed))cb();}catch(...){}},
        [](Host* h,todo::Millis* t){try{*t=h->now?h->now():h->opened;return true;}catch(...){return false;}},
        Send,Pick,[](Host* h,unsigned dpi){h->surface.dpi=dpi;},
        instance,owner,bounds,dpi,mode==Mode::Countdown,colors.value_or(Colors{})
    };
    auto* model=lens_calendar_sheet_seed({&time},now,todo::bridge::Ptr(seed.patch.schedule),todo::bridge::Ptr(view));
    impl_->handle=lens_sheet_new(&cfg,model);
    return lens_sheet_open(impl_->handle);
}
void TodoSheetWindow::Close(bool restore){if(auto p=std::move(impl_))lens_sheet_free(std::exchange(p->handle,nullptr),restore,true);}
HWND TodoSheetWindow::Handle()const noexcept{return impl_?lens_sheet_handle(impl_->handle):nullptr;}
bool TodoSheetWindow::IsOpen()const noexcept{return Handle()!=nullptr;}
std::optional<TodoSheetWindow::CountdownAppearance> TodoSheetWindow::CountdownColors()const{
    Colors colors;
    if(impl_&&lens_sheet_appearance(impl_->handle,&colors))return colors;
    return std::nullopt;
}
bool TodoSheetWindow::Receive(std::string_view m){return Receive(Handle(),m);}
bool TodoSheetWindow::Receive(HWND w,std::string_view m){return lens_sheet_receive(w,m.data(),m.size());}
} // namespace lume::platform::windows
