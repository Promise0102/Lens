#include "platform/windows/rounded_window_surface.h"

namespace lume::platform::windows {
extern "C" {
void lens_rounded_window(HWND,float,bool);
void* lens_rounded_begin(int,int,HDC*);
void lens_rounded_present(const void*,HDC,float);
void lens_rounded_end(void*);
}

void ConfigureRoundedWindow(HWND window,float radius,bool fullClient) {
    lens_rounded_window(window,radius,fullClient);
}
RoundedWindowPaint::RoundedWindowPaint(HDC target,int width,int height)
    : target_(target),surface_(lens_rounded_begin(width,height,&memory_)) {}
RoundedWindowPaint::~RoundedWindowPaint() { lens_rounded_end(surface_); }
void RoundedWindowPaint::Present(float radius) {
    lens_rounded_present(surface_,target_,radius);
}
}
