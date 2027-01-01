#include "core/performance/performance_wire.h"
namespace lume::performance {
using namespace wire;
namespace {
struct Engine {const wchar_t* name;std::size_t len;double usage;};
struct Raw {
    std::uint64_t time,idle,total;
    unsigned processors;
    const NetworkCounters* network;
    std::size_t count;
    bool online;
};
static_assert(sizeof(NetworkCounters)==24&&sizeof(Raw)==56);
Raw Port(const RawSample& s){
    const auto cpu=s.cpu.value_or(CpuCounters{});
    return {s.monotonicMillis,cpu.idle,cpu.total,cpu.processors,
        s.interfaces?s.interfaces->data():nullptr,s.interfaces?s.interfaces->size():0,s.interfaces.has_value()};
}
extern "C" double lens_performance_gpu(const Engine*,std::size_t);
extern "C" void lens_performance_sample(const Raw*,const Raw*,std::uint64_t,std::uint64_t,Sample*);
}
std::optional<double> GpuUsage(const std::optional<std::vector<GpuEngine>>& engines){
    if(!engines)return {};
    std::vector<Engine> data;data.reserve(engines->size());
    for(const auto& e:*engines)data.push_back({e.name.data(),e.name.size(),e.usage});
    return lens_performance_gpu(data.data(),data.size());
}
Snapshot CreateSnapshot(const RawSample& current,const RawSample* previous){
    const auto now=Port(current),old=previous?Port(*previous):Raw{};
    Sample s;
    lens_performance_sample(&now,previous?&old:nullptr,current.totalMemory,current.freeMemory,&s);
    return {Value(s.cpu),Value(s.memory),GpuUsage(current.engines),Value(s.download),Value(s.upload),s.used,s.total,current.monotonicMillis};
}
}
