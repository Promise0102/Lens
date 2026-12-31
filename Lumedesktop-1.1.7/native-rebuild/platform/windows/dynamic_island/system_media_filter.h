#pragma once
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <initializer_list>
#include <limits>
#include <string>
#include <string_view>

namespace lume::platform::windows::system_media {
using View = std::wstring_view;
enum class Kind { Unknown, Music, Video, Image };
enum class Command { Play, Pause, Previous, Next, Seek, Repeat };

inline View Trim(View text) {
    constexpr View spaces=L" \t\r\n\u3000";
    const auto start=text.find_first_not_of(spaces);
    return start==text.npos?View{}:text.substr(start,text.find_last_not_of(spaces)-start+1);
}
inline std::wstring Fold(View text) {
    std::wstring v(Trim(text));
    for (auto& c:v) if(c>=L'A'&&c<=L'Z')c=static_cast<wchar_t>(c-L'A'+L'a');
    return v;
}
inline bool Ends(View text,View suffix){
    return text.size()>=suffix.size()&&text.substr(text.size()-suffix.size())==suffix;
}
inline bool OneOf(View text,std::initializer_list<View> labels){
    return std::find(labels.begin(),labels.end(),text)!=labels.end();
}
// Accept a host or an HTTP(S) URL, not a song mentioning a brand, a
// substring of another domain or a foreign URL with a matching query.
inline bool DouyinSite(View value) {
    value=Trim(value);
    if(value.substr(0,8)==L"https://")value.remove_prefix(8);
    else if(value.substr(0,7)==L"http://")value.remove_prefix(7);
    else if(value.substr(0,2)==L"//")value.remove_prefix(2);
    const auto hostEnd=value.find_first_of(L"/?#");
    auto host=value.substr(0,hostEnd);
    if(Ends(host,L":443"))host.remove_suffix(4);
    if(Ends(host,L":80"))host.remove_suffix(3);
    if(Ends(host,L"."))host.remove_suffix(1);
    if(host.empty()||host.front()==L'.'||host.find(L"..")!=host.npos||
       host.find_first_not_of(L"abcdefghijklmnopqrstuvwxyz0123456789.-")!=host.npos)return false;
    return host==L"douyin.com"||Ends(host,L".douyin.com")||
           host==L"iesdouyin.com"||Ends(host,L".iesdouyin.com");
}
inline View AppLeaf(View value){
    const auto slash=value.find_last_of(L"\\/");
    if(slash!=value.npos)value.remove_prefix(slash+1);
    if(Ends(value,L".exe"))value.remove_suffix(4);
    return Trim(value);
}
// AppUserModelIDs commonly have a package family, publisher and app name.
// Match complete segments only: e.g. "NotDouyin" and DouyinMusic stay distinct.
inline bool HasSegment(View app,std::initializer_list<View> names){
    while(!app.empty()){
        const auto stop=app.find_first_of(L"._!");
        if(OneOf(app.substr(0,stop),names))return true;
        if(stop==app.npos)break;
        app.remove_prefix(stop+1);
    }
    return false;
}
inline bool DouyinApp(View app) {
    if(DouyinSite(app))return true;
    app=AppLeaf(app);
    if(HasSegment(app,{L"douyin",L"douyinpc",L"douyindesktop",L"抖音",L"抖音电脑版",L"抖音桌面版",L"抖音客户端",L"抖音极速版"}))return true;
    const auto family=app.substr(0,app.find_first_of(L"_!"));
    return OneOf(family,{L"com.ss.android.ugc.aweme",L"com.ss.iphone.ugc.aweme",L"com.bytedance.aweme",L"com.bytedance.douyinpc"});
}
inline bool Browser(View app){
    return HasSegment(AppLeaf(app),{L"chrome",L"chromium",L"msedge",L"microsoftedge",L"microsoftedgecp",L"firefox",L"opera",
        L"brave",L"vivaldi",L"browser",L"qqbrowser",L"360chrome",L"360se",L"quark",L"sogouexplorer",L"msedgewebview2",L"arc"});
}
inline bool MusicPlayer(View app){
    return HasSegment(AppLeaf(app),{L"cloudmusic",L"neteasecloudmusic",L"网易云音乐",L"qqmusic",L"spotify",L"spotifymusic",
        L"applemusic",L"kugou",L"kuwomusic",L"foobar2000",L"musicbee",L"yesplaymusic",L"zunemusic",
        L"qq音乐",L"kugoumusic",L"酷狗音乐",L"sodamusic",L"汽水音乐"});
}
inline bool LyricPlayer(View source){
    const auto app=Fold(source);
    return !Browser(app)&&!DouyinApp(app)&&MusicPlayer(app);
}
inline bool PageLabel(View value){
    return OneOf(value,{L"抖音",L"抖音直播",L"douyin",L"抖音 - 记录美好生活",L"抖音，记录美好生活",L"抖音 - 让每个人看见并连接更大的世界"});
}
inline bool WebsiteMarker(View text,bool branding){
    if(DouyinSite(text)||(branding&&PageLabel(text)))return true;
    for(View sep:{L" - ",L" | ",L" · ",L" – ",L" — "}){
        const auto at=text.rfind(sep);
        if(at==text.npos)continue;
        const auto tail=Trim(text.substr(at+sep.size()));
        if(DouyinSite(tail)||(branding&&PageLabel(tail)))return true;
    }
    return false;
}
inline bool Filtered(View app,View title,View artist,View album,View subtitle,View albumArtist,Kind type){
    const auto lower=Fold(app);
    if(DouyinApp(lower))return true;
    const bool browser=Browser(lower);
    for(auto field:{artist,album,subtitle,albumArtist}){
        if(!field.empty()&&WebsiteMarker(Fold(field),browser))return true;
    }
    // A standalone title or an arbitrary music title containing 抖音 does
    // not establish that this is a Douyin tab. Require an origin/brand suffix.
    if(!browser)return false;
    const auto line=Fold(title);
    return WebsiteMarker(line,false)||(type!=Kind::Music&&line!=L"抖音"&&line!=L"douyin"&&WebsiteMarker(line,true));
}
inline int Rank(View app,Kind type,bool playing,bool current,bool held) {
    if(type==Kind::Image)return -1;
    const bool music=MusicPlayer(Fold(app));
    const int content=music?40:type==Kind::Music?32:type==Kind::Video?0:16;
    return (playing?100:0)+content+(current?2:0)+(held?1:0);
}
struct Capabilities {
    bool canSeek=false,canRepeat=false;
    int repeatMode=-1;
    bool previous=false,next=false,play=false,pause=false,toggle=false;
    bool Supports(Command action)const{
        switch(action){
        case Command::Play:return play||toggle;
        case Command::Pause:return pause||toggle;
        case Command::Previous:return previous;
        case Command::Next:return next;
        case Command::Seek:return canSeek;
        case Command::Repeat:return canRepeat;
        }
        return false;
    }
};
inline bool CanIssue(std::uint64_t session,std::string_view id,std::uint64_t actualSession,
                     std::string_view actualId,const Capabilities& capabilities,Command action,
                     std::uint64_t age,bool listed,bool disallowed) {
    return session&&session==actualSession&&!id.empty()&&id==actualId&&age<=3000&&listed&&!disallowed&&capabilities.Supports(action);
}
inline bool RepeatValue(int mode){return mode>=0&&mode<=2;}
inline bool SeekTicks(double seconds,std::int64_t start,std::int64_t end,std::int64_t minimum,std::int64_t maximum,std::int64_t& result){
    if(!std::isfinite(seconds)||seconds<0||seconds>604800||end<=start)return false;
    const auto offset=std::llround(seconds*10000000.);
    if(start>(std::numeric_limits<std::int64_t>::max)()-offset)return false;
    const auto position=start+offset;
    if(position>end)return false;
    if(maximum>minimum&&(position<minimum||position>maximum))return false;
    result=position;return true;
}
}
