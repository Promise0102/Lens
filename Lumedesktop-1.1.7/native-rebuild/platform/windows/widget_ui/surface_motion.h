#pragma once
#include <windows.h>

namespace lume::platform::windows {
// A window owns one short-lived timer. Only the drawing follows these
// fractions. Input, selection and dismissal always use the live target.
struct SurfaceMotion;
extern "C" {
float lens_surface_highlight(const SurfaceMotion*,int) noexcept;
BYTE lens_surface_opacity(const SurfaceMotion*) noexcept;
void lens_surface_finish(SurfaceMotion*) noexcept;
void lens_surface_start(SurfaceMotion*,int,bool,bool,ULONGLONG) noexcept;
bool lens_surface_tick(SurfaceMotion*,ULONGLONG) noexcept;
}
struct SurfaceMotion {
    static constexpr UINT_PTR Timer=0x6a43;
    ULONGLONG opened=0,changed=0;
    int target=-1,previous=-1;
    float entry=1,mix=1,from=0,leaving=0;

    float Highlight(int item) const { return lens_surface_highlight(this,item); }
    BYTE Opacity() const { return lens_surface_opacity(this); }
    void Finish(HWND window) {
        if(window)KillTimer(window,Timer);
        lens_surface_finish(this);
    }
    bool Arm(HWND window) {
        BOOL enabled=FALSE;
        if(SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION,0,&enabled,0)&&enabled&&
           ((opened||changed)||SetTimer(window,Timer,15,nullptr)))return true;
        if(window)KillTimer(window,Timer);
        return false;
    }
    void Enter(HWND window) {
        Finish(window);
        const bool armed=Arm(window);
        lens_surface_start(this,-1,true,armed,armed?GetTickCount64():0);
    }
    void Move(HWND window,int next) {
        if(target==next)return;
        const bool armed=Arm(window);
        lens_surface_start(this,next,false,armed,armed?GetTickCount64():0);
    }
    bool Tick(HWND window) {
        const bool repaint=lens_surface_tick(this,GetTickCount64());
        if(!opened&&!changed)KillTimer(window,Timer);
        return repaint;
    }
};
}
