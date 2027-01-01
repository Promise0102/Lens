#include <atomic>
#include <cassert>
#include <iostream>
#include <fstream>
#include <filesystem>
#include <limits>
namespace fixture {bool original=false,startup=false,busy=false,folder=false;std::atomic<int> progress{510},ticks{0};}
#include "mock-ports.h"
#include "vendor/nlohmann/json.hpp"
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
static constexpr auto pasteOn=LR"({"version":1,"scope":"link","action":"pasteHistory","value":true})";
static constexpr auto pasteOff=LR"({"version":1,"scope":"link","action":"pasteHistory","value":false})";
static constexpr auto style=LR"({"version":1,"scope":"link","action":"pasteAppearance","value":{"position":4,"material":3,"offsetX":-400,"offsetY":400,"radius":20,"fontSize":16,"width":388,"opacity":71,"accent":66051}})";
static constexpr auto oneClip=LR"({"version":1,"scope":"link","action":"pasteLimit","value":1})";
static constexpr auto maxClips=LR"({"version":1,"scope":"link","action":"pasteLimit","value":50})";
static constexpr auto chooseFolder=LR"({"version":1,"scope":"link","action":"chooseReceiveFolder"})";
static constexpr auto openFolder=LR"({"version":1,"scope":"link","action":"openReceiveFolder"})";
static constexpr auto restart=LR"({"version":1,"scope":"link","action":"restartLink"})";

static void Preferences(){
    using namespace fixture;
    std::ofstream(prefs)<<"placeholder";
    LinkSession p([]{});
    p.Restore(prefs);
    assert(!p.PasteEnabled()&&!p.Enabled());
    assert(!p.HandleMessage(LR"({"version":1,"scope":"link","action":"pasteHistory","value":1})"));
    for(auto bad:{LR"({"version":1,"scope":"link","action":"pasteAppearance","value":false})",
        LR"({"version":1,"scope":"link","action":"pasteAppearance","value":{"position":5,"material":3,"offsetX":1,"offsetY":1}})",
        LR"({"version":1,"scope":"link","action":"pasteAppearance","value":{"position":4,"material":-1,"offsetX":1,"offsetY":1}})",
        LR"({"version":1,"scope":"link","action":"pasteAppearance","value":{"position":1,"material":0,"offsetX":"1","offsetY":0}})",
        LR"({"version":1,"scope":"link","action":"pasteAppearance","value":{"position":1,"material":0,"offsetX":1,"offsetX":2,"offsetY":0}})",
        LR"({"version":1,"scope":"link","action":"pasteAppearance","value":{"position":1,"material":0,"offsetX":401,"offsetY":0}})",
        LR"({"version":1,"scope":"link","action":"pasteAppearance","value":{"position":1,"material":0,"offsetX":0,"offsetY":-401}})",
        LR"({"version":1,"scope":"link","action":"pasteAppearance","value":{"position":1,"material":0,"offsetX":0,"offsetY":1,"text":"hidden"}})"})
        assert(!p.HandleMessage(bad));
    assert(saved.empty()&&!p.PasteEnabled());
    assert(state(p)["pasteLimit"]==5&&state(p)["pasteCount"]==0);
    assert(!p.HandleMessage(LR"({"version":1,"scope":"link","action":"pasteLimit","value":51})"));
    assert(!p.HandleMessage(LR"({"version":1,"scope":"link","action":"pasteLimit","value":0})"));
    assert(!p.HandleMessage(LR"({"version":1,"scope":"link","action":"pasteLimit","value":4.2})"));
    assert(!p.HandleMessage(LR"({"version":1,"scope":"link","action":"clearPasteHistory","value":true})"));
    for(const auto& pair:std::vector<std::pair<std::string,int>>{
            {"width",500},{"accent",-1},{"opacity",19},{"fontSize",23},{"radius",29},{"material",4},{"position",6}}){
        const std::wstring json(style);auto bad=Json::parse(json.begin(),json.end());
        bad["value"][pair.first]=pair.second;
        assert(!p.HandleMessage(lume::text::Wide(bad.dump())));
    }
    hookFailure=true;
    assert(apply(p,pasteOn)["error"]=="pasteUnavailable"&&!p.PasteEnabled()&&saved.empty());
    hookFailure=false;writeFailure=true;
    assert(apply(p,pasteOn)["error"]=="pasteUnavailable"&&!p.PasteEnabled()&&stage.empty());
    writeFailure=false;
    assert(apply(p,pasteOn)["pasteHistory"]==true&&p.PasteEnabled()&&!p.Enabled());
    renameFailure=true;
    const auto before=saved;
    assert(apply(p,pasteOff)["error"]=="pasteUnavailable"&&p.PasteEnabled()&&saved==before&&stage.empty());
    assert(!apply(p,style)["error"].get<std::string>().empty()&&saved==before);
    assert(state(p)["pasteAppearance"]["position"]==0);
    renameFailure=false;
    const auto updated=apply(p,style);
    assert(updated["error"]==""&&updated["pasteAppearance"]["offsetX"]==-400&&updated["pasteAppearance"]["offsetY"]==400);
    assert(updated["pasteAppearance"]["material"]==3&&updated["pasteAppearance"]["position"]==4);
    assert(lume::platform::windows::lastStyle.offsetX==-400);
    assert(updated["pasteAppearance"]["fontSize"]==16&&updated["pasteAppearance"]["width"]==388&&
           updated["pasteAppearance"]["opacity"]==71&&updated["pasteAppearance"]["accent"]==66051);
    lume::platform::windows::mockCount=5;
    renameFailure=true;
    const auto failed=apply(p,oneClip);
    assert(failed["error"]=="pasteSettings"&&failed["pasteCount"]==5&&failed["pasteLimit"]==5);
    renameFailure=false;
    assert(apply(p,oneClip)["pasteCount"]==1&&lume::platform::windows::mockLimit==1);
    assert(p.TakePasteCount()==1&&!p.TakePasteCount());
    assert(apply(p,LR"({"version":1,"scope":"link","action":"clearPasteHistory"})")["pasteCount"]==0);
    assert(p.TakePasteCount()==0&&!p.TakePasteCount());
    assert(apply(p,maxClips)["pasteLimit"]==50);
    const auto options=Json::parse(saved);
    assert(options.size()==5&&options["pasteHistory"]==true&&options["pasteAppearance"]==updated["pasteAppearance"]);
    assert(options["pasteLimit"]==50&&!options.contains("pasteCount"));
    p.Shutdown();assert(!p.PasteEnabled());
    LinkSession restored([]{});
    restored.Restore(prefs);
    assert(restored.PasteEnabled()&&!restored.Enabled()&&state(restored)["pasteAppearance"]==updated["pasteAppearance"]);
    assert(state(restored)["pasteLimit"]==50);
    assert(apply(restored,pasteOff)["pasteHistory"]==false);
    restored.Shutdown();
    saved=R"({"version":1,"pasteHistory":true,"pendingFolder":""})";
    LinkSession legacy([]{});
    legacy.Restore(prefs);
    assert(legacy.PasteEnabled()&&state(legacy)["pasteAppearance"]["position"]==0);
    legacy.Shutdown();
    saved=R"({"version":1,"pasteHistory":true,"pendingFolder":"","pasteAppearance":{"position":2,"material":3,"offsetX":-15,"offsetY":29}})";
    LinkSession old23([]{});old23.Restore(prefs);const auto upgraded=state(old23);
    assert(upgraded["pasteHistory"]==true&&upgraded["pasteLimit"]==5&&upgraded["pasteCount"]==0);
    assert(upgraded["pasteAppearance"]["offsetY"]==29&&upgraded["pasteAppearance"]["material"]==3);
    assert(upgraded["pasteAppearance"]["width"]==316&&upgraded["pasteAppearance"]["accent"]==0x6769ee);
    old23.Shutdown();
    saved.clear();
    std::cout<<"PASS pasted preference opt-in, no actual hook, schema validation, rollback, style, shutdown and legacy restore\n";
}

static void FolderAndRestart(LinkSession& s){
    using namespace fixture;
    assert(!s.HandleMessage(LR"({"version":1,"scope":"link","action":"chooseReceiveFolder","path":"arbitrary"})"));
    const auto before=state(s);
    picker.reset();apply(s,chooseFolder);
    assert(state(s)["receiveFolder"]==before["receiveFolder"]);
    picker=L"\\\\remote\\invalid";
    assert(apply(s,chooseFolder)["error"]=="receiveConfig"&&writes==0);
    picker=newFolder;
    const auto requested=apply(s,chooseFolder);
    assert(requested["error"]==""&&requested["receivePending"]==true&&writes==0&&s.Enabled());
    assert(requested["receiveFolder"]==lume::text::Utf8(newFolder));
    assert(apply(s,openFolder)["error"]==""&&opened==newFolder&&opens==1);
    assert(Json::parse(saved)["pendingFolder"]==lume::text::Utf8(newFolder));
    assert(apply(s,pasteOn)["pasteHistory"]==true);
    // Two opt-ins were sent during Monitoring. Clear the old signal so the
    // next assertion observes restoration by the replacement process only.
    Wait(s,[]{return fs::exists("Link/codex.again");});
    fs::remove("Link/codex.again");
    assert(apply(s,restart)["enabled"]==true);
    Wait(s,[&]{return s.Devices().size()==2&&fs::exists("Link/codex.again");});
    assert(state(s)["codex"]==true&&s.PasteEnabled());
    assert(state(s)["receivePending"]==false&&current==newFolder&&writes==1);
    assert(Json::parse(saved)["pendingFolder"]=="");
    assert(apply(s,restart)["enabled"]==true&&writes==1);
    // Host state changes without a new pairing. Never send to a stale online row.
    std::ofstream("Link/drop.pause")<<"wait";
    apply(s,LR"({"version":1,"scope":"link","action":"codex","value":true})");
    Wait(s,[&]{return state(s)["channel"]=="unavailable";});
    const auto waiting=state(s);
    assert(waiting["phones"].size()==2&&waiting["phones"][0]["online"]==false);
    assert(!s.Devices()[0].online);
    assert(!s.Send(s.Devices()[0].id,{fs::absolute("fixture.marker").wstring()}));
    std::ofstream("Link/drop.resume")<<"ready";
    Wait(s,[&]{return state(s)["channel"]=="ready"&&s.Devices()[0].online;});
    std::cout<<"PASS real host waiting -> ready, folder staging, explicit restart, Codex, active state\n";
}

static void PickerBeforeStart(){
    using namespace fixture;
    LinkSession host([]{});
    host.Restore(prefs);
    apply(host,refresh);
    picker=nextFolder;
    rejectedFolder=true;
    assert(apply(host,chooseFolder)["error"]=="receiveConfig"&&current==newFolder&&state(host)["receivePending"]==false);
    rejectedFolder=false;
    assert(apply(host,chooseFolder)["receivePending"]==false&&current==nextFolder);
    fs::remove("Link/config.yaml");
    std::ofstream("Link/create.config")<<"fixture";
    std::ofstream("Link/first.empty")<<"fixture";
    picker=newFolder;
    assert(apply(host,chooseFolder)["receivePending"]==true&&current==nextFolder);
    assert(apply(host,enable)["enabled"]==true);
    Wait(host,[&]{return host.Devices().size()==2&&!state(host)["receivePending"].get<bool>();});
    assert(current==newFolder);
    host.Shutdown();
    std::cout<<"PASS offline folder save, mock first-run creation, no real Explorer or user paths\n";
}

// Exercise the same owned frame and session projection as the pipe reader.
static bool Phones(const std::string& raw,std::vector<lume::platform::windows::LinkPhone>& rows){
    using namespace lume::shell::link;
    auto* frame=lens_link_frame(Text(raw));
    if(!frame)return false;
    const Host host{nullptr,
        [](void*,Op op,Text,int,const Look*)noexcept{return op==Op::ExitStatus?-1:0;},
        [](void*,Query)noexcept{return Text("");}};
    std::unique_ptr<Session,decltype(&lens_link_free)> session(lens_link_new(false),lens_link_free);
    if(!lens_link_drain(session.get(),&host,false,frame))return false;
    return lens_link_devices(session.get(),&rows,[](void* out,Text id,Text name,bool online)noexcept{
        static_cast<std::vector<lume::platform::windows::LinkPhone>*>(out)->push_back(
            {id.Copy(),lume::text::Wide(name.Copy()),online});
        return true;
    });
}
static void DeviceParser(){
    using namespace lume::shell;
    std::vector<lume::platform::windows::LinkPhone> rows;
    assert(Phones(R"({"type":"devices","phones":[]})",rows)&&rows.empty());
    assert(Phones(u8R"({"type":"devices","phones":[{"id":"0123456789abcdef0123456789abcdef","name":"小米 14","online":true}]})",rows));
    assert(rows.size()==1&&rows.front().online&&rows.front().name==L"小米 14");
    for(auto bad:{R"({"type":"devices","phones":[{"id":"short","name":"x","online":true}]})",
                  R"({"type":"devices","phones":[{"id":"0123456789abcdef0123456789abcdef","name":"x","online":"1"}]})",
                  R"({"type":"devices","phones":[{"id":"0123456789abcdef0123456789abcdef","name":"x","online":true},{"id":"0123456789abcdef0123456789abcdef","name":"x","online":false}]})"}){
        rows.clear();
        assert(!Phones(bad,rows));
    }
    std::cout<<"PASS Go-style phone rows, UTF-8, empty list, duplicate identities and invalid field types\n";
}

int main(){
    if(!fs::exists("fixture.marker")||!fs::exists("Link/mock.dat"))return 1;
    DeviceParser();
    Preferences();
    std::atomic<unsigned> wakes{0};
    LinkSession s([&]{++wakes;});
    s.Restore(fixture::prefs);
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
    std::ofstream("Link/config.yaml")<<"fixture";
    std::ofstream("Link/hold.waiting")<<"fixture";
    const auto on=apply(s,enable);
    assert(on["enabled"]==true&&on["port"]==6779&&on["addresses"].size()==4);
    assert(apply(s,refresh)["enabled"]==true);
    Wait(s,[&]{return state(s)["channel"]=="unavailable"&&fs::exists("Link/drop.waiting");});
    assert(s.Devices().empty());
    fs::remove("Link/hold.waiting");
    std::ofstream("Link/ready.now")<<"fixture";
    Wait(s,[&]{return s.Devices().size()==2;});
    const auto snapshot=state(s);
    assert(snapshot["channel"]=="ready"&&snapshot["phones"].size()==2&&snapshot["phones"][0].size()==2);
    assert(snapshot.dump().find("0123456789abcdef")==std::string::npos);
    assert(snapshot["phones"][0]["name"]==u8"模拟设备");
    Monitoring(s);
    FolderAndRestart(s);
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
    PickerBeforeStart();
    LinkSession check([]{},true);
    assert(apply(check,enable)["error"]=="start"&&!check.Enabled());
    std::cout<<"PASS private addresses, two phones, Unicode file, non-forwarding, tray exit, restart and shutdown\n";
}
