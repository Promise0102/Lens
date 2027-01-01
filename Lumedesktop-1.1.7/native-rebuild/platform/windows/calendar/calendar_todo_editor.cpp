#include "platform/windows/calendar/calendar_todo_editor.h"
#include "platform/windows/calendar/calendar_todo_ui.h"
#include "core/todo/task_port.h"
#include <utility>

namespace lume::platform::windows {
namespace {
// The host supplies only C++ model conversion, the clock and the native
// material lease. The edit remains owned by Rust throughout its lifetime.
struct Callbacks {
    todo_ui::Surface surface;
    calendar::Preferences preferences;
    todo::Command seed;
    todo::Millis now;
    CalendarTodoEditor::Save save;
    CalendarTodoEditor::Closed closed;
    CalendarTodoEditor::Now clock;
};
struct Config {
    todo_ui::NativePanel panel;
    Callbacks* context;
    void (*release)(Callbacks*);
    void (*closed)(Callbacks*);
    bool (*save)(Callbacks*,const todo::bridge::Edit*);
    bool (*now)(Callbacks*,todo::Millis*);
    HINSTANCE instance;
    HWND owner;
    RECT host;
    unsigned dpi;
    bool editing;
};
static_assert(sizeof(Config)==216);
extern "C" {
void* lens_calendar_editor_seed(todo::bridge::Port,const todo::bridge::Edit*,todo::Millis,const todo::bridge::View*);
const void* lens_editor_new(const Config*,void*);
bool lens_editor_open(const void*);
void lens_editor_free(const void*,bool,bool);
HWND lens_editor_window(const void*);
}
bool Submit(Callbacks* c,const todo::bridge::Edit* edit) {
    try {
        auto command=c->seed;
        // A missing optional in the validated patch means "leave unchanged".
        command.patch.reminder.reset();
        command.patch.recurrence.reset();
        edit->Apply(command.patch);
        return c->save(command).ok;
    }catch(...){return false;}
}
}
struct CalendarTodoEditor::Impl {
    const void* handle=nullptr;
    ~Impl(){lens_editor_free(handle,false,false);}
};
CalendarTodoEditor::CalendarTodoEditor()=default;
CalendarTodoEditor::~CalendarTodoEditor()=default;
bool CalendarTodoEditor::Open(HINSTANCE instance,HWND owner,RECT host,unsigned dpi,
    const calendar::Preferences& prefs,const todo::ILocalTimePort& time,todo::Command seed,
    todo::Millis now,std::optional<todo::TaskView> existing,Save save,Closed closed,Now clock) {
    if(IsOpen()||!IsWindow(owner)||!dpi||host.right<=host.left||host.bottom<=host.top||!save)return false;
    impl_=std::make_shared<Impl>();
    std::vector<todo::bridge::Step> patchSteps,viewSteps;
    std::optional<todo::bridge::View> view;
    if(existing)view.emplace(*existing,viewSteps);
    const bool editing=seed.type==todo::CommandType::Update;
    auto* c=new Callbacks{todo_ui::Surface(dpi,prefs),prefs,std::move(seed),now,std::move(save),std::move(closed),std::move(clock)};
    const Config cfg{
        todo_ui::BorrowPanel(c->surface,[](void* raw,unsigned scale){
            return todo_ui::BorrowSurface(*new todo_ui::Surface(scale,static_cast<Callbacks*>(raw)->preferences));
        }),
        c,[](Callbacks* context){delete context;},
        [](Callbacks* context){if(auto callback=std::move(context->closed))callback();},
        Submit,
        [](Callbacks* context,todo::Millis* out){
            try{*out=context->clock?context->clock():context->now;return true;}catch(...){return false;}
        },
        instance,owner,host,dpi,editing
    };
    const todo::bridge::Edit patch(c->seed.patch,patchSteps);
    auto* draft=lens_calendar_editor_seed({&time},&patch,now,todo::bridge::Ptr(view));
    impl_->handle=lens_editor_new(&cfg,draft);
    return lens_editor_open(impl_->handle);
}
void CalendarTodoEditor::Close(bool restore){
    if(auto p=std::move(impl_))lens_editor_free(std::exchange(p->handle,nullptr),restore,true);
}
HWND CalendarTodoEditor::Handle() const noexcept{return impl_?lens_editor_window(impl_->handle):nullptr;}
bool CalendarTodoEditor::IsOpen() const noexcept{return Handle()!=nullptr;}
}
