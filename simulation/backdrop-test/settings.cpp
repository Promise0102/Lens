// Run the real serializer with verification=true and one private test file.
// The harness never opens actual user settings, system windows or Windhawk.
#include "apps/shell/system_glass_session.h"
#include "vendor/nlohmann/json.hpp"
#include <windows.h>
#include <array>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <iterator>
#include <stdexcept>
#include <string>

namespace {
using lume::shell::SystemGlassSession;
using J=nlohmann::json;
using Path=std::filesystem::path;
constexpr std::array<const char*,6> targets{"start","explorer","notifications","settings","search","quickSettings"};

void Check(bool ok,const std::string& label){
    if(!ok)throw std::runtime_error(label);
}
void Write(const Path& file,const std::string& body){
    std::ofstream out(file,std::ios::binary|std::ios::trunc);
    if(!out || !(out<<body) || !out.flush())throw std::runtime_error("fixture write");
}
std::string Read(const Path& file){
    std::ifstream in(file,std::ios::binary);
    if(!in)throw std::runtime_error("fixture read");
    return {std::istreambuf_iterator<char>(in),std::istreambuf_iterator<char>()};
}
std::wstring Wire(const J& data){
    const auto ascii=data.dump(-1,' ',true);
    return {ascii.begin(),ascii.end()};
}
J State(const SystemGlassSession& glass){
    const auto value=glass.State();
    return J::parse(value.begin(),value.end());
}
J Settings(unsigned mask,bool enabled,int material,const char* mode,int opacity,const char* style){
    J value={{"version",1},{"enabled",enabled},{"material",material},{"explorerMode",mode},
             {"explorerOpacity",opacity},{"shellStyle",style}};
    for(unsigned i=0;i<targets.size();++i)value[targets[i]]=(mask&(1u<<i))!=0;
    return value;
}
J Defaults(){return Settings(63,false,3,"zen",77,"zen");}
void Verify(const SystemGlassSession& glass,const J& expected,const std::string& context){
    const auto current=State(glass);
    for(const auto& item:expected.items())
        Check(current.contains(item.key()) && current.at(item.key())==item.value(),context+" / "+item.key());
    Check(current.at("type")=="system-glass-state"&&current.at("error")=="",context+" / status");
    Check(current.at("applied")==0 && current.at("unavailable")==0,context+" / no real effects");
    Check(current.contains("glassStatus")&&current.at("glassStatus")=="off",context+" / no real engine");
    bool selected=false;
    for(const auto* key:targets)if(expected.at(key)==true)selected=true;
    const bool wanted=expected.at("enabled")==true&&selected;
    Check(glass.Enabled()==wanted,context+" / lifecycle");
    const bool frame=wanted&&expected.at("explorer")==true&&expected.at("explorerMode")=="frame";
    Check(current.at("explorerStatus")== (frame?"frame":"off"),context+" / frame status");
}
J Command(const char* key,const J& value){
    return {{"version",1},{"scope","systemGlass"},{"action","set"},{"key",key},{"value",value}};
}
void Save(SystemGlassSession& s,const Path& file,J& expected,const char* key,const J& value){
    auto result=s.HandleMessage(Wire(Command(key,value)));
    Check(result && *result==s.State(),std::string("set reply / ")+key);
    expected[key]=value;
    Verify(s,expected,std::string("set / ")+key);
    Check(J::parse(Read(file))==expected,std::string("persisted fields / ")+key);
}
void Reload(const Path& file,const J& expected,const std::string& label){
    SystemGlassSession next(file.u8string(),true);
    next.Restore();
    Verify(next,expected,label);
}
J Legacy(unsigned fields,unsigned mask,bool on,int material){
    auto old=Settings(mask,on,material,"lite",83,"clear");
    old.erase("search");old.erase("quickSettings");
    if(fields<10)old.erase("shellStyle");
    if(fields<9){old.erase("explorerMode");old.erase("explorerOpacity");}
    Check(old.size()==fields,"legacy fixture shape");
    return old;
}
void CheckMigrations(const Path& file){
    for(unsigned fields:{7u,9u,10u}){
        for(unsigned mask=0;mask<16;++mask){
            const int material=2+static_cast<int>(mask%3);
            const auto old=Legacy(fields,mask,true,material);
            Write(file,old.dump());
            auto expected=Settings(mask,true,material,"zen",77,"zen");
            if(fields==9)expected["start"]=expected["notifications"]=true;
            expected["search"]=expected.at("start");
            expected["quickSettings"]=expected.at("notifications");
            Reload(file,expected,"legacy "+std::to_string(fields)+" / "+std::to_string(mask));
            Check(Read(file)==old.dump(),"migration should not rewrite without a save");
        }
        Write(file,Legacy(fields,15,false,4).dump());
        Reload(file,Settings(63,false,4,"zen",77,"zen"),"upgrade while disabled");
    }
    Write(file,Legacy(9,10,true,3).dump());
    SystemGlassSession migrated(file.u8string(),true);
    migrated.Restore();
    auto expected=Settings(63,true,3,"zen",77,"zen");
    Save(migrated,file,expected,"start",false);
    Save(migrated,file,expected,"quickSettings",false);
    Reload(file,expected,"never merge split switches on reload");
    // Traverse all six-bit masks by changing one independent switch at a time.
    // Verify both the serialized state and a fresh session on every step.
    for(unsigned n=0;n<64;++n){
        const unsigned mask=n^(n>>1);
        for(unsigned i=0;i<targets.size();++i){
            const bool selected=(mask&(1u<<i))!=0;
            if(expected.at(targets[i])!=selected)Save(migrated,file,expected,targets[i],selected);
        }
        const auto wanted=Settings(mask,true,3,"zen",77,"zen");
        Check(wanted==expected,"manual mask "+std::to_string(mask));
        Reload(file,wanted,"current mask "+std::to_string(mask));
    }
}
void CheckInvalidFiles(const Path& file){
    const auto candidate=Settings(4,true,4,"lite",89,"clear");
    auto reject=[&](const std::string& text,const std::string& why){
        Write(file,text);
        Reload(file,Defaults(),"invalid file / "+why);
        Check(Read(file)==text,"do not rewrite invalid files / "+why);
    };
    reject("{","truncated");
    reject("null","wrong type");
    reject(std::string(2049,' ')+candidate.dump(),"too large");
    for(const auto& pair:J::array({J::array({"version",2}),J::array({"enabled",0}),J::array({"material",5}),
                         J::array({"explorerMode","glass"}),J::array({"explorerOpacity",44}),
                         J::array({"explorerOpacity",101}),J::array({"explorerOpacity",55.6}),
                         J::array({"shellStyle","Glass"}),J::array({"shellStyle",false})})){
        auto invalid=candidate;
        const auto key=pair[0].get<std::string>();invalid[key]=pair[1];
        reject(invalid.dump(),key);
    }
    for(const auto* key:targets){
        auto invalid=candidate;invalid[key]="false";
        reject(invalid.dump(),std::string("invalid boolean / ")+key);
        invalid.erase(key);invalid["unknown"]=true;
        reject(invalid.dump(),std::string("missing option / ")+key);
    }
    auto invalid=candidate;
    invalid["unexpected"]=true;reject(invalid.dump(),"extra field");
    invalid=candidate;invalid.erase("explorerOpacity");reject(invalid.dump(),"incomplete mode");
    invalid=candidate;invalid.erase("explorerMode");reject(invalid.dump(),"incomplete opacity");
    invalid=candidate;invalid.erase("shellStyle");invalid.erase("settings");reject(invalid.dump(),"wrong ten fields");
    invalid=candidate;invalid.erase("search");reject(invalid.dump(),"missing search");
    invalid=candidate;invalid.erase("quickSettings");reject(invalid.dump(),"missing quick settings");
    invalid=Legacy(9,10,true,3);invalid["settings"]=1;reject(invalid.dump(),"legacy bad switch");
    invalid=Legacy(10,9,true,4);invalid["explorerOpacity"]=23;reject(invalid.dump(),"legacy bad opacity");
    invalid=Legacy(10,6,true,2);invalid["shellStyle"]="opaque";reject(invalid.dump(),"legacy bad style");
    Write(file,candidate.dump());
    SystemGlassSession active(file.u8string(),true);
    active.Restore();
    auto late=Settings(63,false,2,"frame",54,"soft");late["quickSettings"]=nullptr;
    Write(file,late.dump());
    active.Restore();
    Verify(active,candidate,"invalid last key leaves all prior session fields intact");
    Check(Read(file)==late.dump(),"do not rewrite a corrupt reload");
}
void CheckMessages(const Path& file){
    Write(file,Defaults().dump());
    SystemGlassSession s(file.u8string(),true);
    s.Restore();J expected=Defaults();
    Save(s,file,expected,"enabled",true);
    for(const auto* key:targets)Save(s,file,expected,key,false);
    for(const auto* key:targets){
        Save(s,file,expected,key,true);
        Reload(file,expected,std::string("single target / ")+key);
        Save(s,file,expected,key,false);
    }
    for(const auto* key:targets)Save(s,file,expected,key,true);
    for(const auto& style:{"clear","soft","liquid","zen"}){
        Save(s,file,expected,"shellStyle",style);
        Reload(file,expected,std::string("panel style / ")+style);
    }
    Save(s,file,expected,"shellStyle","soft");
    for(const auto& mode:{"frame","lite","frost","zen"})Save(s,file,expected,"explorerMode",mode);
    for(int opacity:{45,100,83})Save(s,file,expected,"explorerOpacity",opacity);
    for(int material:{2,3,4})Save(s,file,expected,"material",material);
    Save(s,file,expected,"notifications",false);
    Save(s,file,expected,"start",false);
    Save(s,file,expected,"explorerMode","lite");
    const auto disk=Read(file); const auto saved=s.State();
    const J snapshot={{"version",1},{"scope","systemGlass"},{"action","snapshot"}};
    const auto reply=s.HandleMessage(Wire(snapshot));
    Check(reply&&*reply==saved,"snapshot response");
    const auto reject=[&](const std::wstring& raw){
        Check(!s.HandleMessage(raw),"invalid message accepted");
        Check(s.State()==saved&&Read(file)==disk,"invalid message changed state");
    };
    for(const auto* key:targets){reject(Wire(Command(key,0)));reject(Wire(Command(key,"true")));}
    for(const auto& val:J::array({"", "mica","SOFT","lite",false,0,nullptr,J::array(),J::object()}))
        reject(Wire(Command("shellStyle",val)));
    for(const auto& val:J::array({44,101,"72",72.5,true,nullptr}))
        reject(Wire(Command("explorerOpacity",val)));
    for(const auto& val:J::array({0,1,5,2.1,false,"3",nullptr}))
        reject(Wire(Command("material",val)));
    for(const auto* invalid:{"unknown","applied","glassStatus","explorerStatus","version","error"})
        reject(Wire(Command(invalid,false)));
    reject(Wire(Command("enabled",1)));
    reject(Wire(Command("explorerMode","clear")));
    auto wrong=snapshot;wrong["action"]="apply";reject(Wire(wrong));
    wrong=snapshot;wrong["scope"]="other";reject(Wire(wrong));
    wrong=snapshot;wrong["version"]=2;reject(Wire(wrong));
    wrong=snapshot;wrong["value"]=true;reject(Wire(wrong));
    wrong=snapshot;wrong["action"]="zen";wrong["key"]="enabled";reject(Wire(wrong));
    wrong=Command("start",true);wrong.erase("key");reject(Wire(wrong));
    wrong=Command("start",true);wrong["extra"]="x";reject(Wire(wrong));
    reject(std::wstring(385,L' ')+Wire(Command("start",true)));
    reject(LR"({"scope":"systemGlass",)");
    const J zen={{"version",1},{"scope","systemGlass"},{"action","zen"}};
    // Deny replacement of the fixture, forcing the atomic save to fail after
    // the temporary write. None of the three Zen values may change on failure.
    HANDLE lease=CreateFileW(file.c_str(),GENERIC_READ,FILE_SHARE_READ,nullptr,OPEN_EXISTING,0,nullptr);
    Check(lease!=INVALID_HANDLE_VALUE,"lock fixture for save failure");
    const auto failure=s.HandleMessage(Wire(zen));
    CloseHandle(lease);
    auto prior=J::parse(saved.begin(),saved.end());prior["error"]="save";
    Check(failure&&*failure==s.State()&&State(s)==prior,"failed preset is atomic");
    Check(Read(file)==disk&&!std::filesystem::exists(Path(file.wstring()+L".tmp")),"failed save left old file intact");
    auto applyZen=[&]{
        const auto done=s.HandleMessage(Wire(zen));
        Check(done&&*done==s.State(),"zen reply");
        expected["explorerMode"]="zen";expected["shellStyle"]="zen";expected["explorerOpacity"]=77;
        Verify(s,expected,"zen keeps selection, master and frame material");
        Check(J::parse(Read(file))==expected,"single saved zen preset");
        Reload(file,expected,"zen reload");
    };
    applyZen();
    Save(s,file,expected,"enabled",false);
    Save(s,file,expected,"shellStyle","soft");
    Save(s,file,expected,"explorerMode","frame");
    Save(s,file,expected,"explorerOpacity",45);
    applyZen();
    const auto reset=s.HandleMessage(LR"({"scope":"systemGlass","action":"reset","version":1})");
    Check(reset&&*reset==s.State(),"reset reply");
    Verify(s,Defaults(),"reset");
    Check(J::parse(Read(file))==Defaults(),"reset saved defaults");
    Reload(file,Defaults(),"reset reload");
    s.Shutdown();
    Check(!s.HandleMessage(Wire(snapshot)),"no commands after shutdown");
}
}
int main(int argc,char** argv){
    if(argc!=2)return 1;
    try{
        const auto file=std::filesystem::path(argv[1])/L"test-system-glass.json";
        Check(!std::filesystem::exists(file),"test needs an unused file");
        Reload(file,Defaults(),"fresh defaults");
        CheckMigrations(file);
        CheckInvalidFiles(file);
        CheckMessages(file);
        std::cout<<"PASS: isolated 7/9/10 to 12-field migration, 64 masks, 4 styles, atomic Zen preset, persistence, reset, invalid payloads and shutdown.\n";
        return 0;
    }catch(const std::exception& e){
        std::cerr<<"FAIL: "<<e.what()<<'\n';
        return 1;
    }
}
