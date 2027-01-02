#include "core/weather/weather_service.h"
namespace lume::weather {
using namespace bridge;
Str bridge::ForecastAgent() noexcept { return Text("Lens/1.1.7.26 (Windows desktop weather; https://github.com/Promise0102/Lens)"); }
extern "C" {
void* lens_weather_provider_new();
void lens_weather_provider_free(void*);
bool lens_weather_provider_save(const void*,Sink);
void lens_weather_provider_restore(void*,Millis,Str);
std::size_t lens_weather_provider_size(const void*,bool);
ProviderError lens_weather_fetch(void*,const Service*,Str,const Place*,Output,Millis*);
}
struct WeatherProvider::State {
    HttpTransport transport;
    Clock clock;
    LocalTime local;
    void* handle=lens_weather_provider_new();
    State(HttpTransport t,Clock c,LocalTime l):transport(std::move(t)),clock(std::move(c)),local(std::move(l)){}
    ~State(){lens_weather_provider_free(handle);}
};
WeatherProvider::WeatherProvider(HttpTransport t,Clock c,LocalTime l)
    : state_(std::make_unique<State>(std::move(t),std::move(c),std::move(l))) {}
WeatherProvider::~WeatherProvider()=default;
ProviderResult WeatherProvider::Fetch(std::string_view city,const Location& p,const Cancellation& cancel) {
    Exchange state{state_->transport,state_->clock,cancel};
    const auto io=Ports(state,state_->local);
    const auto place=Borrow(p);
    ProviderResult r;
    r.error=lens_weather_fetch(state_->handle,&io,Text(city),&place,To(r.snapshot),&r.retryAt);
    return r;
}
std::optional<std::string> WeatherProvider::SaveCache() const {
    std::string s;
    if(!lens_weather_provider_save(state_->handle,To(s))) return {};
    return s;
}
void WeatherProvider::RestoreCache(std::string_view s) {
    try { lens_weather_provider_restore(state_->handle,state_->clock(),Text(s)); } catch (...) {}
}
std::size_t WeatherProvider::CachedEntries() const { return lens_weather_provider_size(state_->handle,false); }
std::size_t WeatherProvider::CachedBodyBytes() const { return lens_weather_provider_size(state_->handle,true); }
}
