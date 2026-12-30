#include <atomic>
#include <cassert>
#include <iostream>
#include <fstream>
#include <filesystem>
#include <limits>
namespace fixture {bool original=false,startup=false,busy=false,folder=false;std::atomic<int> progress{510},ticks{0};}
#include "isolated.inl"
#include "isolated-progress.inl"
namespace fs=std::filesystem;
using lume::shell::LinkSession;
using Json=nlohmann::json;
static const wchar_t enable[]=LR"({"version":1,"scope":"link","action":"enable"})";
static const wchar_t disable[]=LR"({"version":1,"scope":"link","action":"disable"})";
static const wchar_t folder[]=LR"({"version":1,"scope":"link","action":"openApk"})";
static const wchar_t refresh[]=LR"({"version":1,"scope":"link","action":"refresh"})";
static Json apply(LinkSession& session,const wchar_t* command){
    const auto result=session.HandleMessage(command);
    assert(result);
    return Json::parse(result->begin(),result->end());
}
template<class F> void Wait(LinkSession& session,F predicate){
    for(int i=0;i<350;++i){
        session.Drain();if(predicate())return;Sleep(10);
    }
    assert(!"mock IPC timed out");
}
static Json state(LinkSession& s){
    const auto text=s.State();
    return Json::parse(text.begin(),text.end());
}
static void Monitoring(LinkSession& s){
    constexpr auto scan=LR"({"version":1,"scope":"link","action":"scanProgress"})";
    constexpr auto stop=LR"({"version":1,"scope":"link","action":"stopProgress"})";
    constexpr auto toggle=LR"({"version":1,"scope":"link","action":"codex","value":true})";
    assert(state(s)["codex"]==false);
    assert(!s.Notify("choice","Codex"));
    assert(!s.Notify("progress","D:\\Temp\\name.exe"));
    assert(!s.Notify("progress","program\nsecret"));
    assert(!s.Notify("other","fixture.exe"));
    assert(!s.HandleMessage(LR"({"version":1,"scope":"link","action":"codex","value":123})"));
    assert(!s.HandleMessage(LR"({"version":1,"scope":"link","action":"watchProgress","value":"filename.txt"})"));
    assert(apply(s,toggle)["codex"]==true);
    Wait(s,[]{return fs::exists("Link/codex.on");});
    assert(s.Notify("choice","Codex"));
    Wait(s,[]{return fs::exists("Link/choice.once");});
    assert(apply(s,LR"({"version":1,"scope":"link","action":"codex","value":false})")["codex"]==false);
    Wait(s,[]{return fs::exists("Link/codex.off");});
    fixture::progress=-6;
    apply(s,scan);
    Wait(s,[&]{return state(s)["progressStatus"]=="unsupported";});
    auto choose=[&](){
        fixture::progress=510;
        assert(apply(s,scan)["progressStatus"]=="scanning");
        Wait(s,[&]{return state(s)["progress"].size()==1;});
        const auto row=state(s)["progress"][0];
        assert(row["percent"]==51&&row["name"]=="fixture.exe  #1"&&row.size()==3);
        const auto select=lume::text::Wide(Json{{"version",1},{"scope","link"},{"action","watchProgress"},{"value",row["id"]}}.dump());
        const auto result=apply(s,select.c_str());
        assert(result["watching"]==row["id"]&&result["progressStatus"]=="watching");
    };
    for(int test:{-1,-2,-3,-4,-5,-7}){
        choose();fixture::progress=test;
        Wait(s,[&]{return state(s)["progressStatus"]=="lost";});
        assert(!fs::exists("Link/notify.once"));
    }
    choose();apply(s,stop);fixture::progress=1000;Sleep(80);
    assert(!s.Drain()&&!fs::exists("Link/notify.once"));
    choose();fixture::progress=999;
    Wait(s,[&]{return state(s)["progress"][0]["percent"]==99;});
    assert(!fs::exists("Link/notify.once"));
    fixture::progress=1000;
    Wait(s,[&]{return state(s)["progressStatus"]=="done"&&fs::exists("Link/notify.once");});
    assert(state(s)["watching"]=="");
    Sleep(35);const int ticks=fixture::ticks;
    Sleep(65);s.Drain();
    assert(fixture::ticks==ticks&&!fs::exists("Link/notify.twice"));
    apply(s,toggle);
    std::cout<<"PASS fake progress one-shot, loss, identity and range mismatch, filters, cancellation, Codex opt-in\n";
}
int main(){
    if(!fs::exists("fixture.marker")||!fs::exists("Link/mock.dat"))return 1;
    std::atomic<unsigned> wakes{0};
    LinkSession s([&]{++wakes;});
    assert(!s.Enabled());
    assert(!s.HandleMessage(LR"({"version":1,"scope":"link","action":"launch"})"));
    assert(!s.HandleMessage(LR"({"version":1,"scope":"link","action":"enable","path":"wrong"})"));
    assert(!s.HandleMessage(LR"({"version":1,"scope":"link","action":"enable","action":"disable"})"));
    assert(!s.HandleMessage(LR"({"version":2,"scope":"link","action":"enable"})"));
    assert(!s.HandleMessage(LR"({"version":1,"scope":"link","action":"send","paths":["no"]})"));
    assert(apply(s,enable)["error"]=="missing");
    fs::copy_file("Link/mock.dat","Link/WindSend-S-Rust.exe");
    std::ofstream("Link/icon-192.png")<<"test icon";
    fixture::original=true;
    assert(apply(s,enable)["error"]=="running");
    fixture::original=false;fixture::startup=true;
    assert(apply(s,enable)["error"]=="running");
    fixture::startup=false;fixture::busy=true;
    assert(apply(s,enable)["error"]=="busy");
    fixture::busy=false;
    assert(apply(s,folder)["error"]=="folder");
    fixture::folder=true;
    assert(apply(s,folder)["error"]=="");
    assert(!fs::exists("Link/wind.started"));
    std::ofstream("Link/icon-192.png")<<"wrong";
    assert(apply(s,enable)["error"]=="integrity");
    std::ofstream("Link/icon-192.png")<<"test icon";
    std::ofstream("Link/WindSend-S-Rust.exe",std::ios::app)<<"altered";
    assert(apply(s,enable)["error"]=="integrity");
    fs::copy_file("Link/mock.dat","Link/WindSend-S-Rust.exe",fs::copy_options::overwrite_existing);
    std::ofstream("Link/LumaDrop.exe")<<"wrong";
    assert(apply(s,enable)["enabled"]==true);
    assert(s.Enabled()&&!s.DropReady());
    Wait(s,[]{return fs::exists("Link/wind.started");});
    assert(apply(s,disable)["enabled"]==false);
    assert(fs::exists("Link/wind.exit"));
    assert(!fs::exists("Link/drop.started"));
    std::cout<<"PASS validation, private job, independent/autostart/port conflict, missing and hash mismatch\n";
    fs::copy_file("Link/mock.dat","Link/LumaDrop.exe",fs::copy_options::overwrite_existing);
    const auto on=apply(s,enable);
    assert(on["enabled"]==true&&on["port"]==6779&&on["addresses"].size()==4);
    assert(apply(s,refresh)["enabled"]==true);
    Wait(s,[&]{return s.Devices().size()==2;});
    Monitoring(s);
    assert(s.Devices()[0].name==L"模拟设备"&&s.Devices()[0].online&&!s.Devices()[1].online);
    const auto id=s.Devices()[0].id;
    const auto path=fs::absolute(L"虚构测试.apk");
    std::ofstream(path)<<"synthetic only";
    assert(!s.Send("wrong",{path.wstring()}));
    assert(!s.Send(s.Devices()[1].id,{path.wstring()}));
    assert(!s.Send(id,{L"relative.txt"}));
    assert(!s.Send(id,{fs::absolute(L"Link").wstring()}));
    assert(!s.Send(id,std::vector<std::wstring>(33,path.wstring())));
    assert(s.Send(id,{path.wstring()}));
    Wait(s,[&]{return fs::exists("Link/accepted")&&s.Devices().empty();});
    assert(s.State().find(L".apk")==std::wstring::npos&&s.State().find(L"模拟设备")==std::wstring::npos);
    std::ofstream("Link/quit.flag")<<"exit";
    Wait(s,[&]{return !s.Enabled();});
    assert(!s.DropReady()&&fs::exists("Link/drop.exit")&&wakes>=2);
    fs::remove("Link/quit.flag");
    assert(apply(s,enable)["enabled"]==true);
    Wait(s,[&]{return s.Devices().size()==2;});
    assert(state(s)["codex"]==false&&state(s)["progress"].empty());
    s.Shutdown();
    assert(!s.Enabled()&&!s.HandleMessage(enable));
    LinkSession check([]{},true);
    assert(apply(check,enable)["error"]=="start"&&!check.Enabled());
    std::cout<<"PASS private addresses, two phones, Unicode file, non-forwarding, tray exit, restart and shutdown\n";
}
