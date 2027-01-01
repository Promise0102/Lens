#pragma once
#include "core/dock/dock_ffi.h"
#include "platform/windows/dock/launchpad_window.h"
#include "platform/windows/dock/dock_spring.h"

namespace lume::platform::windows::dock_native {
using dock::ffi::View;
using dock::ffi::Span;
struct Tile { dock::Kind kind; float scale; std::size_t rank; };
struct OrderItem { dock::Kind kind; std::size_t index,rank; dock::ffi::Text name; };
enum class External { Pin,Group,Recycle };
enum class Destination { None,Recycle,Discard,Collect,Place };
struct BarDrop { dock::Kind kind; bool commit,bin,removed,group,pinning,changed,recycle,discard,collect,place; };
struct Release { Destination action; bool runningOrder,commitOrder; };
static_assert(sizeof(BarDrop)==16 && sizeof(Release)==8);
enum class Target { Move,Collect,Discard,Hold };
struct Bar { float width; bool stacked; };
struct Placement { std::size_t pinnedSlot, lumePosition; };
struct Preview { double alpha; int dx,dy; unsigned char opacity; bool done; };
struct Stage { POINT origin; float width; unsigned dpi; };
struct Motion { DockSpring scale{1,0},offset,lift,running,press; };
struct Size { unsigned width,height; };
enum class Hover { Idle,Keep,Leave,Hide,Schedule };
struct PageRange { int size,pages; std::size_t start,count; };
using Grid=LaunchpadWindow::Layout;
using Hit=LaunchpadWindow::HitResult;
static_assert(sizeof(Grid)==160 && sizeof(Hit)==8 && sizeof(Motion)==40);
static_assert(sizeof(Tile)==8+sizeof(std::size_t) && sizeof(Bar)==8);
static_assert(sizeof(WidgetRect)==16 && offsetof(Grid,grid)==64);
extern "C" {
External lens_dock_external(int,bool,bool) noexcept;
bool lens_dock_shelf(dock::Kind,bool) noexcept;
Release lens_dock_commit(const BarDrop*) noexcept;
bool lens_dock_hovering(float,float,WidgetRect,bool,bool) noexcept;
PageRange lens_launchpad_page(const Grid*,std::size_t,int) noexcept;
WidgetRect lens_dock_physical(WidgetRect,dock::Edge,float) noexcept;
WidgetRect lens_dock_window_box(float,float,float,LONG,LONG,bool) noexcept;
Stage lens_dock_stage(RECT,UINT,dock::Edge,int,double,int,int,int,float,float,float,float) noexcept;
RECT lens_launchpad_bounds(RECT,RECT,dock::Edge,UINT,bool,bool,int) noexcept;
Bar lens_dock_layout(View<Tile>,View<std::size_t>,WidgetRect*,float,bool,std::size_t,std::size_t,std::size_t,float) noexcept;
std::size_t lens_dock_slot(View<Tile>,View<WidgetRect>,float,std::size_t) noexcept;
std::size_t lens_dock_hit(View<Tile>,View<WidgetRect>,View<std::size_t>,View<float>,float,float,float,bool) noexcept;
float lens_dock_rest(View<WidgetRect>,View<WidgetRect>,View<std::size_t>,float,float,float,bool) noexcept;
float lens_dock_magnification(float,float) noexcept;
float lens_dock_anchor(float,float,int,int) noexcept;
dock::ffi::Plan lens_dock_order(View<OrderItem>,View<std::size_t>,std::size_t,std::size_t,bool) noexcept;
Placement lens_dock_place(View<Tile>,View<std::size_t>,std::size_t,std::size_t,bool) noexcept;
std::size_t lens_dock_target(View<Tile>,View<WidgetRect>,View<std::size_t>,std::size_t,bool,float,float) noexcept;
bool lens_dock_removing(dock::Kind,WidgetRect,float,float,bool) noexcept;
Target lens_dock_destination(dock::Kind,int,bool) noexcept;
bool lens_dock_pinning(View<Tile>,View<WidgetRect>,bool,float,float,float) noexcept;
bool lens_dock_changed(View<Tile>,std::size_t,Placement,bool) noexcept;
Grid lens_launchpad_grid(float,float,bool,int,bool,bool,bool) noexcept;
WidgetRect lens_launchpad_cell(const Grid*,int) noexcept;
Hit lens_launchpad_hit(const Grid*,std::size_t,int,int,float,float,bool) noexcept;
Size lens_launchpad_blur_size(Size) noexcept;
bool lens_launchpad_blur(View<std::uint32_t>,Size,int,std::uint32_t*,std::size_t) noexcept;
void lens_launchpad_clip(std::uint32_t*,std::size_t,Size,float) noexcept;
bool lens_dock_reflect(View<std::uint32_t>,Size,int,dock::Edge,std::uint32_t*) noexcept;
}
}
