#pragma once
#include <windows.h>

namespace lume::platform::windows {
extern "C" {
void lens_clock_grip(SIZE*,unsigned);
bool lens_clock_reachable(const RECT*,const RECT*,const SIZE*);
void lens_clock_recover(POINT*,const SIZE*,const RECT*,const SIZE*);
}
inline SIZE ClockGrip(SIZE size,unsigned dpi){lens_clock_grip(&size,dpi);return size;}
inline bool ClockHasGrip(RECT bounds,RECT work,SIZE grip){return lens_clock_reachable(&bounds,&work,&grip);}
inline POINT RecoverClockPosition(POINT position,SIZE size,RECT work,SIZE grip){
    lens_clock_recover(&position,&size,&work,&grip);return position;
}
}
