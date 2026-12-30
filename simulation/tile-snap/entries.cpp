// Non-input desktop only. No real app, WebView, pointer or preference file.
#include "platform/windows/clock/native_clock_window.h"
#include "platform/windows/calendar/native_calendar_window.h"
#include "core/widget/widget_preferences.h"
#include <windows.h>
#include <thread>
#include <stdexcept>
#include <cstdio>
#define private public
#include "platform/windows/notes/notes_page_window.h"
#undef private
#include "platform/windows/notes/notes_page_window.cpp"
using namespace lume;
using namespace lume::platform::windows;
namespace {
void Check(bool valid,const char* what){if(!valid)throw std::runtime_error(what);}
RECT Bounds(HWND hwnd){RECT r{}; Check(GetWindowRect(hwnd,&r)!=FALSE,"bounds");return r;}
void RectAt(HWND hwnd,const RECT& r){
    Check(SetWindowPos(hwnd,nullptr,r.left,r.top,r.right-r.left,r.bottom-r.top,SWP_NOACTIVATE|SWP_NOZORDER)!=FALSE,"place test window");
}
void Mouse(HWND hwnd,UINT msg,POINT point){
    ScreenToClient(hwnd,&point);
    SendMessageW(hwnd,msg,msg==WM_LBUTTONUP?0:MK_LBUTTON,MAKELPARAM(point.x,point.y));
}
void Run(){
    HINSTANCE instance=GetModuleHandleW(nullptr);
    const auto target=CreateWindowExW(WS_EX_TOOLWINDOW,L"STATIC",L"target",WS_POPUP|WS_VISIBLE,
        700,100,125,300,nullptr,nullptr,instance,nullptr);
    Check(target&&SetPropW(target,widget_snap::Capability,reinterpret_cast<HANDLE>(1)),"peer");
    const int dpi=static_cast<int>(GetDpiForWindow(target));
    const auto px=[dpi](int value){return MulDiv(value,dpi,96);};
    auto peer=[&](LONG x,LONG top){RectAt(target,{x,top,x+px(110),top+px(190)});};
    {
        unsigned saves=0;clock::Appearance look{};look.x=px(70);look.y=px(75);
        clock::Style style=clock::Style::DigitalCard;
        NativeClockWindow* view=nullptr;
        NativeClockWindow clockWindow(instance,[&](clock::Action a){
            ++saves;look.x=a.value;look.y=a.secondary;
            if(a.type==clock::ActionType::Bounds){look.width=a.width;look.height=a.height;}
            else if(a.type==clock::ActionType::ScaleAndPosition)look.scale=a.scale;
            view->Configure(style,look);
        });
        view=&clockWindow;
        Check(view->Configure(style,look)&&view->Start(),"clock opens");
        const auto w=view->Handle();
        auto init=Bounds(w);peer(init.right+px(8+18),init.top);
        POINT grab{init.right-px(4),init.top+px(60)};
        Mouse(w,WM_LBUTTONDOWN,grab);Mouse(w,WM_LBUTTONUP,grab);
        Check(!saves&&Bounds(w).right==init.right,"click without motion");
        Mouse(w,WM_LBUTTONDOWN,grab);Mouse(w,WM_MOUSEMOVE,{grab.x+px(6),grab.y});
        SendMessageW(w,WM_CANCELMODE,0,0);
        Check(!saves&&Bounds(w).right==init.right,"cancel card");
        Mouse(w,WM_LBUTTONDOWN,grab);Mouse(w,WM_MOUSEMOVE,{grab.x+px(4),grab.y});
        Mouse(w,WM_LBUTTONUP,{grab.x+px(4),grab.y});
        Check(saves==1&&Bounds(w).right==Bounds(target).left-px(8),"card release nearest");
        init=Bounds(w);
        grab={init.right-px(4),init.top+px(60)};
        Mouse(w,WM_LBUTTONDOWN,grab);
        Mouse(w,WM_MOUSEMOVE,{grab.x-px(300),grab.y});
        Mouse(w,WM_LBUTTONUP,{grab.x-px(300),grab.y});
        Check(look.width==clock::kCardMinExtent,"clock minimum");
        style=clock::Style::Simple;look.width=look.height=0;look.scale=100;
        Check(view->Configure(style,look),"strip");
        init=Bounds(w);peer(init.right+px(60),init.top);
        grab={init.right-px(4),init.top+px(60)};
        Mouse(w,WM_LBUTTONDOWN,grab);Mouse(w,WM_MOUSEMOVE,{grab.x+px(40),grab.y});
        Mouse(w,WM_LBUTTONUP,{grab.x+px(40),grab.y});
        auto r=Bounds(w);
        Check(look.scale==110&&r.right==Bounds(target).left-px(8)&&
           std::abs((r.right-r.left)*.475-(r.bottom-r.top))<2.0,"strip exact edge with fixed aspect ratio");
        peer(r.right+px(39),r.top);
        POINT center{(r.left+r.right)/2,(r.top+r.bottom)/2};
        auto moved=r;OffsetRect(&moved,px(15),0);
        const auto beforeMove=saves;
        Mouse(w,WM_LBUTTONDOWN,center);
        SendMessageW(w,WM_MOVING,0,reinterpret_cast<LPARAM>(&moved));
        RectAt(w,moved);
        Mouse(w,WM_LBUTTONUP,{center.x+px(15),center.y});
        Check(Bounds(w).right==Bounds(target).left-px(8)&&saves==beforeMove+1,"clock final move");
        const auto prior=saves;
        look.locked=true;view->Configure(style,look);
        Mouse(w,WM_LBUTTONDOWN,grab);Mouse(w,WM_LBUTTONUP,{grab.x+px(6),grab.y});
        Check(prior==saves,"locked clock");
        view->Stop();
    }
    {
        unsigned saves=0;
        calendar::Preferences prefs;prefs.enabled=true;prefs.Active()->hasPosition=true;
        prefs.Active()->x=px(48);prefs.Active()->y=px(55);
        prefs.Active()->width=440;prefs.Active()->height=360;
        prefs.ActiveAppearance().material=calendar::Material::None;
        NativeCalendarWindow cal(instance,[&](calendar::Action a){if(a.type==calendar::ActionType::Bounds)++saves;},[]{});
        Check(cal.Configure(prefs),"cal config");Check(cal.Start(),"calendar opens");
        const auto w=cal.Handle();const auto init=Bounds(w);peer(init.right+px(45),init.top);
        SendMessageW(w,WM_ENTERSIZEMOVE,0,0);SendMessageW(w,WM_EXITSIZEMOVE,0,0);
        Check(!saves,"calendar no change");
        auto prop=init;prop.right=Bounds(target).left-px(8)-px(6);
        SendMessageW(w,WM_ENTERSIZEMOVE,0,0);
        SendMessageW(w,WM_SIZING,WMSZ_RIGHT,reinterpret_cast<LPARAM>(&prop));
        Check(prop.right==Bounds(target).left-px(8),"live calendar");
        prop.right-=px(17);RectAt(w,prop);SendMessageW(w,WM_EXITSIZEMOVE,0,0);
        Check(Bounds(w).right==Bounds(target).left-px(8)&&saves==1,"calendar final readback");
        SendMessageW(w,WM_ENTERSIZEMOVE,0,0);RectAt(w,init);SendMessageW(w,WM_CANCELMODE,0,0);
        SendMessageW(w,WM_EXITSIZEMOVE,0,0); Check(saves==1,"calendar cancel");
        peer(init.right+px(39),init.top);auto moved=init;OffsetRect(&moved,px(15),0);
        SendMessageW(w,WM_ENTERSIZEMOVE,0,0);
        SendMessageW(w,WM_MOVING,0,reinterpret_cast<LPARAM>(&moved));RectAt(w,moved);
        SendMessageW(w,WM_EXITSIZEMOVE,0,0);
        Check(Bounds(w).right==Bounds(target).left-px(8)&&saves==2,"calendar final move");
        cal.Stop();
    }
    {
        unsigned saves=0;RECT saved{};
        auto state=std::make_shared<NotesPageWindow::State>();state->options.noteId="fake";
        state->options.boundsChanged=[&](widget::Preferences){++saves;saved=Bounds(state->hwnd);};
        WNDCLASSW cls{};cls.hInstance=instance;cls.lpfnWndProc=NotesPageWindow::State::Proc;
        cls.lpszClassName=L"LensNoteSnapFixture";
        Check(RegisterClassW(&cls)!=0,"note class");
        const auto w=CreateWindowExW(WS_EX_TOOLWINDOW,cls.lpszClassName,L"",WS_POPUP|WS_VISIBLE,
            px(50),px(50),px(305),px(230),nullptr,nullptr,instance,state.get());
        Check(w!=nullptr,"note opens");state->snap.Bind(w);
        auto init=Bounds(w);peer(init.right+px(60),init.top);
        auto proposal=init;proposal.right=Bounds(target).left-px(8+17);
        SendMessageW(w,WM_ENTERSIZEMOVE,0,0);
        SendMessageW(w,WM_SIZING,WMSZ_RIGHT,reinterpret_cast<LPARAM>(&proposal));RectAt(w,proposal);
        SendMessageW(w,WM_CAPTURECHANGED,0,0);SendMessageW(w,WM_EXITSIZEMOVE,0,0);
        Check(saves==1&&saved.right==Bounds(target).left-px(8),"note saves final rect");
        SendMessageW(w,WM_ENTERSIZEMOVE,0,0);RectAt(w,init);SendMessageW(w,WM_CANCELMODE,0,0);
        SendMessageW(w,WM_EXITSIZEMOVE,0,0);Check(saves==1,"note cancel");
        auto moved=init;OffsetRect(&moved,px(36),0);
        SendMessageW(w,WM_ENTERSIZEMOVE,0,0);RectAt(w,moved);
        SendMessageW(w,WM_EXITSIZEMOVE,0,0);
        Check(saves==2&&saved.right==Bounds(target).left-px(8),"note final move");
        state->options.preferences.locked=true;SendMessageW(w,WM_ENTERSIZEMOVE,0,0);
        SendMessageW(w,WM_EXITSIZEMOVE,0,0);Check(saves==2,"note lock");
        DestroyWindow(w);
    }
    DestroyWindow(target);
}
}
int main(){
    int status=1;HDESK desk=nullptr;
    std::thread thread([&]{
        try{
            auto name=L"Lens-Snap-"+std::to_wstring(GetCurrentProcessId())+L"-"+std::to_wstring(GetTickCount64());
            desk=CreateDesktopW(name.c_str(),nullptr,nullptr,0,DESKTOP_CREATEWINDOW|DESKTOP_READOBJECTS|DESKTOP_WRITEOBJECTS,nullptr);
            Check(desk&&SetThreadDesktop(desk),"private desktop");
            BOOL input=TRUE;DWORD len=0;
            Check(GetUserObjectInformationW(desk,UOI_IO,&input,sizeof(input),&len)&&!input,"refuse real desktop");
            Check(SUCCEEDED(OleInitialize(nullptr)),"OLE");
            Run();OleUninitialize();status=0;
            std::puts("PASS private tile windows: clock card/strip, calendar, note, live/release, 8 DIP gap, scale, lock and cancel");
        }catch(const std::exception& e){std::fprintf(stderr,"FAIL: %s\n",e.what());}
    });
    thread.join();if(desk)CloseDesktop(desk);return status;
}
