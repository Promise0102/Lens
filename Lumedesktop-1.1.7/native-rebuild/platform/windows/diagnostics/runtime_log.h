#pragma once
#include <windows.h>
#include <filesystem>
#include <string>
#include <string_view>

// Rotating local text log only. No crash or hang memory snapshots are collected.
namespace lume::platform::windows::diag {
void Initialize(const std::filesystem::path& directory);
std::filesystem::path Directory();
void Log(std::string_view module, std::string_view message);
// "0xC0000005 (access violation)" style text for a process exit code.
std::string ExitCodeText(unsigned long code);
}  // namespace lume::platform::windows::diag
