#include "platform/windows/weather/weather_http.h"
#include "core/weather/weather_service.h"
#include <array>

namespace lume::platform::windows {
namespace {
using namespace weather;
using namespace weather::bridge;
struct Client {
    Str agent;
    const Cancellation* cancel;
    bool (*cancelled)(const Cancellation*);
    HttpResponse* output;
    bool (*save)(HttpResponse*, const Response*);
    bool loopback;
};
static_assert(sizeof(Client) == 56 && sizeof(Request) == 48 && sizeof(Response) == 72);
extern "C" bool lens_weather_http(const Request*, const Client*);
}
weather::HttpResponse WeatherHttp::Get(const weather::HttpRequest& request, const weather::Cancellation& cancel) const {
    std::array<Header, 16> headers{};
    if (request.headers.size() > headers.size()) return {};
    for (std::size_t i = 0; i < request.headers.size(); ++i) {
        const auto& pair = request.headers[i];
        headers[i] = {Text(pair.first), Text(pair.second)};
    }
    const Request input{Text(request.url), headers.data(), request.headers.size(), request.maxBytes,
        request.timeoutMs, request.direct};
    HttpResponse result;
    const Client client{
        Text("Lens/1.1.7.26 (Windows desktop weather)"), &cancel,
        [](const Cancellation* token) noexcept { return token->Cancelled(); },
        &result, [](HttpResponse* out, const Response* value) noexcept {
            try {
                *out = {value->status, value->body.Copy(), value->retry.Copy(), value->expires.Copy(), value->modified.Copy()};
                return true;
            } catch (...) { return false; }
        }, loopback_};
    if (!lens_weather_http(&input, &client)) return {};
    return result;
}
}
