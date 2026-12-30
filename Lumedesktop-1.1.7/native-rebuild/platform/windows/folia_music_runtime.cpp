#include "platform/windows/folia_music_runtime.h"
#include <stdexcept>

namespace lume::platform::windows {
// The system media widget uses Windows media sessions, not the legacy
// online player. Keep its interface linkable but never launch a runtime.
struct FoliaMusicRuntime::Impl {};
FoliaMusicRuntime::FoliaMusicRuntime(std::filesystem::path) {}
FoliaMusicRuntime::~FoliaMusicRuntime() = default;
music::auth::Json FoliaMusicRuntime::Request(std::string_view, music::auth::Provider,
    music::auth::Json, const music::auth::Cancelled&) {
    throw std::runtime_error("runtime-unavailable");
}
void FoliaMusicRuntime::CancelLogin(music::auth::Provider, std::uint64_t) {}
void FoliaMusicRuntime::Shutdown() {}
bool FoliaMusicRuntime::Available() const { return false; }
void FoliaMusicRuntime::Prepare(const music::auth::Cancelled&,
    const std::function<void(std::string_view)>&) {
    throw std::runtime_error("runtime-unavailable");
}
bool FoliaMusicRuntime::SourceAllowed(std::string_view) const { return false; }
std::shared_ptr<FoliaMusicRuntime> SharedFoliaMusicRuntime(const std::filesystem::path&) {
    return {};
}
}  // namespace lume::platform::windows
