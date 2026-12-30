// Read-only taskbar diagnosis. The build extracts only the matching code.
// Does not install hooks or invoke any commands. Never print application IDs,
// names, native window titles, coordinates, handles or process IDs.
#include "read_only_resolution.h"
#include <cstdio>
using namespace lume::platform::windows::taskbar_middle;

bool VisibleBar(HWND h){
    if(!h||!IsWindowVisible(h)||IsIconic(h)||!Owner(h)||Owner(h)!=Owner(GetShellWindow()))return false;
    DWORD cloak=0;
    if(SUCCEEDED(DwmGetWindowAttribute(h,DWMWA_CLOAKED,&cloak,sizeof(cloak)))&&cloak)return false;
    RECT rc{},overlap{};MONITORINFO m{};m.cbSize=sizeof(m);
    if(!GetWindowRect(h,&rc)||!GetMonitorInfoW(MonitorFromWindow(h,MONITOR_DEFAULTTONULL),&m)||
       !IntersectRect(&overlap,&rc,&m.rcMonitor))return false;
    return overlap.bottom-overlap.top>=12 && overlap.right-overlap.left>=12;
}
int main(){
    std::vector<HWND> bars;
    for(const auto* cls:{L"Shell_TrayWnd",L"Shell_SecondaryTrayWnd"}){
        HWND h=nullptr;
        while((h=FindWindowExW(nullptr,h,cls,nullptr))){
            const auto visible=VisibleBar(h);
            std::printf("%s taskbar: %s\n",Same(cls,L"Shell_TrayWnd")?"primary":"secondary",visible?"visible":"hidden");
            if(visible)bars.push_back(h);
        }
    }
    std::fflush(stdout);
    if(bars.empty()){std::puts("No visible native taskbar; inspection skipped.");return 0;}
    if(FAILED(CoInitializeEx(nullptr,COINIT_MULTITHREADED)))return 3;
    {
        TaskbarReader reader;
        if(!reader.Initialize())return 4;
        for(const auto bar:bars){
            if(!VisibleBar(bar))continue;
            ComPtr<IUIAutomationElement> root;
            if(FAILED(reader.api->ElementFromHandle(bar,&root))||!root)continue;
            ComPtr<IUIAutomationCondition> first,second,either;
            const auto byClass=[&](const wchar_t* cls,ComPtr<IUIAutomationCondition>& out){
                Text text;text.data=SysAllocString(cls);VARIANT value{};value.vt=VT_BSTR;value.bstrVal=text.data;
                return SUCCEEDED(reader.api->CreatePropertyCondition(UIA_ClassNamePropertyId,value,&out));
            };
            if(!byClass(L"Taskbar.TaskListButtonAutomationPeer",first)||!byClass(L"Taskbar.TaskListButton",second)||
               FAILED(reader.api->CreateOrCondition(first.Get(),second.Get(),&either)))return 5;
            ComPtr<IUIAutomationElementArray> buttons;
            if(FAILED(root->FindAll(TreeScope_Descendants,either.Get(),&buttons))||!buttons)continue;
            int count=0;buttons->get_Length(&count);
            int windows=0,grouped=0,unknown=0,resolved=0,singles=0,pins=0,covered=0,resWindow=0,resGroup=0;
            ULONGLONG worst=0;
            for(int i=0;i<count&&i<100;++i){
                if(!VisibleBar(bar))break;
                ComPtr<IUIAutomationElement> button;
                if(FAILED(buttons->GetElement(i,&button))||!button)continue;
                Text id;
                if(FAILED(button->get_CurrentAutomationId(&id.data)))continue;
                const auto key=id.Get();
                if(HandleOf(key))++windows;
                else if(Prefix(key,L"Appid:"))++grouped;
                else{++unknown;continue;}
                RECT rc{};BOOL off=TRUE;
                if(FAILED(button->get_CurrentBoundingRectangle(&rc))||FAILED(button->get_CurrentIsOffscreen(&off))||off)continue;
                POINT pt{(rc.left+rc.right)/2,(rc.top+rc.bottom)/2};
                if(SystemBar(pt)!=bar){++covered;continue;}
                auto start=GetTickCount64();
                // The reader receives just the shell's accessible button label
                // and identifier. No window text is read from any application.
                auto target=reader.Read(pt,bar);
                const auto elapsed=GetTickCount64()-start;
                if(elapsed>worst)worst=elapsed;
                if(target){++resolved;if(HandleOf(key))++resWindow;else ++resGroup;}
                if(Prefix(key,L"Appid:")){
                    Text label;if(SUCCEEDED(button->get_CurrentName(&label.data))){
                        if(!SingleLabel(label.Get()).empty())++singles;
                        else ++pins;
                    }
                }
            }
            std::printf("Buttons=%d Window=<hex>: %d / Appid=<redacted>: %d / unknown=%d / covered=%d / single markers=%d / pinned or group=%d / matched=%d (window=%d, appid=%d) / max ms=%llu\n",
                count,windows,grouped,unknown,covered,singles,pins,resolved,resWindow,resGroup,worst);
        }
    }
    CoUninitialize();
    return 0;
}
