#include "apps/shell/lyrics_overlay_session.h"
#include "apps/shell/island_settings_ffi.h"
#include "platform/windows/local_settings_file_store.h"
#include "platform/windows/text_util.h"
#include <utility>

namespace lume::shell {
namespace {
using namespace island_settings;
using platform::windows::LocalSettingsFileStore;
constexpr std::size_t MaxFileBytes=4096;
struct OverlayStyle { int size,offset; bool fullscreen,enabled,online,local,showFullscreen,stopped; };
struct Presentation {
    std::uint64_t session;
    Bytes app,id,title,artist;
    double position,duration;
    int offset;
    bool measured;
};
static_assert(sizeof(OverlayChange)==8 && sizeof(OverlayStyle)==16 && sizeof(Presentation)==96);
extern "C" {
Overlay* lens_overlay_new() noexcept;
void lens_overlay_free(Overlay*) noexcept;
void lens_overlay_restore(Overlay*,Bytes) noexcept;
void lens_overlay_stop(Overlay*,bool shutdown) noexcept;
OverlayStyle lens_overlay_style(const Overlay*) noexcept;
bool lens_overlay_source(Overlay*,Bytes) noexcept;
void lens_overlay_state(const Overlay*,Bytes,Writer) noexcept;
OverlayChange lens_overlay_command(Overlay*,Text,std::uint64_t,bool,const void*,
    bool (*)(const void*,Bytes) noexcept) noexcept;
Presentation lens_overlay_presentation(const Overlay*,std::uint64_t,bool) noexcept;
void lens_overlay_instructions(void*,void (*)(void*,bool,double,double,Bytes) noexcept) noexcept;
}
bool Save(const void* context,Bytes data) noexcept {
    LocalSettingsFileStore files;
    return Replace(files,*static_cast<const std::string*>(context),std::string(data.View()),MaxFileBytes);
}
dynamic_island::Media Materialize(const IslandLyrics& owner,const Presentation& p) {
    dynamic_island::Media media;
    owner.Style(media);
    media.app=p.app.View();media.id=p.id.View();media.session=p.session;
    media.title=text::Wide(p.title.View());media.artist=text::Wide(p.artist.View());
    media.available=true;media.playing=true;media.positionKnown=p.measured;
    media.position=p.position;media.duration=p.duration;media.lyricOffsetMs=p.offset;
    return media;
}
dynamic_island::LyricCues Instructions() {
    using Rows=std::vector<dynamic_island::LyricCue>;
    auto rows=std::make_shared<Rows>();
    lens_overlay_instructions(rows.get(),[](void* ctx,bool first,double start,double end,Bytes label) noexcept {
        auto& cues=*static_cast<Rows*>(ctx);
        if(first)cues.push_back({start,end,{}});
        auto& line=cues.back();
        line.end=end;
        line.words.push_back({start,end,text::Wide(label.View())});
        line.text+=line.words.back().text;
    });
    return rows;
}
}
IslandLyrics::IslandLyrics(std::string path):path_(std::move(path)),session_(lens_overlay_new()){}
IslandLyrics::~IslandLyrics(){lens_overlay_free(session_);}
void IslandLyrics::Restore(){
    LocalSettingsFileStore files;
    std::string raw;
    if(!lens_overlay_style(session_).stopped&&!path_.empty()&&files.ReadBounded(path_,MaxFileBytes,raw))
        lens_overlay_restore(session_,Borrow(raw));
}
void IslandLyrics::Shutdown(){lens_overlay_stop(session_,true);}
void IslandLyrics::StopPreview(){lens_overlay_stop(session_,false);}
bool IslandLyrics::Online()const{return lens_overlay_style(session_).online;}
bool IslandLyrics::Enabled()const{return lens_overlay_style(session_).enabled;}
bool IslandLyrics::Fullscreen()const{return lens_overlay_style(session_).showFullscreen;}
bool IslandLyrics::LocalPlayer()const{return lens_overlay_style(session_).local;}
void IslandLyrics::Style(dynamic_island::Media& media)const{
    const auto style=lens_overlay_style(session_);
    media.lyricFontSize=style.size;media.lyricsFullscreen=style.fullscreen;media.lyricOffsetMs=style.offset;
}
bool IslandLyrics::SetSource(std::string_view source){
    return lens_overlay_source(session_,Borrow(source));
}
std::wstring IslandLyrics::State(std::string_view error)const{
    std::string data;
    lens_overlay_state(session_,Borrow(error),Write(data));
    return text::Wide(data);
}
OverlayChange IslandLyrics::HandleMessage(std::wstring_view raw,bool running){
    return lens_overlay_command(session_,{raw.data(),raw.size()},GetTickCount64(),running,&path_,Save);
}
std::optional<dynamic_island::Media> IslandLyrics::Preview(std::uint64_t now)const{
    const auto p=lens_overlay_presentation(session_,now,false);
    if(!p.session)return {};
    auto media=Materialize(*this,p);
    static const auto cues=Instructions();
    media.lyrics=cues;
    return media;
}
dynamic_island::Media IslandLyrics::Live(std::wstring line)const{
    auto media=Materialize(*this,lens_overlay_presentation(session_,0,true));
    media.liveLyric=std::move(line);
    return media;
}
}
