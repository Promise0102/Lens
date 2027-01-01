#pragma once
#include "core/dynamic_island/island_ffi.h"
#include <cstdint>

namespace lume::platform::windows::reminder_policy {
using dynamic_island::ffi::Text;
using dynamic_island::ffi::View;
struct Rect {float x,y,w,h;};
struct Geometry {int x,y,width,height,step;unsigned capacity;};
struct Placement {int y;bool show;};
struct Buttons {Rect close,open;};
struct Pointer {int hover,pressed;bool pending;};
enum class Event : unsigned {Move,Leave,Down,Up,CaptureLost,Close};
struct Response {int action;bool capture,release,repaint;};
struct Card {
    Text title,time,status;
    float width,height;
    unsigned foreground,accent;
    int hover,pressed;
};
enum class Op : unsigned {Round,Curve,Segment,Stroke,Arc,Line,Text};
struct Command {
    Op op;
    unsigned color,border;
    float size;
    Rect area,control;
    Text text;
    unsigned weight;
    bool multiline;
};
struct Surface {void* ctx;void (*emit)(void*,const Command&) noexcept;};
static_assert(sizeof(Card)==72&&sizeof(Command)==72&&sizeof(Buttons)==32&&sizeof(Response)==8);
extern "C" {
Geometry lens_reminder_geometry(int,int,int,int,unsigned) noexcept;
Placement lens_reminder_place(const Geometry&,std::size_t,bool) noexcept;
Response lens_reminder_pointer(Pointer*,const Buttons&,Event,int,int,unsigned) noexcept;
Buttons lens_reminder_draw(const Card&,Surface) noexcept;
}
struct Local {int year,month,day,hour,minute;bool valid;};
struct Schedule {Local begin,finish;std::int64_t start,end,now;bool scheduled;};
struct Bytes {const char* data;std::size_t size;};
struct Key {Bytes id;std::int64_t at;};
struct State {std::size_t pending;int error;bool retry;};
struct Batch;
enum class Effect : unsigned {Done,Offer,Mark,Allowed,Hide,Quiet,SaveQuiet,Capacity,Show};
enum class Reply : unsigned {No,Yes,Wait,WriteFailed,PresenterFailed};
struct Step {std::size_t index,pending;Effect op;int error;};
static_assert(sizeof(Schedule)==80&&sizeof(Key)==24&&sizeof(Step)==24);
extern "C" {
void lens_reminder_label(const Schedule&,void*,void (*)(void*,Text,Text) noexcept) noexcept;
bool lens_reminder_active(bool,bool,bool,bool) noexcept;
unsigned lens_reminder_delay(std::int64_t,std::int64_t,bool,bool,unsigned,unsigned) noexcept;
bool lens_reminder_work(bool,bool,bool,std::size_t,bool,bool) noexcept;
std::size_t lens_reminder_find(Key,std::size_t,const void*,Key (*)(const void*,std::size_t) noexcept) noexcept;
bool lens_reminder_available(bool,bool,std::size_t,std::size_t) noexcept;
State lens_reminder_unavailable(bool,std::size_t) noexcept;
Batch* lens_reminder_batch(std::size_t,bool) noexcept;
Step lens_reminder_step(const Batch*) noexcept;
Step lens_reminder_next(Batch*,Reply) noexcept;
void lens_reminder_drop(Batch*) noexcept;
}
}
