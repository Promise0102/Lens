#pragma once
#include "platform/windows/dock/dock_paint.h"

namespace lume::platform::windows::dock_native {
struct Pointer { float x,y; bool inside; };
static_assert(sizeof(Stage)==16 && sizeof(Pointer)==12);
struct Actor { Motion motion; float previous; bool running; };
struct Identity { dock::ffi::Text key; bool running; };
struct Input {
    View<std::size_t> order;
    View<WidgetRect> rest;
    float pointerX,pointerY,left,width,spacing;
    int mode,offset;
    std::size_t hover,pressed,dragged,gapSlot,lastGap;
    bool stacked,bottom,hovering,removing,pinning,collection,preview,reduced;
};
struct Dynamics { DockSpring anchor,gap,label; std::size_t labelIndex=SIZE_MAX; };
struct BarFrame { Bar bar; float left; bool moving; };
struct Drag { float x,y,grabX,grabY; };
struct Ghost { WidgetRect icon,canvas,target; };
struct Recycle { float flight,settle; bool live; };
struct BarStyle {
    dock::Edge edge;
    float depth,left,width,reflection,opacity;
    std::size_t dragged,label;
    bool stacked,reduced,frosted,overTarget;
};
struct Art {
    WidgetRect thumbnail;
    unsigned count;
    bool hover,pulse,collectionTarget,hasThumbnail;
};
struct Flight { Recycle phase; float x,y; bool bitmap,multiple; };
struct GallerySession;
enum class PreviewEvent:unsigned { Move,LeftDown,LeftUp,MiddleDown,MiddleUp,Previous,Next,Leave,Cancel };
enum class ResultKind { None,Capture,Cancel,Close,Focus,Page };
enum class Retire { Finish,Fade,Keep };
enum class Redraw { Idle,Paint,Present };
struct GalleryStatus { std::size_t index; bool fading,busy; };
struct GallerySchedule { Hover action; unsigned delay; };
struct GalleryScene { Gallery layout; float highlights[15]; bool rebuild; };
struct GalleryResponse {
    std::uint64_t window;
    ResultKind action;
    unsigned leaveDelay;
    bool animate,release,handled;
};
static_assert(sizeof(GalleryStatus)==16 && sizeof(GallerySchedule)==8 && sizeof(GalleryScene)==128);
static_assert(sizeof(Actor)==48 && sizeof(BarFrame)==16 && sizeof(Input)==112 && sizeof(Dynamics)==32);
static_assert(sizeof(BarStyle)==48 && sizeof(Art)==24 && sizeof(Flight)==24 && sizeof(GalleryResponse)==24);
extern "C" {
Pointer lens_dock_pointer(POINT,Stage,dock::Edge,float) noexcept;
void lens_dock_adopt(View<dock::ffi::Text>,View<Actor>,View<WidgetRect>,View<Identity>,Actor*,float,bool,bool) noexcept;
void lens_dock_rebase(Actor*,View<WidgetRect>,float,bool) noexcept;
BarFrame lens_dock_frame(const Input*,Dynamics*,Actor*,Tile*,WidgetRect*,double) noexcept;
std::size_t lens_dock_hit_animated(View<Tile>,View<WidgetRect>,View<std::size_t>,View<Actor>,float,float,float,float,bool) noexcept;
WidgetRect lens_dock_icon_rect(const Actor*,WidgetRect,float,dock::Edge,float) noexcept;
Recycle lens_dock_recycle_phase(double,bool) noexcept;
Ghost lens_dock_drag_ghost(Drag,dock::Edge,float) noexcept;
Drag lens_dock_grab(const Actor*,WidgetRect,float,float,float) noexcept;
void lens_dock_land(Actor*,Drag,float,WidgetRect,WidgetRect,bool) noexcept;
void lens_dock_body(const Sink*,WidgetRect,float) noexcept;
void lens_dock_scene(const Sink*,const BarStyle*,View<std::size_t>,View<Tile>,View<WidgetRect>,
    View<Actor>,View<Art>,const Flight*,Wide) noexcept;
GallerySession* lens_gallery_new() noexcept;
void lens_gallery_free(GallerySession*) noexcept;
GalleryStatus lens_gallery_status(const GallerySession*) noexcept;
GallerySchedule lens_gallery_sync(GallerySession*,std::size_t,int,bool,bool) noexcept;
Retire lens_gallery_hide(GallerySession*,std::size_t,bool,double) noexcept;
bool lens_gallery_finish(GallerySession*) noexcept;
std::size_t lens_gallery_timeout(GallerySession*,std::size_t,bool) noexcept;
bool lens_gallery_leave_timeout(GallerySession*,bool) noexcept;
void lens_gallery_open(GallerySession*,std::size_t,View<std::uint64_t>) noexcept;
GalleryScene lens_gallery_scene(GallerySession*,float,float,float,bool,bool) noexcept;
Redraw lens_gallery_tick(GallerySession*,float,bool) noexcept;
Preview lens_gallery_frame(GallerySession*,double,unsigned,dock::Edge,bool,bool) noexcept;
GalleryResponse lens_gallery_input(GallerySession*,PreviewEvent,int,int,unsigned,bool,double) noexcept;
}
}
