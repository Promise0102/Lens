// Runs the production control center's drawing, hit testing and event handlers
// in memory. No Window is created. The fake HWND is only a pointer to Impl.
#include <windows.h>
#include <wincodec.h>
#include <wrl/client.h>
#include <thread>
#include <map>
#include <array>
#include <chrono>
#include <algorithm>
#include <vector>
#include <iostream>
#include <mutex>
#include <set>
#include <memory>
#include <atomic>
#include <stdexcept>
#include <condition_variable>
#include "vendor/nlohmann/json.hpp"
#include "platform/windows/widget_ui/widget_canvas.h"
#include "platform/windows/control_center/panel_worker.h"
namespace fixture {
POINT point{};
BOOL Cursor(POINT* p){*p=point;return TRUE;}
BOOL LocalPoint(HWND,POINT*){return TRUE;}
SHORT KeyState(int){return 0;}
std::set<UINT_PTR> clocks;
UINT_PTR SetClock(HWND,UINT_PTR id,UINT,TIMERPROC){clocks.insert(id);return id;}
BOOL StopClock(HWND,UINT_PTR id){clocks.erase(id);return TRUE;}
BOOL IgnorePost(HWND,UINT,WPARAM,LPARAM){return TRUE;}
}
#include "isolated-panel.inl"
namespace fixture {
using namespace lume::platform::windows;
namespace cc=lume::platform::windows::control_center;
using Microsoft::WRL::ComPtr;
using Json=nlohmann::json;
using Panel=ControlCenterWindow::Impl;
using Queue=cc::PanelWorker;
using Job=Queue::Job;
#include "image-writer.inl"

using namespace std::chrono_literals;
template<typename F>void Await(F done,const char* why){
 for(unsigned i=0;i<2500;++i){ if(done())return; std::this_thread::sleep_for(1ms); }
 Check(done(),why);
}
struct Model {
 std::string selected="a";
 std::map<std::string,int> levels={{"a",60},{"b",40},{"c",72}};
 std::vector<Job> jobs;
 std::set<std::string> denied;
 Json failed=Json::array();
 bool invalid=false;
 unsigned unavailable=0;
 int completed=0;
 Json Read()const{
  Json displays=Json::array();
  for(const auto& [id,value]:levels) {
   std::string name=(id=="a"?"P24A2G":id=="b"?"Studio Display":"内置显示器");
   displays.push_back({{"id",id},{"name",name},{"level",value},{"internal",id=="c"}});
  }
  const bool enabled=!selected.empty()&&levels.count(selected);
  Json bright={{"available",enabled},{"display",enabled?selected:""},{"level",enabled?levels.at(selected):0},
      {"displays",displays},{"unavailable",unavailable},{"externalUnavailable",unavailable},{"failed",failed}};
  return Json{{"brightness",bright},{"accent","#5b7bea"},{"audio",{{"available",true},{"volume",30},{"muted",false},
      {"output","device-1"},{"outputs",Json::array({{{"id","device-1"},{"name","耳机"}}})}}},
      {"battery",{{"available",true},{"percent",86}}},
      {"wifi",{{"available",true},{"on",true},{"ssid","Studio Wi-Fi"},{"signal",92}}},{"bluetooth",{{"available",true},{"on",true}}},
      {"airplane",{{"available",true},{"on",false}}}};
 }
 std::string Process(const Job& job){
  if(job.key=="barrier"){ ++completed;return Read().dump(); }
  jobs.push_back(job);
  const auto& v=job.value;
  if(job.key=="display" && v.is_string()) {
   const auto id=v.get<std::string>();
   if(levels.count(id))selected=id;
  }
  if(job.key=="brightness"){
   if(!v.is_object() || !v.contains("id")||!v.at("id").is_string()||!v.contains("level")||!v.at("level").is_number_integer()) {invalid=true;return {};}
   const auto id=v.at("id").get<std::string>();
   const auto value=v.at("level").get<int>();
   if(!levels.count(id)||value<0||value>100){invalid=true;return {};}
   if(denied.count(id)){failed=Json::array({id});return {};}
   levels.at(id)=value;
  }
  return {};
 }
 std::set<std::string> Writes()const {
  std::set<std::string> result;
  for(const auto& j:jobs)if(j.key=="brightness")result.insert(j.value.at("id").get<std::string>());
  return result;
 }
 bool Has(const std::string& key)const{
  return std::any_of(jobs.begin(),jobs.end(),[&](const auto& row){return row.key==key;});
 }
};
struct Case {
 std::shared_ptr<Model> m=std::make_shared<Model>();
 std::shared_ptr<Panel> p=std::make_shared<Panel>();
 std::shared_ptr<std::atomic_bool> notified=std::make_shared<std::atomic_bool>(false);
 Case(){
  clocks.clear();
  p->worker=std::make_shared<Queue>([model=m](auto,const Job& job){return model->Process(job);});
  p->workerGeneration=p->worker->Bind([flag=notified](auto){flag->store(true);return true;});
  p->window=reinterpret_cast<HWND>(p.get());
  p->shown=true;p->haveState=p->fresh=true;p->useHardware=false;
  p->power.checkedAt=GetTickCount64();p->power.mouse={cc::PeripheralState::Ready,L"模拟鼠标",83};
  p->power.keyboard={cc::PeripheralState::Ready,L"模拟键盘",67};
  p->canvas=std::make_unique<WidgetCanvas>();p->look=ControlCenterWindow::Material::None;
  p->openSettings=[](HWND,const wchar_t*){return false;};
  p->state=m->Read();
  Check(p->Render(),"first in-memory draw");
 }
 ~Case(){p->worker->Unbind(p->workerGeneration);p->window=nullptr;}
 void Input(UINT id,WPARAM w=0,LPARAM l=0){Panel::Proc(p->window,id,w,l);}
 void Pump() {
  Check(p->worker->Push(p->workerGeneration,{"barrier",0}),"queue unavailable");
  Await([&]{return notified->load();},"timeout waiting for worker");
  notified->store(false);
  Input(kState,p->workerGeneration,0);
  Check(!m->invalid,"unsupported or stale brightness write");
 }
 void Begin(){m->jobs.clear();}
 void Click(int x,int y){
  Begin();point={x,y};
  Input(WM_LBUTTONDOWN,MK_LBUTTON,MAKELPARAM(x,y));Input(WM_LBUTTONUP,0,MAKELPARAM(x,y));
  Pump();
 }
 void Wheel(int x,int y,int direction){
  Begin();point={x,y};
  Input(WM_MOUSEWHEEL,MAKEWPARAM(0,direction*WHEEL_DELTA),MAKELPARAM(x,y));
  Pump();
 }
 void Expect(std::set<std::string> targets,const char* why)const {
  if(m->Writes()!=targets){
   for(const auto& j:m->jobs)std::cerr<<"  "<<j.key<<" "<<j.value.dump()<<std::endl;
   throw std::runtime_error(why);
  }
 }
 void Save(const wchar_t* file){
  Check(p->lastFrame.width==372 && p->lastFrame.height==p->PanelHeight(),"panel dimensions");SavePng(file,p->lastFrame);
 }
 void Stop(){
  p->worker->Unbind(p->workerGeneration);
  Await([&]{return !p->worker->Running();},"worker did not stop");
 }
};
void Coalescing(){
 struct Block { std::atomic_bool wait{true},busy{false};std::mutex mutex;std::map<std::string,int> levels;};
 auto state=std::make_shared<Block>();
 auto queue=std::make_shared<Queue>([s=state](auto,const Job& job){
   if(job.key=="pause"){
    s->busy.store(true);
    for(int i=0;i<2500 && s->wait;++i)std::this_thread::sleep_for(1ms);
   }else if(job.key=="brightness"){
    std::lock_guard lock(s->mutex);
    s->levels[job.value.at("id").get<std::string>()]=job.value.at("level").get<int>();
   }
   return std::string{};
 });
 const auto g=queue->Bind([](auto){return true;});
 queue->Push(g,{"pause",0});Await([&]{return state->busy.load();},"blocked worker unavailable");
 for(int i=0;i<100;++i) {
  queue->Push(g,{"brightness",{{"id","a"},{"level",i}}});
  queue->Push(g,{"brightness",{{"id","b"},{"level",100-i}}});
 }
 const auto n=queue->Queued();state->wait=false;
 Await([&]{return !queue->Queued();},"queue did not drain");
 queue->Unbind(g);
 Await([&]{return !queue->Running();},"queue did not sleep");
 Check(n==2&&state->levels["a"]==99&&state->levels["b"]==1,"slider coalescing crossed display bounds");
 std::puts("PASS two independent brightness targets coalesce 200 actions to two final levels");
}
void Layouts(){
 Case c;
 c.Save(L"summary.png");
 c.Click(38,298);Check(c.p->page=="brightness","sun navigation");
 c.Save(L"displays.png");
 c.p->en=true;c.p->Render();c.Save(L"displays-en.png");c.p->en=false;
 c.Click(30,33);
 c.m->levels={{"c",72}};c.m->selected="c";c.Pump();
 Check(c.p->PanelHeight()==380&&!c.p->QuickScreen(false)&&c.p->QuickScreen(true),"built-in screen by itself");
 c.Save(L"internal-only.png");
 c.m->levels={{"a",60}};c.m->selected="a";c.Pump();
 Check(c.p->PanelHeight()==380&&c.p->QuickScreen(false)&&!c.p->QuickScreen(true),"external screen by itself");
 c.Save(L"single-external.png");
 c.m->levels.clear();c.m->selected.clear();c.Pump();
 Check(c.p->PanelHeight()==328,"no brightness placeholder on home");
 c.Save(L"none.png");c.Click(270,295);Check(c.p->page=="brightness","offline brightness access");
 c.Save(L"no-adjustable.png");
 c.Stop();
 std::puts("PASS two external + internal, internal-only, external-only and offline geometry");
}
void Interactions(){
 Case c;
 Check(c.p->PanelHeight()==432,"two independent home rows");
 c.Click(213,350);c.Expect({"a"},"home external slider");
 Check(c.m->levels["a"]==50&&c.m->levels["c"]==72,"home external travel or separation");
 c.Begin();c.Input(WM_KEYDOWN,VK_RIGHT);c.Pump();c.Expect({"a"},"keyboard must target focused external display");
 Check(c.m->levels["a"]==51,"keyboard step");
 c.Wheel(213,350,+1);c.Expect({"a"},"external wheel");
 Check(c.m->levels["a"]==56&&c.m->levels["c"]==72,"external wheel changed the built-in display");
 c.Begin();c.Input(WM_MOUSEWHEEL,MAKEWPARAM(MK_CONTROL,-WHEEL_DELTA),MAKELPARAM(213,350));c.Pump();
 c.Expect({"a"},"Ctrl+wheel must target hovered display");Check(c.m->levels["a"]==55,"Ctrl+wheel step");
 c.Click(38,298);
 Check(c.p->page=="brightness","sun did not open brightness");
 c.Expect({},"navigation must not change brightness");
 c.Click(233,155);
 c.Expect({"a"},"first row must target first external monitor");Check(c.m->levels["a"]==75,"first slider scaling");
 c.Click(120,231);
 c.Expect({"b"},"second row must target second external monitor");Check(c.m->levels["b"]==25,"second slider scaling");
 c.Wheel(111,231,+1);c.Expect({"b"},"wheel target");Check(c.m->levels["b"]>25,"wheel direction");
 c.Click(115,202);Check(c.m->selected=="b","select second display");
 c.Click(245,76);c.Expect({"b"},"individual shortcut");Check(c.m->levels["b"]==50,"shortcut level");
 c.Click(73,75);c.Expect({},"sync switch should not adjust brightness on its own");
 c.Click(178,76);c.Expect({"a","b"},"sync must target only two external displays");
 Check(c.m->levels["a"]==25&&c.m->levels["b"]==25&&c.m->levels["c"]==72,"internal screen changed in external mode");
 c.Save(L"linked.png");
 c.Click(315,76);c.Expect({"a","b"},"upper linked shortcut");Check(c.m->levels["b"]==75,"upper linked level");
 c.Click(73,75);
 c.m->denied.insert("b");
 c.Click(245,76);c.Expect({"b"},"refusal must not fall back to another display");
 Check(c.m->levels["b"]==75,"failed write changed the fake device");
 Check(c.p->Screen("b")&&c.p->Rejected(*c.p->Screen("b")),"missing per-device failure state");
 c.Save(L"refused.png");
 c.m->denied.clear();c.m->failed=Json::array();
 c.Click(310,32);Check(c.m->Has("brightness-rescan")||c.m->Has("refresh"),"manual refresh");c.Expect({},"refresh changed brightness");
 c.Click(30,33);Check(c.p->page.empty(),"back action");
 c.Click(270,c.p->PanelHeight()-33);Check(c.p->page=="brightness","display footer did not open brightness");
 c.Click(30,33);
 c.Begin();c.Input(WM_LBUTTONDOWN,MK_LBUTTON,MAKELPARAM(170,350));c.Pump();c.Expect({"b"},"start drag on selected monitor");
 auto stale=c.m->Read();stale["brightnessTopology"]=0u;stale["audio"]["volume"]=47;
 c.m->selected="c";c.m->levels.erase("a");c.m->levels.erase("b");c.m->unavailable=2;
 c.Begin();c.Input(WM_DISPLAYCHANGE);Check(c.p->dragging.empty()&&!c.p->QuickScreen(false),"unplug cancels external gesture and hides rows immediately");
 c.p->ReceiveSnapshot(stale);c.p->Render();
 Check(c.p->PanelHeight()==380&&c.p->QuickScreen(true)&&!c.p->QuickScreen(false),"late pre-disconnect result revived an external screen");
 Check(c.p->Group("audio").value("volume",0)==47,"stale brightness masked an unrelated update");
 for(const auto& hit:c.p->hits)Check(hit.key!="slider:light:a"&&hit.key!="slider:light:b","stale response revived a touch target");
 c.Input(WM_MOUSEMOVE,MK_LBUTTON,MAKELPARAM(260,298));c.Input(WM_LBUTTONUP,0,MAKELPARAM(260,298));
 c.Input(WM_TIMER,kBrightnessCheck);c.Pump();c.Expect({},"stale drag retargeted built-in display");
 Check(c.p->PanelHeight()==380&&c.p->QuickScreen(true)&&!c.p->QuickScreen(false),"external row must disappear when off");
 for(const auto& hit:c.p->hits)Check(hit.key!="slider:light:a"&&hit.key!="slider:light:b","dead external hit target");
 Check(c.m->levels["c"]==72,"internal brightness changed");
 c.Click(166,298);c.Expect({"c"},"internal slider must remain available independently");
 c.Save(L"offline.png");
 if(c.p->page.empty())c.Click(270,c.p->PanelHeight()-33);
 Check(c.p->page=="brightness","offline external display must allow rescan");
 c.m->levels.clear();c.m->selected.clear();c.Pump();c.Save(L"empty.png");
 for(const auto& hit:c.p->hits)Check(hit.key.rfind("slider:light:",0)!=0,"unavailable displays must not have sliders");
 c.Click(178,76);c.Expect({},"preset while disconnected");
 c.m->levels["b"]=21;c.m->selected="b";c.m->unavailable=0;c.Pump();
 auto current=c.m->Read();current["brightnessTopology"]=1u;c.p->ReceiveSnapshot(current);
 Check(c.p->Screen("b")&&!c.p->Screen("a"),"current screen snapshot was not accepted");
 c.p->ReceiveSnapshot(stale);
 Check(c.p->Screen("b")&&!c.p->Screen("a")&&c.p->Screen("b")->at("level")==21,"old result overrode newly connected external");
 c.Click(245,76);c.Expect({"b"},"reconnected display");Check(c.m->levels["b"]==50,"restored display shortcut");
 c.Click(30,33);Check(c.p->PanelHeight()==380&&c.p->QuickScreen(false)&&!c.p->QuickScreen(true),"external only row");
 c.Save(L"external-only.png");
 c.Click(175,298);c.Expect({"b"},"external-only compact slider");
 c.m->selected.clear();c.m->levels.clear();c.Pump();Check(c.p->PanelHeight()==328,"all screen rows collapse");
 c.Save(L"no-screens.png");
 c.Stop();
 std::puts("PASS external screens, wheel, presets, linked mode, refusal, unplug, offline, reconnect and worker release");
}
void Visibility(){
 Case c;
 c.Begin();c.Input(WM_TIMER,kRefreshTimer);c.Pump();
 Check(c.m->Has("refresh"),"visible panel did not request state");
 c.Click(201,350);
 Check(clocks.count(kBrightnessCheck)==1,"missing delayed brightness verification");
 c.Begin();c.Input(WM_CLOSE);
 Await([&]{return !c.p->worker->Running();},"panel close did not release its worker");
 Check(!c.p->shown&&!c.p->workerGeneration&&!clocks.count(kBrightnessCheck)&&!c.p->QuickScreen(false),"closed panel retained screen state or timer");
 for(int cycle=0;cycle<3;++cycle){
  c.Input(WM_DISPLAYCHANGE);
  c.Input(WM_TIMER,kRefreshTimer);
  c.Input(WM_TIMER,kBrightnessCheck);
 }
 Check(!c.p->workerGeneration&&!c.p->worker->Running()&&!c.p->worker->Queued()&&clocks.empty()&&c.m->jobs.empty(),"closed panel restarted brightness polling");
 std::puts("PASS stale snapshot isolation, unrelated audio refresh, timer cancellation and no polling after close");
}
void Run(HDESK& desk,int& status){
 try{
  const auto name=L"LumaFixtureBrightness-"+std::to_wstring(GetCurrentProcessId())+L"-"+std::to_wstring(GetTickCount64());
  desk=CreateDesktopW(name.c_str(),nullptr,nullptr,0,DESKTOP_CREATEWINDOW|DESKTOP_READOBJECTS|DESKTOP_WRITEOBJECTS,nullptr);
  Check(desk&&SetThreadDesktop(desk),"cannot create a private desktop");
  BOOL input=TRUE;DWORD needed=0;
  const auto current=GetThreadDesktop(GetCurrentThreadId());
  Check(current&&GetUserObjectInformationW(current,UOI_IO,&input,sizeof(input),&needed)&&!input,"refusing input desktop");
  wchar_t actual[200]{};
  Check(GetUserObjectInformationW(current,UOI_NAME,actual,sizeof(actual),&needed)&&name==actual,"desktop name mismatch");
  Check(SUCCEEDED(CoInitializeEx(nullptr,COINIT_APARTMENTTHREADED)),"COM initialization");
  std::puts("PASS verified private non-input desktop; no visible windows, no devices");
  Coalescing();Layouts();Interactions();Visibility();CoUninitialize();status=0;
 }catch(const std::exception& e){std::cerr<<"FAIL "<<e.what()<<std::endl;status=1;}
}
}
int main(){
 HDESK desk=nullptr;int status=2;
 std::thread t([&]{fixture::Run(desk,status);});t.join();
 if(desk)CloseDesktop(desk);return status;
}
