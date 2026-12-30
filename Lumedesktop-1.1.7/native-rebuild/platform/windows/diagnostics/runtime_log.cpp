#include "platform/windows/diagnostics/runtime_log.h"
#include <windows.h>
#include <cstdio>
#include <mutex>
#include <system_error>

namespace lume::platform::windows::diag {
namespace {
constexpr ULONGLONG MaxLogBytes = 2ull << 20;
constexpr std::size_t MaxLineBytes = 2048;

std::mutex& Lock() { static std::mutex lock; return lock; }
std::filesystem::path& Root() { static std::filesystem::path root; return root; }

std::string Stamp() {
    SYSTEMTIME now{};
    GetLocalTime(&now);
    char text[64]{};
    std::snprintf(text, sizeof(text), "%04u-%02u-%02u %02u:%02u:%02u.%03u [%5lu] ", now.wYear, now.wMonth, now.wDay,
                  now.wHour, now.wMinute, now.wSecond, now.wMilliseconds, GetCurrentThreadId());
    return text;
}

void AppendLocked(const std::string& line) {
    const auto& root = Root();
    if (root.empty()) return;
    const auto file = root / L"lume.log";
    WIN32_FILE_ATTRIBUTE_DATA info{};
    if (GetFileAttributesExW(file.c_str(), GetFileExInfoStandard, &info) &&
        ((static_cast<ULONGLONG>(info.nFileSizeHigh) << 32) | info.nFileSizeLow) + line.size() > MaxLogBytes &&
        !MoveFileExW(file.c_str(), (root / L"lume.1.log").c_str(), MOVEFILE_REPLACE_EXISTING)) return;
    const auto handle = CreateFileW(file.c_str(), FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                                    nullptr, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (handle == INVALID_HANDLE_VALUE) return;
    DWORD written = 0;
    WriteFile(handle, line.data(), static_cast<DWORD>(line.size()), &written, nullptr);
    CloseHandle(handle);
}

}  // namespace

void Initialize(const std::filesystem::path& directory) {
    std::error_code error;
    std::filesystem::create_directories(directory, error);
    std::lock_guard<std::mutex> lock(Lock());
    Root() = directory;
    // The material DLL has its own CRT and cannot call the shell logger. Share
    // only a Unicode output path; detailed timing remains explicitly opt-in.
    const auto materialLog=directory/L"material.log";
    SetEnvironmentVariableW(L"LUME_MATERIAL_DIAGNOSTIC_LOG",materialLog.c_str());
}

std::filesystem::path Directory() {
    std::lock_guard<std::mutex> lock(Lock());
    return Root();
}

void Log(std::string_view module, std::string_view message) {
    try {
        std::string line = Stamp();
        line.append(module.substr(0, 24));
        line.append(": ");
        line.append(message.substr(0, MaxLineBytes));
        for (auto& c : line) if (c == '\r' || c == '\n') c = ' ';
        line.append("\r\n");
        std::lock_guard<std::mutex> lock(Lock());
        AppendLocked(line);
    } catch (...) {}
}

std::string ExitCodeText(unsigned long code) {
    const char* meaning = nullptr;
    switch (code) {
    case 0: meaning = "normal"; break;
    case 0xC0000005: meaning = "access violation"; break;
    case 0xC0000017: meaning = "out of memory"; break;
    case 0xC00000FD: meaning = "stack overflow"; break;
    case 0xC0000374: meaning = "heap corruption"; break;
    case 0xC0000409: meaning = "fail fast / stack buffer overrun"; break;
    case 0xC000001D: meaning = "illegal instruction"; break;
    case 0xC0000135: meaning = "DLL not found"; break;
    case 0xC0000142: meaning = "DLL initialization failed"; break;
    case 0x40010004: meaning = "terminated by debugger"; break;
    case 0xC000013A: meaning = "Ctrl+C / closed"; break;
    case 0x80000003: meaning = "breakpoint"; break;
    case 0xE06D7363: meaning = "C++ exception"; break;
    case 1: meaning = "terminated"; break;
    default: break;
    }
    char text[96]{};
    if (meaning) std::snprintf(text, sizeof(text), "0x%08lX (%s)", code, meaning);
    else std::snprintf(text, sizeof(text), "0x%08lX", code);
    return text;
}
}  // namespace lume::platform::windows::diag
