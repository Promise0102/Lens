#pragma once
#include "apps/shell/island_settings_ffi.h"
#include "apps/shell/netease_local_playback.h"
#include "core/dynamic_island/island_ffi.h"
#include "core/ui/music_page_protocol.h"

namespace lume::shell::island_playback {
using island_settings::Bytes;
using island_settings::Borrow;
using island_settings::Writer;
using dynamic_island::ffi::Text;
using dynamic_island::ffi::View;
using dynamic_island::Action;
using dynamic_island::Media;

// Strings are lent for one call. Artwork, cues and native identifiers stay in
// their original owner, including when the host moves a selected snapshot.
struct Track {
    Bytes app,id;
    Text title,artist;
    std::uint64_t session;
    double position,duration;
    int repeat;
    bool available,playing,known,estimated,exact,seek,previous,toggle,next,canRepeat;
    bool cover,timed,live,untimed;
};
inline Track Read(const Media& m) noexcept {
    return {Borrow(m.app),Borrow(m.id),View(m.title),View(m.artist),m.session,m.position,m.duration,
        m.repeatMode,m.available,m.playing,m.positionKnown,m.estimatedPosition,!m.neteaseSongId.empty(),
        m.canSeek,m.canPrevious,m.canToggle,m.canNext,m.canRepeat,!m.artwork.empty(),bool(m.lyrics),
        !m.liveLyric.empty(),bool(m.untimedPreview)};
}
inline Track Read(const std::optional<Media>& m) noexcept {return m?Read(*m):Track{};}
struct Merge {
    bool replace,keepCover,copyIdentity,copyArtist,resume,copyTime,copyDuration;
};
struct Feed {bool attach,netease,clear,visible,fast,cover,enabled;};
struct Lookup {Bytes source;bool missing,lookup;};
struct Timing {bool visible,fromLog,useDuration;};
struct Source {Bytes label;bool estimated;};
struct Refresh {bool exiting,running,idle,hideFullscreen,captions,widget,fast,responding;};
using Delivery=NeteaseLocalPlayback::Delivery;
struct Response {bool local,system,keepCover,pending,follow;};
struct Poll {unsigned period;bool island;};
struct Widget {double duration,position;music::PlaybackStatus status;bool available;};
struct Session {
    std::uint64_t until,session;
    bool expected,waiting,external;
};
struct Update {bool emit,clear,paint,playing;};
enum class Target:unsigned {Ignore,Local,Repeat,Skip,Seek};
struct Control {Target target;int repeat;};
static_assert(sizeof(Track)==112 && sizeof(Merge)==7 && sizeof(Feed)==7 && sizeof(Lookup)==24);
static_assert(sizeof(Timing)==3 && sizeof(Source)==24 && sizeof(Refresh)==8 && sizeof(Poll)==8);
static_assert(sizeof(Response)==5 && sizeof(Delivery)==4);
static_assert(sizeof(Widget)==24 && sizeof(Session)==24 && sizeof(Update)==4 && sizeof(Control)==8);
static_assert(static_cast<int>(music::PlaybackStatus::Playing)==2 && static_cast<int>(music::PlaybackStatus::Paused)==3);
static_assert(static_cast<int>(Action::Previous)==1 && static_cast<int>(Action::Next)==2 && static_cast<int>(Action::CycleRepeat)==4);
static_assert(static_cast<int>(ui::MusicAction::Toggle)==11 && static_cast<int>(ui::MusicAction::Previous)==12 &&
    static_cast<int>(ui::MusicAction::Next)==13 && static_cast<int>(ui::MusicAction::Snapshot)==0);
extern "C" {
Merge lens_island_merge(const Track&,const Track&,bool netease) noexcept;
Response lens_island_response(const Track&,const Track&,const Track&,bool netease,bool sameCatalog,
    Delivery,std::uint64_t elapsed,bool confirmed) noexcept;
Feed lens_island_feed(const Track&,bool netease,bool player,bool enabled,bool local,bool online,Bytes,Text,Text) noexcept;
Lookup lens_island_lookup(bool cues,bool pending,bool online,bool known) noexcept;
Timing lens_island_timing(const Track&,bool netease,bool local,bool cues,bool matched) noexcept;
Source lens_island_caption_source(const Track&,bool fromLog,Bytes) noexcept;
void lens_island_media_summary(const Track&,unsigned*,Writer) noexcept;
Poll lens_island_media_poll(Refresh) noexcept;
bool lens_island_widget_refresh(bool idle,bool visible,std::uint64_t now,std::uint64_t*) noexcept;
Widget lens_island_media_widget(const Track&) noexcept;
void lens_island_expect(Session*,std::uint64_t now,std::uint64_t session,bool playing) noexcept;
Update lens_island_update_media(Session*,std::uint64_t now,Bytes,const Track&,bool external) noexcept;
bool lens_island_confirm_media(Session*,const Track&,const Track&) noexcept;
bool lens_island_poll_external(const Session*,bool visible,bool available,bool provider) noexcept;
Control lens_island_control(const Track&,Action,bool seek,bool exiting) noexcept;
ui::MusicAction lens_island_player_action(Action,bool exiting,bool current,bool same) noexcept;
ui::MusicAction lens_island_widget_action(ui::MusicAction,bool available,bool same) noexcept;
}
inline void MergeLocal(std::optional<Media>& media,std::optional<Media> local,bool netease) {
    const auto plan=lens_island_merge(Read(media),Read(local),netease);
    if(plan.keepCover)local->artwork=std::move(media->artwork);
    if(plan.replace)media=std::move(local);
    if(plan.copyIdentity){
        media->neteaseSongId=std::move(local->neteaseSongId);
        media->neteaseCover=std::move(local->neteaseCover);
    }
    if(plan.copyArtist)media->artist=std::move(local->artist);
    if(plan.resume)media->playing=true;
    if(plan.copyTime){
        media->positionKnown=true;
        media->position=local->position;
        media->estimatedPosition=local->estimatedPosition;
    }
    if(plan.copyDuration)media->duration=local->duration;
}

// Owned by the UI thread. Retain only the target identity and paused position,
// never a stale copy of the artwork, control capabilities or lyric buffers.
class Toggle {
    Media target;
    std::uint64_t started=0;
    bool pending=false;
public:
    bool Pending() const noexcept {return pending;}
    void Clear() {target={};pending=false;}
    void Begin(const Media& shown,bool playing,std::uint64_t now) {
        target.session=shown.session;
        target.id=shown.id;
        target.app=shown.app;
        target.neteaseSongId=shown.neteaseSongId;
        target.available=shown.available;
        target.playing=playing;
        target.position=shown.position;
        target.positionKnown=shown.positionKnown;
        started=now;
        pending=true;
    }
    std::optional<Media> RequestLocal(NeteaseLocalPlayback& player,const Media& shown,
                                      bool playing,std::uint64_t now) {
        if(shown.playing==playing||!player.Control(Action::Toggle,shown))return {};
        Begin(shown,playing,now);
        auto updated=shown;
        updated.playing=playing;
        return updated;
    }
    void Merge(std::optional<Media>& media,std::optional<Media> local,bool netease,
               Delivery delivery,std::uint64_t now) {
        if(target.available){
            const auto plan=lens_island_response(Read(target),Read(media),Read(local),netease,
                local&&local->neteaseSongId==target.neteaseSongId,delivery,now-started,!pending);
            if(plan.keepCover)local->artwork=std::move(media->artwork);
            if(plan.local)media=std::move(local);
            pending=plan.pending;
            if(pending){
                if(!target.playing&&media->playing&&target.positionKnown){
                    media->positionKnown=true;
                    media->position=target.position;
                }
                media->playing=target.playing;
            }else if(!plan.follow)Clear();
            if(plan.local||plan.system)return;
        }
        MergeLocal(media,std::move(local),netease);
    }
};
}
