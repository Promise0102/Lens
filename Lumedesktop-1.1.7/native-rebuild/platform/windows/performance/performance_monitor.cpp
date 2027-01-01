#include "platform/windows/performance/performance_monitor.h"
#include "platform/windows/performance/performance_sampler.h"
#include "core/performance/performance_wire.h"
#include <utility>

namespace lume::platform::windows {
namespace {
using namespace performance;
struct Timed { wire::Sample sample; std::uint64_t millis; };
struct EngineView { const wchar_t* name; std::size_t len; double usage; };
struct View {
    std::uint64_t millis,idle,total,memory,available;
    const NetworkCounters* network;
    std::size_t count;
    const EngineView* engines;
    std::size_t len;
    unsigned processors;
    bool online,gpu;
};
static_assert(sizeof(Timed)==64 && sizeof(View)==80 && sizeof(NetworkCounters)==24 && sizeof(EngineView)==24);
using Notify=std::function<void()>;
extern "C" {
void* lens_sampler_new();
void lens_sampler_drop(void*);
void lens_sampler_read(void*,RawSample*,void (*)(RawSample*,const View*));
void* lens_monitor_new(Notify*,void (*)(Notify*));
void lens_monitor_drop(void*);
bool lens_monitor_start(const void*);
void lens_monitor_stop(const void*);
void lens_monitor_set_active(const void*,bool);
bool lens_monitor_running(const void*);
bool lens_monitor_latest(const void*,Timed*);
}
void Copy(RawSample* result,const View* view) noexcept {
    try {
        result->monotonicMillis=view->millis;
        result->totalMemory=view->memory;
        result->freeMemory=view->available;
        if(view->processors)result->cpu=CpuCounters{view->idle,view->total,view->processors};
        if(view->online)result->interfaces.emplace(view->network,view->network+view->count);
        if(view->gpu){
            auto& engines=result->engines.emplace();
            engines.reserve(view->len);
            for(std::size_t i=0;i<view->len;++i){
                const auto& e=view->engines[i];
                engines.push_back({std::wstring{e.name,e.len},e.usage});
            }
        }
    }catch(...){*result={};}
}
void Post(Notify* notify) noexcept {
    try { if(*notify)(*notify)(); }catch(...){}
}
}

// Kept for synchronous diagnostics. The live worker computes deltas directly
// in Rust and never materializes C++ vectors on its notification path.
struct PerformanceSampler::State {
    void* handle=lens_sampler_new();
    ~State(){lens_sampler_drop(handle);}
};
PerformanceSampler::PerformanceSampler():state_(std::make_unique<State>()){}
PerformanceSampler::~PerformanceSampler()=default;
RawSample PerformanceSampler::Read(){
    RawSample result;
    lens_sampler_read(state_->handle,&result,Copy);
    return result;
}

struct PerformanceMonitor::State {
    explicit State(Notify f):notify(std::move(f)),handle(lens_monitor_new(&notify,Post)){}
    ~State(){lens_monitor_drop(handle);}
    Notify notify;
    void* handle;
};
PerformanceMonitor::PerformanceMonitor(Notify notify):state_(std::make_unique<State>(std::move(notify))){}
PerformanceMonitor::~PerformanceMonitor()=default;
bool PerformanceMonitor::Start(){return lens_monitor_start(state_->handle);}
void PerformanceMonitor::Stop(){lens_monitor_stop(state_->handle);}
void PerformanceMonitor::SetActive(bool active){lens_monitor_set_active(state_->handle,active);}
bool PerformanceMonitor::Running()const{return lens_monitor_running(state_->handle);}
std::optional<Snapshot> PerformanceMonitor::Latest()const{
    using wire::Value;
    Timed r{};
    if(!lens_monitor_latest(state_->handle,&r))return {};
    const auto& s=r.sample;
    return Snapshot{Value(s.cpu),Value(s.memory),Value(s.gpu),Value(s.download),Value(s.upload),s.used,s.total,r.millis};
}
}
