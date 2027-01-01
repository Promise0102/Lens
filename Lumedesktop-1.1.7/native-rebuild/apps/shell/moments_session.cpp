#include "apps/shell/moments_session.h"
#include "apps/shell/widget_shell.h"
#include "platform/windows/moments/moments_player.h"
#include "platform/windows/widget_ui/LumeWidgetMenu.h"
#include "platform/windows/widget_ui/widget_corner.h"
#include "core/widget/widget_bridge.h"
#include "platform/windows/widget_ui/widget_paint.h"
#include <shellapi.h>
#include <shobjidl.h>
#include <windowsx.h>
#include <atomic>
#include <cmath>
#include <random>
#include <utility>
namespace lume::shell {
using namespace platform::windows;
namespace {
constexpr UINT_PTR kTick=0x7103;
using widget_paint::Wide;
using widget_paint::Borrow;
using widget::bridge::Files;
using widget::bridge::Text;
using widget::bridge::Str;
using Paths=std::vector<std::wstring>;
constexpr int kStyles=2;
struct List {
    Paths* ctx;
    bool (*push)(Paths*,Wide);
    bool (*same)(Wide,Wide);
};
List Output(Paths& items){
    return {&items,[](Paths* out,Wide v) noexcept {
        try{out->emplace_back(v.ptr,v.size);return true;}catch(...){return false;}
    },[](Wide a,Wide b) noexcept {
        return CompareStringOrdinal(a.ptr,static_cast<int>(a.size),b.ptr,static_cast<int>(b.size),TRUE)==CSTR_EQUAL;
    }};
}
struct Size {unsigned width,height;float radius;};
struct Image {WidgetCanvas& canvas;std::shared_ptr<const WidgetBitmap> frame;};
extern "C" {
void* lens_moments_new(const Files*,Str,List);
void lens_moments_free(void*);
void lens_moments_extra(const void*,widget_paint::Writer);
std::size_t lens_moments_index(const void*);
int lens_moments_style(const void*);
int lens_moments_edit(void*,const Files*,Str,ui::PageCommand,const Wide*,std::size_t,List);
bool lens_moments_tick(void*,unsigned,bool,unsigned,unsigned);
void lens_moments_size(void*,float,float);
void lens_moments_present(const void*,unsigned,float,Size*);
void lens_moments_draw(void*,const widget_paint::Canvas*,bool,bool,Image*,void(*)(Image*,const WidgetRect*));
bool lens_moments_hit(const void*,float,float);
unsigned lens_moments_event(void*,unsigned,float,float);
}
// The system's file chooser, for several photos and videos at once.
std::vector<std::wstring> ChooseFiles(HWND owner){
    std::vector<std::wstring> chosen;
    IFileOpenDialog* dialog=nullptr;
    if(FAILED(CoCreateInstance(CLSID_FileOpenDialog,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(&dialog))))return chosen;
    const COMDLG_FILTERSPEC filters[]{
        {L"照片和视频",L"*.jpg;*.jpeg;*.png;*.bmp;*.gif;*.webp;*.tif;*.tiff;*.heic;*.heif;*.mp4;*.m4v;*.mov;*.wmv;*.avi;*.mkv;*.webm"},
        {L"照片",L"*.jpg;*.jpeg;*.png;*.bmp;*.gif;*.webp;*.tif;*.tiff;*.heic;*.heif"},
        {L"视频",L"*.mp4;*.m4v;*.mov;*.wmv;*.avi;*.mkv;*.webm"}};
    dialog->SetOptions(FOS_FILEMUSTEXIST|FOS_PATHMUSTEXIST|FOS_FORCEFILESYSTEM|FOS_ALLOWMULTISELECT|FOS_DONTADDTORECENT);
    dialog->SetFileTypes(static_cast<UINT>(std::size(filters)),filters);
    dialog->SetTitle(L"添加照片或视频");
    IShellItemArray* results=nullptr;
    if(SUCCEEDED(dialog->Show(owner))&&SUCCEEDED(dialog->GetResults(&results))){
        DWORD count=0;results->GetCount(&count);
        for(DWORD index=0;index<count;++index){
            IShellItem* item=nullptr;PWSTR path=nullptr;
            if(SUCCEEDED(results->GetItemAt(index,&item))){
                if(SUCCEEDED(item->GetDisplayName(SIGDN_FILESYSPATH,&path))){chosen.emplace_back(path);CoTaskMemFree(path);}
                item->Release();
            }
        }
        results->Release();
    }
    dialog->Release();
    return chosen;
}
const std::vector<std::wstring> kStyleNames{L"样式一",L"样式二"};
// The picture an empty widget shows, installed beside the pages. Empty when
// the installation has none; the widget then shows its add button alone.
std::wstring CoverPath(){
    wchar_t module[32768]{};
    const DWORD length=GetModuleFileNameW(nullptr,module,32768);
    if(!length||length>=32768)return {};
    std::wstring path(module,length);
    const auto slash=path.find_last_of(L"\\/");
    if(slash==std::wstring::npos)return {};
    path.resize(slash+1);path+=L"ui\\assets\\moments\\cover.jpg";
    const DWORD attributes=GetFileAttributesW(path.c_str());
    return attributes!=INVALID_FILE_ATTRIBUTES&&!(attributes&FILE_ATTRIBUTE_DIRECTORY)?path:std::wstring{};
}
}
struct MomentsSession::Impl{
    Impl(HINSTANCE instance,std::string path,Notify notify,std::function<void()> settings,settings::IFileStore* files):
        player([this]{
            const HWND hwnd=target.load();
            if(hwnd&&!pending.exchange(true)&&!PostMessageW(hwnd,NativeWidgetWindow::UpdateMessage,0,0))pending=false;
        }),
        shell(instance,std::move(path),std::move(notify),std::move(settings),files,Ports()),
        filePath(shell.Path().empty()?std::string{}:shell.Path()+".media"),
        filesPort(widget::bridge::Port(shell.Files())),
        model(lens_moments_new(&filesPort,Text(filePath),Output(items)),lens_moments_free),
        random(static_cast<unsigned>(GetTickCount64())),cover(CoverPath()){}
    int Style()const{return lens_moments_style(model.get());}
    std::size_t Current()const{return lens_moments_index(model.get());}
    bool Add(const Paths& paths){return Edit(ui::PageCommand::MomentsAdd,paths)>0;}
    WidgetShellPorts Ports(){
        WidgetShellPorts ports;
        ports.type="moments";ports.windowTitle=L"Lens 时光";
        ports.dropFiles=true;
        ports.draw=[this](WidgetCanvas& canvas,float w,float h){Draw(canvas,w,h);};
        ports.menu=[this](HWND owner,POINT point,const widget::Preferences& prefs,bool canCreate){
            return LumeWidgetMenu::ShowPanel(owner,point,{},L"时光样式",kStyleNames,Style(),prefs.frosted,prefs.locked,canCreate?L"新建时光":nullptr,prefs.transparent,true,prefs.acrylic);
        };
        ports.command=[this](UINT command){
            if(command>=LumeWidgetMenu::PanelStyleCommand&&command<LumeWidgetMenu::PanelStyleCommand+kStyles){
                const auto code=static_cast<int>(ui::PageCommand::MomentsStyleFirst)+static_cast<int>(command-LumeWidgetMenu::PanelStyleCommand);
                shell.Notify_(Edit(static_cast<ui::PageCommand>(code))<=0);
            }
        };
        ports.square=[this]{return Style()==2;};
        ports.interactiveAt=[this](float x,float y){return lens_moments_hit(model.get(),x,y);};
        ports.event=[this](HWND hwnd,UINT message,WPARAM w,LPARAM l){return Event(hwnd,message,w,l);};
        ports.update=[this]{pending=false;shell.Paint();};
        ports.visible=[this](bool shown){visible=shown;if(shown)Present();else Rest();};
        ports.running=[this](bool on){
            const HWND hwnd=shell.Handle();
            target=on?hwnd:nullptr;
            if(hwnd){if(on)SetTimer(hwnd,kTick,1000,nullptr);else KillTimer(hwnd,kTick);}
            if(on){lens_moments_event(model.get(),0,0,0);Present();}else Rest();
        };
        ports.extra=[this]{std::wstring s;lens_moments_extra(model.get(),widget_paint::To(&s));return s;};
        ports.resetOwn=[this]{return Edit(ui::PageCommand::MomentsReset)>0;};
        return ports;
    }
    void Draw(WidgetCanvas& canvas,float w,float h){
        lens_moments_size(model.get(),w,h);
        Present();
        Image image{canvas,player.Frame()};
        const auto port=widget_paint::Port(canvas);
        lens_moments_draw(model.get(),&port,image.frame!=nullptr,player.Failed(),&image,
            [](Image* i,const WidgetRect* r) noexcept {
                try{i->canvas.ImageFrame(i->frame,*r);}catch(...){}
            });
    }
    void Rest(){player.Stop();}
    void Present(){
        const HWND hwnd=shell.Handle();
        if(!hwnd||!visible||(items.empty()&&cover.empty())){Rest();return;}
        Size size{};
        lens_moments_present(model.get(),GetDpiForWindow(hwnd),widget_corner::Resolve(shell.GlassScope(),22.f),&size);
        player.Show(items.empty()?cover:items[Current()],size.width,size.height,size.radius);
    }
    std::optional<LRESULT> Event(HWND hwnd,UINT message,WPARAM w,LPARAM l){
        if(message==WM_TIMER){if(w!=kTick)return {};Tick(1);return 0;}
        if(message==WM_DROPFILES){
            const auto drop=reinterpret_cast<HDROP>(w);
            std::vector<std::wstring> paths;
            const UINT count=std::min<UINT>(DragQueryFileW(drop,0xffffffff,nullptr,0),512);
            for(UINT i=0;i<count;++i){
                const UINT length=DragQueryFileW(drop,i,nullptr,0);
                if(!length||length>32767)continue;
                std::wstring value(length+1,L'\0');
                if(DragQueryFileW(drop,i,value.data(),length+1)!=length)continue;
                value.resize(length);paths.push_back(std::move(value));
            }
            DragFinish(drop);
            if(!shell.Busy()&&Add(paths))shell.Notify_();
            return 0;
        }
        if(message!=WM_LBUTTONDOWN&&message!=WM_LBUTTONUP&&message!=WM_MOUSEMOVE&&message!=WM_MOUSELEAVE&&
           message!=WM_CAPTURECHANGED&&message!=WM_LBUTTONDBLCLK)return {};
        const float scale=96.f/static_cast<float>(std::max(48u,GetDpiForWindow(hwnd)));
        const auto effects=lens_moments_event(model.get(),message,GET_X_LPARAM(l)*scale,GET_Y_LPARAM(l)*scale);
        if(effects&2)SetCapture(hwnd);
        if((effects&4)&&GetCapture()==hwnd)ReleaseCapture();
        if(effects&1)shell.Paint();
        if(effects&8){
            const auto chosen=ChooseFiles(hwnd);
            if(!shell.Busy()&&Add(chosen))shell.Notify_();
        }
        if(effects&16)return 0;
        return {};
    }
    void Tick(unsigned seconds){
        if(shell.Running()&&visible&&lens_moments_tick(model.get(),seconds,player.Failed(),player.Plays(),random()))Present();
    }
    int Edit(ui::PageCommand command,const Paths& choices={}){
        std::vector<Wide> names;
        for(const auto& path:choices)names.push_back(Borrow(path));
        Paths next;
        const int effect=lens_moments_edit(model.get(),&filesPort,Text(filePath),command,names.data(),names.size(),Output(next));
        if(effect==-2)shell.SetError(L"save");
        if(effect>=1&&effect<=3)shell.SetError({});
        if(effect==2){items=std::move(next);Present();shell.Paint();}
        if(effect==3&&!shell.Refit())return -1;
        return effect;
    }
    std::optional<std::wstring> HandlePage(ui::PageCommand command,HWND owner){
        using C=ui::PageCommand;
        if(shell.Busy())return {};
        if(command==C::MomentsAdd){
            if(!owner||!IsWindow(owner))return shell.State();
            const auto chosen=ChooseFiles(owner);
            if(shell.Busy()||chosen.empty())return shell.State();
            return shell.State(true,Add(chosen));
        }
        if(command==C::MomentsReset)return shell.HandlePage(command);
        const auto result=Edit(command);
        if(!result)return shell.HandlePage(command);
        return result==5?shell.State():shell.State(true,result>0);
    }
    std::atomic<HWND> target{nullptr};std::atomic<bool> pending{false};
    MomentsPlayer player;  // Before the shell: the window goes first, then the player's thread.
    bool visible=true;
    WidgetShell shell;
    std::string filePath;
    Files filesPort;
    Paths items;
    std::unique_ptr<void,decltype(&lens_moments_free)> model;
    std::mt19937 random;
    std::wstring cover;
};
MomentsSession::MomentsSession(HINSTANCE instance,std::string path,Notify notify,std::function<void()> settings,settings::IFileStore* files):
    impl_(std::make_unique<Impl>(instance,std::move(path),std::move(notify),std::move(settings),files)){}
MomentsSession::~MomentsSession(){impl_->shell.Shutdown();}
bool MomentsSession::Restore(){return impl_->shell.Restore();}
void MomentsSession::SetMaterialSelectionHandler(MaterialSelectionHandler handler){impl_->shell.SetMaterialSelectionHandler(std::move(handler));}
void MomentsSession::SetCreateHandler(std::function<void()> handler){impl_->shell.SetCreateHandler(std::move(handler));}
void MomentsSession::SetGlassScope(uint32_t scope){impl_->shell.SetGlassScope(scope);}
std::optional<std::wstring> MomentsSession::HandlePage(ui::PageCommand command,HWND owner){return impl_->HandlePage(command,owner);}
std::wstring MomentsSession::State()const{return impl_->shell.State();}
void MomentsSession::Shutdown(){impl_->shell.Shutdown();}
bool MomentsSession::Running()const{return impl_->shell.Running();}
HWND MomentsSession::Handle()const{return impl_->shell.Handle();}
const widget::Preferences& MomentsSession::Snapshot()const{return impl_->shell.Preferences();}
bool MomentsSession::Add(const std::vector<std::wstring>& paths){return !impl_->shell.Busy()&&impl_->Add(paths);}
const std::vector<std::wstring>& MomentsSession::Items()const{return impl_->items;}
std::size_t MomentsSession::Current()const{return impl_->Current();}
void MomentsSession::TickForTest(unsigned seconds){impl_->Tick(seconds);}
}
