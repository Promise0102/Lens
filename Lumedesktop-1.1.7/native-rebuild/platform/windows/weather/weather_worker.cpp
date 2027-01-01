#include "platform/windows/weather/weather_reading.h"
#include <new>
namespace lume::platform::windows {
using namespace weather;
using namespace weather::bridge;
namespace {
struct Host {
    void* ctx;
    bool (*open)(void*);
    void (*close)(void*);
    Millis (*clock)(void*);
    void (*notify)(void*);
    bool (*prepare)(void*);
    void (*cancel)(void*);
    void (*load)(void*,Str,Output);
    ProviderError (*fetch)(void*,Str,bool,Output,Millis*,bool*);
};
extern "C" {
void* lens_weather_worker_new(Host,Millis);
void lens_weather_worker_free(void*);
bool lens_weather_worker_start(void*,Str,bool);
void lens_weather_worker_stop(void*);
bool lens_weather_worker_running(const void*);
void lens_weather_worker_latest(const void*,Output,weather_port::Status*);
void lens_weather_worker_refresh(const void*);
}
void Publish(Output out,const std::optional<Snapshot>& snapshot) {
    if (snapshot) {
        const auto view=Borrow(*snapshot);
        out.write(out.context,&view);
    }
}
}
struct WeatherWorker::State {
    WeatherBackendFactory factory;
    std::function<void()> notify;
    Clock clock;
    std::unique_ptr<IWeatherBackend> backend;
    std::unique_ptr<Cancellation> token;
    // Rust joins before the context, backend and callbacks can be released.
    std::unique_ptr<void,void(*)(void*)> worker;
    State(WeatherBackendFactory f,std::function<void()> n,Clock c,Millis interval)
        : factory(std::move(f)),notify(std::move(n)),clock(std::move(c)),
          worker(lens_weather_worker_new(Ports(),interval),lens_weather_worker_free) {}
    Host Ports() {
        return {this,
            [](void* ctx) noexcept {
                auto& s=*static_cast<State*>(ctx);
                try {s.backend=s.factory();return bool(s.backend);} catch (...) {return false;}
            },
            [](void* ctx) noexcept {
                auto& s=*static_cast<State*>(ctx);
                s.token.reset();s.backend.reset();
            },
            [](void* ctx) noexcept -> Millis {
                try {return static_cast<State*>(ctx)->clock();} catch (...) {return -1;}
            },
            [](void* ctx) noexcept {
                auto& s=*static_cast<State*>(ctx);
                try {if(s.notify)s.notify();} catch (...) {}
            },
            [](void* ctx) noexcept {
                auto& s=*static_cast<State*>(ctx);
                s.token.reset(new(std::nothrow) Cancellation);
                return bool(s.token);
            },
            [](void* ctx) noexcept {
                auto& s=*static_cast<State*>(ctx);
                if(s.token)s.token->Cancel();
            },
            [](void* ctx,Str city,Output out) noexcept {
                try {Publish(out,static_cast<State*>(ctx)->backend->Load(city.View()));} catch (...) {}
            },
            [](void* ctx,Str city,bool invalidate,Output out,Millis* retry,bool* failed) noexcept {
                auto& s=*static_cast<State*>(ctx);
                try {
                    if(invalidate)s.backend->InvalidateLocation();
                    const auto value=s.backend->Fetch(city.View(),*s.token);
                    Publish(out,value.result.snapshot);
                    *retry=value.result.retryAt;*failed=value.cacheWriteFailed;
                    return value.result.error;
                } catch (...) {return ProviderError::Unavailable;}
            }};
    }
};
WeatherWorker::WeatherWorker(WeatherBackendFactory factory,std::function<void()> notify,Clock clock,
        std::chrono::milliseconds interval)
    : state_(std::make_unique<State>(std::move(factory),std::move(notify),std::move(clock),interval.count())) {}
WeatherWorker::~WeatherWorker()=default;
bool WeatherWorker::Start(std::string city) {return lens_weather_worker_start(state_->worker.get(),Text(city),true);}
bool WeatherWorker::SetCity(std::string city) {return lens_weather_worker_start(state_->worker.get(),Text(city),false);}
void WeatherWorker::Refresh() {lens_weather_worker_refresh(state_->worker.get());}
void WeatherWorker::Stop() {lens_weather_worker_stop(state_->worker.get());}
bool WeatherWorker::Running() const {return lens_weather_worker_running(state_->worker.get());}
WeatherReading WeatherWorker::Latest() const {
    WeatherReading value;
    weather_port::Status status{};
    lens_weather_worker_latest(state_->worker.get(),To(value.snapshot),&status);
    value.error=status.error;value.loading=status.loading;value.cacheWriteFailed=status.failed;
    return value;
}
}
