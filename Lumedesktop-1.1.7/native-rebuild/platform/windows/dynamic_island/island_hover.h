#pragma once

namespace lume::platform::windows {
struct IslandHover;
extern "C" {
float lens_island_highlight(const IslandHover*,int) noexcept;
void lens_island_move_highlight(IslandHover*,int) noexcept;
}
// Fractional feedback only. Hit testing and commands keep the live pointer ID.
struct IslandHover {
    int current=-1,previous=-1;
    float from=0,leaving=0,progress=1;

    float operator()(int id)const{return lens_island_highlight(this,id);}
    void Move(int id){lens_island_move_highlight(this,id);}
};
static_assert(sizeof(IslandHover)==20);
}
