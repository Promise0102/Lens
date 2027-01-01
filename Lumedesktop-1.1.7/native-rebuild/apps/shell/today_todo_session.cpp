#include "apps/shell/today_todo_session.h"
#include "apps/shell/widget_session_common.h"
#include "apps/shell/picker_graphics.h"
#include "core/widget/widget_preferences_store.h"
#include "platform/windows/local_settings_file_store.h"
#include "platform/windows/today_todo/today_todo_view.h"
#include "platform/windows/widget_ui/native_widget_window.h"
#include "platform/windows/calendar/todo_sheet_window.h"
#include <windowsx.h>
#include <algorithm>
#include <array>
#include "core/todo/todo_time.h"
#include "platform/windows/widget_ui/LumeWidgetMenu.h"
#include "platform/windows/widget_ui/LumeWidgetColorPicker.h"
#include <utility>
namespace lume::shell {
using namespace platform::windows;
namespace {
// It can be dragged narrower than the other widgets, down to 220 DIP.
constexpr widget::Limits Limits{400,190,220,152,720,720};
constexpr UINT_PTR DateTimer=0xA11;
using widget::bridge::Str;
using widget::bridge::Text;
struct Member{void* ctx;widget::Preferences prefs;};
using Group=std::array<Member,32>;
struct Gesture{
    calendar::Date day;Str key;std::uint64_t generation;Str task;
    std::int64_t revision,updated;bool done,projected;
};
Gesture Row(calendar::Date date,const todo::Scope& scope,const todo::TaskView& task){
    return {date,Text(scope.accountKey),scope.generation,Text(task.id),task.revision,task.updatedAt,task.completed,task.projected};
}
extern "C" {
void lens_today_extra(const Group*,unsigned,widget_paint::Writer);
unsigned lens_today_selected(const Group*,unsigned);
unsigned lens_today_available(const Group*);
int lens_today_group(const Group*,ui::PageCommand,unsigned,bool,widget::Limits,bool (*)(void*,const widget::Preferences*));
int lens_today_resolve(const Gesture*,const Gesture*,unsigned,bool);
int lens_today_menu(unsigned);
RECT lens_today_editor(RECT,RECT,unsigned);
widget::Preferences lens_today_spawn(widget::Limits,const widget::Preferences*,const widget::Preferences*,unsigned,unsigned,const RECT*);
}
}
struct TodayTodoSession::Impl {
    Impl(HINSTANCE instance,std::string path,Notify notify,std::function<void()> settings,
         CalendarTodoPort todos,settings::IFileStore* files,
         std::function<void(const std::string&,calendar::Date,HWND)> openTodoEditor,Impl* owner=nullptr,unsigned slot=0):
        root(owner?owner:this),externalFiles(files),instance(instance),path(std::move(path)),notify(std::move(notify)),openSettings(std::move(settings)),
        todos(std::move(todos)),openTodoEditor(std::move(openTodoEditor)),
        slot(slot),
        store(files?*files:localFiles,Limits),loaded(store.Load(this->path)),prefs(loaded.value),
        window(instance,L"Lens 今日待办",Limits,lume::platform::windows::WithGlassScope(WidgetWindowPorts{
            [this](WidgetCanvas& c,float w,float h){view.Draw(c,w,h);},
            [this](WidgetAction a,const auto& bounds){Native(a,bounds);},
            {},
            [this]{if(!stopped&&!applying&&this->notify)this->notify(State(),false);},
            [this](HWND h,UINT m,WPARAM w,LPARAM l){return Event(h,m,w,l);},
            {},
            [this](float x,float y){return view.ActionAt(x,y)!=TodayTodoAction::None;},
            false,false,false // No hover close button; close remains in the context menu/settings.
        },glass_scope::ForInstance(glass_scope::TodayTodo,slot))){}
    ~Impl(){Shutdown();}
    Group Members()const{
        Group group{};
        group[0]={const_cast<Impl*>(this),prefs};
        for(const auto& child:children)if(child)group[child->slot]={child.get(),child->prefs};
        return group;
    }
    Impl& Selected(){
        const auto group=Members();
        return *static_cast<Impl*>(group[lens_today_selected(&group,selectedSlot)].ctx);
    }
    const Impl& Selected()const{return const_cast<Impl*>(this)->Selected();}
    void Select(unsigned index){
        selectedSlot=index;
        explicitlySelected=true;
        if(glassChanged)glassChanged();
    }
    uint32_t Scope()const{return glass_scope::ForInstance(glass_scope::TodayTodo,slot);}
    std::wstring State(bool applied=false,bool saved=false)const {
        if(root!=this)return root->State(applied,saved);
        const auto group=Members();
        const auto& shown=*static_cast<Impl*>(group[lens_today_selected(&group,selectedSlot)].ctx);
        const auto& look=shown.prefs;
        auto visibleError=error;
        if(visibleError.empty())for(const auto& child:children)if(child&&child->prefs.enabled&&!child->error.empty()){visibleError=child->error;break;}
        std::wstring extra;
        lens_today_extra(&group,selectedSlot,widget_paint::To(&extra));
        return widget_session::StateJson({"todayTodo",Enabled(),Running(),look.locked,widget_session::Material(look,true),
            shown.window.MaterialState(),shown.loaded.state,visibleError,look.width,look.height,applied,saved&&visibleError.empty()},extra);
    }
    // The settings page's 组件颜色: like the calendar's, the panel colour,
    // and choosing one switches to the solid material.
    std::wstring EditColor(HWND owner){
        if(root!=this)return root->EditColor(owner);
        if(stopped||applying||!owner||!IsWindow(owner))return State();
        auto& target=Selected();
        PickerGraphics graphics;
        const int panel=target.prefs.panelColor;
        LumeWidgetColor color{static_cast<BYTE>((panel>>16)&255),static_cast<BYTE>((panel>>8)&255),static_cast<BYTE>(panel&255),255};
        if(!graphics.Ready()||!LumeWidgetColorPicker::Show(owner,color,RGB(44,44,46))||stopped)return State();
        auto next=target.prefs;next.solid=true;next.transparent=false;next.acrylic=false;next.panelColor=(color.red<<16)|(color.green<<8)|color.blue;
        const bool saved=target.Apply(next);return State(true,saved);
    }
    bool Enabled()const{if(prefs.enabled)return true;for(const auto& child:children)if(child&&child->prefs.enabled)return true;return false;}
    bool Running()const{if(window.Handle()&&timer)return true;for(const auto& child:children)if(child&&child->Running())return true;return false;}
    HWND Handle()const{if(window.Handle())return window.Handle();for(const auto& child:children)if(child&&child->window.Handle())return child->window.Handle();return nullptr;}
    settings::IFileStore& Files(){return externalFiles?*externalFiles:localFiles;}
    void Refresh(){
        if(root==this)for(auto& child:children)if(child)child->Refresh();
        if(stopped||refreshing||!window.Handle())return;
        refreshing=true;
        const auto previous=view.Scope();
        if(todos.time&&todos.now&&todos.read)view.Update(todos.read(),*todos.time,todos.now());
        if(previous.accountKey!=view.Scope().accountKey||previous.generation!=view.Scope().generation)editor.Close(false);
        refreshing=false;window.Paint();
    }
    bool CheckDate(){
        if(!todos.time||!todos.now)return false;
        if(todos.refreshTime)todos.refreshTime();
        const auto local=todos.time->ToLocal(todos.now());
        if(!local)return false;
        if(view.Date()!=local->date)Refresh();
        const auto delay=widget_session::lens_widget_midnight(local->hour,local->minute,local->second,local->millisecond);
        timer=SetTimer(window.Handle(),DateTimer,delay,nullptr)!=0;
        return timer;
    }
    void StopRuntime(){
        editor.Close(false);
        if(const auto hwnd=window.Handle())KillTimer(hwnd,DateTimer);
        timer=false;pressed.reset();pressedHit=-1;window.Stop();view=TodayTodoView{};
    }
    bool Runtime(const widget::Preferences& value){
        if(!value.enabled){StopRuntime();return window.Configure(value);}
        // Have real data ready for the first paint, before showing the window.
        if(!todos.time||!todos.now||!todos.read)return false;
        view.Update(todos.read(),*todos.time,todos.now());
        if(!window.Configure(value)||!window.Start())return false;
        if(!CheckDate()){StopRuntime();return false;}
        return true;
    }
    bool Restore(){
        if(stopped)return false;
        bool restored=true;
        if(root==this){
            if(!childrenLoaded&&!path.empty()){
                childrenLoaded=true;
                for(std::size_t i=0;i<children.size();++i){const auto childPath=path+".instance-"+std::to_string(i+1)+".json";
                    if(Files().Exists(childPath)||Files().Exists(childPath+".bak"))
                        children[i]=std::make_unique<Impl>(instance,childPath,notify,openSettings,todos,&Files(),openTodoEditor,this,static_cast<unsigned>(i+1));
                }
            }
            for(auto& child:children)if(child&&!child->Restore())restored=false;
        }
        applying=true;const bool ok=Runtime(prefs);applying=false;
        if(!ok){const bool layer=window.PlacementFailed();StopRuntime();error=layer?L"layer":L"runtime";}
        return ok&&restored;
    }
    bool Apply(widget::Preferences next){
        if(stopped||applying)return false;
        return widget_session::Apply(window,prefs,next,Limits,loaded.state,applying,error,true,
            [this](const auto& p,bool){return Runtime(p);},[this](const auto& p){return store.Save(path,p);});
    }
    std::optional<std::wstring> HandlePage(ui::PageCommand command){
        if(stopped||applying)return {};
        const auto group=Members();
        const auto result=lens_today_group(&group,command,selectedSlot,explicitlySelected,Limits,
            [](void* context,const widget::Preferences* next) noexcept {
                try{return static_cast<Impl*>(context)->Apply(*next);}catch(...){return false;}
            });
        if(!result)return {};
        if(result>=100){Select(static_cast<unsigned>(result-100));return State();}
        if(result==6)return State();
        if(result==3)error=L"rollback";
        if(result==2&&error.empty())error=L"save";
        if(result==1&&glassChanged)glassChanged();
        return State(true,result==1||result==4);
    }
    std::optional<std::wstring> HandleMaterialSelection(ui::PageCommand command,HWND source){
        if(root!=this)return root->HandleMaterialSelection(command,source);
        if(stopped||applying||!source)return {};
        auto* target=window.Handle()==source?this:nullptr;
        if(!target)for(auto& child:children)if(child&&child->window.Handle()==source){target=child.get();break;}
        if(!target||target->stopped||target->applying)return {};
        return target->HandleAppearance(command);
    }
    std::optional<std::wstring> HandleAppearance(ui::PageCommand command){
        auto next=prefs;
        if(!widget_session::Page("todayTodo",command,next,Limits))return {};
        const bool saved=Apply(next);return State(true,saved);
    }
    void Native(WidgetAction action,const widget::Preferences& bounds){
        if(stopped||applying)return;
        // Children read the root's port, including those created after it was set.
        const auto request=root->materialSelection;
        const auto material=widget_session::Selection("todayTodo",action);
        if(request&&material!=ui::PageCommand::Invalid){request(material,window.Handle());return;}
        if(action==WidgetAction::Settings){
            root->Select(slot);
            if(notify)notify(State(),false);
            if(openSettings)openSettings();
            return;
        }
        const auto next=widget_session::ActionPreferences(action,prefs,bounds,Limits,true);
        if(!next)return;
        const bool ok=Apply(*next);
        if(ok&&action==WidgetAction::Close&&root->glassChanged)root->glassChanged();
        if(notify)notify(State(),!ok);
    }
    std::optional<LRESULT> Event(HWND hwnd,UINT message,WPARAM w,LPARAM l){
        if(stopped)return {};
        if(message==WM_CONTEXTMENU){Context(hwnd,l);return 0;}
        if(message==WM_TIMER&&w!=DateTimer)return {};
        if(message==WM_TIMECHANGE||message==WM_SETTINGCHANGE||message==WM_POWERBROADCAST||message==WM_TIMER){
            if(timer&&!CheckDate()){error=L"runtime";if(notify)notify(State(),false);}
            return message==WM_POWERBROADCAST?TRUE:0;
        }
        if(message==WM_CAPTURECHANGED||message==WM_KILLFOCUS){pressed.reset();pressedHit=-1;return {};}
        if(message==WM_KEYDOWN||message==WM_MOUSEWHEEL){
            float delta{};
            const auto mode=widget_session::lens_widget_scroll_input(false,message,static_cast<unsigned>(w),
                GET_WHEEL_DELTA_WPARAM(w),view.VisibleHeight(),&delta);
            if(!mode)return {};
            if(view.Scroll(delta,mode==2))window.Paint();
            return 0;
        }
        if(message==WM_MOUSEMOVE){
            const auto dpi=GetDpiForWindow(hwnd);const float scale=96.f/(dpi?dpi:96);
            if(view.SetHover(view.Hit(GET_X_LPARAM(l)*scale,GET_Y_LPARAM(l)*scale)))window.Paint();
            TRACKMOUSEEVENT tracking{sizeof(tracking),TME_LEAVE,hwnd,0};TrackMouseEvent(&tracking);
            return {};  // The widget window still handles dragging and its own hover.
        }
        if(message==WM_MOUSELEAVE){if(view.SetHover(-1))window.Paint();return {};}
        if(message!=WM_LBUTTONDOWN&&message!=WM_LBUTTONUP&&message!=WM_LBUTTONDBLCLK)return {};
        const auto dpi=GetDpiForWindow(hwnd);const float scale=96.f/(dpi?dpi:96);
        const float x=GET_X_LPARAM(l)*scale,y=GET_Y_LPARAM(l)*scale;
        const auto hit=view.Hit(x,y);const auto action=view.ActionAt(x,y);
        if(message==WM_LBUTTONDOWN||message==WM_LBUTTONDBLCLK){
            if(hit==-1||(hit>=0&&action==TodayTodoAction::None))return {};
            pressed=view.TaskAt(hit);pressedHit=hit;pressedScope=view.Scope();pressedDate=view.Date();pressedAction=action;
            SetCapture(hwnd);return 0;
        }
        if(pressedHit==-1)return {};
        const auto saved=pressed;const auto savedHit=pressedHit;const auto savedAction=pressedAction;const auto scope=pressedScope;const auto date=pressedDate;
        pressed.reset();pressedHit=-1;if(GetCapture()==hwnd)ReleaseCapture();
        if(hit!=savedHit||action!=savedAction)return 0;
        // Refresh before using a press: a day/scope or row change must cancel it.
        CheckDate();Refresh();const auto current=view.TaskAt(hit);
        if(!saved||!current)return 0;
        const auto old=Row(date,scope,*saved),row=Row(view.Date(),view.Scope(),*current);
        const int effect=lens_today_resolve(&old,&row,0,view.Writable()&&todos.dispatch);
        if(!effect)return 0;
        if(effect==1){OpenEditor(*current);return 0;}
        if(effect<0){view.SetError(L"待办暂不可修改");window.Paint();return 0;}
        todo::Command command;command.scope=view.Scope();command.id=current->id;
        command.type=static_cast<todo::CommandType>(effect);
        Submit(command);return 0;
    }
    todo::CommandResult Submit(const todo::Command& command){
        todo::CommandResult result;result.error=todo::Error::ReadOnly;
        if(stopped||!todos.dispatch)return result;
        try{result=todos.dispatch(command);}catch(...){result.error=todo::Error::WriteFailed;}
        if(!stopped){Refresh();view.SetError(result.ok?L"":L"保存失败，请重试");window.Paint();}
        return result;
    }
    void OpenEditor(std::optional<todo::TaskView> task={}){
        if(openTodoEditor){openTodoEditor(task?task->id:std::string{},view.Date(),window.Handle());return;}
        if(editor.IsOpen()){SetForegroundWindow(editor.Handle());return;}
        if(!todos.time||!todos.now||!todos.read)return;
        const auto snapshot=todos.read();
        const auto found=std::find_if(snapshot.tasks.begin(),snapshot.tasks.end(),[&](const auto& t){return task&&t.id==task->id&&!t.deletedAt;});
        if(!snapshot.writable||(task&&found==snapshot.tasks.end())){view.SetError(L"待办暂不可编辑");window.Paint();return;}
        todo::Command seed;seed.scope=snapshot.scope;std::optional<todo::TaskView> existing;
        if(task){existing=*found;seed.id=found->id;seed.type=todo::CommandType::Update;}
        else {const auto now=todos.now();const auto local=todos.time->ToLocal(now);if(!local)return;
            seed.patch.schedule=todo::DefaultSchedule(local->date,now,*todos.time);
            if(!seed.patch.schedule){view.SetError(L"日期不可用");window.Paint();return;}}

        const auto hwnd=window.Handle();const auto dpi=GetDpiForWindow(hwnd);
        RECT owner{};GetWindowRect(hwnd,&owner);MONITORINFO monitor{sizeof(monitor)};
        if(!GetMonitorInfoW(MonitorFromWindow(hwnd,MONITOR_DEFAULTTONEAREST),&monitor))return;
        const auto host=lens_today_editor(monitor.rcWork,owner,dpi);
        calendar::Preferences appearance;
        appearance.ActiveAppearance().material=prefs.acrylic?calendar::Material::Acrylic:prefs.frosted?calendar::Material::FrostedGlass:calendar::Material::LiquidGlass;
        const auto guard=alive;
        const bool ok=editor.Open(instance,hwnd,host,dpi,appearance,*todos.time,seed,todos.now(),existing,
            [this,guard](const todo::Command& command){
                if(!*guard){todo::CommandResult result;result.error=todo::Error::StaleScope;return result;}
                return Submit(command);
            },[this,guard]{if(*guard&&!stopped)Refresh();},todos.now);
        if(!ok){view.SetError(L"编辑窗口打开失败");window.Paint();}
    }
    bool CanCreate()const{
        const auto group=root->Members();
        return lens_today_available(&group)!=0;
    }
    void NewList(Impl& source){
        if(root!=this){root->NewList(source);return;}
        if(stopped||path.empty()||!source.window.Handle())return;
        const auto group=Members();
        if(const unsigned freeSlot=lens_today_available(&group)){
            const auto i=freeSlot-1;
            if(!children[i])children[i]=std::make_unique<Impl>(instance,path+".instance-"+std::to_string(i+1)+".json",
                notify,openSettings,todos,&Files(),openTodoEditor,this,static_cast<unsigned>(i+1));
            const auto bounds=source.window.Bounds();
            const auto handle=source.window.Handle();
            MONITORINFO monitor{sizeof(monitor)};
            const auto work=GetMonitorInfoW(MonitorFromWindow(handle,MONITOR_DEFAULTTONEAREST),&monitor)?&monitor.rcWork:nullptr;
            const auto next=lens_today_spawn(Limits,&source.prefs,&bounds,freeSlot,GetDpiForWindow(handle),work);
            const bool ok=children[i]->Apply(next);
            if(ok&&glassCopy)glassCopy(source.Scope(),children[i]->Scope());
            if(ok)error.clear();
            if(!ok){source.view.SetError(L"新建清单失败");source.window.Paint();error=children[i]->error;}
            if(notify)notify(State(),!ok);return;
        }
        source.view.SetError(L"清单数量已达上限");source.window.Paint();
    }
    void Context(HWND hwnd,LPARAM l){
        if(menuOpen||applying||editor.IsOpen())return;
        POINT point{GET_X_LPARAM(l),GET_Y_LPARAM(l)};if(point.x==-1&&point.y==-1)GetCursorPos(&point);
        POINT local=point;ScreenToClient(hwnd,&local);const auto dpi=GetDpiForWindow(hwnd);const float scale=96.f/(dpi?dpi:96);
        CheckDate();Refresh();const auto selected=view.TaskAt(view.Hit(local.x*scale,local.y*scale));
        const auto scope=view.Scope();const auto day=view.Date();
        menuOpen=true;const auto command=LumeWidgetMenu::ShowTodayTodo(hwnd,point,selected.has_value(),
            view.Writable(),CanCreate(),prefs.frosted,prefs.locked,prefs.solid,prefs.transparent,true,prefs.acrylic);menuOpen=false;
        if(stopped||!window.Handle()||!prefs.enabled)return;
        if(command==52){OpenEditor();return;}
        if(command==53){root->NewList(*this);return;}
        if(command==50||command==51){
            CheckDate();Refresh();
            if(!selected||!todos.read)return;
            const auto snapshot=todos.read();const auto found=std::find_if(snapshot.tasks.begin(),snapshot.tasks.end(),[&](const auto& t){return t.id==selected->id&&!t.deletedAt;});
            if(found==snapshot.tasks.end())return;
            const auto old=Row(day,scope,*selected),row=Row(view.Date(),snapshot.scope,*found);
            const auto effect=lens_today_resolve(&old,&row,command,snapshot.writable);
            if(!effect)return;
            if(effect==1){OpenEditor(*found);return;}
            todo::Command remove;remove.scope=snapshot.scope;remove.id=found->id;remove.type=todo::CommandType::Delete;Submit(remove);return;
        }
        const int action=lens_today_menu(command);
        if(action>=0)Native(static_cast<WidgetAction>(action),window.Bounds());
    }
    void Shutdown(){if(stopped)return;stopped=true;*alive=false;for(auto& child:children)if(child)child->Shutdown();StopRuntime();}
    Impl* root;settings::IFileStore* externalFiles;bool childrenLoaded=false,menuOpen=false;
    HINSTANCE instance;std::string path;Notify notify;std::function<void()> openSettings;CalendarTodoPort todos;
    std::function<void(const std::string&,calendar::Date,HWND)> openTodoEditor;MaterialSelectionHandler materialSelection;
    unsigned slot=0,selectedSlot=0;
    bool explicitlySelected=false;
    std::function<void(uint32_t,uint32_t)> glassCopy;
    std::function<void()> glassChanged;
    TodoSheetWindow editor;std::shared_ptr<bool> alive=std::make_shared<bool>(true);
    LocalSettingsFileStore localFiles;widget::PreferencesStore store;widget::LoadedPreferences loaded;widget::Preferences prefs;
    TodayTodoView view;bool stopped=false,applying=false,timer=false,refreshing=false;
    std::optional<todo::TaskView> pressed;int pressedHit=-1;TodayTodoAction pressedAction=TodayTodoAction::None;todo::Scope pressedScope;calendar::Date pressedDate{};std::wstring error;
    NativeWidgetWindow window;
    std::array<std::unique_ptr<Impl>,31> children;
};
TodayTodoSession::TodayTodoSession(HINSTANCE instance,std::string path,Notify notify,std::function<void()> settings,CalendarTodoPort todos,settings::IFileStore* files,
    std::function<void(const std::string&,calendar::Date,HWND)> openTodoEditor):
    impl_(std::make_unique<Impl>(instance,std::move(path),std::move(notify),std::move(settings),std::move(todos),files,std::move(openTodoEditor))){}
TodayTodoSession::~TodayTodoSession()=default;
bool TodayTodoSession::Restore(){return impl_->Restore();}
void TodayTodoSession::SetMaterialSelectionHandler(MaterialSelectionHandler handler){impl_->root->materialSelection=std::move(handler);}
void TodayTodoSession::SetGlassHandlers(std::function<void(uint32_t,uint32_t)> copy,std::function<void()> changed){
    impl_->glassCopy=std::move(copy);impl_->glassChanged=std::move(changed);
}
uint32_t TodayTodoSession::SelectedGlassScope()const{return impl_->Selected().Scope();}
std::optional<std::wstring> TodayTodoSession::HandleMaterialSelection(ui::PageCommand command,HWND source){return impl_->HandleMaterialSelection(command,source);}
std::optional<std::wstring> TodayTodoSession::HandlePage(ui::PageCommand command){return impl_->HandlePage(command);}
std::wstring TodayTodoSession::EditColor(HWND owner){return impl_->EditColor(owner);}
std::wstring TodayTodoSession::State()const{return impl_->State();}
void TodayTodoSession::Shutdown(){impl_->Shutdown();}
bool TodayTodoSession::Running()const{return impl_->Running();}
HWND TodayTodoSession::Handle()const{return impl_->Handle();}
const widget::Preferences& TodayTodoSession::Snapshot()const{return impl_->prefs;}
calendar::Date TodayTodoSession::DisplayedDate()const{return impl_->view.Date();}
void TodayTodoSession::Refresh(){impl_->Refresh();}
}
