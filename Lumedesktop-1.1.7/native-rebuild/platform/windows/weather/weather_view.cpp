#include "platform/windows/weather/weather_draw.h"
namespace lume::platform::windows {
using namespace weather_port;
using weather::bridge::Data;
using weather::bridge::Str;
using weather::bridge::Text;

extern "C" {
unsigned lens_weather_icon(int,bool);
void lens_weather_draw_icon(const Canvas*,unsigned,const WidgetRect*);
void lens_weather_text(Str,Writer);
void lens_weather_temperature(double,Writer);
void lens_weather_hour(Str,Writer);
void lens_weather_status(Status,const Data*,Writer);
void lens_weather_fit(const Canvas*,Wide,float,Writer);
}
unsigned WeatherIconResource(int code,bool day){return lens_weather_icon(code,day);}
void DrawWeatherIcon(WidgetCanvas& canvas,unsigned id,WidgetRect area) {
    const auto port=Port(canvas);
    lens_weather_draw_icon(&port,id,&area);
}
std::wstring WeatherText(std::string_view text){
    std::wstring out;
    lens_weather_text(Text(text),To(&out));
    return out;
}
std::wstring WeatherTemperature(double value){
    std::wstring out;
    lens_weather_temperature(value,To(&out));
    return out;
}
std::wstring WeatherHourLabel(std::string_view text){
    std::wstring out;
    lens_weather_hour(Text(text),To(&out));
    return out;
}
std::wstring WeatherStatus(const WeatherReading& reading){
    const Reading value(reading);
    std::wstring out;
    lens_weather_status(value.status,value.View(),To(&out));
    return out;
}
std::wstring FitWeatherLabel(WidgetCanvas& canvas,const std::wstring& text,float width){
    const auto port=Port(canvas);
    std::wstring out;
    lens_weather_fit(&port,{text.data(),text.size()},width,To(&out));
    return out;
}
}
