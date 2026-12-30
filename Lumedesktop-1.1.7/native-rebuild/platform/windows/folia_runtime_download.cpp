#include "platform/windows/folia_runtime_download.h"
#include <stdexcept>

namespace lume::platform::windows {
// Compatibility with old callers only. No installer, network transport,
// cache inspection, deletion or archive extraction is part of this build.
bool FoliaRuntimeAvailable(const std::filesystem::path&, const std::filesystem::path&) noexcept {
    return false;
}
void RemoveRetiredFoliaCache(const std::filesystem::path&) noexcept {}
void RemoveRetiredBundledFoliaRuntime(const std::filesystem::path&) noexcept {}
std::filesystem::path EnsureFoliaRuntime(const std::filesystem::path&, const std::filesystem::path&,
    const music::auth::Cancelled&, const std::function<void(std::string_view)>&) {
    throw std::runtime_error("runtime-unavailable");
}
#ifdef LUME_FOLIA_DOWNLOAD_TESTING
std::filesystem::path EnsureFoliaRuntimeForTests(const std::filesystem::path&, const std::filesystem::path&,
    const music::auth::Cancelled&, const FoliaRuntimeTestTransport&,
    const std::function<void(std::string_view)>&) {
    throw std::runtime_error("runtime-unavailable");
}
#endif
}  // namespace lume::platform::windows
