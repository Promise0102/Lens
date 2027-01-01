#pragma once
#include "core/weather/weather_bridge.h"
#include "platform/windows/weather/weather_worker.h"

namespace lume::platform::windows::weather_port {
struct Status { weather::ProviderError error; bool loading,failed; };
inline Status Flags(const WeatherReading& r) {return {r.error,r.loading,r.cacheWriteFailed};}
struct Reading {
    explicit Reading(const WeatherReading& r) : status(Flags(r)) {
        if(r.snapshot) data=weather::bridge::Borrow(*r.snapshot);
    }
    const weather::bridge::Data* View() const {return data?&*data:nullptr;}
    Status status;
    std::optional<weather::bridge::Data> data;
};
}
