#pragma once
#include "platform/windows/dynamic_island/island_hover.h"
#include "platform/windows/dynamic_island/island_paint.h"

namespace lume::platform::windows::island_tray {
struct State;
struct Point { float x,y; };
struct Grid { std::size_t count,offset; float w,h,slide; bool clipboard; };
struct Item {
    island_paint::Text label;
    const void* icon;
    unsigned kind,width,height;
    int arrival;
};
struct Frame {
    Grid grid;
    double now,arrived;
    void* context;
    Item (*read)(void*,std::size_t) noexcept;
    IslandHover hover;
    float alpha;
    int copied;
    unsigned staged;
    bool english,reduced,over;
};
struct Reorder { std::size_t from,to; };
static_assert(sizeof(Grid)==32&&sizeof(Item)==40&&sizeof(Frame)==104&&offsetof(Frame,alpha)==84);
extern "C" {
std::size_t lens_island_file_columns(float) noexcept;
State* lens_island_tray_new() noexcept;
void lens_island_tray_drop(State*) noexcept;
void lens_island_tray_reset(State*) noexcept;
int lens_island_tray_hit(const State*,float,float) noexcept;
bool lens_island_tray_begin(State*,Grid,int,Point,Point,double) noexcept;
std::size_t lens_island_tray_move(State*,Grid,Point,double,bool) noexcept;
Reorder lens_island_tray_end(State*,Grid,bool) noexcept;
bool lens_island_tray_draw(State*,island_paint::Canvas,const Frame*) noexcept;
}
using Handle=std::unique_ptr<State,decltype(&lens_island_tray_drop)>;
}
