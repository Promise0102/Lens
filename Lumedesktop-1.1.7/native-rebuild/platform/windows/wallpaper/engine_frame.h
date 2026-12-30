#pragma once
#include <filesystem>
#include <vector>

namespace lume::platform::windows {
// Call on a COM-initialized worker. The selected local project is read only.
// Returns one JPEG (long edge <= 1920, <= 2 MiB), or empty on failure.
std::vector<unsigned char> ReadEngineFrameJpeg(const std::filesystem::path& file);
}
