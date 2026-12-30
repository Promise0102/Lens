#pragma once
#include <algorithm>
#include <functional>
#include <string>
#include <utility>
#include <vector>

namespace lume::platform::windows {
// UI thread ports only. The network host owns pairing, identity and all I/O.
// The island holds the paths in memory only while a user makes a choice.
struct LinkPhone {
    std::string id;
    std::wstring name;
    bool online=false;
};
using IslandLinkTargets=std::function<std::vector<LinkPhone>()>;
using IslandLinkSend=std::function<bool(const std::string&,const std::vector<std::wstring>&)>;
using IslandLinkEnabled=std::function<bool()>;
void RefreshIslandLink();
namespace island_link {
struct Ports {
    IslandLinkTargets targets;
    IslandLinkSend send;
    IslandLinkEnabled enabled;
};
inline thread_local Ports ports;
}
inline void ConfigureIslandLink(IslandLinkTargets targets={},IslandLinkSend send={},IslandLinkEnabled enabled={}) {
    island_link::ports={std::move(targets),std::move(send),std::move(enabled)};
    RefreshIslandLink();
}
inline bool IslandLinkAvailable() {
    const auto& p=island_link::ports;
    if(!p.targets||!p.send)return false;
    try{return p.enabled?p.enabled():!p.targets().empty();}catch(...){return false;}
}
inline std::vector<LinkPhone> LinkTargets(){
    std::vector<LinkPhone> rows;
    if(!IslandLinkAvailable())return rows;
    try{
        for(auto& target:island_link::ports.targets()){
            if(target.id.empty()||target.id.size()>256||
               std::any_of(rows.begin(),rows.end(),[&](const auto& r){return r.id==target.id;}))continue;
            if(target.name.size()>80){
                target.name.resize(80);
                if(target.name.back()>=0xd800&&target.name.back()<=0xdbff)target.name.pop_back();
            }
            for(auto& c:target.name)
                if(c<32||(c>=0x7f&&c<=0x9f)||(c>=0x2028&&c<=0x202e)||(c>=0x2066&&c<=0x2069))c=L' ';
            rows.push_back(std::move(target));
            if(rows.size()==2)break;
        }
    }catch(...){rows.clear();}
    return rows;
}
inline bool LinkSend(const std::string& id,const std::vector<std::wstring>& paths){
    if(id.empty()||paths.empty()||paths.size()>32)return false;
    const auto devices=LinkTargets();
    const auto found=std::find_if(devices.begin(),devices.end(),[&](const auto& p){return p.id==id&&p.online;});
    if(found==devices.end())return false;
    try{const auto send=island_link::ports.send;return send&&send(id,paths);}catch(...){return false;}
}
} // namespace lume::platform::windows
