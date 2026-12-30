// Exercise native brightness routing with compile-time mock display handles.
// No DXVA2 or WMI libraries are linked into this fixture.
#include <windows.h>
#include <physicalmonitorenumerationapi.h>
#include <highlevelmonitorconfigurationapi.h>
#include <lowlevelmonitorconfigurationapi.h>
#include <cassert>
#include <cstdio>
#include <cwchar>
#include <vector>
#include <string>
#include <thread>
namespace hw {
struct Fake {
    const wchar_t* name;
    DWORD lo,cur,hi;
    bool vcp=false,available=true,writable=true;
    int writes=0;
};
struct Screen {
    const wchar_t* source;
    std::vector<Fake*> panels;
};
std::vector<Screen*> monitors;
Fake* zeroPanel=nullptr;
Fake* Resolve(HANDLE h) {
    auto* panel=h?static_cast<Fake*>(h):zeroPanel;
    assert(panel);
    return panel;
}
unsigned opened=0,closed=0;
BOOL Enumerate(HDC,LPRECT,MONITORENUMPROC ask,LPARAM ctx) {
    for (auto* screen:monitors)
        if (!ask(reinterpret_cast<HMONITOR>(screen),nullptr,nullptr,ctx))return FALSE;
    return TRUE;
}
BOOL Device(HMONITOR h,MONITORINFOEXW* info) {
    wcscpy_s(info->szDevice,reinterpret_cast<Screen*>(h)->source);
    return TRUE;
}
BOOL Count(HMONITOR h,DWORD* count) {
    *count=static_cast<DWORD>(reinterpret_cast<Screen*>(h)->panels.size());return TRUE;
}
BOOL Open(HMONITOR h,DWORD count,PHYSICAL_MONITOR* out) {
    auto& list=reinterpret_cast<Screen*>(h)->panels;
    assert(list.size()==count);
    for(DWORD i=0;i<count;++i) {
        out[i].hPhysicalMonitor=list[i]==zeroPanel?nullptr:list[i];
        wcscpy_s(out[i].szPhysicalMonitorDescription,list[i]->name);
    }
    opened+=count;
    return TRUE;
}
BOOL Close(DWORD n,PHYSICAL_MONITOR*) {closed+=n;return TRUE;}
BOOL High(HANDLE h,DWORD* low,DWORD* current,DWORD* high) {
    auto* panel=Resolve(h);if(panel->vcp||!panel->available)return FALSE;
    *low=panel->lo;*current=panel->cur;*high=panel->hi;return TRUE;
}
BOOL Low(HANDLE h,BYTE code,MC_VCP_CODE_TYPE* type,DWORD* level,DWORD* maximum) {
    assert(code==0x10);
    auto* panel=Resolve(h);if(!panel->vcp||!panel->available)return FALSE;
    *type=MC_SET_PARAMETER;*level=panel->cur;*maximum=panel->hi;return TRUE;
}
BOOL Change(HANDLE h,DWORD value,bool vcp){
    auto* panel=Resolve(h);
    assert(panel->vcp==vcp);
    assert(value>=panel->lo&&value<=panel->hi);
    if(!panel->writable)return FALSE;
    panel->cur=value;
    ++panel->writes;
    return TRUE;
}
BOOL WriteHigh(HANDLE h,DWORD v){return Change(h,v,false);}
BOOL WriteLow(HANDLE h,BYTE c,DWORD v){assert(c==0x10);return Change(h,v,true);}
}
#define EnumDisplayMonitors hw::Enumerate
#define GetMonitorInfoW hw::Device
#define GetNumberOfPhysicalMonitorsFromHMONITOR hw::Count
#define GetPhysicalMonitorsFromHMONITOR hw::Open
#define DestroyPhysicalMonitors hw::Close
#define GetMonitorBrightness hw::High
#define GetVCPFeatureAndVCPFeatureReply hw::Low
#define SetMonitorBrightness hw::WriteHigh
#define SetVCPFeature hw::WriteLow
#include "platform/windows/control_center/brightness_devices.h"
namespace br=lume::platform::windows::control_center::brightness;
int main(){
    using hw::Fake;
    using hw::Screen;
    using br::Route;
    using br::Panel;
    Fake normal{L"Panel A",10,60,210};
    Fake legacy{L"Panel A",0,125,250,true};
    Fake disabled{L"Panel C",0,0,0,false,false};
    Fake badRange{L"Panel D",30,29,100};
    Screen group{L"SOURCE1",{&normal,&legacy,&disabled,&badRange}};
    hw::monitors={&group};
    std::vector<Route> routes={
        {L"LAPTOP",{{L"\\\\?\\DISPLAY#TEST#ABC#{GUID}",L"Laptop",true}}},
        {L"SOURCE1",{{L"UID-A",L"Panel A",false},{L"UID-B",L"Panel A",false}}},
        {L"UNCONTROLLABLE",{{L"UID-3",L"Panel Z",false}}},
        {L"SECOND-PANEL",{{L"UID-4",L"Other",true}}}
    };
    std::vector<Panel> panels={{L"DISPLAY\\TEST\\ABC_0",40,{0,20,40,60,80,100}}};
    assert(br::PanelMatches(L"\\\\?\\DISPLAY#Test#Abc#{GUID}",panels[0].instance));
    assert(!br::PanelMatches(L"\\\\?\\DISPLAY#Test#Abc#{GUID}",L"DISPLAY\\TEST\\ABCD_0"));
    assert(br::IsPanel(DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS));
    assert(!br::IsPanel(DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HDMI));
    auto cache=br::Discover(routes,panels);
    assert(cache.items.size()==3&&cache.unavailable==4&&cache.unavailableExternal==3);
    auto visible=cache.Public();
    assert(!visible[0].internal&&!visible[1].internal&&visible[2].internal);
    assert(visible[0].level==25&&visible[1].level==50&&visible[2].level==40);
    assert(visible[0].name!=visible[1].name&&visible[0].id!=visible[1].id);
    assert(hw::opened==4&&hw::closed==0);
    int panelWrites=0;
    auto writePanel=[&](const std::wstring& id,int value){
        assert(id==panels[0].instance&&value==60); ++panelWrites;return true;
    };
    assert(cache.items[1].Apply(routes,65,writePanel));
    assert(legacy.cur==163&&normal.writes==0&&legacy.writes==1);
    assert(cache.items[0].Apply(routes,-10,writePanel)&&normal.cur==10);
    assert(cache.items[0].Apply(routes,180,writePanel)&&normal.cur==210);
    assert(cache.items[2].Apply(routes,57,writePanel)&&panelWrites==1&&cache.items[2].info.level==60);
    normal.writable=false;
    assert(!cache.items[0].Apply(routes,10,writePanel)&&cache.items[0].info.level==100);
    auto swapped=routes;swapped[1].targets[0].path=L"replacement";
    assert(!cache.items[1].Apply(swapped,17,writePanel)&&legacy.writes==1);
    auto unplugged=routes;unplugged.erase(unplugged.begin()+1);
    assert(!cache.items[1].Apply(unplugged,12,writePanel)&&legacy.writes==1);
    Screen replacement{L"SOURCE1",{&normal}};
    hw::monitors={&replacement};
    assert(!cache.items[1].Apply(routes,16,writePanel)&&legacy.writes==1);
    hw::monitors={&group};
    cache={};
    assert(hw::closed==hw::opened);
    std::thread worker([&]{
        thread_local br::Snapshot other;
        other=br::Discover(routes,panels);
        assert(other.items[0].info.id==visible[0].id&&other.items[1].info.id==visible[1].id);
        assert(other.items[1].info.level==65);
    });
    worker.join();
    assert(hw::closed==hw::opened&&hw::opened==8);
    assert(br::Discover({},{}).unavailableExternal==0);
    // A real DXVA2 call can return a valid null-valued handle. A value of
    // zero is also a valid brightness, independent of the handle number.
    Fake first{L"Generic PnP Monitor",0,0,100};
    Screen primary{L"PRIMARY",{&first}};
    hw::monitors={&primary};hw::zeroPanel=&first;
    const std::vector<Route> exact={{L"PRIMARY",{{L"MONITOR-1",L"Desktop screen",false}}}};
    for(bool lowLevel:{false,true}){
        first.cur=0;first.vcp=lowLevel;
        auto current=br::Discover(exact,{});
        assert(current.unavailableExternal==0&&current.items.size()==1);
        auto& screen=current.items.front();
        assert(!screen.handle&&!screen.info.internal&&screen.info.level==0&&screen.range.vcp==lowLevel);
        assert(screen.info.name==L"Desktop screen");
        assert(screen.Apply(exact,37,writePanel)&&first.cur==37);
        assert(screen.Apply(exact,0,writePanel)&&first.cur==0);
        assert(!screen.Apply({},54,writePanel)&&first.cur==0);
        first.available=false;
        auto missing=br::Discover(exact,{});
        assert(missing.items.empty()&&missing.unavailableExternal==1);
        first.available=true;
    }
    assert(first.writes==4&&panelWrites==1&&hw::opened==hw::closed);
    puts("PASS: zero DXVA2 handle at 0%, hardware and VCP paths, disconnect and cleanup.");
    puts("PASS: mock external-first, multi-physical, mixed WMI and DDC/CI, VCP 0x10, routing, limits, removal, failed writes, stable IDs and handle cleanup.");
}
