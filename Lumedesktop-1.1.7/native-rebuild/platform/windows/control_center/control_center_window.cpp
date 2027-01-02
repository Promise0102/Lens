#include "platform/windows/material/acrylic_background.h"
#include "platform/windows/control_center/control_center_window.h"
#include "platform/windows/control_center/control_center_bridge.h"
#include "platform/windows/dock/dock_popup_bounds.h"
#include "platform/windows/dock/dock_spring.h"
#include "platform/windows/control_center/system_controls.h"
#include "platform/windows/control_center/network_controls.h"
#include "platform/windows/control_center/panel_worker.h"
#include "platform/windows/control_center/peripheral_power.h"
#include "platform/windows/material/material_api.h"
#include "platform/windows/material/widget_material_runtime.h"
#include "platform/windows/widget_ui/layered_surface.h"
#include "platform/windows/widget_ui/widget_corner.h"
#include "platform/windows/widget_ui/window_layer_policy.h"
#include "platform/windows/calendar/calendar_todo_ui.h"
#include "platform/windows/rounded_window_surface.h"
#include "platform/windows/text_util.h"
#include <shellapi.h>
#include <windowsx.h>
#include <winrt/base.h>
#include <algorithm>
#include <atomic>
#include <cstdio>
#include <optional>
#include <thread>

namespace lume::platform::windows {
namespace cc = control_center;
namespace {
using Json = nlohmann::json;
constexpr wchar_t kClass[]=L"LumeControlCenter", kPasswordClass[]=L"LumeControlCenterPassword";
constexpr UINT kState=WM_APP+0x6f6, kAction=WM_APP+0x6f8,kDismiss=WM_APP+0x6f9;
constexpr UINT kBluetoothState=WM_APP+0x6fb;
constexpr UINT_PTR kRefreshTimer=1,kContactTimer=2,kMaterialStartTimer=3,kPowerTimer=4;
constexpr UINT_PTR kBrightnessCheck=5,kMotionTimer=6;
constexpr int kWidth=372,kGap=12;
constexpr float kCornerRadius=22.f;
// The Dock and its settings page share one UI thread. Keep this separate
// from the Dock preference passed to Toggle and Prewarm.
thread_local std::optional<ControlCenterWindow::Material> centerMaterial;
std::atomic<bool> english{false};
std::atomic<ULONGLONG> lastDismiss{0};
std::string Utf8(std::wstring_view value){return lume::text::Utf8(value);}
std::wstring Wide(std::string_view value){return lume::text::Wide(value);}
nlohmann::json Choices(const std::vector<cc::Choice>& items) {
    auto out = nlohmann::json::array();
    for (const auto& item : items) out.push_back({{"id", Utf8(item.id)}, {"name", Utf8(item.name)}});
    return out;
}
nlohmann::json Encode(const cc::State& s) {
    return {{"wifi", {{"available", s.wifi.available}, {"on", s.wifi.on}, {"ssid", Utf8(s.ssid)}, {"signal", s.signal}}},
            {"ethernet", s.ethernet}, {"wifiAdapter",s.wifiAdapter?Json(*s.wifiAdapter):Json{}},
            {"bluetooth", {{"available", s.bluetooth.available}, {"on", s.bluetooth.on}}},
            {"airplane", {{"available", s.airplaneAvailable}, {"on", s.airplaneOn}}},
            {"audio", {{"available", s.audioAvailable}, {"volume", s.volume}, {"muted", s.muted}, {"output", Utf8(s.output)},
                       {"outputs", Choices(s.outputs)}}},
            {"brightness", {{"available", s.brightnessAvailable}, {"level", s.brightness}, {"display", Utf8(s.display)}}},
            {"battery", {{"available", s.batteryAvailable}, {"percent", s.battery}, {"charging", s.charging}}}};
}
// Windows settings pages the panel may open; anything else is refused.
bool LaunchSettings(HWND owner,const wchar_t* uri){
    SHELLEXECUTEINFOW info{sizeof(info)};info.fMask=SEE_MASK_FLAG_NO_UI;info.hwnd=owner;
    info.lpVerb=L"open";info.lpFile=uri;info.nShow=SW_SHOWNORMAL;
    return ShellExecuteExW(&info)!=FALSE;
}
// The COM apartment and blocking system calls stay on the serial native
// worker. Rust owns generation isolation, batching decisions and retry state.
struct Worker {
    std::weak_ptr<cc::PanelWorker> queue;
    std::unique_ptr<cc::DeviceWorker,decltype(&cc::lens_center_worker_free)> model{
        cc::lens_center_worker_new(),cc::lens_center_worker_free};
    struct Context {
        Worker& worker;
        cc::PanelWorker::Generation generation;
        const cc::PanelWorker::Job& job;
    };
    static int Perform(void* context,cc::Operation op,cc::Str text,int n) noexcept {
        using Op=cc::Operation;
        auto& self=*static_cast<Context*>(context);
        try{
            switch(op){
            case Op::Wifi:return cc::SetRadio(true,n!=0);
            case Op::Bluetooth:return cc::SetRadio(false,n!=0);
            case Op::Airplane:return cc::SetAirplane(n!=0);
            case Op::Volume:return cc::SetVolume(n);
            case Op::Mute:return cc::SetMute(n!=0);
            case Op::Output:return cc::SetOutput(Wide(text.View()));
            case Op::Brightness:return cc::SetBrightness(Wide(text.View()),n);
            case Op::Scan:cc::ScanNetworks();return 1;
            case Op::Disconnect:return cc::Disconnect();
            case Op::Connect:{
                // The native password edit is consumed only by this adapter.
                const auto& value=self.job.value;
                const auto password=value.contains("password")&&value["password"].is_string()?
                    Wide(value["password"].get_ref<const std::string&>()):std::wstring{};
                return static_cast<int>(cc::Connect(Wide(text.View()),password));
            }
            case Op::Connected:return cc::ConnectedTo(Wide(text.View()));
            case Op::Forget:cc::ForgetCreatedProfile(Wide(text.View()));return 1;
            case Op::Pair:return cc::PairDevice(Wide(text.View()));
            case Op::Pending:{
                const auto active=self.worker.queue.lock();
                return !active||active->PendingActions(self.generation);
            }
            }
        }catch(...){}
        return -1;
    }
    static bool Read(void*,cc::Query what,cc::Str display,bool rescan,cc::Sink out) noexcept {
        try{
            Json result=Json::object();
            switch(what){
            case cc::Query::System:{
                result=Encode(cc::Read(Wide(display.View()),rescan));
                auto& brightness=result["brightness"];
                auto& screens=brightness["displays"]=Json::array();
                for(const auto& m:cc::BrightnessMonitors())
                    screens.push_back({{"id",Utf8(m.id)},{"name",Utf8(m.name)},{"level",m.level},{"internal",m.internal}});
                brightness["unavailable"]=cc::UnavailableBrightnessCount();
                brightness["externalUnavailable"]=cc::UnavailableExternalBrightnessCount();
                char accent[8]{};
                std::snprintf(accent,sizeof(accent),"#%06x",static_cast<unsigned>(cc::AccentColor()&0xffffff));
                result["accent"]=accent;
                break;
            }
            case cc::Query::Networks:{
                auto& networks=result["networks"]=Json::array();
                DWORD error=ERROR_SUCCESS;
                for(const auto& n:cc::Networks(&error))
                    networks.push_back({{"ssid",Utf8(n.ssid)},{"signal",n.signal},{"secured",n.secured},
                                        {"connected",n.connected},{"known",n.known}});
                if(error!=ERROR_SUCCESS)result["wifiListError"]=error;
                break;
            }
            case cc::Query::Devices:{
                const auto devices=cc::BluetoothDevices();
                auto& rows=result["devices"]=Json::array();
                for(const auto& device:devices.devices)
                    rows.push_back({{"name",Utf8(device.name)},{"id",Utf8(device.id)},{"connected",device.connected},
                                    {"paired",device.paired},{"canPair",!device.paired&&!device.id.empty()}});
                result["bluetoothListIncomplete"]=devices.incomplete;
                break;
            }
            }
            return out.Send(result.dump(-1,' ',false,Json::error_handler_t::replace));
        }catch(...){return false;}
    }
    std::string Execute(cc::PanelWorker::Generation current,const cc::PanelWorker::Job& job,bool bluetooth){
        Context ctx{*this,current,job};
        const cc::Devices port{&ctx,Perform,Read,[]() noexcept {return GetTickCount64();}};
        const auto& v=job.value;
        std::string payload,result;
        if(job.key=="connect"){
            if(!v.contains("ssid")||!v["ssid"].is_string())return {};
            payload=v["ssid"].dump();
        }else payload=v.dump();
        cc::lens_center_job(model.get(),&port,current,bluetooth,cc::Text(job.key),cc::Text(payload),cc::To(result));
        return result;
    }
};
static_assert(int(cc::ConnectResult::Started)==0 && int(cc::ConnectResult::Unsupported)==2);
std::shared_ptr<cc::PanelWorker> CreateWorker(bool bluetooth){
    auto backend=std::make_shared<Worker>();
    auto queue=std::make_shared<cc::PanelWorker>(
        [backend,bluetooth](auto generation,const auto& job){return backend->Execute(generation,job,bluetooth);},
        []{winrt::init_apartment(winrt::apartment_type::multi_threaded);},[]{winrt::uninit_apartment();});
    backend->queue=queue;
    return queue;
}
std::shared_ptr<cc::PanelWorker> SharedWorker(){
    static const auto worker=CreateWorker(false);
    return worker;
}
std::shared_ptr<cc::PanelWorker> SharedBluetoothWorker(){
    static const auto worker=CreateWorker(true);
    return worker;
}
}  // namespace

struct ControlCenterWindow::Impl : std::enable_shared_from_this<Impl> {
    cc::Model center{cc::lens_center_new(),cc::lens_center_free};
    cc::Status Status()const {return cc::lens_center_status(center.get());}
    HWND window=nullptr,owner=nullptr,passwordWindow=nullptr,passwordEdit=nullptr;
    HINSTANCE instance=nullptr;
    std::shared_ptr<cc::PanelWorker> worker;
    std::shared_ptr<cc::PanelWorker> bluetoothWorker;
    std::function<bool(HWND,const wchar_t*)> openSettings;
    cc::PanelWorker::Generation workerGeneration=0;
    cc::PanelWorker::Generation bluetoothGeneration=0;
    std::unique_ptr<WidgetCanvas> canvas;
    LayeredSurface surface;
    WidgetMaterialRuntime material;
    std::unique_ptr<todo_ui::Surface> passwordSurface;
    cc::PeripheralPower power;
    bool useHardware=true;
    RECT anchor{};
    dock::Edge edge=dock::Edge::Bottom;
    Material dockLook=Material::Liquid,look=Material::Liquid;
    inline static thread_local std::weak_ptr<Impl> visibleCenter;
    bool closing=false,shown=false,en=false,solidFallback=false;
    std::string passwordSsid;
    double motionAt=0;
    bool retiring=false;
    POINT cursor{};
    WidgetBitmap lastFrame;
    bool inputMaskReady=false;
    std::uint32_t contentGeneration=0;
    struct OutsideState {
        std::atomic<HWND> window{nullptr},password{nullptr};
        std::atomic<cc::PanelWorker::Generation> generation{0};
        std::atomic<DWORD> thread{0};
        std::atomic<bool> stopped{false};
    };
    std::shared_ptr<OutsideState> outside;
    inline static thread_local OutsideState* hookState=nullptr;

    static bool Contains(HWND window,POINT point){RECT bounds{};return window&&IsWindowVisible(window)&&GetWindowRect(window,&bounds)&&PtInRect(&bounds,point);}
    static LRESULT CALLBACK OutsideMouse(int code,WPARAM message,LPARAM data){
        if(code>=0&&(message==WM_LBUTTONDOWN||message==WM_RBUTTONDOWN||message==WM_MBUTTONDOWN||message==WM_XBUTTONDOWN)){
            const auto point=reinterpret_cast<const MSLLHOOKSTRUCT*>(data)->pt;
            if(const auto state=hookState;state&&!state->stopped.load()){
                const auto window=state->window.load();
                if(window&&!Contains(window,point)&&!Contains(state->password.load(),point))
                    PostMessageW(window,kDismiss,static_cast<WPARAM>(state->generation.load()),0);
            }
        }
        return CallNextHookEx(nullptr,code,message,data);
    }
    void WatchOutside(){
        if(outside)return;
        auto watcher=std::make_shared<OutsideState>();watcher->window=window;watcher->password=passwordWindow;watcher->generation=workerGeneration;outside=watcher;
        // Low-level callbacks must keep pumping even while the UI initializes
        // a glass scene or paints an input popup. The thread owns no UI state.
        try{std::thread([watcher]{
            MSG message{};PeekMessageW(&message,nullptr,WM_USER,WM_USER,PM_NOREMOVE);watcher->thread=GetCurrentThreadId();
            if(watcher->stopped)return;hookState=watcher.get();
            const auto hook=SetWindowsHookExW(WH_MOUSE_LL,OutsideMouse,GetModuleHandleW(nullptr),0);
            if(hook){while(!watcher->stopped&&GetMessageW(&message,nullptr,0,0)>0){TranslateMessage(&message);DispatchMessageW(&message);}UnhookWindowsHookEx(hook);}
            hookState=nullptr;
        }).detach();}catch(...){outside.reset();}
    }
    void StopWatchingOutside(){
        if(const auto watcher=std::exchange(outside,{})){watcher->stopped=true;watcher->window=nullptr;watcher->password=nullptr;
            if(const auto thread=watcher->thread.load())PostThreadMessageW(thread,WM_QUIT,0,0);}
    }
    void BindWorker(){
        if(!workerGeneration)workerGeneration=worker->Bind([weak=weak_from_this()](auto generation){const auto self=weak.lock();return self&&self->window&&!self->closing&&PostMessageW(self->window,kState,static_cast<WPARAM>(generation),0)!=FALSE;});
    }
    void StopBluetooth(){
        if(bluetoothGeneration)bluetoothWorker->Unbind(std::exchange(bluetoothGeneration,0));
    }
    void ReadBluetooth(){
        if(!bluetoothWorker)return;
        if(!shown||!Status().bluetooth){StopBluetooth();return;}
        if(!bluetoothGeneration)bluetoothGeneration=bluetoothWorker->Bind([weak=weak_from_this()](auto generation){
            const auto self=weak.lock();return self&&self->window&&!self->closing&&PostMessageW(self->window,kBluetoothState,static_cast<WPARAM>(generation),0)!=FALSE;
        });
        bluetoothWorker->Push(bluetoothGeneration,{"refresh",false});
    }
    // No callback into the borrowed model or synchronous window messages here.
    cc::Queue Jobs(std::string& ssid){
        return {this,[](void* ctx,cc::Str name,cc::Str raw) noexcept {
            try{
                auto& self=*static_cast<Impl*>(ctx);
                auto key=name.Copy();
                const auto bytes=raw.View();
                auto value=Json::parse(bytes.begin(),bytes.end(),nullptr,false);
                if(value.is_discarded())return false;
                if(self.bluetoothWorker&&(key=="pair"||key=="retry-devices"))
                    return self.bluetoothGeneration&&self.bluetoothWorker->Push(self.bluetoothGeneration,{std::move(key),std::move(value)});
                if(key=="bluetooth")self.StopBluetooth();
                return self.workerGeneration&&self.worker->Push(self.workerGeneration,{std::move(key),std::move(value)});
            }catch(...){return false;}
        },cc::To(ssid)};
    }
    void ReadState(bool force=false){
        BindWorker();
        std::string unused;
        const auto jobs=Jobs(unused);
        cc::lens_center_read(center.get(),&jobs,GetTickCount64(),force);
    }
    void ReadAccessoryPower(bool manual=false,bool completion=false){
        if(!useHardware||!window||closing||!shown)return;
        const bool pendingRead=power.loading;
        const auto before=power.checkedAt;
        power=cc::ReadPower(!completion,manual);
        if(power.loading) {
            if(!completion)SetTimer(window,kPowerTimer,180,nullptr);
        } else KillTimer(window,kPowerTimer);
        if((pendingRead!=power.loading||power.checkedAt!=before||Status().battery) &&
           !(completion&&power.loading)) Render();
    }
    bool Prewarm(){if(!window||closing)return false;if(!Status().cached&&!workerGeneration)ReadState();return true;}
    void Dismiss(){POINT point{};lastDismiss=GetCursorPos(&point)&&PtInRect(&anchor,point)?GetTickCount64():0;Close(true);}

    std::wstring T(const wchar_t* zh,const wchar_t* translated)const{return en?translated:zh;}
    unsigned Dpi()const{return window?GetDpiForWindow(window):GetDpiForSystem();}
    std::uint32_t AppearanceScope()const{
        return centerMaterial?glass_scope::ControlCenter:glass_scope::Dock;
    }
    float Radius()const{return widget_corner::Resolve(AppearanceScope(),kCornerRadius);}
    void SyncCorners(){
        inputMaskReady=false;
        if(window)ConfigureRoundedWindow(window,Radius()*Dpi()/96.f,true);
    }
    bool Glass()const{return look==Material::Liquid||look==Material::Frosted;}
    bool UseGlass()const{return Glass()&&!solidFallback;}
    void Place(){
        if(!window)return;const int dpi=static_cast<int>(Dpi());
        MONITORINFO monitor{sizeof(monitor)};const POINT centre{(anchor.left+anchor.right)/2,anchor.top};
        if(!GetMonitorInfoW(MonitorFromPoint(centre,MONITOR_DEFAULTTONEAREST),&monitor))return;
        auto area=monitor.rcWork;const LONG margin=MulDiv(8,dpi,96);
        InflateRect(&area,-margin,-margin);
        const auto inside=SpaceInsideDock(area,anchor,edge,MulDiv(kGap,dpi,96));
        const LONG width=std::min<LONG>(MulDiv(kWidth,dpi,96),area.right-area.left);
        const LONG height=std::min<LONG>(MulDiv(Status().height,dpi,96),area.bottom-area.top);
        const bool fits=inside.right-inside.left>=width&&inside.bottom-inside.top>=height;
        const auto origin=DockPopupOrigin(fits?inside:area,anchor,edge,width,height);
        SetWindowPos(window,HWND_TOPMOST,origin.x,origin.y,width,height,SWP_NOACTIVATE);
    }
    bool UpdateMaterial(){
        if(!window||closing||(!shown&&!retiring)||!UseGlass()||lastFrame.pixels.empty())return false;
        LumeMaterialParameters parameters{};parameters.size=sizeof(parameters);parameters.owner=window;
        parameters.frosted=look==Material::Frosted;parameters.opticalProfile=look==Material::Frosted?1u:3u;
        parameters.studioScope=AppearanceScope();
        parameters.opacityEnabled=1;parameters.opacity=Status().opacity;parameters.lightForeground=1;parameters.cornerRadius=Radius();
        RECT rect{};GetClientRect(window,&rect);
        parameters.contentEnabled=1;parameters.contentWidth=rect.right*96.f/Dpi();parameters.contentHeight=rect.bottom*96.f/Dpi();
        parameters.contentPixels=lastFrame.pixels.data();parameters.contentPixelWidth=lastFrame.width;parameters.contentPixelHeight=lastFrame.height;parameters.contentGeneration=contentGeneration;
        MaterialContact(window,rect.right*96.f/Dpi(),rect.bottom*96.f/Dpi(),Dpi(),parameters.contactX,parameters.contactY);
        BOOL animations=TRUE;SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION,0,&animations,0);parameters.reducedMotion=!animations;
        return material.State()==WidgetMaterialState::Detached?material.Attach(parameters):material.Update(parameters);
    }
    bool Render(){
        if(!window||closing||!shown||!canvas)return false;
        RECT client{};GetClientRect(window,&client);const float width=client.right*96.f/Dpi(),height=client.bottom*96.f/Dpi();
        if(!canvas->Begin(width,height,Dpi()))return false;
        const auto radius=Radius();
        if(look==Material::Acrylic) PaintAcrylic(*canvas,window,AppearanceScope(),{0,0,width,height},radius);
        else canvas->Rounded({0,0,width,height},radius,UseGlass()?0x000000:0x1e1e22,UseGlass()?.004f:1.f);
        canvas->Offset(0,Status().slide);
        const auto port=widget_paint::Surface(*canvas);
        const cc::Power readings(power);
        cc::lens_center_draw(center.get(),&port,&readings,GetTickCount64(),height,UseGlass()&&look==Material::Liquid);
        if(!canvas->Finish(lastFrame))return false;
        if(UseGlass()){
            // The material presents glass and controls in the same frame. The
            // HWND only retains an almost transparent native input surface;
            // no provisional solid panel or separate foreground is exposed.
            // The layered HWND keeps its hit pixels until the next Present.
            // Only a shape, size or material change requires another mask.
            if(!inputMaskReady||surface.Width()!=lastFrame.width||surface.Height()!=lastFrame.height){
                WidgetBitmap inputMask;
                inputMask.width=lastFrame.width;inputMask.height=lastFrame.height;inputMask.pixels.resize(lastFrame.pixels.size());
                for(std::size_t i=0;i<lastFrame.pixels.size();++i)inputMask.pixels[i]=(lastFrame.pixels[i]>>24)?0x01000000u:0;
                inputMaskReady=surface.Present(window,inputMask);
                if(!inputMaskReady)return false;
            }
            if(++contentGeneration==0)++contentGeneration;
            if(!UpdateMaterial())return Fallback();
            return true;
        }
        inputMaskReady=false;
        return surface.Present(window,lastFrame,nullptr,static_cast<BYTE>(std::clamp(Status().opacity,0.f,1.f)*255));
    }
    bool Fallback(){
        if(!UseGlass())return false;solidFallback=true;KillTimer(window,kMaterialStartTimer);KillTimer(window,kContactTimer);material.Detach();
        return Render();
    }
    void CheckMaterial(bool expired=false){
        if(!shown||!UseGlass())return;const auto status=material.Status();
        const bool ready=status.frameReady&&status.frames;
        if(status.failed||(expired&&!ready))Fallback();else if(ready)KillTimer(window,kMaterialStartTimer);
    }
    void ClosePassword(){
        const auto old=passwordWindow;passwordWindow=nullptr;passwordEdit=nullptr;passwordSsid.clear();
        if(outside)outside->password=nullptr;
        if(old){SetWindowLongPtrW(old,GWLP_USERDATA,0);SetWindowTextW(GetDlgItem(old,1),L"");DestroyWindow(old);}
        passwordSurface.reset();if(shown&&IsWindow(window)){EnableWindow(window,TRUE);SetForegroundWindow(window);}
    }
    void ConnectPassword(){
        if(!passwordWindow||!passwordEdit)return;
        const auto password=Utf8(todo_ui::Text(passwordEdit));const auto ssid=passwordSsid;
        if(shown&&workerGeneration)worker->Push(workerGeneration,{"connect",{{"ssid",ssid},{"password",password}}});
        ClosePassword();
    }
    static LRESULT CALLBACK PasswordProc(HWND hwnd,UINT message,WPARAM wp,LPARAM lp){
        auto* raw=reinterpret_cast<Impl*>(GetWindowLongPtrW(hwnd,GWLP_USERDATA));
        if(message==WM_NCCREATE){raw=static_cast<Impl*>(reinterpret_cast<CREATESTRUCTW*>(lp)->lpCreateParams);SetWindowLongPtrW(hwnd,GWLP_USERDATA,reinterpret_cast<LONG_PTR>(raw));}
        if(!raw)return DefWindowProcW(hwnd,message,wp,lp);const auto self=raw->shared_from_this();
        switch(message){
        case WM_PAINT:case WM_PRINTCLIENT:{PAINTSTRUCT paint{};const auto dc=message==WM_PAINT?BeginPaint(hwnd,&paint):reinterpret_cast<HDC>(wp);RECT rect{};GetClientRect(hwnd,&rect);
            if(self->passwordSurface){self->passwordSurface->Clear(dc,rect);self->passwordSurface->Label(dc,Wide(self->passwordSsid),{20,14,280,24},DT_LEFT,16);self->passwordSurface->Label(dc,self->T(L"输入网络安全密钥",L"Enter the network security key"),{20,45,280,24});}
            if(message==WM_PAINT)EndPaint(hwnd,&paint);return 0;}
        case WM_CTLCOLOREDIT:case WM_CTLCOLORSTATIC:return self->passwordSurface?self->passwordSurface->Color(reinterpret_cast<HDC>(wp),reinterpret_cast<HWND>(lp)):0;
        case WM_DRAWITEM:if(self->passwordSurface){const auto& item=*reinterpret_cast<DRAWITEMSTRUCT*>(lp);self->passwordSurface->Button(item,false,CLR_INVALID,item.CtlID==2?todo_ui::Surface::Appearance::Filled:todo_ui::Surface::Appearance::Plain);return TRUE;}return FALSE;
        case WM_COMMAND:if(HIWORD(wp)==BN_CLICKED)PostMessageW(hwnd,kAction,LOWORD(wp),0);return 0;
        case kAction:if(wp==2)self->ConnectPassword();else self->ClosePassword();return 0;
        case todo_ui::KeyMessage:if(wp==VK_RETURN){PostMessageW(hwnd,kAction,2,0);return 1;}if(wp==VK_ESCAPE){PostMessageW(hwnd,kAction,3,0);return 1;}
            if(wp==VK_TAB){todo_ui::Fence({self->passwordEdit,GetDlgItem(hwnd,2),GetDlgItem(hwnd,3)},reinterpret_cast<HWND>(lp),GetKeyState(VK_SHIFT)<0);return 1;}return 0;
        case WM_CLOSE:self->ClosePassword();return 0;
        case WM_ACTIVATE:if(LOWORD(wp)==WA_INACTIVE&&self->shown&&self->passwordWindow==hwnd&&reinterpret_cast<HWND>(lp)!=self->window)self->Dismiss();return 0;
        case WM_DESTROY:if(self->passwordWindow==hwnd){self->passwordWindow=nullptr;self->passwordEdit=nullptr;self->passwordSurface.reset();if(self->shown)EnableWindow(self->window,TRUE);}return 0;
        default:return DefWindowProcW(hwnd,message,wp,lp);
        }
    }
    void Password(const std::string& ssid){
        if(passwordWindow)return;passwordSsid=ssid;
        calendar::Preferences appearance;appearance.ActiveAppearance().textColor.rgb=0xffffff;passwordSurface=std::make_unique<todo_ui::Surface>(Dpi(),appearance);
        WNDCLASSEXW wc{sizeof(wc)};wc.hInstance=instance;wc.lpfnWndProc=PasswordProc;wc.lpszClassName=kPasswordClass;wc.hCursor=LoadCursorW(nullptr,IDC_ARROW);
        if(!RegisterClassExW(&wc)&&GetLastError()!=ERROR_CLASS_ALREADY_EXISTS){passwordSurface.reset();return;}
        RECT bounds{};GetWindowRect(window,&bounds);const auto dpi=Dpi();const int width=MulDiv(332,dpi,96),height=MulDiv(186,dpi,96);
        passwordWindow=CreateWindowExW(WS_EX_TOOLWINDOW|WS_EX_TOPMOST|WS_EX_CONTROLPARENT,kPasswordClass,T(L"连接 Wi-Fi",L"Connect to Wi-Fi").c_str(),WS_POPUP|WS_CLIPCHILDREN,
            bounds.left+(bounds.right-bounds.left-width)/2,bounds.top+MulDiv(90,dpi,96),width,height,window,nullptr,instance,this);
        if(!passwordWindow){passwordSurface.reset();return;}
        if(outside)outside->password=passwordWindow;
        window_layer::Register(passwordWindow,window_layer::Kind::ExplicitTool,window);
        ConfigureRoundedWindow(passwordWindow,16.f*dpi/96.f,true);
        passwordEdit=passwordSurface->Add(passwordWindow,passwordWindow,L"EDIT",L"",1,ES_PASSWORD|ES_AUTOHSCROLL);
        SendMessageW(passwordEdit,EM_SETLIMITTEXT,63,0);
        const auto connect=passwordSurface->Add(passwordWindow,passwordWindow,L"BUTTON",T(L"连接",L"Connect").c_str(),2,BS_OWNERDRAW);
        const auto cancel=passwordSurface->Add(passwordWindow,passwordWindow,L"BUTTON",T(L"取消",L"Cancel").c_str(),3,BS_OWNERDRAW);
        todo_ui::Move(passwordEdit,{20,78,292,32},dpi);todo_ui::Move(connect,{224,130,88,34},dpi);todo_ui::Move(cancel,{126,130,88,34},dpi);
        EnableWindow(window,FALSE);passwordSurface->AttachOpaque(passwordWindow,16.f);passwordSurface->Show(passwordEdit);SetForegroundWindow(passwordWindow);SetFocus(passwordEdit);
    }
    bool OpenSettings(std::uint8_t page){
        const auto launch=openSettings?openSettings:LaunchSettings;
        // The native boundary only allows these specific settings URIs.
        switch(page){
        case 1: if(launch(window,L"ms-settings:network-wifisettings"))return true; [[fallthrough]];
        case 2: if(launch(window,L"ms-settings:network-status"))return true;break;
        case 3: if(launch(window,L"ms-settings:bluetooth"))return true;break;
        case 4: if(launch(window,L"ms-settings:display"))return true;break;
        case 5: break;
        default:return false;
        }
        return launch(window,L"ms-settings:");
    }
    void Apply(cc::Effects effects,const std::string& ssid={}){
        if(!shown||closing)return;
        if(effects.close){Close(true);return;}
        if(effects.release&&GetCapture()==window)ReleaseCapture();
        if(effects.capture)SetCapture(window);
        if(effects.track){
            TRACKMOUSEEVENT track{sizeof(track),TME_LEAVE,window,0};
            TrackMouseEvent(&track);
        }
        if(effects.settings){
            if(OpenSettings(effects.settings))Close();
            else Input(cc::Input::SettingsFailed);
            return;
        }
        if(effects.password)Password(ssid);
        if(effects.battery)ReadAccessoryPower(true);
        if(effects.bluetooth)ReadBluetooth();
        if(effects.checkMs)SetTimer(window,kBrightnessCheck,effects.checkMs,nullptr);
        if(effects.animate&&!StartMotion()){
            cc::lens_center_step(center.get(),1.f,false);
            effects.redraw=true;
        }
        if(effects.place){Place();SyncCorners();}
        if(effects.redraw)Render();
    }
    void Input(cc::Input kind,POINT point={},int code=0,bool modifier=false){
        std::string ssid;
        const auto jobs=Jobs(ssid);
        const float scale=96.f/static_cast<float>(Dpi());
        const auto effects=cc::lens_center_input(center.get(),&jobs,kind,point.x*scale,point.y*scale,code,modifier,GetTickCount64());
        Apply(effects,ssid);
    }
    void Receive(bool bluetooth){
        const auto value=bluetooth?bluetoothWorker->Take(bluetoothGeneration):worker->Take(workerGeneration);
        Apply(cc::lens_center_snapshot(center.get(),cc::Text(value),GetTickCount64(),bluetooth));
    }
    void StartMaterialTimers(){
        if(!shown||!UseGlass())return;
        SetTimer(window,kContactTimer,33,nullptr);
        if(!SetTimer(window,kMaterialStartTimer,1200,nullptr))Fallback();else CheckMaterial();
    }
    void RefreshAppearance(){
        if(!shown||closing||!window)return;
        KillTimer(window,kContactTimer);KillTimer(window,kMaterialStartTimer);
        material.Detach();ForgetAcrylicWindow(window);
        look=centerMaterial.value_or(dockLook);solidFallback=false;
        SyncCorners();
        if(Render())StartMaterialTimers();else Close();
    }
    bool StartMotion(){
        BOOL enabled=TRUE;
        if(!SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION,0,&enabled,0)||!enabled)return false;
        if(!motionAt){
            if(!SetTimer(window,kMotionTimer,12,nullptr))return false;
            motionAt=AnimationSeconds();
        }
        return true;
    }
    void StepMotion(bool finish=false){
        if(!motionAt)return;
        const double now=AnimationSeconds();
        const auto frame=cc::lens_center_step(center.get(),finish?1.f:static_cast<float>(now-motionAt),retiring);
        motionAt=now;
        if(frame.done){ReleasePanel();return;}
        if(!frame.moving){KillTimer(window,kMotionTimer);motionAt=0;}
        if(frame.redraw)Render();
        else if(UseGlass()){
            if(!UpdateMaterial()&&!retiring)Fallback();
        }else surface.PresentCurrent(window,nullptr,static_cast<BYTE>(Status().opacity*255));
    }
    void ReleasePanel(){
        KillTimer(window,kMotionTimer);motionAt=0;
        ShowWindow(window,SW_HIDE);
        if(retiring)SetWindowLongPtrW(window,GWL_EXSTYLE,GetWindowLongPtrW(window,GWL_EXSTYLE)&~static_cast<LONG_PTR>(WS_EX_TRANSPARENT));
        retiring=false;
        material.Detach();ForgetAcrylicWindow(window);canvas.reset();surface.Release();lastFrame={};inputMaskReady=false;
    }
    void Close(bool animate=false){
        if(!window||closing)return;
        const bool fade=animate&&shown&&!passwordWindow&&(!UseGlass()||material.Status().frameReady)&&StartMotion();
        shown=false;StopWatchingOutside();
        if(visibleCenter.lock().get()==this)visibleCenter.reset();
        ClosePassword();cc::lens_center_close(center.get());KillTimer(window,kRefreshTimer);KillTimer(window,kContactTimer);KillTimer(window,kMaterialStartTimer);KillTimer(window,kPowerTimer);
        KillTimer(window,kBrightnessCheck);
        if(workerGeneration)worker->Unbind(std::exchange(workerGeneration,0));
        StopBluetooth();
        if(GetCapture()==window)ReleaseCapture();
        if(!fade){ReleasePanel();return;}
        // Workers and input retire immediately. Only the cached frame lingers.
        retiring=true;
        SetWindowLongPtrW(window,GWL_EXSTYLE,GetWindowLongPtrW(window,GWL_EXSTYLE)|WS_EX_TRANSPARENT);
    }
    bool Show(){
        if(!window||closing)return false;
        if(retiring)ReleasePanel();
        shown=true;solidFallback=false;en=english.load();
        look=centerMaterial.value_or(dockLook);visibleCenter=weak_from_this();
        BindWorker();canvas=std::make_unique<WidgetCanvas>();
        cc::lens_center_show(center.get(),en,bluetoothWorker!=nullptr,StartMotion());
        Place();SyncCorners();
        if(!Render()){Close();return false;}
        const auto target=window;ShowWindow(target,SW_SHOW);if(closing||!IsWindow(target))return false;SetForegroundWindow(target);
        if(!shown)return true;WatchOutside();ReadState();ReadAccessoryPower();SetTimer(target,kRefreshTimer,2000,nullptr);
        StartMaterialTimers();
        return true;
    }
    void Destroy(){
        auto keep=shared_from_this();if(closing)return;Close();closing=true;
        const auto old=window;window=nullptr;material.Detach();
        if(old){ForgetAcrylicWindow(old);SetWindowLongPtrW(old,GWLP_USERDATA,0);DestroyWindow(old);}
    }
    static LRESULT CALLBACK Proc(HWND hwnd,UINT message,WPARAM wp,LPARAM lp){
        auto* raw=reinterpret_cast<Impl*>(GetWindowLongPtrW(hwnd,GWLP_USERDATA));
        if(message==WM_NCCREATE){raw=static_cast<Impl*>(reinterpret_cast<CREATESTRUCTW*>(lp)->lpCreateParams);raw->window=hwnd;SetWindowLongPtrW(hwnd,GWLP_USERDATA,reinterpret_cast<LONG_PTR>(raw));}
        if(!raw)return DefWindowProcW(hwnd,message,wp,lp);const auto self=raw->shared_from_this();
        if(message==widget_corner::Message()){
            if(self->shown&&!self->closing){self->SyncCorners();self->Render();}
            return 0;
        }
        const auto point=[&]{return POINT{GET_X_LPARAM(lp),GET_Y_LPARAM(lp)};};
        switch(message){
        case WM_PAINT:{PAINTSTRUCT paint{};BeginPaint(hwnd,&paint);EndPaint(hwnd,&paint);self->Render();return 0;}
        case WM_ERASEBKGND:return 1;
        case WM_PRINTCLIENT:if(!self->lastFrame.pixels.empty()){const auto& frame=self->lastFrame;BITMAPINFO info{};info.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);info.bmiHeader.biWidth=static_cast<LONG>(frame.width);info.bmiHeader.biHeight=-static_cast<LONG>(frame.height);info.bmiHeader.biPlanes=1;info.bmiHeader.biBitCount=32;SetDIBitsToDevice(reinterpret_cast<HDC>(wp),0,0,frame.width,frame.height,0,0,0,frame.height,frame.pixels.data(),&info,DIB_RGB_COLORS);}return 0;
        case WM_LBUTTONDOWN:self->Input(cc::Input::Down,point());return 0;
        case WM_MOUSEMOVE:self->Input(cc::Input::Move,point());return 0;
        case WM_MOUSELEAVE:self->Input(cc::Input::Leave);return 0;
        case WM_LBUTTONUP:self->Input(cc::Input::Up,point());return 0;
        case WM_CAPTURECHANGED:self->Input(cc::Input::Cancel);return 0;
        case WM_MOUSEWHEEL:{
            auto p=point();
            if(ScreenToClient(hwnd,&p))
                self->Input(cc::Input::Wheel,p,GET_WHEEL_DELTA_WPARAM(wp),(GET_KEYSTATE_WPARAM(wp)&MK_CONTROL)!=0);
            return 0;
        }
        case WM_KEYDOWN:self->Input(cc::Input::Key,{},static_cast<int>(wp),GetKeyState(VK_SHIFT)<0);return 0;
        case WM_ACTIVATE:
            // Disabling the active parent before showing its password popup
            // can send WA_INACTIVE with no destination. That popup handles its
            // own focus loss and remains protected by the outside-click watch.
            if(LOWORD(wp)==WA_INACTIVE&&self->shown){const auto to=reinterpret_cast<HWND>(lp);if(!(self->passwordWindow&&(!to||to==self->passwordWindow)))self->Dismiss();}return 0;
        case WM_ACTIVATEAPP:if(!wp&&self->shown)self->Dismiss();return 0;
        case kDismiss:if(self->shown&&static_cast<cc::PanelWorker::Generation>(wp)==self->workerGeneration)self->Dismiss();return 0;
        case WM_DISPLAYCHANGE:self->Input(cc::Input::Display);return 0;
        case WM_SETTINGCHANGE:if(wp==SPI_SETCLIENTAREAANIMATION)self->StepMotion(true);return 0;
        case WM_TIMER:
            if(wp==kMotionTimer){self->StepMotion();return 0;}
            if(wp==kBrightnessCheck){
                KillTimer(hwnd,kBrightnessCheck);
                if(self->shown)self->ReadState(true);
                return 0;
            }
            if(wp==kRefreshTimer&&self->shown){
                self->Input(cc::Input::Refresh);
                self->ReadState();self->ReadAccessoryPower();
            }
            else if(wp==kPowerTimer&&self->shown)self->ReadAccessoryPower(false,true);
            else if(wp==kContactTimer&&self->shown){POINT cursor{};GetCursorPos(&cursor);if(cursor.x!=self->cursor.x||cursor.y!=self->cursor.y){self->cursor=cursor;if(!self->UpdateMaterial())self->Fallback();}}
            else if(wp==kMaterialStartTimer&&self->shown)self->CheckMaterial(true);return 0;
        case LumeAcrylicChangedMessage:if(self->look==Material::Acrylic)self->Render();return 0;
        case LumeMaterialStatusChangedMessage:self->CheckMaterial();return 0;
        case kBluetoothState:
            if(self->bluetoothGeneration&&static_cast<cc::PanelWorker::Generation>(wp)==self->bluetoothGeneration)self->Receive(true);
            return 0;
        case kState:
            if(self->workerGeneration&&static_cast<cc::PanelWorker::Generation>(wp)==self->workerGeneration){
                self->Receive(false);
                if(!self->shown&&self->workerGeneration)self->worker->Unbind(std::exchange(self->workerGeneration,0));
            }
            return 0;
        case WM_DPICHANGED:self->Place();self->SyncCorners();self->Render();return 0;
        case WM_CLOSE:self->Close();return 0;
        case WM_DESTROY:if(self->window==hwnd){self->Close();self->window=nullptr;self->closing=true;SetWindowLongPtrW(hwnd,GWLP_USERDATA,0);}return 0;
        default:return DefWindowProcW(hwnd,message,wp,lp);
        }
    }
};

ControlCenterWindow::ControlCenterWindow()=default;
ControlCenterWindow::ControlCenterWindow(std::shared_ptr<cc::PanelWorker> worker,std::function<bool(HWND,const wchar_t*)> openSettings,std::shared_ptr<cc::PanelWorker> bluetoothWorker)
    :worker_(std::move(worker)),bluetoothWorker_(std::move(bluetoothWorker)),openSettings_(std::move(openSettings)){}
ControlCenterWindow::~ControlCenterWindow(){if(impl_)impl_->Destroy();}
void ControlCenterWindow::SetEnglish(bool value){english=value;}
std::optional<ControlCenterWindow::Material> ControlCenterWindow::MaterialOverride(){return centerMaterial;}
void ControlCenterWindow::SetMaterialOverride(std::optional<Material> selection){
    if(centerMaterial==selection)return;
    centerMaterial=selection;
    if(const auto panel=Impl::visibleCenter.lock())panel->RefreshAppearance();
}
bool ControlCenterWindow::Create(HINSTANCE instance,HWND owner,RECT anchor,Material look,bool show,dock::Edge edge){
    if(impl_){impl_->Destroy();impl_.reset();}
    auto state=std::make_shared<Impl>();state->instance=instance;state->owner=owner;state->anchor=anchor;state->edge=edge;state->dockLook=look;state->worker=worker_?worker_:SharedWorker();
    state->bluetoothWorker=worker_?bluetoothWorker_:SharedBluetoothWorker();
    state->useHardware=!worker_;
    WNDCLASSEXW wc{sizeof(wc)};wc.hInstance=instance;wc.lpfnWndProc=Impl::Proc;wc.lpszClassName=kClass;wc.hCursor=LoadCursorW(nullptr,IDC_ARROW);
    state->openSettings=openSettings_;
    if(!RegisterClassExW(&wc)&&GetLastError()!=ERROR_CLASS_ALREADY_EXISTS)return false;
    const auto window=CreateWindowExW(WS_EX_TOOLWINDOW|WS_EX_TOPMOST|WS_EX_LAYERED,kClass,english?L"Lens control center":L"Lens · 控制中心",WS_POPUP,0,0,1,1,owner,nullptr,instance,state.get());
    if(!window)return false;impl_=state;window_layer::Register(window,window_layer::Kind::ExplicitTool,owner);
    return !show||state->Show();
}
bool ControlCenterWindow::Prewarm(HINSTANCE instance,HWND owner,Material look){
    if(!IsWindow(owner))return false;
    if(!impl_||!impl_->window||impl_->owner!=owner||impl_->dockLook!=look)if(!Create(instance,owner,{},look,false))return false;
    return impl_->Prewarm();
}
bool ControlCenterWindow::Toggle(HINSTANCE instance,HWND owner,RECT anchor,Material look,dock::Edge edge){
    if(IsOpen()){impl_->Close(true);return true;}
    if(GetTickCount64()-lastDismiss.load()<350)return true;
    if(impl_&&impl_->window&&impl_->owner==owner&&impl_->dockLook==look){impl_->anchor=anchor;impl_->edge=edge;return impl_->Show();}
    return Create(instance,owner,anchor,look,true,edge);
}
void ControlCenterWindow::Close(){if(impl_)impl_->Close();}
bool ControlCenterWindow::IsOpen()const noexcept{return impl_&&impl_->window&&impl_->shown;}
HWND ControlCenterWindow::Handle()const noexcept{return impl_?impl_->window:nullptr;}
} // namespace lume::platform::windows
