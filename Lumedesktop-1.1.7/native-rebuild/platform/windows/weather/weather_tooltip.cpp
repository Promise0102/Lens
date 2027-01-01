#include "platform/windows/weather/weather_tooltip.h"
#include "platform/windows/widget_ui/window_layer_policy.h"
#include "platform/windows/weather/weather_draw.h"

namespace lume::platform::windows {
extern "C" void lens_weather_tips(weather_port::Status,const weather::bridge::Data*,weather::bridge::Local,weather_port::Writer*);
WeatherTipText WeatherTips(const WeatherReading& reading,const weather::LocalTime& local) {
    WeatherTipText tips;
    std::array<weather_port::Writer,9> slots{};
    for(std::size_t i=0;i<tips.size();++i) slots[i]=weather_port::To(&tips[i]);
    const weather_port::Reading value(reading);
    lens_weather_tips(value.status,value.View(),weather::bridge::Port(local),slots.data());
    return tips;
}
extern "C" {
const void* lens_weather_tooltip_new();
void lens_weather_tooltip_free(const void*);
void lens_weather_tooltip_stop(const void*);
bool lens_weather_tooltip_attach(const void*, HWND, void (*)(HWND, HWND));
void lens_weather_tooltip_update(const void*, weather_port::Status, const weather::bridge::Data*);
void lens_weather_tooltip_resize(const void*, float, float, int);
}
WeatherTooltip::WeatherTooltip() : state_(lens_weather_tooltip_new()) {}
WeatherTooltip::~WeatherTooltip() { lens_weather_tooltip_free(state_); }
bool WeatherTooltip::Attach(HWND owner) {
    return lens_weather_tooltip_attach(state_, owner, [](HWND w, HWND parent) noexcept {
        window_layer::Register(w, window_layer::Kind::Popup, parent);
    });
}
void WeatherTooltip::Update(const WeatherReading& reading) {
    const weather_port::Reading value(reading);
    lens_weather_tooltip_update(state_, value.status, value.View());
}
void WeatherTooltip::Resize(float width, float height, int style) {
    lens_weather_tooltip_resize(state_, width, height, style);
}
void WeatherTooltip::Stop() { lens_weather_tooltip_stop(state_); }
}
