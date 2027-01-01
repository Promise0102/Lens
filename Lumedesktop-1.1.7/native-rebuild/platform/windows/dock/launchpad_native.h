#pragma once
#include "platform/windows/dock/dock_native.h"
#include "platform/windows/material/material_api.h"

namespace lume::platform::windows::dock_native {
struct Launch;
struct TraceStart {
    double now;
    std::uint64_t cpu;
    std::size_t count;
    PageRange range;
    int page;
    unsigned dpi,width,height;
    bool timed,frosted,compact,collection,reduced;
};
struct TraceStatus {bool active,pending,opening;};
struct TraceReport {double start,refresh;dock::ffi::Text text;};
enum class TraceSample : unsigned {
    Pointer,Release,Frame,Paint,DropUpdate,GhostMove,Preview,
    Draw,Readback,Upload,Compose,DropChange,Ghost,Copy,DragFrame,OpenFrame
};
static_assert(sizeof(TraceStart)==72 && sizeof(TraceReport)==32 && sizeof(TraceStatus)==3);
struct Clock { LONGLONG now,frequency; double aheadMs; };
struct Status {
    float presence,velocity,scale;
    bool started,opening,staged,closing,pending;
};
struct Step { float dt; bool moving,tiles,collection,finishCollection; };
enum class Draw { Keep,HitSurface,ReleaseHit,Resample,Original };
struct Frame {
    LumeMaterialKeyframe key;
    RECT screen;
    WidgetRect content;
    const LumeMaterialKeyframe* timeline;
    LONGLONG start;
    unsigned count;
    float stepMs,width,height,canvasWidth,canvasHeight;
    Draw action;
    unsigned char opacity;
    bool glass;
};
enum class Move { Animate,Place,Turn };
enum class LaunchAction {
    Ignore,Focus,Search,Open,Previous,Next,Back,Maximize,Add,
    Clear,Hide,CancelDrag,AcceptRename,CancelRename,First,DropHere,DropDock,LeaveCollection
};
enum class Folder { Popup,Title,Close,Open,Clear,Replace };
enum class Crossing { Grid,Dock,Shell,LeaveCollection };
enum class End { Cancel,Reorder,Highlighted,UnderCursor };
struct DragStatus { int pressed,dragged,drop,collection; float left,top; bool outside; };
enum class Movement { Waiting,Begin,Moving };
struct Route { Crossing crossing; bool enter,leave; };
struct Feedback { unsigned changes; bool animate,paint; };
struct Landing { std::uint64_t revision; int from,to,collection; End action; bool reorder; };
static_assert(sizeof(DragStatus)==28 && sizeof(Route)==8 && sizeof(Feedback)==8 && sizeof(Landing)==32);
struct LaunchTile { dock::ffi::Text path; bool dragged; };
static_assert(sizeof(Status)==20 && sizeof(Step)==8 && sizeof(LumeMaterialKeyframe)==208);
static_assert(offsetof(Frame,timeline)==240 && sizeof(Frame)==288);
extern "C" {
void lens_launchpad_trace_open(Launch*,double,unsigned,bool) noexcept;
void lens_launchpad_trace_drag(Launch*,TraceStart) noexcept;
TraceStatus lens_launchpad_trace_status(const Launch*) noexcept;
void lens_launchpad_trace_sample(Launch*,TraceSample,double,double,double) noexcept;
void lens_launchpad_trace_finish(Launch*,dock::ffi::Text) noexcept;
TraceReport lens_launchpad_trace_report(Launch*,bool,double,std::uint64_t,bool) noexcept;
Folder lens_launchpad_folder(bool,bool,bool,bool,bool,bool) noexcept;
DragStatus lens_launchpad_drag_status(const Launch*) noexcept;
bool lens_launchpad_drag_reset(Launch*) noexcept;
bool lens_launchpad_press(Launch*,const Grid*,Hit,int,int,int) noexcept;
Movement lens_launchpad_drag_move(Launch*,const Grid*,dock::ffi::Text,int,int,float,float,unsigned) noexcept;
Route lens_launchpad_route(Launch*,const Grid*,bool,bool,bool,bool,bool,bool) noexcept;
Feedback lens_launchpad_feedback(Launch*,const Grid*,int,bool) noexcept;
int lens_launchpad_drag_edge(Launch*,WidgetRect,ULONGLONG) noexcept;
void lens_launchpad_suspend_drag(Launch*,const Grid*) noexcept;
int lens_launchpad_restore_drag(Launch*,const Grid*,bool,int) noexcept;
Landing lens_launchpad_land_drag(Launch*,const Grid*,int,dock::ffi::Text,bool,bool,bool) noexcept;
LaunchAction lens_launchpad_key(UINT,bool,bool,bool,bool,bool,bool,bool) noexcept;
LaunchAction lens_launchpad_pointer_up(Launch*,const Grid*,Hit,int,float,float,bool,bool,bool) noexcept;
void lens_launchpad_catalog(Launch*,View<unsigned char>) noexcept;
std::size_t lens_launchpad_projection(const Launch*,const Landing*,bool,std::size_t,std::size_t*,std::size_t) noexcept;
Launch* lens_launchpad_new() noexcept;
void lens_launchpad_free(Launch*) noexcept;
Status lens_launchpad_status(const Launch*) noexcept;
void lens_launchpad_detach(Launch*) noexcept;
bool lens_launchpad_open(Launch*,Clock,bool,bool,bool,bool,bool) noexcept;
void lens_launchpad_resume(Launch*,Clock) noexcept;
void lens_launchpad_close(Launch*,bool) noexcept;
void lens_launchpad_settle(Launch*,bool) noexcept;
Step lens_launchpad_step(Launch*,Clock,double,bool,bool,bool,DockSpring*,bool,bool) noexcept;
Frame lens_launchpad_frame(Launch*,Clock,RECT,UINT,unsigned,bool,bool,bool,bool) noexcept;
void lens_launchpad_hit_presented(Launch*,unsigned) noexcept;
void lens_launchpad_reset_tiles(Launch*) noexcept;
bool lens_launchpad_tiles(Launch*,const Grid*,View<LaunchTile>,Move,float,int,int) noexcept;
WidgetRect lens_launchpad_collection(WidgetRect,const Grid*,float) noexcept;
WidgetRect lens_launchpad_icon(WidgetRect,int) noexcept;
WidgetRect lens_launchpad_field(const Grid*,bool,bool) noexcept;
bool lens_launchpad_search(std::uint32_t*,View<std::uint32_t>,Size) noexcept;
}
}
