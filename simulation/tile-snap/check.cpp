#include "core/widget/snap_geometry.h"
#include <array>
#include <cstdlib>
#include <iostream>
#include <random>
namespace {
using namespace lume::widget;
struct Tile {float x,y,width,height;};
const Tile area{0,0,1920,1080};
int checked=0;
void Check(bool ok,const char* msg){
    ++checked;
    if(!ok){std::cerr<<"FAIL: "<<msg<<"\n";std::exit(1);}
}
float R(Tile a){return a.x+a.width;}
float B(Tile a){return a.y+a.height;}
void Cases(){
    SnapState state{};
    const Tile ai{0,0,308,328},daily{316,0,240,328},games{0,336,249,285},work{257,336,300,286},performance{0,630,184,190};
    const auto resized=ResolveWidgetResize(work,10,{ai,daily,games,performance},area,state,8,120,216,1200,720,true);
    Check(R(resized)==R(daily)&&resized.x==work.x&&resized.y==work.y,"one-pixel right edge mismatch");
    Check(resized.x-R(games)==8&&resized.y-B(daily)==8,"both eight-DIP gutters");
    Check(B(resized)==B(games),"nearest bottom alignment");
    state={};
    const auto live=ResolveWidgetMove(Tile{331,18,240,328},{ai},area,state,8,false);
    Check(live.x==331&&live.y==18,"free outside live radius");
    const auto drop=ResolveWidgetMove(live,{ai},area,state,8,true);
    Check(drop.x==316&&drop.y==0&&drop.width==240&&drop.height==328,"settle both axes on drop");
    const auto far=ResolveWidgetMove(Tile{615,770,270,180},{ai},area,state,8,true);
    Check(far.x==615&&far.y==770,"no distant jumps");
    const Tile right{500,100,200,200};
    state={};
    auto move=ResolveWidgetMove(Tile{193,100,300,200},{right},area,state);
    Check(move.x==192&&state.horizontal.active,"live horizontal gutter");
    move=ResolveWidgetMove(Tile{203,100,300,200},{right},area,state);
    Check(move.x==192,"hysteresis holds inside twelve DIP");
    move=ResolveWidgetMove(Tile{205,100,300,200},{right},area,state);
    Check(move.x==205,"hysteresis releases beyond twelve DIP");
    move=ResolveWidgetMove(Tile{193,311,300,200},{right},area,state);
    Check(move.x==193,"stale guides disappear across rows");
    const auto closer=ResolveWidgetResize(Tile{250,336,290,267},2,{{222,0,334,328},{350,611,192,99}},area,state,8,120,216,1200,720,true);
    Check(R(closer)==542,"closest outer edge wins across rows");
    auto grow=ResolveWidgetResize(Tile{180,295,300,200},2,{right},area,state,8,120,100,600,500,true);
    Check(R(grow)==492&&grow.x==180&&grow.y==295&&grow.height==200,"actual resize and fixed opposite edge");
    auto shrink=ResolveWidgetResize(Tile{180,295,318,200},2,{right},area,state,8,120,100,600,500,true);
    Check(R(shrink)==492&&shrink.x==180,"shrink");
    auto minimum=ResolveWidgetResize(Tile{180,295,318,200},2,{right},area,state,8,317,100,600,500,true);
    Check(minimum.width==318&&!state.horizontal.active,"no subminimum snap");
    auto maximum=ResolveWidgetResize(Tile{180,295,300,200},2,{right},area,state,8,120,100,301,500,true);
    Check(maximum.width==300,"no overmaximum snap");
    auto lt=ResolveWidgetResize(Tile{722,322,165,158},5,{right},area,state,8,120,90,500,500,true);
    Check(lt.x==708&&lt.y==308&&R(lt)==887&&B(lt)==480,"leading corner preserves opposite corner");
    auto neg=ResolveWidgetMove(Tile{-1795,-835,220,160},{{-1800,-1000,224,156}},{-1920,-1080,1920,1080},state,8,true);
    Check(R(neg)==-1576&&neg.y==-836,"negative monitor position, nearer right edge");
    for(auto dpi:{96u,120u,144u,168u,192u}){
        const auto spacing=SnapSpacing(dpi);
        auto tile=ResolveWidgetMove(Tile{700+spacing*3,100,210,230},{right},area,state,spacing,true);
        Check(tile.x==700+spacing&&tile.y==100,"DPI-scaled spacing and drop tolerance");
    }
    auto edge=ResolveWidgetResize(Tile{17,80,320,200},1,{},area,state,8,120,100,600,500,true);
    Check(edge.x==0&&R(edge)==337,"resize to work area without overshoot");
    auto collision=ResolveWidgetMove(Tile{481,308,180,100},{right,{669,308,200,120}},area,state,8,true);
    Check(R(collision)<=661,"avoid crowding a third tile");
    auto blocked=ResolveWidgetMove(Tile{120,240,220,160},{{125,243,200,146}},area,state,8,true);
    Check(blocked.x==120&&blocked.y==240,"never attract overlapping twins");
    auto isolated=ResolveWidgetMove(Tile{57,211,220,110},{{-220,211,218,110}},area,state,8,true);
    Check(!state.horizontal.active&&!state.vertical.active&&isolated.x==57,"no guides from a different monitor");
}
void Stress(){
    std::mt19937 rng(1079);
    std::uniform_int_distribution<int> x(0,1510),y(0,715),n(120,350);
    auto make=[&](){return Tile{float(x(rng)),float(y(rng)),float(n(rng)),float(n(rng))};};
    for(int it=0;it<3500;++it){
        std::vector<Tile> others;
        for(unsigned k=0;k<16;++k)others.push_back(make());
        const Tile src=make();SnapState state{};
        for(auto sides:{0u,1u,2u,4u,8u,5u,6u,9u,10u}){
            const Tile out=sides?ResolveWidgetResize(src,sides,others,area,state,8,120,120,350,350,true):
                ResolveWidgetMove(src,others,area,state,8,true);
            Check(out.x>=area.x&&out.y>=area.y&&R(out)<=R(area)&&B(out)<=B(area),"work-area bounds");
            Check(out.width>=120&&out.width<=350&&out.height>=120&&out.height<=350,"size bounds");
            Check(std::abs(out.x-src.x)<=24&&std::abs(out.y-src.y)<=24&&std::abs(R(out)-R(src))<=24&&std::abs(B(out)-B(src))<=24,"bounded adjustment");
            if(!sides)Check(src.width==out.width&&src.height==out.height,"move preserves size");
            else Check(((sides&1)||src.x==out.x)&&((sides&2)||R(src)==R(out))&&
                       ((sides&4)||src.y==out.y)&&((sides&8)||B(src)==B(out)),"resize modifies only selected edges");
            for(auto t:others)Check(snap_detail::Separation(out,t)>=std::min(8.f,snap_detail::Separation(src,t)),"no new or deeper overlap");
        }
    }
}
}
int main(){Cases();Stress();std::cout<<"PASS: "<<checked<<" snap checks (move, all resize handles, actual shelf layout, DPI, negatives, limits, hysteresis, collision).\n";}
