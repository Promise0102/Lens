#include "apps/shell/lyrics_overlay_session.h"
#include "platform/windows/local_settings_file_store.h"
#include "vendor/nlohmann/json.hpp"
#include <windows.h>
#include <utility>
#include <algorithm>

namespace lume::shell {
namespace {
using Json=nlohmann::json;
bool Version(const Json& data) {
    return data.is_object()&&data.contains("version")&&data["version"].is_number_integer()&&data["version"]==1;
}
bool Between(const Json& data,int lo,int hi){return data.is_number_integer()&&data>=lo&&data<=hi;}
Json Values(bool enabled,bool fullscreen,int size,int offset,bool online,bool localPlayer) {
    return {{"version",1},{"enabled",enabled},{"fullscreen",fullscreen},{"fontSize",size},
            {"offsetMs",offset},{"online",online},{"localPlayer",localPlayer}};
}
}
IslandLyrics::IslandLyrics(std::string path):path_(std::move(path)){}
void IslandLyrics::Restore(){
    using platform::windows::LocalSettingsFileStore;
    LocalSettingsFileStore files;
    std::string raw;
    if(stopped_||path_.empty()||!files.ReadBounded(path_,4096,raw))return;
    const auto j=Json::parse(raw,nullptr,false);
    if(!Version(j)||!j.contains("enabled")||!j["enabled"].is_boolean()||
       !j.contains("fullscreen")||!j["fullscreen"].is_boolean()||
       !j.contains("offsetMs")||!Between(j["offsetMs"],-3000,3000)||!j.contains("fontSize"))return;
    // Import the old standalone caption scale once, preserving timing and visibility.
    const bool legacy=j.size()==6&&j.contains("position")&&
        (j["position"]=="top"||j["position"]=="center"||j["position"]=="bottom");
    const bool independent=j.size()==7&&j.contains("localPlayer")&&j["localPlayer"].is_boolean();
    const bool modern=(j.size()==6||independent)&&j.contains("online")&&j["online"].is_boolean();
    if(legacy?!Between(j["fontSize"],16,36):(!modern&&j.size()!=5)||!Between(j["fontSize"],11,17))return;
    online_=modern&&j["online"].get<bool>();
    enabled_=j["enabled"].get<bool>();fullscreen_=j["fullscreen"].get<bool>();
    // Previously, switching off lyrics also disabled the local player reader.
    // Import that choice once. The first save persists two independent flags.
    localPlayer_=independent?j["localPlayer"].get<bool>():enabled_;
    const int oldSize=j["fontSize"].get<int>();
    size_=legacy?std::clamp(13+(oldSize-24)/3,11,17):oldSize;
    offset_=j["offsetMs"].get<int>();source_=enabled_?"waiting":"off";
}
void IslandLyrics::Shutdown(){stopped_=true;StopPreview();source_="off";}
void IslandLyrics::Style(dynamic_island::Media& media)const{
    media.lyricFontSize=size_;media.lyricsFullscreen=fullscreen_;media.lyricOffsetMs=offset_;
}
bool IslandLyrics::SetSource(std::string_view source){
    if(source_==source)return false;
    source_=source;return true;
}
std::wstring IslandLyrics::State(std::string_view error)const{
    auto j=Values(enabled_,fullscreen_,size_,offset_,online_,localPlayer_);
    j["type"]="lyric-overlay-state";j["source"]=source_;
    j["error"]=saveError_?std::string("save"):std::string(error);
    const auto s=j.dump();return {s.begin(),s.end()};
}
bool IslandLyrics::HandleMessage(std::wstring_view raw){
    if(stopped_||raw.size()>512)return false;
    const auto j=Json::parse(raw.begin(),raw.end(),nullptr,false);
    if(!Version(j)||!j.contains("scope")||j["scope"]!="lyricOverlay"||
       !j.contains("action")||!j["action"].is_string())return false;
    if(j.size()==3&&j["action"]=="snapshot")return true;
    if(j.size()==3&&j["action"]=="preview"){
        auto now=GetTickCount64();
        previewUntil_=previewUntil_>now?0:now+7000;
        return true;
    }
    auto next=Values(enabled_,fullscreen_,size_,offset_,online_,localPlayer_);
    if(j.size()==3&&j["action"]=="reset")next=Values(true,true,13,0,false,true);
    else if(j.size()==5&&j["action"]=="set"&&j.contains("key")&&j["key"].is_string()&&j.contains("value")){
        const auto& key=j["key"].get_ref<const std::string&>();const auto& value=j["value"];
        if(!(((key=="enabled"||key=="fullscreen"||key=="online"||key=="localPlayer")&&value.is_boolean())||
             (key=="fontSize"&&Between(value,11,17))||(key=="offsetMs"&&Between(value,-3000,3000))))return false;
        next[key]=value;
    }else return false;
    platform::windows::LocalSettingsFileStore files;
    const auto tmp=path_+".tmp";
    saveError_=path_.empty()||!files.Write(tmp,next.dump())||!files.Rename(tmp,path_);
    if(saveError_){if(!path_.empty())files.Remove(tmp);return true;}
    online_=next["online"].get<bool>();
    localPlayer_=next["localPlayer"].get<bool>();
    enabled_=next["enabled"].get<bool>();fullscreen_=next["fullscreen"].get<bool>();
    size_=next["fontSize"].get<int>();offset_=next["offsetMs"].get<int>();
    if(!enabled_||j["action"]=="reset")StopPreview();
    return true;
}
std::optional<dynamic_island::Media> IslandLyrics::Preview(std::uint64_t now)const{
    if(stopped_||!previewUntil_||now>=previewUntil_||previewUntil_-now>7000)return {};
    dynamic_island::Media media;
    media.app="LumaDesk:preview";media.id="caption-preview";media.session=0x7fff0011;
    media.available=true;media.playing=true;media.title=L"歌词预览";media.artist=L"Lens";
    media.positionKnown=true;media.position=static_cast<double>(7000-(previewUntil_-now))*.001;
    media.duration=7;Style(media);media.lyricOffsetMs=0;
    static const auto cues=std::make_shared<const std::vector<dynamic_island::LyricCue>>(
        std::vector<dynamic_island::LyricCue>{
            {0,1.75,L"灵动岛歌词预览",{{0,.60,L"灵动岛"},{.60,1.21,L"歌词"},{1.21,1.75,L"预览"}}},
            {1.75,3.5,L"歌词随播放进度滚动",{{1.75,2.2,L"歌词"},{2.2,2.8,L"随播放"},{2.8,3.1,L"进度"},{3.1,3.5,L"滚动"}}},
            {3.5,4.7,L"展开查看五行歌词",{{3.5,3.85,L"展开"},{3.85,4.25,L"查看"},{4.25,4.7,L"五行歌词"}}},
            {4.7,5.8,L"当前行随进度高亮",{{4.7,5.15,L"当前行"},{5.15,5.5,L"随进度"},{5.5,5.8,L"高亮"}}},
            {5.8,7,L"即将返回当前播放",{{5.8,6.2,L"即将返回"},{6.2,6.6,L"当前"},{6.6,7,L"播放"}}}});
    media.lyrics=cues;
    return media;
}
}
