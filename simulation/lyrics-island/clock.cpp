// Synthetic values only. No windows, process discovery, account, audio, disk or network calls.
#include "apps/shell/caption_clock.h"
#include <cassert>
#include <iostream>
#include <limits>
using namespace lume;
using namespace lume::dynamic_island;
int main(){
    auto rows=std::make_shared<const std::vector<LyricCue>>(std::vector<LyricCue>{
        {0,1,L"重复"},{1,4,L"示例二"},{4,6,L"重复"},{6,9,L"示例四"}});
    auto mock=[](){
        Media item;item.session=8;item.id="mock-a";item.app="LumaDesk:caption";
        item.available=true;item.playing=true;item.title=L"测试甲";item.artist=L"样本";
        item.duration=10;return item;
    };
    shell::CaptionClock clock;
    auto media=mock();clock.Apply(media,rows,L"",1000);
    assert(!media.positionKnown&&!media.lyrics&&media.untimedPreview==rows);
    clock.Apply(media,rows,L"重复",1100);
    assert(!media.positionKnown&&media.liveLyric==L"重复"&&media.untimedPreview==rows);
    clock.Apply(media,rows,L"示例二",1200);
    assert(media.positionKnown&&media.estimatedPosition&&media.position==1&&media.lyrics==rows);
    clock.Apply(media,rows,L"示例二",1700);
    assert(media.position==1.5&&media.estimatedPosition);
    media.playing=false;clock.Apply(media,rows,L"示例二",2000);
    const auto frozen=media.position;
    clock.Apply(media,rows,L"示例二",80000);assert(media.position==frozen);
    media.playing=true;clock.Apply(media,rows,L"示例二",81000);
    assert(media.position==frozen);
    clock.Apply(media,rows,L"",81500);assert(media.estimatedPosition&&media.position==2);
    clock.Apply(media,rows,L"",83200);assert(!media.positionKnown&&!media.lyrics&&media.untimedPreview==rows);
    media=mock();media.positionKnown=true;media.position=5.2;
    clock.Apply(media,rows,L"示例二",84000);
    assert(media.position==5.2&&!media.estimatedPosition&&media.positionKnown&&media.liveLyric.empty());
    media=mock();clock.Apply(media,rows,L"",84500);assert(media.position==5.7&&media.estimatedPosition);
    media=mock();media.positionKnown=true;media.position=.5;
    clock.Apply(media,rows,L"",85100);assert(!media.estimatedPosition&&media.position==.5);
    media=mock();media.id="mock-b";clock.Apply(media,rows,L"",85300);
    assert(!media.positionKnown&&!media.lyrics);
    clock.Apply(media,{},L"原样可见",85400);assert(media.liveLyric==L"原样可见"&&!media.positionKnown);
    clock.Apply(media,rows,L"原样可见",85500);assert(media.liveLyric==L"原样可见"&&media.untimedPreview==rows);
    clock.Apply(media,rows,L"示例四",85700);assert(media.position==6&&media.estimatedPosition);
    clock.Apply(media,rows,L"示例四",86700);clock.Apply(media,rows,L"示例四",87700);
    clock.Apply(media,rows,L"示例四",88700);assert(!media.positionKnown&&media.liveLyric==L"示例四");
    clock.Apply(media,rows,L"示例四",88900);assert(!media.positionKnown);
    media=mock();media.positionKnown=true;media.position=std::numeric_limits<double>::quiet_NaN();
    clock.Apply(media,rows,L"",89000);assert(!media.positionKnown&&!media.lyrics);
    media.positionKnown=true;media.position=1.;clock.Apply(media,rows,L"",89500);
    clock.Clear();media.positionKnown=false;
    clock.Apply(media,rows,L"",89600);assert(!media.positionKnown&&media.untimedPreview==rows);
    std::cout<<"PASS: local caption timing, unique alignment, chorus ambiguity, limited continuation, pause/resume, seeks, stale correction and track switch.\n";
}
