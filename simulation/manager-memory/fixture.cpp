// Only the native settings host and shipped offline resources. No shell services.
// Keep the HWND offscreen and unlisted throughout this isolated measurement.
#include <windows.h>
#include <cstdio>
#include <iostream>
#include <string>
static BOOL ShowFixture(HWND h,int how) {
 if(how==SW_SHOWNORMAL||how==SW_SHOW||how==SW_RESTORE){
  SetWindowLongPtrW(h,GWL_EXSTYLE,(GetWindowLongPtrW(h,GWL_EXSTYLE)&~WS_EX_APPWINDOW)|WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE);
  SetWindowPos(h,nullptr,-30000,-30000,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE);
  return ShowWindow(h,SW_SHOWNOACTIVATE);
 }
 return ShowWindow(h,how);
}
static bool cancelStartup=false;
static UINT_PTR FixtureTimer(HWND,UINT_PTR,UINT,TIMERPROC);
#define SetTimer FixtureTimer
#define ShowWindow ShowFixture
#define LENS_WEBVIEW_VERIFICATION 1
#include "platform/windows/manager_window.cpp"
#include "platform/windows/webview_page_window.cpp"
#undef ShowWindow
#undef SetTimer
using namespace lume;
static UINT_PTR FixtureTimer(HWND h,UINT_PTR id,UINT ms,TIMERPROC callback){
 // Queue close just as COM creation starts, irrespective of integrity-check speed.
 if(cancelStartup&&h&&id==platform::windows::kStartupTimeout)
  PostMessageW(h,WM_CLOSE,0,0);
 return SetTimer(h,id,ms,callback);
}
static platform::windows::WebViewPageWindow* active;
static ULONGLONG start=0,loaded=0;
static int stage=0, ready=0;
static std::string mode;
static void CALLBACK Timer(HWND,UINT,UINT_PTR,DWORD){
 auto elapsed=GetTickCount64()-loaded;
 if(GetTickCount64()-start>45000){stage=-1;active->RequestClose();return;}
 if(mode=="release"){
  if(loaded&&elapsed>=1000)active->RequestClose();
  return;
 }
 if(!loaded)return;
 auto h=active->Handle();
 if(stage==0&&elapsed>=4400){
   std::cout<<"minimize "<<elapsed<<std::endl;
   ShowWindow(h,SW_SHOWMINNOACTIVE);stage=1;
 } else if(stage==1&&elapsed>=22500){
   std::cout<<"restore "<<elapsed<<std::endl;
   ShowWindow(h,SW_SHOWNOACTIVATE);stage=2;
 } else if(stage==2&&elapsed>=29000){
   if(IsIconic(h))stage=-2;else stage=3;
   active->RequestClose();
 }
}
// Leave the native shell and its apartment running after the manager closes.
// Exiting the fixture at that point would conceal leaked WebView processes.
static int CheckRelease(){
 if(FAILED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)))return 1;
 int result=0;
 for(stage=0;stage<4;++stage){
  loaded=0;
  cancelStartup=stage==0;
  const int status=active->Run(GetModuleHandleW(nullptr),[](ui::PageCommand c){
   if(c==ui::PageCommand::Ready)loaded=GetTickCount64();
   return std::wstring{};
  },true);
  if(stage<0||status||active->Handle()||(stage==0)!=(loaded==0)){result=1;break;}
  const auto closed=GetTickCount64();
  std::cout<<"closed "<<stage<<" "<<closed-start<<std::endl;
  // Cancel a cold start and immediately reopen. Also reopen a fully loaded
  // manager while the prior browser group is still shutting down.
  if(stage==0||stage==2)continue;
  while(GetTickCount64()-closed<10000){
   MSG msg{};
   while(PeekMessageW(&msg,nullptr,0,0,PM_REMOVE)){TranslateMessage(&msg);DispatchMessageW(&msg);}
   MsgWaitForMultipleObjects(0,nullptr,FALSE,25,QS_ALLINPUT);
  }
 }
 CoUninitialize();
 return result;
}
int main(int argc,char** argv){
 mode=argc>1?argv[1]:"catalog";
 platform::windows::WebViewPageWindow host;
 active=&host;start=GetTickCount64();
 const auto timer=SetTimer(nullptr,0,75,&Timer);
 if(mode=="release"){
  const int result=CheckRelease();
  KillTimer(nullptr,timer);
  return result;
 }
 host.ConfigureApplicationCommands([](std::wstring_view s){
   if(s.find(L"\"bench\"")!=s.npos)std::wcout<<s<<std::endl;
 });
 int r=host.Run(GetModuleHandleW(nullptr),[&](ui::PageCommand c){
  if(c==ui::PageCommand::Ready){
   if(!loaded)loaded=GetTickCount64();
   ++ready;
   std::cout<<"ready "<<ready<<" "<<GetTickCount64()-start<<std::endl;
   // A normal host publishes the catalog state on readiness. Without this
   // minimal snapshot the organizer card stays busy and rightly blocks eviction.
   if(mode=="catalog"||mode=="query")
    return std::wstring(LR"({"version":1,"type":"organizer-state","enabled":false,"running":false,"locked":false,"material":"frosted-glass","width":420,"height":392,"materialStatus":"inactive","loadStatus":"loaded","result":"snapshot","error":"","saved":false,"title":"","count":0,"instance":0,"instances":0,"selectedCollectionId":"","iconScale":70,"iconSpacing":8,"showNames":true,"collectNew":false,"mode":"expanded","layout":"icons","collections":[]})");
  }
  return std::wstring{};
 },true,(mode=="editor"?L"const testMode='editor';":mode=="widgets"?L"const testMode='widgets';":
          mode=="query"?L"const testMode='query';":L"const testMode='catalog';")+std::wstring(LR"JS(
   setTimeout(()=>{
     if(testMode==='editor')document.querySelector('[data-titlebar-settings]')?.click();
     if(testMode==='widgets')document.querySelector('[data-open="widgets"]')?.click();
     if(testMode==='query')document.querySelector('.SearchInput').value='isolated-test';
     const grid=document.querySelector('.CardGrid');
     if(grid)grid.scrollTop=135;
     const state=()=>({widgets:!!document.querySelector('.widget-catalog'),scroll:grid?.scrollTop||0,
       query:document.querySelector('.SearchInput')?.value==='isolated-test',editor:!!document.querySelector('.application-settings')});
     chrome.webview.postMessage({scope:'bench',stage:'entered',...state()});
     chrome.webview.addEventListener('message',({data})=>{
       if(data.type==='visibility'&&data.visible)chrome.webview.postMessage({scope:'bench',stage:'retained',...state()});
     });
   },1400);
 )JS"));
 KillTimer(nullptr,timer);
 std::cout<<"result="<<r<<" stage="<<stage<<" ready="<<ready<<std::endl;
 return stage==3&&ready>0&&!r?0:1;
}
