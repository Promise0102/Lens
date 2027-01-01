#include "platform/windows/weather/weather_draw.h"
namespace lume::platform::windows {
using namespace weather_port;
extern "C" {
bool lens_weather_style_valid(int);
void lens_weather_draw(const Canvas*,float,float,Status,const weather::bridge::Data*,weather::bridge::Str,int);
void lens_weather_tip_rects(float,float,int,WidgetRect*);
}
bool WeatherStyleValid(int style){return lens_weather_style_valid(style);}
void DrawWeatherStyle(WidgetCanvas& canvas,float w,float h,const WeatherReading& reading,std::string_view city,int style) {
    const auto port=Port(canvas);
    const Reading value(reading);
    lens_weather_draw(&port,w,h,value.status,value.View(),weather::bridge::Text(city),style);
}
void DrawWeather(WidgetCanvas& canvas,float w,float h,const WeatherReading& reading,std::string_view city,int style) {
    DrawWeatherStyle(canvas,w,h,reading,city,style);
}
std::array<WidgetRect,9> WeatherTipRects(float w,float h,int style) {
    std::array<WidgetRect,9> rects{};
    lens_weather_tip_rects(w,h,style,rects.data());
    return rects;
}
}
