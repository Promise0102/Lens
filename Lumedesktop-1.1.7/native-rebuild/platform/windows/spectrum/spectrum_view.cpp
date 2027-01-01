#include "platform/windows/spectrum/spectrum_view.h"
#include "platform/windows/widget_ui/widget_paint.h"
namespace lume::platform::windows {
namespace {
struct Levels{const float* data;std::size_t n;};
extern "C" void lens_spectrum_draw(const widget_paint::Canvas*,float,float,Levels,spectrum::Style,const spectrum::BarStyle*);
extern "C" void lens_spectrum_grip(spectrum::Style,float,float,const spectrum::BarStyle*,WidgetRect*);
}
WidgetRect SpectrumGrip(spectrum::Style style,float w,float h,const spectrum::BarStyle& bars){
    WidgetRect area{};
    lens_spectrum_grip(style,w,h,&bars,&area);
    return area;
}
void DrawSpectrum(WidgetCanvas& c,float w,float h,const std::vector<float>& v,spectrum::Style s,const spectrum::BarStyle& bar){
    const auto canvas=widget_paint::Port(c);
    lens_spectrum_draw(&canvas,w,h,{v.data(),v.size()},s,&bar);
}
void DrawSpectrumBlocks(WidgetCanvas& c,float w,float h,const std::vector<float>& v,const spectrum::BarStyle& b){
    DrawSpectrum(c,w,h,v,spectrum::Style::Blocks,b);
}
void DrawSpectrumPulse(WidgetCanvas& c,float w,float h,const std::vector<float>& v,const spectrum::BarStyle& b){
    DrawSpectrum(c,w,h,v,spectrum::Style::Pulse,b);
}
void DrawSpectrumWaves(WidgetCanvas& c,float w,float h,const std::vector<float>& v,const spectrum::BarStyle& b){
    DrawSpectrum(c,w,h,v,spectrum::Style::Waves,b);
}
}
