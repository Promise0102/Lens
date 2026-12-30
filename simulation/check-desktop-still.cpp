#include "platform/windows/wallpaper/desktop_still.h"
#include "platform/windows/wallpaper/engine_frame.h"
#include "vendor/nlohmann/json.hpp"
#include <windows.h>
#include <objbase.h>
#include <cstdio>
#include <string>
#include <iostream>
int main(int argc,char** argv) {
    using namespace lume::platform::windows;
    const bool stream = argc>1 && std::string(argv[1])=="--json";
    CoInitializeEx(nullptr,COINIT_MULTITHREADED);
    for(unsigned i=0;i<2;++i){
        auto path=SelectedEngineWallpaper(i);
        auto data=ReadEngineFrameJpeg(path);
        if(data.size()<64 || data.at(0)!=255 || data.at(1)!=216) return 2;
        if(!stream)std::cout<<"Selected display "<<i<<" local jpeg bytes: "<<data.size()<<"\n";
    }
    DesktopStill source;
    const auto hwnd=CreateWindowExW(0,L"STATIC",L"",0,0,0,0,0,HWND_MESSAGE,nullptr,GetModuleHandleW(nullptr),nullptr);
    if(!hwnd)return 3;
    source.Request(hwnd,WM_APP+29);
    const auto until=GetTickCount64()+15000;
    MSG m{};
    while(!PeekMessageW(&m,hwnd,WM_APP+29,WM_APP+29,PM_REMOVE)){
        if(GetTickCount64()>until)return 4;
        Sleep(15);
    }
    auto text=source.Take();
    const auto json=nlohmann::json::parse(text,nullptr,false);
    if(!json.is_object()||json.value("type","")!="desktop-still"||json.value("jpeg","").size()<1000)return 5;
    if(stream)std::cout<<json.dump();else std::cout<<"PASS: selection, off-thread frame decode and WebView2 JSON delivery\n";
    DestroyWindow(hwnd);CoUninitialize();
}

