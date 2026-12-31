#pragma once
#include <windows.h>

namespace lume::platform::windows {
// A window owns one short-lived timer. Only the drawing follows these
// fractions. Input, selection and dismissal always use the live target.
struct SurfaceMotion {
    static constexpr UINT_PTR Timer=0x6a43;
    ULONGLONG opened=0,changed=0;
    int target=-1,previous=-1;
    float entry=1,mix=1,from=0,leaving=0;

    float Highlight(int item) const {
        if(item<0)return 0;
        if(item==target)return from+(1-from)*mix;
        return item==previous?leaving*(1-mix):0;
    }
    BYTE Opacity() const {
        // The shared hit surface has alpha 1. Keep it above the rounding
        // threshold even on the first frame of a layered window.
        return static_cast<BYTE>(144+111*entry);
    }
    void Finish(HWND window) {
        if(window)KillTimer(window,Timer);
        entry=mix=1;opened=changed=0;
    }
    bool Arm(HWND window) {
        BOOL enabled=FALSE;
        if(SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION,0,&enabled,0)&&enabled&&
           ((opened||changed)||SetTimer(window,Timer,15,nullptr)))return true;
        Finish(window);return false;
    }
    void Enter(HWND window) {
        Finish(window);
        target=previous=-1;
        if(Arm(window)){entry=0;opened=GetTickCount64();}
    }
    void Move(HWND window,int next) {
        if(target==next)return;
        const float incoming=Highlight(next);
        leaving=Highlight(target);previous=target;target=next;from=incoming;
        if(Arm(window)){changed=GetTickCount64();mix=0;}
    }
    bool Tick(HWND window) {
        const auto now=GetTickCount64();
        const bool repaint=changed!=0;
        const auto advance=[now](ULONGLONG& start,unsigned duration){
            if(!start||now-start>=duration){start=0;return 1.f;}
            const float t=1.f-static_cast<float>(now-start)/duration;
            return 1.f-t*t;
        };
        entry=advance(opened,150);
        mix=advance(changed,100);
        if(!opened&&!changed)KillTimer(window,Timer);
        return repaint;
    }
};
}
