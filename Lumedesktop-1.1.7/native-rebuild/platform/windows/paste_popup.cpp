#include "platform/windows/paste_popup.h"
#include "platform/windows/material/acrylic_background.h"
#include "platform/windows/material/widget_material_runtime.h"
#include "platform/windows/silent_privacy.h"
#include "platform/windows/widget_ui/layered_surface.h"
#include "platform/windows/widget_ui/text_fit.h"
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
constexpr ULONGLONG CaretBudget=240,ScrollDuration=115;
constexpr std::size_t MaxRows=5,MaxHistory=50;
// The animation only needs one extra row. Never cache or measure the
// other 44 strings in a 50-item history.
using Rows=std::array<std::wstring,MaxRows+1>;
float RowHeight(const PasteAppearance& look){return static_cast<float>(look.fontSize+20);}
float Height(std::size_t count,const PasteAppearance& look={}){
    return Top+RowHeight(look)*static_cast<float>(std::clamp<std::size_t>(count,1,MaxRows))+Foot;
}
std::size_t First(std::size_t count,std::size_t index){
    if(count<=MaxRows||index>=count||index<=MaxRows/2)return 0;
    return std::min(index-MaxRows/2,count-MaxRows);
}
struct Motion {
    float from=0,to=0;
    ULONGLONG started=0;
    bool Moving(ULONGLONG now) const {return from!=to&&now-started<ScrollDuration;}
    float At(ULONGLONG now) const {
        if(!Moving(now))return to;
        const float remain=1.f-static_cast<float>(now-started)/static_cast<float>(ScrollDuration);
        return to+(from-to)*remain*remain*remain;
    }
    void Set(std::size_t first,ULONGLONG now,bool animate){
        const float target=static_cast<float>(first);
        if(!animate){from=to=target;return;}
        if(target==to)return;
        // A wrap or a fast fling should not animate through unrelated entries.
        from=std::clamp(At(now),target-1.f,target+1.f);
        if(std::abs(to-target)>1)from=target;
        to=target;started=now;
    }
    std::size_t Base()const{return static_cast<std::size_t>(std::min(from,to));}
};
PasteAppearance Normalize(PasteAppearance look){
    if(look.position<0||look.position>4)look.position=0;
    if(look.material<0||look.material>3)look.material=0;
    look.offsetX=std::clamp(look.offsetX,-400,400);
    look.offsetY=std::clamp(look.offsetY,-400,400);
    look.radius=std::clamp(look.radius,0,28);
    look.fontSize=std::clamp(look.fontSize,11,18);
    look.width=std::clamp(look.width,260,480);
    look.opacity=std::clamp(look.opacity,20,100);
    if(look.accent<0||look.accent>0xffffff)look.accent=0x6769ee;
    return look;
}
bool Same(const PasteAppearance& a,const PasteAppearance& b){
    return a.position==b.position&&a.material==b.material&&a.offsetX==b.offsetX&&a.offsetY==b.offsetY&&
           a.radius==b.radius&&a.fontSize==b.fontSize&&a.width==b.width&&a.opacity==b.opacity&&a.accent==b.accent;
}
bool CenterFallback(int position,HMONITOR target,HMONITOR pointer){
    return position==0&&target&&target!=pointer;
}
bool Glass(int material){return material==1||material==2;}
int VisibleMaterial(int choice,bool ready){return Glass(choice)&&!ready?0:choice;}
LumeMaterialParameters GlassParameters(int choice,HWND window,float radius=Radius){
    LumeMaterialParameters p{};
    p.size=sizeof(p);p.owner=window;p.frosted=choice==2;p.opticalProfile=p.frosted?1u:3u;
    p.cornerRadius=radius;p.lightForeground=1;p.studioScope=Scope;p.reducedMotion=1;
    return p;
}

// Use the higher-contrast foreground for the actual selected colour.
// The selection stays opaque even at the lowest background opacity.
double Luminance(unsigned rgb){
    const auto linear=[](unsigned c){
        const auto x=(c&255u)/255.;
        return x<=.04045?x/12.92:std::pow((x+.055)/1.055,2.4);
    };
    return .2126*linear(rgb>>16)+.7152*linear(rgb>>8)+.0722*linear(rgb);
}
unsigned Highlight(unsigned rgb){
    const auto l=Luminance(rgb);
    if(l<=.179||l>=.23)return rgb;
    // Keep medium-tone chips in the light-ink family with a small uniform
    // darkening rather than introducing an abrupt low-contrast text colour.
    const auto channel=[](unsigned c){return ((c&255u)*87+50)/100;};
    return (channel(rgb>>16)<<16)|(channel(rgb>>8)<<8)|channel(rgb);
}
unsigned Foreground(unsigned rgb){return Luminance(rgb)>.179?0u:0xffffffu;}
unsigned Pale(unsigned rgb){
    // Header, scroll position and number chip remain visible for dark accents.
    const auto channel=[](unsigned c){return ((c&255u)+255u)/2;};
    return (channel(rgb>>16)<<16)|(channel(rgb>>8)<<8)|channel(rgb);
}

// Keep a bounded, single-line preview. Never pass clipboard data to the
// accessibility worker, a window title, diagnostic logs or the filesystem.
std::wstring Preview(const std::wstring& input){
    std::wstring out;
    const std::size_t stop=std::min<std::size_t>(input.size(),256);
    out.reserve(stop+1);
    bool space=false;
    for(std::size_t i=0;i<stop;++i){
        const wchar_t ch=input[i];
        if(ch<=32||ch==0x3000||ch==0x2028||ch==0x2029){space=true;continue;}
        if((ch>=0x202a&&ch<=0x202e)||(ch>=0x2066&&ch<=0x2069))continue;
        if(space&&!out.empty())out+=L' ';
        space=false;
        out+=ch;
    }
    if(!out.empty()&&out.back()>=0xd800&&out.back()<=0xdbff)out.pop_back();
    if(input.size()>stop)out+=L"…";
    return out.empty()?L"（空白）":out;
}
void Draw(WidgetCanvas& c,const Rows& rows,std::size_t count,std::size_t selected,int material=0,
          const PasteAppearance& look={},std::size_t base=0,float scroll=0){
    using Weight=WidgetTextWeight;
    using Align=WidgetTextAlign;
    const auto width=static_cast<float>(look.width);
    const auto font=static_cast<float>(look.fontSize);
    const auto accent=static_cast<unsigned>(look.accent);
    const auto highlight=Highlight(accent),ink=Foreground(highlight),pale=Pale(accent);
    const float radius=static_cast<float>(look.radius),inner=std::min(10.f,radius*.55f);
    const float stride=RowHeight(look),height=Height(count,look),footer=height-Foot;
    const float tint=material==1?.66f:material==2?.56f:material==3?.45f:1.f;
    const float alpha=static_cast<float>(look.opacity)*.01f*tint;
    const bool contrast=alpha<.68f;
    // Paint the tint once: an opaque frame underneath would swallow opacity.
    c.Rounded({0,0,width,height},radius,material?0x080a19:0x14151c,alpha);
    if(!material){
        const float spread=std::max(1.f,radius);
        c.Line(spread,.6f,width-spread,.6f,0xdedfff,.37f,1);
        c.Line(spread,height-.6f,width-spread,height-.6f,0xc4c5e2,.24f,1);
        c.Line(.6f,spread,.6f,height-spread,0xc4c5e2,.28f,1);
        c.Line(width-.6f,spread,width-.6f,height-spread,0xc4c5e2,.28f,1);
        if(radius>1.f){
            for(int i=0;i<4;++i)c.AnnularSector(i<2?width-radius:radius,i==0||i==3?radius:height-radius,
                radius-1,radius,90.f*static_cast<float>(i),90,0xdedfff,.3f);
        }
    }
    const auto label=[&](const std::wstring& text,WidgetRect box,float px,unsigned fg,Weight weight,
                         Align align=Align::Left,bool selectedRow=false){
        if(contrast&&!selectedRow){
            auto shadow=box;shadow.y+=1;
            c.Text(text,shadow,px,0x000000,.94f,weight,align);
        }
        c.Text(text,box,px,fg,1,weight,align);
    };
    // Clipboard glyph
    c.Rounded({16,13,12,14},3,pale);
    c.Rounded({17.4f,14.4f,9.2f,11.2f},1.7f,0x171821);
    c.Rounded({18.7f,11,6.6f,4.6f},1.6f,pale);
    c.Line(19.5f,19,24.5f,19,pale,.9f,1.15f);
    c.Line(19.5f,22,23,22,pale,.9f,1.15f);
    label(L"剪贴板",{35,7,130,24},13,0xf1f1fb,Weight::Semibold);
    const auto counter=selected<count?std::to_wstring(selected+1)+L" / "+std::to_wstring(count):
        L"共 "+std::to_wstring(count)+L" 条";
    label(counter,{width-100,7,81,24},11.5f,contrast?0xf1f2fe:0xb8bad1,Weight::Medium,Align::Right);
    if(!count)label(selected?L"正在确认输入框…":L"还没有可选文本，请先复制文字",{10,Top,width-20,stride},
                    13,0xededf4,Weight::Medium,Align::Center);
    const bool more=count>MaxRows;
    if(count&&c.PushClip({0,Top,width,footer-Top})){
        for(std::size_t local=0;local<rows.size()&&base+local<count;++local){
            const auto i=base+local;
            const float y=Top+(static_cast<float>(i)-scroll)*stride;
            if(y>=footer||y+stride<=Top)continue;
            const float cy=y+stride*.5f;
            const bool active=i==selected;
            const float right=more?16.f:9.f;
            const WidgetRect card{8,y+1,width-8-right,stride-2};
            if(active){
                // A near-black swatch needs an outline against the dark pane.
                if(Luminance(highlight)<.035){
                    c.Rounded(card,inner,pale,.86f);
                    c.Rounded({card.x+1,card.y+1,card.width-2,card.height-2},
                              std::max(0.f,inner-1),highlight);
                }else c.Rounded(card,inner,highlight);
                c.Rounded({11,cy-6.5f,2.5f,13},1.25f,ink?pale:ink,.96f);
            }else if(alpha<.47f){
                // Keep text readable against a bright window under clear glass.
                c.Rounded(card,inner,0x10111c,.44f-alpha*.46f);
            }
            c.Rounded({18,cy-10,24,20},std::min(inner,5.f),active?(ink?0x06070d:0xffffff):0x303142,active?.2f:.94f);
            label(std::to_wstring(i+1),{18,cy-10,24,20},11.5f,active?ink:0xd0d1e4,
                  Weight::Semibold,Align::Center,active);
            const auto weight=active?Weight::Semibold:Weight::Normal;
            const float available=width-right-59;
            label(FitWeightedText(c,rows[local],available,font,weight),{49,y+1,available,stride-2},font,
                  active?ink:0xe7e8f2,weight,Align::Left,active);
        }
        c.PopClip();
    }
    if(more){
        const auto track=footer-Top-8;
        const auto thumb=std::max(18.f,track*static_cast<float>(MaxRows)/static_cast<float>(count));
        const auto distance=std::clamp(scroll/static_cast<float>(count-MaxRows),0.f,1.f);
        c.Rounded({width-9.5f,Top+4,2.5f,track},1.25f,0xffffff,.13f);
        c.Rounded({width-9.5f,Top+4+distance*(track-thumb),2.5f,thumb},1.25f,pale,.86f);
    }
    c.Line(15,footer+3,width-15,footer+3,0xffffff,.12f,1);
    const auto hint=!count?(selected?L"松开关闭 · Esc 取消":L"只记录开启后复制的文本 · 松开关闭"):
        selected>=count?L"V / 滚轮选择 · 松开关闭 · Esc 取消":L"V / 滚轮切换 · 松开粘贴 · Esc 取消";
    label(hint,{10,footer+5,width-20,24},width<290?10.5f:11.5f,
          contrast?0xe1e4f4:0xbec0d5,Weight::Normal,Align::Center);
}
bool ValidCaret(const RECT& caret,const RECT& bounds){
    return caret.right>=caret.left && caret.bottom>caret.top &&
        static_cast<LONGLONG>(caret.right)-caret.left<=96 &&
        static_cast<LONGLONG>(caret.bottom)-caret.top<=256 &&
        caret.left>=bounds.left && caret.left<bounds.right &&
        caret.top>=bounds.top && caret.top<bounds.bottom;
}
POINT Place(const RECT& work,const RECT& anchor,SIZE size,unsigned dpi,const PasteAppearance& requested={}){
    const auto look=Normalize(requested);
    const LONG gap=MulDiv(8,static_cast<int>(dpi),96);
    const LONG margin=MulDiv(20,static_cast<int>(dpi),96);
    LONG x=work.left+(work.right-work.left-size.cx)/2;
    LONG y=work.top+(work.bottom-work.top-size.cy)/2;
    if(look.position<=1){
        x=anchor.left;y=anchor.bottom+gap;
        if(y+size.cy>work.bottom)y=anchor.top-gap-size.cy;
    }else if(look.position>=3){
        y=work.bottom-margin-size.cy;
        if(look.position==4)x=work.right-margin-size.cx;
    }
    x+=MulDiv(look.offsetX,static_cast<int>(dpi),96);
    y+=MulDiv(look.offsetY,static_cast<int>(dpi),96);
    x=std::clamp(x,work.left,std::max(work.left,work.right-size.cx));
    y=std::clamp(y,work.top,std::max(work.top,work.bottom-size.cy));
    return {x,y};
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
        const auto maxX=(work.right-work.left)*96/static_cast<LONG>(width);
        const auto maxY=(work.bottom-work.top)*96/static_cast<LONG>(height);
        if(std::min(maxX,maxY)<48)return false;
        const auto next=std::min({x,static_cast<UINT>(maxX),static_cast<UINT>(maxY),768u});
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
