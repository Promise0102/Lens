#include "platform/windows/weather/weather_backend.h"
#include "platform/windows/silent_privacy.h"
#include "platform/windows/weather/weather_http.h"
#include "platform/windows/weather/weather_timezone.h"
#include "core/weather/weather_geo.h"
#include "core/weather/weather_places.h"
#include <locationapi.h>
#include <roapi.h>
#include <winstring.h>
#include <windows.devices.geolocation.h>
#include <windows.h>
#include <wrl/client.h>
#include <cstring>
#include <iterator>
#include <string_view>
#include <vector>
namespace lume::platform::windows {
namespace {
using namespace weather;
template<class T> T LoadProc(HMODULE module, const char* name) {
    const auto address = GetProcAddress(module, name);
    T result = nullptr;
    static_assert(sizeof(result) == sizeof(address), "Windows function pointer ABI");
    std::memcpy(&result, &address, sizeof(result));
    return result;
}
// Preserve the existing COM fallback despite its deprecation in newer Windows SDKs.
#ifdef _MSC_VER
#pragma warning(push)
#pragma warning(disable : 4995)
#endif
std::optional<DeviceFix> LegacyLocation(const Cancellation& cancel) {
    if (cancel.Cancelled()) return {};
    using Initialize = HRESULT(WINAPI*)(LPVOID, DWORD);
    using Uninitialize = void(WINAPI*)();
    using Create = HRESULT(WINAPI*)(REFCLSID, LPUNKNOWN, DWORD, REFIID, LPVOID*);
    const auto ole32 = LoadLibraryW(L"ole32.dll");
    if (!ole32) return {};
    const auto initialize = LoadProc<Initialize>(ole32, "CoInitializeEx");
    const auto uninitialize = LoadProc<Uninitialize>(ole32, "CoUninitialize");
    const auto create = LoadProc<Create>(ole32, "CoCreateInstance");
    if (!initialize || !uninitialize || !create) {
        FreeLibrary(ole32);
        return {};
    }
    const auto initialized = initialize(nullptr, COINIT_MULTITHREADED);
    if (FAILED(initialized) && initialized != RPC_E_CHANGED_MODE) {
        FreeLibrary(ole32);
        return {};
    }
    struct Apartment {
        HRESULT result;
        Uninitialize uninitialize;
        HMODULE module;
        ~Apartment() {
            if (SUCCEEDED(result)) uninitialize();
            FreeLibrary(module);
        }
    } apartment{initialized, uninitialize, ole32};
    const GUID locationClass{
        0xe5b8e079, 0xee6d, 0x4e33, {0xa4, 0x38, 0xc8, 0x7f, 0x2e, 0x95, 0x92, 0x54}};
    const GUID locationInterface{
        0xab2ece69, 0x56d9, 0x4f28, {0xb5, 0x25, 0xde, 0x1b, 0x0e, 0xe4, 0x42, 0x37}};
    const GUID latLongInterface{
        0x7fed806d, 0x0ef8, 0x4f07, {0x80, 0xac, 0x36, 0xa0, 0xbe, 0xae, 0x31, 0x34}};
    Microsoft::WRL::ComPtr<ILocation> location;
    if (FAILED(create(locationClass, nullptr, CLSCTX_INPROC_SERVER, locationInterface,
        reinterpret_cast<void**>(location.GetAddressOf())))) return {};
    if (cancel.Cancelled()) return {};
    LOCATION_REPORT_STATUS status{};
    if (FAILED(location->GetReportStatus(latLongInterface, &status)) || status != REPORT_RUNNING || cancel.Cancelled()) return {};
    ILocationReport* base = nullptr;
    if (FAILED(location->GetReport(latLongInterface, &base)) || !base) return {};
    Microsoft::WRL::ComPtr<ILocationReport> report;
    report.Attach(base);
    if (cancel.Cancelled()) return {};
    Microsoft::WRL::ComPtr<ILatLongReport> latLong;
    if (FAILED(report->QueryInterface(latLongInterface, reinterpret_cast<void**>(latLong.GetAddressOf()))))
        return {};
    double latitude = 0, longitude = 0;
    if (FAILED(latLong->GetLatitude(&latitude)) || FAILED(latLong->GetLongitude(&longitude)))
        return {};
    // This deprecated API cannot identify an IP/default source. It must not
    // become a high-confidence device anchor.
    return DeviceFix{Location{latitude, longitude, {}, {}}};
}
#ifdef _MSC_VER
#pragma warning(pop)
#endif
// Windows.Devices.Geolocation may use GPS, Wi-Fi, IP or a configured default.
// Preserve its source, accuracy and sample age for the resolver. Requires "let
// desktop apps access your location". combase is loaded on demand, as ole32
// is above. Waits at most about 12 seconds on the weather worker.
std::optional<DeviceFix> GeolocatorLocation(const Cancellation& cancel) {
    if (cancel.Cancelled()) return {};
    namespace geo = ABI::Windows::Devices::Geolocation;
    namespace foundation = ABI::Windows::Foundation;
    using Initialize = HRESULT(WINAPI*)(RO_INIT_TYPE);
    using Uninitialize = void(WINAPI*)();
    using Activate = HRESULT(WINAPI*)(HSTRING, IInspectable**);
    using CreateReference = HRESULT(WINAPI*)(PCWSTR, UINT32, HSTRING_HEADER*, HSTRING*);
    const auto combase = LoadLibraryW(L"combase.dll");
    if (!combase) return {};
    struct Module { HMODULE value; ~Module() { FreeLibrary(value); } } module{combase};
    const auto initialize = LoadProc<Initialize>(combase, "RoInitialize");
    const auto uninitialize = LoadProc<Uninitialize>(combase, "RoUninitialize");
    const auto activate = LoadProc<Activate>(combase, "RoActivateInstance");
    const auto reference = LoadProc<CreateReference>(combase, "WindowsCreateStringReference");
    if (!initialize || !uninitialize || !activate || !reference) return {};
    const auto initialized = initialize(RO_INIT_MULTITHREADED);
    if (FAILED(initialized) && initialized != RPC_E_CHANGED_MODE) return {};
    struct Apartment {
        HRESULT result;
        Uninitialize uninitialize;
        ~Apartment() { if (SUCCEEDED(result)) uninitialize(); }
    } apartment{initialized, uninitialize};
    constexpr wchar_t className[] = L"Windows.Devices.Geolocation.Geolocator";
    HSTRING_HEADER header{};
    HSTRING name = nullptr;
    if (FAILED(reference(className, static_cast<UINT32>(std::size(className) - 1), &header, &name))) return {};
    Microsoft::WRL::ComPtr<IInspectable> instance;
    if (FAILED(activate(name, instance.GetAddressOf()))) return {};
    Microsoft::WRL::ComPtr<geo::IGeolocator> geolocator;
    if (FAILED(instance.As(&geolocator))) return {};
    geo::PositionStatus status{};
    if (SUCCEEDED(geolocator->get_LocationStatus(&status)) &&
        (status == geo::PositionStatus_Disabled || status == geo::PositionStatus_NotAvailable)) return {};
    foundation::TimeSpan maximumAge{}, timeout{};
    maximumAge.Duration = 15LL * 60 * 10000000;  // 100 ns units
    timeout.Duration = 10LL * 10000000;
    Microsoft::WRL::ComPtr<foundation::IAsyncOperation<geo::Geoposition*>> operation;
    if (FAILED(geolocator->GetGeopositionAsyncWithAgeAndTimeout(maximumAge, timeout, operation.GetAddressOf())))
        return {};
    Microsoft::WRL::ComPtr<foundation::IAsyncInfo> info;
    if (FAILED(operation.As(&info))) return {};
    auto state = foundation::AsyncStatus::Started;
    for (const auto deadline = GetTickCount64() + 12000; GetTickCount64() < deadline;) {
        if (cancel.Cancelled()) { info->Cancel(); return {}; }
        if (FAILED(info->get_Status(&state)) || state != foundation::AsyncStatus::Started) break;
        Sleep(50);
    }
    if (cancel.Cancelled() || state != foundation::AsyncStatus::Completed) { info->Cancel(); return {}; }
    Microsoft::WRL::ComPtr<geo::IGeoposition> position;
    Microsoft::WRL::ComPtr<geo::IGeocoordinate> coordinate;
    Microsoft::WRL::ComPtr<geo::IGeocoordinateWithPoint> withPoint;
    Microsoft::WRL::ComPtr<geo::IGeopoint> point;
    if (FAILED(operation->GetResults(position.GetAddressOf())) || !position ||
        FAILED(position->get_Coordinate(coordinate.GetAddressOf())) || !coordinate ||
        FAILED(coordinate.As(&withPoint)) || FAILED(withPoint->get_Point(point.GetAddressOf())) || !point)
        return {};
    geo::BasicGeoposition basic{};
    if (FAILED(point->get_Position(&basic))) return {};
    DeviceFix fix; fix.location = {basic.Latitude, basic.Longitude, {}, {}};
    foundation::DateTime timestamp{};
    if (FAILED(coordinate->get_Accuracy(&fix.accuracyMeters)) || FAILED(coordinate->get_Timestamp(&timestamp))) return {};
    fix.sampledAt = timestamp.UniversalTime / 10000 - 11644473600000LL;
    Microsoft::WRL::ComPtr<geo::IGeocoordinateWithPositionData> data;
    geo::PositionSource source = geo::PositionSource_Unknown;
    if (SUCCEEDED(coordinate.As(&data)) && SUCCEEDED(data->get_PositionSource(&source))) {
        switch (source) {
        case geo::PositionSource_Satellite: fix.source = DeviceLocationSource::Satellite; break;
        case geo::PositionSource_WiFi: fix.source = DeviceLocationSource::Wifi; break;
        case geo::PositionSource_Cellular: fix.source = DeviceLocationSource::Cellular; break;
        case geo::PositionSource_IPAddress: fix.source = DeviceLocationSource::Ip; break;
        case geo::PositionSource_Default: fix.source = DeviceLocationSource::Default; break;
        default: break;
        }
    }
    return fix;
}
std::optional<DeviceFix> SystemLocation(const Cancellation& cancel) {
    if (cancel.Cancelled() || !HasExistingCapabilityAccess(L"location")) return {};
    if (auto location = GeolocatorLocation(cancel)) return location;
    if (cancel.Cancelled()) return {};
    return LegacyLocation(cancel);
}
using namespace weather::bridge;
static_assert(sizeof(WeatherCacheKind) == 4 && SnapshotMaxBytes == 128 * 1024 && ProviderMaxBytes == 512 * 1024);
extern "C" {
Millis lens_weather_wall_millis();
void lens_weather_country_codes(Sink);
bool lens_weather_local_system(Millis, Sink);
bool lens_weather_disk_read(const wchar_t*, std::size_t, WeatherCacheKind, std::size_t, Sink);
bool lens_weather_disk_write(const wchar_t*, std::size_t, WeatherCacheKind, Str);
void* lens_weather_cache_new();
void lens_weather_cache_free(void*);
bool lens_weather_cache_read(const void*, WeatherCacheKind, void*,
    bool (*)(void*, WeatherCacheKind, std::size_t, Sink), Sink);
bool lens_weather_cache_write(const void*, WeatherCacheKind, void*,
    bool (*)(void*, WeatherCacheKind, Str), Str);
}
std::vector<std::string> SystemCountries() {
    std::vector<std::string> countries;
    lens_weather_country_codes({&countries, [](void* ctx, Str code) noexcept {
        try { static_cast<std::vector<std::string>*>(ctx)->push_back(code.Copy()); return true; }
        catch (...) { return false; }
    }});
    return countries;
}
std::optional<std::string> SystemLocalTime(Millis utc) {
    std::string text;
    if (!lens_weather_local_system(utc, To(text))) return {};
    return text;
}
struct Cache {
    void* context;
    bool (*read)(void*,WeatherCacheKind,Sink);
    bool (*write)(void*,WeatherCacheKind,Str);
    bool writable;
};
extern "C" {
void* lens_weather_backend_new(const Cache*,Millis);
void lens_weather_backend_free(void*);
void lens_weather_backend_invalidate(void*);
void lens_weather_backend_load(const void*,const Cache*,Str,Millis,Output);
ProviderError lens_weather_backend_fetch(void*,const Service*,const Geo*,const Cache*,Str,Output,Millis*,bool*);
}
class NativeBackend final : public IWeatherBackend {
public:
    explicit NativeBackend(WeatherBackendOptions options)
        : cache_(std::move(options.cache)),
          clock_(options.clock ? std::move(options.clock) : Clock{WeatherNow}),
          local_(options.local ? std::move(options.local) : LocalTime{[this](Millis time, std::string_view zone) {
              if (!timezone_) timezone_ = std::make_unique<WeatherTimezone>();
              return timezone_->Local(time, zone);
          }}),
          transport_(options.transport ? std::move(options.transport) :
              HttpTransport{[this](const auto& request, const auto& cancel) { return http_.Get(request, cancel); }}),
          device_(options.systemLocation ? DeviceLocation{[](Millis, const Cancellation& cancel) { return SystemLocation(cancel); }} : DeviceLocation{}),
          environment_(options.environment ? *options.environment : LocationEnvironment{SystemCountries(), SystemLocalTime, [this] {
              if (!timezone_) timezone_ = std::make_unique<WeatherTimezone>();
              return timezone_->SystemZone();
          }}),
          store_{[this] { return Read(WeatherCacheKind::Location); },
                 [this](std::string_view text) { return Write(WeatherCacheKind::Location, text); }},
          disk_{this,
              [](void* ctx,WeatherCacheKind kind,Sink out) noexcept {
                  const auto s=static_cast<NativeBackend*>(ctx)->Read(kind);
                  return s && out.Send(*s);
              },
              [](void* ctx,WeatherCacheKind kind,Str text) noexcept {
                  return static_cast<NativeBackend*>(ctx)->Write(kind,text.View());
              },static_cast<bool>(cache_.write)},
          handle_(lens_weather_backend_new(&disk_,clock_()),lens_weather_backend_free) {}
    std::optional<Snapshot> Load(std::string_view city) override {
        std::optional<Snapshot> result;
        lens_weather_backend_load(handle_.get(),&disk_,Text(city),clock_(),To(result));
        return result;
    }
    WeatherFetch Fetch(std::string_view city,const Cancellation& cancel) override {
        Exchange state{transport_,clock_,cancel};
        const auto io=Ports(state,local_);
        GeoContext context{cancel,device_,normalize_,environment_,store_};
        const auto geo=GeoPorts(context);
        WeatherFetch fetch;
        fetch.result.error=lens_weather_backend_fetch(handle_.get(),&io,&geo,&disk_,Text(city),
            To(fetch.result.snapshot),&fetch.result.retryAt,&fetch.cacheWriteFailed);
        return fetch;
    }
    void InvalidateLocation() override { lens_weather_backend_invalidate(handle_.get()); }
private:
    std::optional<std::string> Read(WeatherCacheKind kind) noexcept {
        std::string text;
        if (!lens_weather_cache_read(signatures_.get(), kind, &cache_,
            [](void* ctx, WeatherCacheKind k, std::size_t bound, Sink out) noexcept {
                try {
                    const auto& read = static_cast<WeatherCachePort*>(ctx)->read;
                    if (!read) return false;
                    const auto result = read(k, bound);
                    return result && out.Send(*result);
                } catch (...) { return false; }
            }, To(text))) return {};
        return text;
    }
    bool Write(WeatherCacheKind kind, std::string_view text) noexcept {
        return lens_weather_cache_write(signatures_.get(), kind, &cache_,
            [](void* ctx, WeatherCacheKind k, Str data) noexcept {
                try {
                    const auto& write = static_cast<WeatherCachePort*>(ctx)->write;
                    return write && write(k, data.View());
                } catch (...) { return false; }
            }, Text(text));
    }
    WeatherCachePort cache_;
    Clock clock_;
    std::unique_ptr<WeatherTimezone> timezone_;
    WeatherHttp http_;
    LocalTime local_;
    HttpTransport transport_;
    DeviceLocation device_;
    PlaceNormalizer normalize_{SimplifyWeatherPlaceName};
    LocationEnvironment environment_;
    LocationStore store_;
    std::unique_ptr<void, void(*)(void*)> signatures_{lens_weather_cache_new(), lens_weather_cache_free};
    Cache disk_;
    std::unique_ptr<void,void(*)(void*)> handle_;
};
}
WeatherCachePort LocalWeatherCache(std::filesystem::path directory) {
    return {
        [directory](WeatherCacheKind kind, std::size_t bound) -> std::optional<std::string> {
            std::string text;
            if (!lens_weather_disk_read(directory.c_str(), directory.native().size(), kind, bound, To(text))) return {};
            return text;
        },
        [directory](WeatherCacheKind kind, std::string_view text) {
            return lens_weather_disk_write(directory.c_str(), directory.native().size(), kind, Text(text));
        }
    };
}
weather::Millis WeatherNow() { return lens_weather_wall_millis(); }
std::unique_ptr<IWeatherBackend> CreateWeatherBackend(WeatherBackendOptions options) {
    return std::make_unique<NativeBackend>(std::move(options));
}
}
