#pragma once
#include "core/weather/weather_bridge.h"
#include "core/weather/weather_provider.h"

namespace lume::weather::bridge {
struct Header { Str key,value; };
struct Request {
    Str url;
    const Header* headers;
    std::size_t count, maxBytes;
    unsigned timeout;
    bool direct;
};
struct Response { int status; Str body,retry,expires,modified; };

// Reply spans remain valid until the next transport call on this worker.
struct Exchange {
    const HttpTransport& transport;
    const Clock& clock;
    const Cancellation& cancellation;
    HttpResponse reply{};
};
// Versioned identifiers stay with the release script's source files.
Str ForecastAgent() noexcept;
Str LocationAgent() noexcept;
struct Service {
    Exchange* state;
    Millis (*clock)(Exchange*);
    bool (*cancelled)(Exchange*);
    bool (*request)(Exchange*,const Request*,Response*);
    Local local;
    Str forecastAgent,locationAgent;
};
inline Service Ports(Exchange& state,const LocalTime& local) {
    return {&state,
        [](Exchange* e) noexcept -> Millis { try { return e->clock(); } catch (...) { return -1; } },
        [](Exchange* e) noexcept { return e->cancellation.Cancelled(); },
        [](Exchange* e,const Request* input,Response* out) noexcept {
            try {
                HttpRequest request;
                request.url=input->url.View(); request.timeoutMs=input->timeout;
                request.maxBytes=input->maxBytes; request.direct=input->direct;
                for (std::size_t i=0;i<input->count;++i) {
                    const auto& h=input->headers[i];
                    request.headers.emplace_back(h.key.Copy(),h.value.Copy());
                }
                auto& r=e->reply;
                r=e->transport(request,e->cancellation);
                *out={r.status,Text(r.body),Text(r.retryAfter),Text(r.expires),Text(r.lastModified)};
                return true;
            } catch (...) { return false; }
        }, Port(local),ForecastAgent(),LocationAgent()};
}
}
