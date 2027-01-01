#include "platform/windows/paste_popup.h"
#include "platform/windows/material/acrylic_background.h"
#include "platform/windows/material/widget_material_runtime.h"
#include "platform/windows/silent_privacy.h"
#include "platform/windows/widget_ui/layered_surface.h"
#include "platform/windows/dynamic_island/island_paint.h"
#include <oleacc.h>
#include <shellscalingapi.h>
#include <uiautomation.h>
#include <wrl/client.h>
#include <algorithm>
#include <array>
#include <atomic>
#include <cmath>
#include <new>
#include <optional>
#include <utility>
#pragma comment(lib,"shcore.lib")
#pragma comment(lib,"oleacc.lib")
#pragma comment(lib,"oleaut32.lib")
#pragma comment(lib,"runtimeobject.lib")

namespace lume::platform::windows {
namespace paste_view {
using Microsoft::WRL::ComPtr;
constexpr wchar_t ClassName[]=L"Lens.PastePopup";
constexpr float Width=316,Top=36,Stride=33,Foot=34;
constexpr UINT_PTR CaretTimer=1,MaterialTimer=2,ScrollTimer=3;
constexpr auto Scope=glass_scope::DynamicIsland;
constexpr float Radius=15;
constexpr ULONGLONG CaretBudget=240;
constexpr std::size_t MaxRows=5,MaxHistory=50;
// The animation only needs one extra row. Never cache or measure the
// other 44 strings in a 50-item history.
using Rows=std::array<std::wstring,MaxRows+1>;
struct Motion;
extern "C" {
PasteAppearance lens_paste_view_normalize(PasteAppearance) noexcept;
bool lens_paste_view_same(const PasteAppearance*,const PasteAppearance*) noexcept;
int lens_paste_view_material(int,bool) noexcept;
bool lens_paste_view_center(int,HMONITOR,HMONITOR) noexcept;
float lens_paste_view_stride(const PasteAppearance*) noexcept;
float lens_paste_view_height(std::size_t,const PasteAppearance*) noexcept;
std::size_t lens_paste_view_first(std::size_t,std::size_t) noexcept;
bool lens_paste_view_moving(const Motion*,ULONGLONG) noexcept;
float lens_paste_view_at(const Motion*,ULONGLONG) noexcept;
void lens_paste_view_scroll(Motion*,std::size_t,ULONGLONG,bool) noexcept;
bool lens_paste_view_caret(RECT,RECT) noexcept;
unsigned lens_paste_view_dpi(RECT,std::size_t,const PasteAppearance*,unsigned) noexcept;
POINT lens_paste_view_place(RECT,RECT,SIZE,unsigned,PasteAppearance) noexcept;
double lens_paste_view_luminance(unsigned) noexcept;
unsigned lens_paste_view_highlight(unsigned) noexcept;
unsigned lens_paste_view_ink(unsigned) noexcept;
std::size_t lens_paste_view_preview(island_paint::Text,wchar_t*) noexcept;
void lens_paste_view_draw(island_paint::Canvas,const island_paint::Text*,std::size_t,std::size_t,int,
                      const PasteAppearance*,std::size_t,float) noexcept;
}
float RowHeight(const PasteAppearance& look){return lens_paste_view_stride(&look);}
float Height(std::size_t count,const PasteAppearance& look={}){return lens_paste_view_height(count,&look);}
std::size_t First(std::size_t count,std::size_t index){return lens_paste_view_first(count,index);}
struct Motion {
    float from=0,to=0;
    ULONGLONG started=0;
    bool Moving(ULONGLONG now) const {return lens_paste_view_moving(this,now);}
    float At(ULONGLONG now) const {return lens_paste_view_at(this,now);}
    void Set(std::size_t first,ULONGLONG now,bool animate){lens_paste_view_scroll(this,first,now,animate);}
    std::size_t Base()const{return static_cast<std::size_t>(std::min(from,to));}
};
static_assert(sizeof(PasteAppearance)==36&&sizeof(Motion)==16&&sizeof(RECT)==16&&sizeof(POINT)==8);
PasteAppearance Normalize(PasteAppearance look){return lens_paste_view_normalize(look);}
bool Same(const PasteAppearance& a,const PasteAppearance& b){return lens_paste_view_same(&a,&b);}
bool CenterFallback(int position,HMONITOR target,HMONITOR pointer){return lens_paste_view_center(position,target,pointer);}
bool Glass(int material){return material!=lens_paste_view_material(material,false);}
int VisibleMaterial(int choice,bool ready){return lens_paste_view_material(choice,ready);}
LumeMaterialParameters GlassParameters(int choice,HWND window,float radius=Radius){
    LumeMaterialParameters p{};
    p.size=sizeof(p);p.owner=window;p.frosted=choice==2;p.opticalProfile=p.frosted?1u:3u;
    p.cornerRadius=radius;p.lightForeground=1;p.studioScope=Scope;p.reducedMotion=1;
    return p;
}

double Luminance(unsigned rgb){return lens_paste_view_luminance(rgb);}
unsigned Highlight(unsigned rgb){return lens_paste_view_highlight(rgb);}
unsigned Foreground(unsigned rgb){return lens_paste_view_ink(rgb);}
std::wstring Preview(const std::wstring& input){
    std::wstring output(257,L'\0');
    output.resize(lens_paste_view_preview(island_paint::View(input),output.data()));
    return output;
}
void Draw(WidgetCanvas& c,const Rows& rows,std::size_t count,std::size_t selected,int material=0,
          const PasteAppearance& look={},std::size_t base=0,float scroll=0){
    std::array<island_paint::Text,MaxRows+1> views{};
    for(std::size_t i=0;i<views.size();++i)views[i]=island_paint::View(rows[i]);
    lens_paste_view_draw(island_paint::Paint(c),views.data(),count,selected,material,&look,base,scroll);
}
bool ValidCaret(const RECT& caret,const RECT& bounds){return lens_paste_view_caret(caret,bounds);}
POINT Place(const RECT& work,const RECT& anchor,SIZE size,unsigned dpi,const PasteAppearance& requested={}){
    return lens_paste_view_place(work,anchor,size,dpi,requested);
}
std::optional<RECT> NativeCaret(HWND foreground,HWND focus,const RECT& bounds){
    GUITHREADINFO info{sizeof(info)};
    const auto thread=GetWindowThreadProcessId(focus?focus:foreground,nullptr);
    if(!thread||!GetGUIThreadInfo(thread,&info)||!info.hwndCaret||
       (focus&&info.hwndFocus!=focus)||GetAncestor(info.hwndCaret,GA_ROOT)!=foreground)return {};
    RECT r=info.rcCaret;
    SetLastError(0);
    if(!MapWindowPoints(info.hwndCaret,nullptr,reinterpret_cast<POINT*>(&r),2)&&GetLastError())return {};
    return ValidCaret(r,bounds)?std::optional<RECT>{r}:std::nullopt;
}

// One bounded, asynchronous accessibility lookup per invocation. A stalled
// provider cannot delay keyboard processing or queue additional worker jobs.
struct Probe {
    HWND foreground=nullptr,focus=nullptr;
    RECT bounds{},caret{};
    ULONGLONG deadline=0;
    std::atomic<bool> cancelled{false},ready{false};
    bool valid=false;
    bool Current()const{
        return !cancelled.load()&&GetTickCount64()<deadline&&GetForegroundWindow()==foreground;
    }
};
std::atomic_flag busy=ATOMIC_FLAG_INIT;
// Checking existing capture access should never hold up the keyboard loop.
// The request carries only a tri-state result, no HWND or clipboard data.
using Access=std::shared_ptr<std::atomic<int>>;
std::atomic_flag checkingAccess=ATOMIC_FLAG_INIT;
void CALLBACK ReadAccess(PTP_CALLBACK_INSTANCE,void* payload)noexcept{
    std::unique_ptr<Access> result(static_cast<Access*>(payload));
    (*result)->store(HasExistingCapabilityAccess(L"graphicsCaptureWithoutBorder")?1:-1);
    checkingAccess.clear();
}

bool AccessibleCaret(HWND window,Probe& query){
    ComPtr<IAccessible> caret;
    if(!window||!query.Current()||FAILED(AccessibleObjectFromWindow(window,static_cast<DWORD>(OBJID_CARET),
       IID_PPV_ARGS(&caret)))||!caret)return false;
    VARIANT child{};
    child.vt=VT_I4;child.lVal=CHILDID_SELF;
    LONG x=0,y=0,w=0,h=0;
    if(!query.Current()||caret->accLocation(&x,&y,&w,&h,child)!=S_OK||
       w<0||w>96||h<=0||h>256||x>LONG_MAX-w||y>LONG_MAX-h)return false;
    query.caret={x,y,x+w,y+h};
    return ValidCaret(query.caret,query.bounds);
}
bool AutomationCaret(Probe& query){
    ComPtr<IUIAutomation> api;
    if(!query.Current()||FAILED(CoCreateInstance(__uuidof(CUIAutomation8),nullptr,CLSCTX_INPROC_SERVER,
       IID_PPV_ARGS(&api)))||!api)return false;
    ComPtr<IUIAutomation2> limits;
    if(SUCCEEDED(api.As(&limits))&&limits){limits->put_ConnectionTimeout(80);limits->put_TransactionTimeout(80);}
    ComPtr<IUIAutomationElement> field;
    ComPtr<IUIAutomationTextPattern2> pattern;
    ComPtr<IUIAutomationTextRange> range;
    BOOL active=FALSE;
    if(!query.Current()||FAILED(api->GetFocusedElement(&field))||!field||
       !query.Current()||FAILED(field->GetCurrentPatternAs(UIA_TextPattern2Id,IID_PPV_ARGS(&pattern)))||!pattern||
       !query.Current()||FAILED(pattern->GetCaretRange(&active,&range))||!active||!range)return false;
    // Only geometry from the active insertion point. No TextRange::GetText,
    // ValuePattern, clipboard read, tree traversal or focus change.
    SAFEARRAY* raw=nullptr;
    const HRESULT status=range->GetBoundingRectangles(&raw);
    std::unique_ptr<SAFEARRAY,decltype(&SafeArrayDestroy)> boxes(raw,&SafeArrayDestroy);
    if(FAILED(status)||!raw||SafeArrayGetDim(raw)!=1||SafeArrayGetElemsize(raw)!=sizeof(double))return false;
    LONG lower=0,upper=0;
    if(FAILED(SafeArrayGetLBound(raw,1,&lower))||FAILED(SafeArrayGetUBound(raw,1,&upper))||
       static_cast<LONGLONG>(upper)-lower!=3)return false;
    LONG coords[4]{};
    for(LONG i=0;i<4;++i){
        double value=0;auto index=lower+i;
        if(FAILED(SafeArrayGetElement(raw,&index,&value))||!std::isfinite(value)||std::abs(value)>1000000.)return false;
        coords[i]=static_cast<LONG>(std::lround(value));
    }
    query.caret={coords[0],coords[1],coords[0]+coords[2],coords[1]+coords[3]};
    return ValidCaret(query.caret,query.bounds);
}
void CALLBACK Resolve(PTP_CALLBACK_INSTANCE,void* payload)noexcept{
    std::unique_ptr<std::shared_ptr<Probe>> owner(static_cast<std::shared_ptr<Probe>*>(payload));
    auto& query=**owner;
    if(SUCCEEDED(CoInitializeEx(nullptr,COINIT_MULTITHREADED))){
        try{
            query.valid=AccessibleCaret(query.focus,query)||
                (query.focus!=query.foreground&&AccessibleCaret(query.foreground,query))||AutomationCaret(query);
        }catch(...){query.valid=false;}
        query.ready.store(true);
        CoUninitialize();
    }else query.ready.store(true);
    busy.clear();
}

} // namespace paste_view

struct PastePopup::Impl {
    HWND window=nullptr,foreground=nullptr,focus=nullptr;
    RECT anchor{};
    unsigned dpi=0;
    std::size_t count=0,selected=0;
    paste_view::Rows rows;
    paste_view::Motion motion{};
    std::size_t firstRow=0;
    void ClearRows(){
        for(auto& row:rows){
            if(!row.empty())SecureZeroMemory(row.data(),row.size()*sizeof(wchar_t));
            row.clear();
        }
    }
    std::shared_ptr<paste_view::Probe> probe;
    std::unique_ptr<WidgetCanvas> canvas;
    LayeredSurface surface;
    PasteAppearance look{};
    WidgetMaterialRuntime glass;
    paste_view::Access access;
    bool attached=false,glassReady=false,centerFallback=false;
    ULONGLONG materialDeadline=0;

    ~Impl(){Hide();if(window)DestroyWindow(window);}
    void Cancel(){
        if(!probe)return;
        probe->cancelled.store(true);
        if(window)KillTimer(window,paste_view::CaretTimer);
        probe.reset();
    }
    void Hide(){
        Cancel();
        const bool visible=foreground!=nullptr;
        foreground=focus=nullptr;
        access.reset();attached=glassReady=centerFallback=false;
        if(window){
            KillTimer(window,paste_view::MaterialTimer);
            KillTimer(window,paste_view::ScrollTimer);
            if(visible)ShowWindow(window,SW_HIDE);
            if(look.material==3)ForgetAcrylicWindow(window);
        }
        glass.Detach();
        look={};
        ClearRows();motion={};firstRow=0;
        count=selected=dpi=0;
        canvas.reset(); // Retire text metrics and prepared drawing resources.
        surface.Release();
    }
    bool Present(bool redraw){
        auto placement=look;
        if(centerFallback)placement.position=2;
        const auto monitor=placement.position>=2?MonitorFromWindow(foreground,MONITOR_DEFAULTTONEAREST):
            MonitorFromRect(&anchor,MONITOR_DEFAULTTONEAREST);
        MONITORINFO info{sizeof(info)};
        if(!monitor||!GetMonitorInfoW(monitor,&info))return false;
        const RECT work=info.rcWork;
        UINT x=96,y=96;
        if(FAILED(GetDpiForMonitor(monitor,MDT_EFFECTIVE_DPI,&x,&y))||!x)x=96;
        const auto width=static_cast<float>(look.width);
        const auto height=paste_view::Height(count,look);
        const auto next=paste_view::lens_paste_view_dpi(work,count,&look,x);
        if(!next)return false;
        const auto material=paste_view::VisibleMaterial(look.material,glassReady);
        const SIZE size{MulDiv(static_cast<int>(width),static_cast<int>(next),96),
                        MulDiv(static_cast<int>(height),static_cast<int>(next),96)};
        const auto point=paste_view::Place(work,anchor,size,next,placement);
        if(redraw||dpi!=next||material==3){
            dpi=next;
            if(!canvas)canvas=std::make_unique<WidgetCanvas>();
            if(!canvas->Begin(width,height,dpi))return false;
            if(material==3){
                PaintAcrylic(*canvas,window,paste_view::Scope,
                    {0,0,width,height},static_cast<float>(look.radius),&point,0,dpi,384);
            }
            paste_view::Draw(*canvas,rows,count,selected,material,look,firstRow,motion.At(GetTickCount64()));
            if(!canvas->Finish(surface))return false;
        }
        if(GetForegroundWindow()!=foreground||!surface.PresentCurrent(window,&point))return false;
        return SetWindowPos(window,HWND_TOPMOST,0,0,0,0,
            SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE|SWP_NOOWNERZORDER|SWP_SHOWWINDOW)!=FALSE;
    }
    void StartGlass(){
        if(!paste_view::Glass(look.material)||paste_view::checkingAccess.test_and_set())return;
        try{
            access=std::make_shared<std::atomic<int>>(0);
            auto* job=new paste_view::Access(access);
            if(TrySubmitThreadpoolCallback(paste_view::ReadAccess,job,nullptr)){
                materialDeadline=GetTickCount64()+750;
                if(!SetTimer(window,paste_view::MaterialTimer,32,nullptr))access.reset();
                return;
            }
            delete job;
        }catch(...){}
        paste_view::checkingAccess.clear();access.reset();
    }
    void CheckGlass(){
        if(!foreground||(!attached&&!access))return;
        const bool expired=GetTickCount64()>=materialDeadline;
        if(access){
            const int allowed=access->load();
            if(!allowed&&!expired)return;
            access.reset();
            if(!expired&&allowed==1&&GetForegroundWindow()==foreground)
                attached=glass.Attach(paste_view::GlassParameters(look.material,window,static_cast<float>(look.radius)));
        }
        // Start solid. Reveal the actual material only after its first frame.
        const auto status=attached?glass.Status():LumeMaterialStatus{};
        const bool ready=attached&&status.frameReady&&status.frames&&!status.failed;
        if(!ready&&attached&&!expired&&!status.failed)return;
        KillTimer(window,paste_view::MaterialTimer);
        if(!ready){attached=false;glass.Detach();}
        if(glassReady!=ready){
            glassReady=ready;
            if(!Present(true))Hide();
        }
    }
    void WaitForCaret(const RECT& bounds){
        if(paste_view::busy.test_and_set())return;
        try{
            probe=std::make_shared<paste_view::Probe>();
            probe->foreground=foreground;probe->focus=focus;probe->bounds=bounds;
            probe->deadline=GetTickCount64()+paste_view::CaretBudget;
            auto* task=new std::shared_ptr<paste_view::Probe>(probe);
            if(TrySubmitThreadpoolCallback(paste_view::Resolve,task,nullptr)){
                if(!SetTimer(window,paste_view::CaretTimer,16,nullptr))Cancel();
                return;
            }
            delete task;
        }catch(...){}
        paste_view::busy.clear();Cancel();
    }
    void CheckCaret(){
        if(!probe)return;
        if(!probe->Current()){Cancel();return;}
        if(!probe->ready.load())return;
        const auto completed=probe;
        Cancel();
        if(!completed->valid)return;
        GUITHREADINFO info{sizeof(info)};
        const auto thread=GetWindowThreadProcessId(focus?focus:foreground,nullptr);
        if(!thread||!GetGUIThreadInfo(thread,&info)||(focus&&info.hwndFocus!=focus))return;
        centerFallback=false;
        anchor=completed->caret;
        if(!Present(false))Hide();
    }
    static LRESULT CALLBACK Proc(HWND h,UINT message,WPARAM w,LPARAM l){
        if(message==WM_NCCREATE){
            const auto* cs=reinterpret_cast<CREATESTRUCTW*>(l);
            SetWindowLongPtrW(h,GWLP_USERDATA,reinterpret_cast<LONG_PTR>(cs->lpCreateParams));
        }
        auto* self=reinterpret_cast<Impl*>(GetWindowLongPtrW(h,GWLP_USERDATA));
        if(message==WM_NCHITTEST)return HTTRANSPARENT;
        if(message==WM_MOUSEACTIVATE)return MA_NOACTIVATE;
        if(self&&message==WM_TIMER&&w==paste_view::ScrollTimer){
            try {
                if(!self->motion.Moving(GetTickCount64()))KillTimer(h,paste_view::ScrollTimer);
                if(self->foreground&&!self->Present(true))self->Hide();
            }catch(...){self->Hide();}
            return 0;
        }
        if(self&&message==WM_TIMER&&w==paste_view::CaretTimer){
            try{self->CheckCaret();}catch(...){self->Hide();}
            return 0;
        }
        if(self&&((message==WM_TIMER&&w==paste_view::MaterialTimer)||message==LumeMaterialStatusChangedMessage)){
            try{self->CheckGlass();}catch(...){self->Hide();}
            return 0;
        }
        if(self&&message==LumeAcrylicChangedMessage&&self->foreground&&self->look.material==3){
            try{if(!self->Present(true))self->Hide();}catch(...){self->Hide();}
            return 0;
        }
        if(self&&message==WM_NCDESTROY){
            if(self->look.material==3)ForgetAcrylicWindow(h);
            SetWindowLongPtrW(h,GWLP_USERDATA,0);self->window=nullptr;self->Hide();
        }
        return DefWindowProcW(h,message,w,l);
    }
    bool Create(){
        if(window)return true;
        WNDCLASSW wc{};wc.hInstance=GetModuleHandleW(nullptr);
        wc.lpfnWndProc=Proc;wc.lpszClassName=paste_view::ClassName;
        if(!RegisterClassW(&wc)&&GetLastError()!=ERROR_CLASS_ALREADY_EXISTS)return false;
        window=CreateWindowExW(WS_EX_TRANSPARENT|WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE|WS_EX_LAYERED,
            wc.lpszClassName,L"",WS_POPUP,0,0,1,1,nullptr,nullptr,wc.hInstance,this);
        return window!=nullptr;
    }
    bool Show(HWND front,HWND field,const std::vector<std::wstring>& list,std::size_t index,
              const PasteAppearance& requested){
        const auto size=std::min(list.size(),paste_view::MaxHistory);
        // index == size means that the live clipboard is not a remembered
        // text. Keep the list accessible, without preselecting stale content.
        if(index>std::max<std::size_t>(1,size)||!front||front!=GetForegroundWindow()||!Create())return false;
        const auto appearance=paste_view::Normalize(requested);
        const bool first=foreground!=front||focus!=field||!paste_view::Same(look,appearance);
        if(first)Hide();
        look=appearance;
        foreground=front;focus=field;
        const auto at=GetTickCount64();
        const auto firstVisible=paste_view::First(size,index);
        BOOL animate=FALSE;
        if(!first&&size==count&&size>paste_view::MaxRows&&selected<size&&index<size){
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION,0,&animate,0);
        }
        motion.Set(firstVisible,at,animate!=FALSE);
        if(motion.Moving(at)){
            if(!SetTimer(window,paste_view::ScrollTimer,16,nullptr))motion.Set(firstVisible,at,false);
        }else KillTimer(window,paste_view::ScrollTimer);
        count=size;selected=index;
        firstRow=motion.Base();
        ClearRows();
        for(std::size_t i=0;i<rows.size()&&firstRow+i<count;++i)
            rows[i]=paste_view::Preview(list[firstRow+i]);
        if(first&&look.position<=1){
            RECT bounds{};
            if(!GetWindowRect(front,&bounds))return false;
            const auto native=look.position==0?paste_view::NativeCaret(front,field,bounds):std::nullopt;
            if(native)anchor=*native;
            else{
                POINT pointer{};
                if(!GetCursorPos(&pointer)){
                    if(look.position==1)return false;
                    centerFallback=true;
                }else{
                    centerFallback=paste_view::CenterFallback(look.position,
                        MonitorFromWindow(front,MONITOR_DEFAULTTONEAREST),MonitorFromPoint(pointer,MONITOR_DEFAULTTONEAREST));
                    anchor={pointer.x,pointer.y,pointer.x+1,pointer.y+1};
                }
                if(look.position==0)WaitForCaret(bounds);
            }
        }
        if(!Present(true))return false;
        if(first)StartGlass();
        return true;
    }
};

PastePopup::PastePopup() noexcept=default;
PastePopup::~PastePopup()=default;
bool PastePopup::Show(HWND foreground,HWND focus,const std::vector<std::wstring>& newestFirst,std::size_t selected,
                      const PasteAppearance& look){
    try{
        if(!impl_)impl_=std::make_unique<Impl>();
        if(impl_->Show(foreground,focus,newestFirst,selected,look))return true;
    }catch(...){}
    Hide();
    return false;
}
void PastePopup::Hide(){if(impl_)impl_->Hide();}
} // namespace lume::platform::windows
