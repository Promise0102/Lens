#include "apps/shell/bongo_cat_session.h"
#include "vendor/nlohmann/json.hpp"

#include <fstream>
#include <iostream>
#include <stdexcept>

namespace fs=std::filesystem;
using lume::shell::BongoCatSession;
using Json=nlohmann::json;
namespace {
void Check(bool ok,const char* what) { if(!ok)throw std::runtime_error(what); }

constexpr auto Enable=LR"({"version":1,"scope":"bongoCat","action":"enable"})";
constexpr auto Disable=LR"({"version":1,"scope":"bongoCat","action":"disable"})";
constexpr auto Snapshot=LR"({"version":1,"scope":"bongoCat","action":"snapshot"})";

void Expect(const std::wstring& raw,bool enabled,bool running,const std::string& error="") {
    const auto result=Json::parse(raw.begin(),raw.end());
    Check(result==Json{{"version",1},{"type","bongoCat-state"},{"enabled",enabled},
                       {"running",running},{"error",error}},"unexpected BongoCat response");
}

// The only child is a private copy of this test executable. No pet or UI is loaded.
int MockChild(const fs::path& folder) {
    if(fs::current_path()!=folder)return 10;
    const auto temp=folder/L"Data"/L"Temp";
    for(const auto key:{L"TEMP",L"TMP",L"TMPDIR"}){
        wchar_t value[32768]{};
        if(!GetEnvironmentVariableW(key,value,32768)||fs::path(value)!=temp)return 11;
    }
    const auto name=L"Local\\Lens.BongoCat.Exit."+std::to_wstring(GetCurrentProcessId());
    HANDLE event=CreateEventW(nullptr,FALSE,FALSE,name.c_str());
    if(!event)return 12;
    std::ofstream(folder/L"started.txt",std::ios::app)<<GetCurrentProcessId()<<'\n';
    const bool stopped=WaitForSingleObject(event,10000)==WAIT_OBJECT_0;
    CloseHandle(event);
    if(stopped)std::ofstream(folder/L"stopped.txt",std::ios::app)<<GetCurrentProcessId()<<'\n';
    return stopped?0:13;
}
int Lines(const fs::path& path) {
    std::ifstream input(path);std::string line;int count=0;
    while(std::getline(input,line))++count;
    return count;
}
void Test(const fs::path& root,const fs::path& self) {
    const auto data=root/L"Data",app=root/L"BongoCat",file=data/L"bongo-cat.json";
    const auto started=app/L"started.txt",stopped=app/L"stopped.txt";
    fs::create_directory(data);
    BongoCatSession session;
    session.Restore(root,data,false);
    Expect(session.State(),false,false,"missing");
    Expect(session.HandleMessage(Enable).value(),false,false,"missing");
    Check(!fs::exists(file),"missing package cannot save activation");
    Check(!session.HandleMessage(L"not-json")&&
          !session.HandleMessage(LR"({"version":1,"scope":"bongoCat","action":"enable","path":"override"})")&&
          !session.HandleMessage(LR"({"version":1,"scope":"bongoCat","action":"launch"})")&&
          !session.HandleMessage(LR"({"version":2,"scope":"bongoCat","action":"enable"})"),"reject invalid commands");

    fs::create_directory(app);
    fs::copy_file(self,app/L"BongoCat.exe");
    Expect(session.HandleMessage(Snapshot).value(),false,false);
    session.Restore(root,data,true);
    Expect(session.HandleMessage(Enable).value(),false,false,"runtime");
    Check(!fs::exists(file)&&!fs::exists(app/L"Data")&&!fs::exists(started),"verification produces no side effects");
    session.Restore(root,data,false);
    Expect(session.HandleMessage(Enable).value(),true,true);
    Expect(session.HandleMessage(Enable).value(),true,true);
    session.Restore(root,data,false);
    session.Shutdown();
    session.Shutdown();
    Check(Lines(started)==1&&Lines(stopped)==1&&fs::exists(file),"idempotent start and graceful shutdown");
    Check(!session.HandleMessage(Enable),"late command ignored");

    session.Restore(root,data,false);
    Expect(session.State(),true,true);
    BongoCatSession independent;
    const auto second=root/L"OtherData";
    fs::create_directory(second);
    independent.Restore(root,second,false);
    Expect(independent.HandleMessage(Enable).value(),true,true);
    Expect(session.HandleMessage(Disable).value(),false,false);
    Expect(independent.State(),true,true);
    independent.Shutdown();
    Check(Lines(started)==3&&Lines(stopped)==3,"exit requests scoped to the owned child");

    session.Shutdown();
    session.Restore(root,data,false);
    Expect(session.State(),false,false);
    fs::create_directory(data/L"bongo-cat.json.tmp");
    Expect(session.HandleMessage(Enable).value(),false,false,"save");
    Check(Lines(started)==4&&Lines(stopped)==4,"unsaved activation leaves no child");
    fs::remove(data/L"bongo-cat.json.tmp");
    {
        BongoCatSession restored;
        restored.Restore(root,second,false);
        Expect(restored.State(),true,true);
        fs::create_directory(second/L"bongo-cat.json.tmp");
        Expect(restored.HandleMessage(Disable).value(),true,true,"save");
    }
    Check(Lines(started)==5&&Lines(stopped)==5,"destructor gracefully stops only its own child");
}
}
int wmain() {
    wchar_t path[32768]{};
    if(!GetModuleFileNameW(nullptr,path,32768))return 2;
    const fs::path self(path);
    if(self.filename()==L"BongoCat.exe")return MockChild(self.parent_path());
    const auto root=self.parent_path()/(L"Lens BongoCat test "+std::to_wstring(GetCurrentProcessId()));
    if(!fs::create_directory(root))return 3;
    try{
        Test(root,self);
        fs::remove_all(root);
        std::cout<<"BongoCat session tests passed\n";
        return 0;
    }catch(const std::exception& error){
        std::cerr<<error.what()<<"\n";
        return 1;
    }
}
