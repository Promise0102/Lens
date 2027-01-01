#include "platform/windows/dynamic_island/reset_radar_parse.h"

namespace lume::platform::windows::radar {
namespace {
// Fixed-size, NUL-terminated fields. No pointer is retained by the parser.
struct Record {
    std::int64_t from,through,estimateFrom,estimateThrough;
    int count;
    bool degraded,inferred;
    char day[11],status[12],kind[8],observed[14],next[64],checked[36],precision[12],nextKind[8],clock[6];
};
static_assert(sizeof(Record)==216);
extern "C" bool lens_radar_parse(const char*,std::size_t,Record*) noexcept;
}

std::optional<Summary> Parse(const std::string& utf8) {
    Record value{};
    if(!lens_radar_parse(utf8.data(),utf8.size(),&value))return {};
    return Summary{
        value.day,value.status,value.kind,value.observed,value.next,value.checked,value.count,value.degraded,
        value.from,value.through,value.estimateFrom,value.estimateThrough,value.precision,
        value.inferred,value.nextKind,value.clock,false
    };
}
} // namespace lume::platform::windows::radar
