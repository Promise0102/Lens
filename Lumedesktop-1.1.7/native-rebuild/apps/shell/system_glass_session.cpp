#include "apps/shell/system_glass_session.h"
#include "platform/windows/local_settings_file_store.h"
#include "vendor/nlohmann/json.hpp"
#include <array>

namespace lume::shell {
namespace {
using Json=nlohmann::json;
constexpr std::array<const char*,6> targets{"start","explorer","notifications","settings","search","quickSettings"};
bool ValidMaterial(const Json& v){return v.is_number_integer()&&(v==2||v==3||v==4);}
bool V1(const Json& j){
    return j.is_object()&&j.contains("version")&&j["version"].is_number_integer()&&j["version"]==1;
}
bool Mode(const Json& v){return v=="zen"||v=="frame"||v=="lite"||v=="frost";}
bool Strength(const Json& v){return v.is_number_integer()&&v>=45&&v<=100;}
bool PanelStyle(const Json& v){return v=="zen"||v=="liquid"||v=="clear"||v=="soft";}
Json Values(bool on,unsigned mask,int material,const std::string& mode,int strength,const std::string& style){
    Json j={{"version",1},{"enabled",on},{"material",material},{"explorerMode",mode},{"explorerOpacity",strength},{"shellStyle",style}};
    for(unsigned i=0;i<targets.size();++i)j[targets[i]]=(mask&(1u<<i))!=0;
    return j;
}
}
void SystemGlassSession::Apply(bool retry){
    if(verification_||stopped_)return;
    // Whole-window DWM attributes are reserved for Explorer frame mode.
    // Transparent flyout host margins must never receive a backdrop.
    const bool frame=Enabled()&&(targets_&2u)&&mode_=="frame";
    if(!frame)backdrop_.Configure(0,material_);
    explorer_.Set(ModuleMask(),mode_,transparency_,shellStyle_,retry);
    const auto state=explorer_.Status();
    if(frame&&(state=="off"||state=="active"))backdrop_.Configure(2u,material_);
}
bool SystemGlassSession::Changed(){
    if(!explorer_.Changed())return false;
    const auto state=explorer_.Status();
    if(!verification_&&Enabled()&&(targets_&2u)&&mode_=="frame"&&(state=="off"||state=="active"))
        backdrop_.Configure(2u,material_);
    return true;
}
void SystemGlassSession::Restore(){
    std::string text;
    platform::windows::LocalSettingsFileStore files;
    if(stopped_||file_.empty()||!files.ReadBounded(file_,2048,text))return;
    const auto j=Json::parse(text,nullptr,false);
    const bool split=j.size()==12;
    if(!V1(j)||(!split&&j.size()!=7&&j.size()!=9&&j.size()!=10)||!j.contains("enabled")||!j["enabled"].is_boolean()||
       !j.contains("material")||!ValidMaterial(j["material"]))return;
    if(j.size()>=10&&(!j.contains("shellStyle")||!PanelStyle(j["shellStyle"])))return;
    if(j.size()>=9){
        if(!j.contains("explorerMode")||!j.contains("explorerOpacity")||
           !Mode(j["explorerMode"])||!Strength(j["explorerOpacity"]))return;
    }
    unsigned mask=0;
    const auto count=split?targets.size():4u;
    for(unsigned i=0;i<count;++i){
        const auto key=targets[i];
        if(!j.contains(key)||!j[key].is_boolean())return;
        if(j[key]==true)mask|=1u<<i;
    }
    // Old hosts grouped Search with Start, and Quick Settings with notifications.
    // The nine-field build also forced the two display switches off. Expand
    // those groups only for legacy files so split choices survive a restart.
    if(!split){
        if(j.size()==9)mask|=5u;
        if(mask&1u)mask|=16u;
        if(mask&4u)mask|=32u;
    }
    mode_=split?j.at("explorerMode").get<std::string>():"zen";
    transparency_=split?j.at("explorerOpacity").get<int>():ZenOpacity;
    shellStyle_=split?j.at("shellStyle").get<std::string>():"zen";
    targets_=mask;enabled_=j["enabled"].get<bool>();material_=j["material"].get<int>();
    Apply();
}
std::wstring SystemGlassSession::State()const{
    auto j=Values(enabled_,targets_,material_,mode_,transparency_,shellStyle_);
    const auto status=explorer_.Status();
    j["glassStatus"]=status;
    j["explorerStatus"]=(!Enabled()||!(targets_&2u))?"off":
        mode_=="frame"&&status!="pending"?"frame":status;
    j["type"]="system-glass-state";
    j["error"]=saveError_?"save":"";
    j["applied"]=backdrop_.AppliedMask()|(status=="active"?ModuleMask():0u);
    j["unavailable"]=backdrop_.UnavailableMask()|((status=="missing"||status=="failed"||status=="conflict")?ModuleMask():0u);
    const auto value=j.dump();
    return {value.begin(),value.end()};
}
std::optional<std::wstring> SystemGlassSession::HandleMessage(std::wstring_view raw){
    if(stopped_||raw.size()>384||raw.find(L"\"systemGlass\"")==raw.npos)return {};
    const auto j=Json::parse(raw.begin(),raw.end(),nullptr,false);
    if(!V1(j)||!j.contains("scope")||j["scope"]!="systemGlass"||
       !j.contains("action")||!j["action"].is_string())return {};
    if(j.size()==3&&j["action"]=="snapshot"){
        Apply(true);
        return State();
    }
    bool on=enabled_;
    int material=material_;
    unsigned mask=targets_;
    auto mode=mode_;
    auto style=shellStyle_;
    auto strength=transparency_;
    if(j.size()==3&&(j["action"]=="reset"||j["action"]=="zen")){
        if(j["action"]=="reset"){on=false;material=3;mask=AllTargets;}
        mode="zen";strength=ZenOpacity;style="zen";
    }else if(j.size()==5&&j["action"]=="set"&&j.contains("key")&&j["key"].is_string()&&j.contains("value")){
        const auto& key=j["key"];const auto& v=j["value"];
        if(key=="material"&&ValidMaterial(v))material=v.get<int>();
        else if(key=="explorerMode"&&Mode(v))mode=v.get<std::string>();
        else if(key=="shellStyle"&&PanelStyle(v))style=v.get<std::string>();
        else if(key=="explorerOpacity"&&Strength(v))strength=v.get<int>();
        else if(key=="enabled"&&v.is_boolean())on=v.get<bool>();
        else {
            if(!v.is_boolean())return {};
            unsigned i=0;
            while(i<targets.size()&&key!=targets[i])++i;
            if(i>=targets.size())return {};
            if(v==true)mask|=1u<<i;
            else mask&=~(1u<<i);
        }
    }else return {};
    const auto temp=file_+".tmp";
    platform::windows::LocalSettingsFileStore files;
    saveError_=file_.empty()||!files.Write(temp,Values(on,mask,material,mode,strength,style).dump())||!files.Rename(temp,file_);
    if(saveError_){
        if(!file_.empty())files.Remove(temp);
    }else{
        enabled_=on;targets_=mask;material_=material;transparency_=strength;mode_=mode;shellStyle_=style;Apply();
    }
    return State();
}
}
