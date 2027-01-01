#include "platform/windows/clock/clock_renderer.h"
#include "platform/windows/widget_ui/widget_corner.h"

namespace lume::platform::windows {
namespace {
using Publish = bool (*)(ClockBitmap*,unsigned,unsigned,bool,float,const std::uint32_t*) noexcept;
extern "C" {
void* lens_clock_renderer_new() noexcept;
void lens_clock_renderer_free(void*) noexcept;
bool lens_clock_render(void*,clock::Style,const clock::Appearance*,const SYSTEMTIME*,unsigned,
                       bool,float,ClockBitmap*,Publish) noexcept;
}
bool Copy(ClockBitmap* out,unsigned width,unsigned height,bool panel,float radius,
          const std::uint32_t* pixels) noexcept {
    try {
        out->pixels.assign(pixels,pixels+static_cast<std::size_t>(width)*height);
        out->originX=out->originY=0;
        out->width=width;
        out->height=height;
        out->panel=panel;
        out->cornerRadius=radius;
        return true;
    } catch (...) {return false;}
}
}
struct ClockRenderer::State {
    void* renderer=lens_clock_renderer_new();
    ~State(){lens_clock_renderer_free(renderer);}
};
ClockRenderer::ClockRenderer() = default;
ClockRenderer::~ClockRenderer() = default;
bool ClockRenderer::Initialize() {
    if(state_)return true;
    auto candidate=std::make_unique<State>();
    if(!candidate->renderer)return false;
    state_=std::move(candidate);
    return true;
}
bool ClockRenderer::Render(clock::Style style,const clock::Appearance& appearance,
                           const SYSTEMTIME& time,unsigned dpi,ClockBitmap& bitmap,bool interactive) {
    return Initialize() && lens_clock_render(state_->renderer,style,&appearance,&time,dpi,interactive,
        widget_corner::Resolve(glassScope_,-1),&bitmap,Copy);
}
} // namespace lume::platform::windows
