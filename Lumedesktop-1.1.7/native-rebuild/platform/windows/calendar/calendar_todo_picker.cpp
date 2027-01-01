#include "platform/windows/calendar/calendar_todo_picker.h"
#include "platform/windows/calendar/calendar_todo_ui.h"
#include <utility>

namespace lume::platform::windows {
namespace {
// The Rust window retains this adapter until the last synchronous callback
// returns. No HWND state, input data or active control is kept in the adapter.
struct Callbacks {
    todo_ui::Surface surface;
    CalendarTodoPicker::DateChanged date;
    CalendarTodoPicker::CurrentTime now;
    CalendarTodoPicker::ReminderChanged reminder;
    CalendarTodoPicker::ChoiceChanged choice;
    Callbacks(unsigned dpi,const calendar::Preferences& prefs):surface(dpi,prefs){}
};
struct Binding {
    todo_ui::NativeSurface surface;
    Callbacks* context;
    void (*release)(Callbacks*);
    bool (*date)(Callbacks*,todo::LocalDateTime);
    bool (*now)(Callbacks*,todo::LocalDateTime*);
    void (*reminder)(Callbacks*,bool,todo::Millis);
    void (*choice)(Callbacks*,int);
};
struct Params {
    Binding binding;
    HINSTANCE instance;
    HWND owner,trigger;
    RECT host;
    unsigned dpi;
    bool numeric,opaque;
    todo::LocalDateTime value{},today{};
    int reminder=0;
    todo::Millis lead=0;
    const wchar_t* const* labels=nullptr;
    int count=0,chosen=-1;
};
static_assert(sizeof(todo::LocalDateTime)==28 && sizeof(Params)==280);
static_assert(static_cast<int>(todo::ReminderKind::None)==0&&static_cast<int>(todo::ReminderKind::Relative)==1);
extern "C" {
const void* lens_picker_new(const Params*);
bool lens_picker_open(const void*,const Params*);
void lens_picker_free(const void*,bool);
HWND lens_picker_window(const void*);
}
Binding Bind(Callbacks* c) {
    return {todo_ui::BorrowSurface(c->surface),c,
        [](Callbacks* s){delete s;},
        [](Callbacks* s,todo::LocalDateTime t){return !s->date||s->date(t);},
        [](Callbacks* s,todo::LocalDateTime* t){
            if(!s->now)return true;
            const auto value=s->now();
            if(!value)return false;
            *t=*value;
            return true;
        },
        [](Callbacks* s,bool none,todo::Millis millis){
            if(s->reminder)s->reminder({none?todo::ReminderKind::None:todo::ReminderKind::Relative,millis,0,false});
        },
        [](Callbacks* s,int index){if(s->choice)s->choice(index);}
    };
}
}
struct CalendarTodoPicker::Impl {
    const void* handle=nullptr;
    ~Impl(){lens_picker_free(handle,false);}
};
CalendarTodoPicker::CalendarTodoPicker(bool opaque):opaque_(opaque){}
CalendarTodoPicker::~CalendarTodoPicker(){Close();}
bool CalendarTodoPicker::OpenDate(HINSTANCE instance,HWND owner,HWND trigger,RECT host,unsigned dpi,
    const calendar::Preferences& prefs,todo::LocalDateTime value,todo::LocalDateTime now,DateChanged callback,CurrentTime clock) {
    Close();
    impl_=std::make_shared<Impl>();
    auto binding=Bind(new Callbacks(dpi,prefs));
    binding.context->date=std::move(callback);
    binding.context->now=std::move(clock);
    const Params params{binding,instance,owner,trigger,host,dpi,false,opaque_,value,now};
    impl_->handle=lens_picker_new(&params);
    return lens_picker_open(impl_->handle,&params);
}
bool CalendarTodoPicker::OpenReminder(HINSTANCE instance,HWND owner,HWND trigger,RECT host,unsigned dpi,
    const calendar::Preferences& prefs,todo::ReminderDraft value,ReminderChanged callback) {
    Close();
    impl_=std::make_shared<Impl>();
    auto binding=Bind(new Callbacks(dpi,prefs));
    binding.context->reminder=std::move(callback);
    const Params params{binding,instance,owner,trigger,host,dpi,true,opaque_,{},{},static_cast<int>(value.kind),value.leadMilliseconds};
    impl_->handle=lens_picker_new(&params);
    return lens_picker_open(impl_->handle,&params);
}
bool CalendarTodoPicker::OpenChoice(HINSTANCE instance,HWND owner,HWND trigger,RECT host,unsigned dpi,
    const calendar::Preferences& prefs,std::vector<std::wstring> options,int chosen,ChoiceChanged callback) {
    Close();
    if(options.empty())return false;
    std::vector<const wchar_t*> labels;
    labels.reserve(options.size());
    for(const auto& label:options)labels.push_back(label.c_str());
    impl_=std::make_shared<Impl>();
    auto binding=Bind(new Callbacks(dpi,prefs));
    binding.context->choice=std::move(callback);
    const Params params{binding,instance,owner,trigger,host,dpi,false,opaque_,{},{},0,0,labels.data(),static_cast<int>(labels.size()),chosen};
    impl_->handle=lens_picker_new(&params);
    return lens_picker_open(impl_->handle,&params);
}
void CalendarTodoPicker::Close(bool restore){
    if(auto p=std::move(impl_))lens_picker_free(std::exchange(p->handle,nullptr),restore);
}
HWND CalendarTodoPicker::Handle() const noexcept{return impl_?lens_picker_window(impl_->handle):nullptr;}
bool CalendarTodoPicker::IsOpen() const noexcept{return Handle()!=nullptr;}
}
