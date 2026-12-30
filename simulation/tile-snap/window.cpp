#include "platform/windows/widget_ui/native_widget_window.h"
#include "core/widget/snap_geometry.h"
#include <objbase.h>
#include <stdexcept>
#include <thread>
#include <iostream>

using namespace lume;
using namespace lume::platform::windows;
void Check(bool ok,const char* message){if(!ok)throw std::runtime_error(message);}
void Place(HWND h,RECT r) {
    Check(SetWindowPos(h,nullptr,r.left,r.top,r.right-r.left,r.bottom-r.top,SWP_NOZORDER|SWP_NOACTIVATE)!=FALSE,"placement");
}
RECT Bounds(HWND h){RECT r{};Check(GetWindowRect(h,&r)!=FALSE,"bounds");return r;}
void Exercise(){
    const widget::Limits limits{260,240,120,120,720,720};
    widget::Preferences saved{};
    WidgetWindowPorts ports;
    ports.glass=false;ports.showCloseButton=false;
    ports.draw=[](WidgetCanvas& c,float w,float h){c.Rounded({0,0,w,h},12,0x213152,1);};
    ports.action=[&](WidgetAction kind,const widget::Preferences& p){if(kind==WidgetAction::Bounds)saved=p;};
    NativeWidgetWindow source(GetModuleHandleW(nullptr),L"Tile A",limits,ports);
    NativeWidgetWindow peer(GetModuleHandleW(nullptr),L"Tile B",limits,ports);
    auto prefs=widget::Defaults(limits);prefs.enabled=true;prefs.placed=true;prefs.x=100;prefs.y=130;
    Check(source.Configure(prefs)&&source.Start()&&peer.Configure(prefs)&&peer.Start(),"fixture windows");
    const auto h=source.Handle(),neighbor=peer.Handle();
    const auto dpi=GetDpiForWindow(h);
    const auto dip=[&](int p){return MulDiv(p,static_cast<int>(dpi),96);};
    const LONG gap=static_cast<LONG>(widget::SnapSpacing(dpi));
    const LONG row=125,edge=540;
    const RECT target{edge,row,edge+dip(220),row+dip(205)};
    Place(neighbor,target);
    const LONG anchor=edge-gap-dip(208);
    const RECT initial{anchor,row,anchor+dip(160),row+dip(205)};
    Place(h,initial);
    auto begin=[&]{SendMessageW(h,WM_ENTERSIZEMOVE,0,0);};
    auto finish=[&]{SendMessageW(h,WM_EXITSIZEMOVE,0,0);};
    begin();RECT live=initial;live.right=edge-gap-dip(6);
    SendMessageW(h,WM_SIZING,WMSZ_RIGHT,reinterpret_cast<LPARAM>(&live));
    Check(live.right==edge-gap&&live.left==anchor,"interactive resize directly updates RECT");
    Place(h,live);finish();
    Check(Bounds(h).right==edge-gap&&saved.width==208,"immediate resize persistence");
    Place(h,initial);begin();RECT close=initial;close.right=edge-gap-dip(18);
    SendMessageW(h,WM_SIZING,WMSZ_RIGHT,reinterpret_cast<LPARAM>(&close));
    Check(close.right==edge-gap-dip(18),"outside live band");
    Place(h,close);finish();
    Check(Bounds(h).right==edge-gap&&saved.width==208,"release corrects live HWND before persistence");
    Place(h,initial);begin();close.right=edge-gap-dip(18);
    SendMessageW(h,WM_SIZING,WMSZ_RIGHT,reinterpret_cast<LPARAM>(&close));Place(h,close);
    SendMessageW(h,WM_CANCELMODE,0,0);finish();
    Check(Bounds(h).right==close.right,"cancel skips settle");
    begin();finish();Check(Bounds(h).right==close.right,"click alone does not settle");
    begin();RECT move=close;
    SendMessageW(h,WM_MOVING,0,reinterpret_cast<LPARAM>(&move));
    move=close;OffsetRect(&move,-dip(1),dip(13));Place(h,move);finish();
    auto after=Bounds(h);
    Check(after.right==edge-gap&&after.top==row&&after.right-after.left==move.right-move.left,"move release preserves dimensions");
    prefs.locked=true;Check(source.Configure(prefs),"lock");Place(h,initial);begin();
    RECT locked=initial;locked.right=edge-gap-dip(3);
    SendMessageW(h,WM_SIZING,WMSZ_RIGHT,reinterpret_cast<LPARAM>(&locked));finish();
    Check(locked.right==edge-gap-dip(3)&&Bounds(h).right==initial.right,"locked window has no magnetic behavior");
    source.Stop();peer.Stop();
}
int main(){
    int status=2;HDESK desk=nullptr;
    std::thread test([&]{
        try{
            const auto name=L"LensTileSnap_"+std::to_wstring(GetCurrentProcessId());
            desk=CreateDesktopW(name.c_str(),nullptr,nullptr,0,DESKTOP_CREATEWINDOW|DESKTOP_READOBJECTS|DESKTOP_WRITEOBJECTS,nullptr);
            Check(desk&&SetThreadDesktop(desk),"private, never activated desktop required");
            Check(SUCCEEDED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)),"COM");
            Exercise();CoUninitialize();
            std::cout<<"PASS: two private tiles, WM_SIZING, release RECT, persistence, cancel, idle and lock.\n";
            status=0;
        }catch(const std::exception& ex){std::cerr<<"FAIL: "<<ex.what()<<'\n';}
    });
    test.join();if(desk)CloseDesktop(desk);return status;
}
