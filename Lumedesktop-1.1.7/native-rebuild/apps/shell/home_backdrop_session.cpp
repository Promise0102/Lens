#include "apps/shell/home_backdrop_session.h"
#include "platform/windows/local_settings_file_store.h"
#include "vendor/nlohmann/json.hpp"
#include <windows.h>
#include <set>

namespace lume::shell {
namespace {
using Json=nlohmann::json;
constexpr std::size_t Limit=256;

template<class Text>
Json Decode(const Text& text) {
    // Both the command and the settings file are tiny, flat scalar objects.
    // Reject duplicate keys, nested objects and arrays, including in corrupt files.
    bool flat=true;
    std::set<std::string> keys;
    const auto doc=Json::parse(text.begin(),text.end(),
        [&flat,&keys](int depth, Json::parse_event_t event, Json& item) {
            if(depth>1||event==Json::parse_event_t::array_start||
               (depth>0&&event==Json::parse_event_t::object_start)||
               (event==Json::parse_event_t::key&&!keys.insert(item.get<std::string>()).second))flat=false;
            return flat;
        },false);
    if(!flat||!doc.is_object()||!doc.contains("version")||
       !doc["version"].is_number_integer()||doc["version"]!=1)return {};
    return doc;
}
bool Percent(const Json& v) {
    if(v.is_number_unsigned())return v.get<std::uint64_t>()<=100;
    if(!v.is_number_integer())return false;
    const auto n=v.get<std::int64_t>();
    return n>=0&&n<=100;
}
bool Material(const Json& v) {
    return v=="liquid-glass"||v=="frosted-glass"||v=="acrylic"||v=="none";
}
bool Save(const std::string& file,int percent,const std::string& material) {
    if(file.empty())return false;
    platform::windows::LocalSettingsFileStore files;
    const auto data=Json{{"version",1},{"transparency",percent},{"material",material}}.dump();
    // Stage in the same directory so publishing replaces a complete file.
    const auto tmp=file+".tmp-"+std::to_string(GetCurrentProcessId())+"-"+std::to_string(GetTickCount64());
    if(files.Exists(tmp))return false;
    if(files.Write(tmp,data)&&files.Rename(tmp,file))return true;
    files.Remove(tmp);
    return false;
}
} // namespace

void HomeBackdropSession::Restore() {
    saveError_=false;
    transparency_=100;
    material_="liquid-glass";
    std::string text;
    platform::windows::LocalSettingsFileStore files;
    if(file_.empty()||!files.ReadBounded(file_,Limit,text))return;
    const auto doc=Decode(text);
    if(!doc.contains("transparency")||!Percent(doc["transparency"]))return;
    if(doc.size()==3&&doc.contains("material")&&Material(doc["material"]))
        material_=doc["material"].get<std::string>();
    else if(doc.size()!=2)return;
    // The two-field format stored the colour veil: 100 meant opaque.
    const auto percent=doc["transparency"].get<int>();
    transparency_=doc.size()==2?100-percent:percent;
}
std::wstring HomeBackdropSession::State() const {
    const auto data=Json{{"version",1},{"type","home-backdrop-state"},
        {"transparency",transparency_},{"material",material_},{"error",saveError_?"save":""}}.dump();
    return {data.begin(),data.end()};
}
std::optional<std::wstring> HomeBackdropSession::HandleMessage(std::wstring_view raw) {
    if(raw.size()>Limit||raw.find(L"\"homeBackdrop\"")==raw.npos)return {};
    const auto doc=Decode(raw);
    if(!doc.contains("scope")||doc["scope"]!="homeBackdrop"||!doc.contains("action"))return {};
    if(doc.size()==3&&doc["action"]=="snapshot")return State();
    if(doc["action"]!="set"||!doc.contains("value")||!Percent(doc["value"]))return {};
    if(doc.contains("material")?(doc.size()!=5||!Material(doc["material"])):doc.size()!=4)return {};
    const int next=doc["value"].get<int>();
    const auto material=doc.value("material",material_);
    saveError_=(next!=transparency_||material!=material_)&&!Save(file_,next,material);
    if(!saveError_){transparency_=next;material_=material;}
    return State();
}
} // namespace lume::shell
