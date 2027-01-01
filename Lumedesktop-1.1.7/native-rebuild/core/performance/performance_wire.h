#pragma once
#include "core/performance/performance_metrics.h"
#include <limits>
#include <cmath>
namespace lume::performance::wire {
inline constexpr double Missing=std::numeric_limits<double>::quiet_NaN();
inline std::optional<double> Value(double n){return std::isfinite(n)?std::optional<double>{n}:std::nullopt;}
struct Sample {
    double cpu=Missing,memory=Missing,gpu=Missing,download=Missing,upload=Missing;
    std::uint64_t used=0,total=0;
};
inline Sample Borrow(const Snapshot& s){
    return {s.cpu.value_or(Missing),s.memory.value_or(Missing),s.gpu.value_or(Missing),
        s.download.value_or(Missing),s.upload.value_or(Missing),s.usedMemory,s.totalMemory};
}
}
