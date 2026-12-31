#pragma once

namespace lume::platform::windows {
// Fractional feedback only. Hit testing and commands keep the live pointer ID.
struct IslandHover {
    int current=-1,previous=-1;
    float from=0,leaving=0,progress=1;

    float operator()(int id)const{
        if(id<0)return 0;
        if(id==current)return from+(1-from)*progress;
        return id==previous?leaving*(1-progress):0;
    }
    void Move(int id){
        const auto entering=(*this)(id);
        leaving=(*this)(current);
        previous=current;
        current=id;
        from=entering;
        progress=0;
    }
};
}
