#include "apps/shell/almanac_session.h"
#include "apps/shell/widget_panel.h"
#include "platform/windows/almanac/almanac_view.h"

namespace lume::shell {
using namespace platform::windows;
namespace {
constexpr widget::Limits Limits{400,190,320,152,720,720};
extern "C" bool lens_panel_event(const widget_panel::Panel*,HWND,UINT,WPARAM,LPARAM,LRESULT*);
}
struct AlmanacSession::Impl : widget_panel::Owner {
    Now now;
    AlmanacView view;
    NativeWidgetWindow window;
    Impl(HINSTANCE instance,std::string path,Notify callback,std::function<void()> settings,
         settings::IFileStore* files,Now clock)
        :Owner(std::move(callback),std::move(settings)),now(std::move(clock)),
         window(instance,L"Lens 黄历",Limits,Ports()){
        Bind(window,path,files,Date,Input);
    }
    ~Impl(){Release();}
    static bool Date(void* ctx,SYSTEMTIME* value) noexcept {
        auto& self=*static_cast<Impl*>(static_cast<Owner*>(ctx));
        try {
            if(self.now)*value=self.now();else GetLocalTime(value);
            const auto before=self.view.Revision();
            self.view.SetDate({value->wYear,value->wMonth,value->wDay});
            return self.view.Revision()!=before;
        }catch(...){return false;}
    }
    static int Input(void* ctx,int op,int row,float x,float y) noexcept {
        auto& v=static_cast<Impl*>(static_cast<Owner*>(ctx))->view;
        switch(op){
            case 0:return v.ActivityAt(x,y);
            case 1:v.Focus(row);break;
            case 2:return v.Scroll(row,x,y!=0);
            case 3:v=AlmanacView{};break;
        }
        return 0;
    }
    WidgetWindowPorts Ports(){
        auto ports=Common();
        ports.draw=[this](WidgetCanvas& c,float w,float h){view.Draw(c,w,h);};
        ports.panels=[this](float w,float h){return view.Panels(w,h);};
        ports.event=[this](HWND h,UINT m,WPARAM w,LPARAM l)->std::optional<LRESULT>{
            LRESULT result{};
            if(handle&&lens_panel_event(handle,h,m,w,l,&result))return result;
            return {};
        };
        ports.glassScope=glass_scope::Almanac;
        ports.createLabel=L"新建黄历";
        return ports;
    }
};
AlmanacSession::AlmanacSession(HINSTANCE instance,std::string path,Notify notify,std::function<void()> settings,settings::IFileStore* files,Now now):
    impl_(std::make_unique<Impl>(instance,std::move(path),std::move(notify),std::move(settings),files,std::move(now))){}
AlmanacSession::~AlmanacSession()=default;
bool AlmanacSession::Restore(){return impl_->Restore();}
void AlmanacSession::SetMaterialSelectionHandler(MaterialSelectionHandler handler){impl_->materialSelection=std::move(handler);}
void AlmanacSession::SetCreateHandler(std::function<void()> handler){impl_->create=std::move(handler);}
void AlmanacSession::SetGlassScope(uint32_t scope){impl_->window.SetGlassScope(scope);}
std::optional<std::wstring> AlmanacSession::HandlePage(ui::PageCommand command){return impl_->HandlePage(command);}
std::wstring AlmanacSession::State()const{return impl_->State();}
void AlmanacSession::Shutdown(){impl_->Shutdown();}
bool AlmanacSession::Running()const{return impl_->Running();}
HWND AlmanacSession::Handle()const{return impl_->window.Handle();}
const widget::Preferences& AlmanacSession::Snapshot()const{return impl_->Snapshot();}
calendar::Date AlmanacSession::DisplayedDate()const{return impl_->view.Date();}
unsigned AlmanacSession::DataRevision()const{return impl_->view.Revision();}
}
