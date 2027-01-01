#pragma once
#include "platform/windows/dynamic_island/notification_ffi.h"

namespace lume::platform::windows::island_window {
using notice_policy::Bytes;
using notice_policy::Borrow;
using dynamic_island::ffi::Text;
using dynamic_island::ffi::View;
struct Caption {
    double start=0,end=0,now=0;
    std::uint64_t changed=0,since=0,paused=0,checked=0;
    float progress=0,previous=0;
    bool live=false,motion=true,ink=false;
};
struct Line {
    Text current,expected,text,next;
    double start,end,position;
    std::uint64_t time;
    int offset;
    float duration;
    bool live,playing,dragging,styleChanged,cuesChanged;
};
struct Refresh {bool change,roll,dropPrevious,reflow,measure,next;};
struct Phase {std::uint64_t elapsed;float phase;bool rolling,lookahead;};
struct Frame {
    Bytes app,id,catalog;
    Text title,artist;
    std::uint64_t session;
    double position,duration;
    int offset;
    bool playing,known,available,seek,captions,fullscreen;
};
inline Frame Snapshot(const dynamic_island::Media& m){
    return {Borrow(m.app),Borrow(m.id),Borrow(m.neteaseSongId),View(m.title),View(m.artist),
        m.session,m.position,m.duration,m.lyricOffsetMs,m.playing,m.positionKnown,m.available,m.canSeek,
        dynamic_island::HasLyrics(m),m.lyricsFullscreen};
}
struct Context {
    std::uint64_t now;
    double estimated,scrub;
    bool expanded,single,compact,widgets,media,overlay,artChange,pressed,autoHide;
    std::uint64_t pauseUntil;
};
struct Update {
    bool scrub,release,fade,track,play,art,layer,clear,pause,activity,animate;
    std::uint64_t pauseUntil;
};
struct Seek {std::uint64_t until;double position;bool send;};
enum class Stage : unsigned {Skip,Existing,Add};
struct Staged {std::size_t offset;unsigned feedback,timer;};
enum class File : unsigned {Ignore,Open,Copy,Cut,Remove,Clear,All,One};
struct Feedback {bool expanded,popup;};
struct Display {bool link,visible,suppressed,expanded,notice,detail,sample,tucked,music,flip,hasClock;};
struct Activity {std::uint64_t manual,automatic;};
struct Idle {unsigned delay;bool idle;};
struct FeedbackInput {
    double now,until,duration;
    unsigned speed;
    bool window,visible,suppressed,sample,motion,balanced;
};
struct Animation {double start,until;unsigned timer;};
struct Style {unsigned shape,size,material,face,font,delay;bool hide,time,hover;};
struct Change {unsigned collapse;bool reveal,sync,reset,detach;};
enum class SourceChange : unsigned {Unchanged,Replace,Detach};
enum class FeedKind : unsigned {History,Weather,Todos};
struct FeedUpdate {bool reset,music,place;};
struct Preview {unsigned width,height;float radius,mix,offset,scale;bool valid;};
static_assert(sizeof(Caption)==72&&sizeof(Line)==112&&sizeof(Frame)==120&&sizeof(Context)==48&&sizeof(Update)==24);
extern "C" {
Idle lens_island_idle(const Activity&,ULONGLONG,bool) noexcept;
bool lens_island_activity(Activity*,ULONGLONG,ULONGLONG,bool,bool) noexcept;
Animation lens_island_animation_start(const FeedbackInput&) noexcept;
Change lens_island_style_change(Style,Style,bool,bool,bool) noexcept;
Preview lens_island_preview_frame(float,float,unsigned,float,float,float,unsigned,unsigned) noexcept;
Seek lens_island_seek_release(ULONGLONG,double,float,bool,bool,bool,bool,bool) noexcept;
bool lens_island_scrubbing(bool,ULONGLONG,ULONGLONG,bool) noexcept;
void lens_island_app_label(Bytes,Text,bool,void*,void (*)(void*,Text) noexcept) noexcept;
bool lens_island_valid_edges(float,float,float) noexcept;
bool lens_notice_is_message(Bytes);
Refresh lens_island_track_line(Caption*,const Line&) noexcept;
Phase lens_island_line_phase(const Caption&,ULONGLONG,bool,float,bool,bool) noexcept;
float lens_island_caption_size(int,bool,bool) noexcept;
bool lens_island_motion_due(Caption*,ULONGLONG) noexcept;
double lens_island_follow_line(const Caption&,bool,bool,bool) noexcept;
bool lens_island_caption_ink(Caption*,bool,float,bool) noexcept;
Update lens_island_window_update(Caption*,const Frame&,const Frame&,const Context&) noexcept;
unsigned lens_island_pause_delay(ULONGLONG,ULONGLONG) noexcept;
std::size_t lens_island_limit_notice(Text,std::size_t) noexcept;
bool lens_island_detail(bool,bool,bool,bool,bool) noexcept;
SourceChange lens_island_history_change(bool,bool,const int*,const int*,bool,bool) noexcept;
FeedUpdate lens_island_feed_update(FeedKind,bool,bool,bool,bool,bool,bool) noexcept;
unsigned lens_island_history_icon(Bytes,bool) noexcept;
bool lens_island_file_allowed(std::size_t) noexcept;
Stage lens_island_stage(std::size_t,bool) noexcept;
Staged lens_island_arrival(std::size_t,std::size_t,bool,std::size_t) noexcept;
File lens_island_file_action(std::size_t,std::size_t,bool,bool) noexcept;
File lens_island_file_menu(unsigned,bool,bool,bool,std::size_t) noexcept;
Feedback lens_island_copy_feedback(bool,bool,bool) noexcept;
float lens_island_tool_width(float,float,int,unsigned,float) noexcept;
float lens_island_preview_scale(float,float,float) noexcept;
bool lens_island_flip_visible(Display) noexcept;
}
}
