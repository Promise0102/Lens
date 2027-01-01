#include "core/weather/weather_geo.h"
namespace lume::weather {
using namespace bridge;
Str bridge::LocationAgent() noexcept { return Text("Lens/1.1.7.24 (desktop weather)"); }
extern "C" {
bool lens_weather_reliable(const Fix*,Millis);
void* lens_weather_resolver_new();
void lens_weather_resolver_free(void*);
void lens_weather_invalidate(void*);
ProviderError lens_weather_resolve(void*,const Service*,const Geo*,Str,void*,PlaceSink,bool*);
}
bool ReliableDeviceFix(const DeviceFix& value,Millis now) {
    const auto sample=Borrow(value);
    return lens_weather_reliable(&sample,now);
}
WeatherLocation::WeatherLocation(HttpTransport t,Clock c,LocalTime l,PlaceNormalizer n,DeviceLocation d,
                                 LocationEnvironment e,LocationStore s)
    : transport_(std::move(t)),clock_(std::move(c)),local_(std::move(l)),normalize_(std::move(n)),
      device_(std::move(d)),environment_(std::move(e)),store_(std::move(s)),
      handle_(lens_weather_resolver_new(),lens_weather_resolver_free) {}
void WeatherLocation::Invalidate() { lens_weather_invalidate(handle_.get()); }
LocationResult WeatherLocation::Resolve(std::string_view city,const Cancellation& cancel) {
    Exchange state{transport_,clock_,cancel};
    const auto io=Ports(state,local_);
    GeoContext context{cancel,device_,normalize_,environment_,store_};
    const auto geo=GeoPorts(context);
    LocationResult result;
    result.error=lens_weather_resolve(handle_.get(),&io,&geo,Text(city),&result.location,CopyPlace,&result.approximate);
    return result;
}
}
