#include "apps/shell/netease_local_lyrics.h"
#include "apps/shell/external_lyrics.h"
#include "apps/shell/brim_lyrics.h"
#include "core/music/music_lyrics.h"
#include "platform/windows/dynamic_island/system_media_session.h"
#include "platform/windows/text_util.h"
#include <windows.h>
#include <atomic>
#include <cmath>
#include <filesystem>
#include <memory>
#include <string_view>
#include <utility>

namespace lume::shell {
namespace {
namespace fs = std::filesystem;
using Cues = dynamic_island::LyricCues;
constexpr ULONGLONG RefreshMs = 4000;
struct File {
    HANDLE handle = INVALID_HANDLE_VALUE;
    explicit File(HANDLE value) : handle(value) {}
    File(const File&) = delete;
    File& operator=(const File&) = delete;
    ~File() { if (handle != INVALID_HANDLE_VALUE) CloseHandle(handle); }
};

std::wstring FilePart(std::wstring name) {
    constexpr std::wstring_view invalid = L"<>:\"/\\|?*";
    for (auto& c : name) if (c < 32 || invalid.find(c) != invalid.npos) c = L'_';
    const auto start = name.find_first_not_of(L' ');
    if (start == name.npos) return {};
    name.erase(0, start);
    while (!name.empty() && (name.back() == L'.' || name.back() == L' ')) name.pop_back();
    return name;
}

bool LocalDirectory(const fs::path& directory) {
    const auto& value = directory.native();
    if (value.size() < 4 || value.size() > 32000 || value[1] != L':' || value[2] != L'\\' ||
        value.find(L':', 2) != value.npos || value.find(L'\0') != value.npos) return false;
    auto current = directory.root_path();
    const auto kind = GetDriveTypeW(current.c_str());
    if (kind != DRIVE_FIXED && kind != DRIVE_REMOVABLE && kind != DRIVE_RAMDISK) return false;
    // Reject directory junctions and cloud placeholders, including ancestors.
    for (const auto& part : directory.relative_path()) {
        if (part == L".." || part == L".") return false;
        current /= part;
        const auto attrs = GetFileAttributesW(current.c_str());
        if (attrs == INVALID_FILE_ATTRIBUTES || !(attrs & FILE_ATTRIBUTE_DIRECTORY) ||
            (attrs & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE))) return false;
    }
    return true;
}

bool ExactFile(HANDLE file, const std::wstring& name) {
    // A title is untrusted metadata. Check the resolved handle before reading.
    std::wstring actual(name.size() + 1, L'\0');
    const auto n = GetFinalPathNameByHandleW(file, actual.data(), static_cast<DWORD>(actual.size()),
                                             FILE_NAME_NORMALIZED | VOLUME_NAME_DOS);
    return n == name.size() && CompareStringOrdinal(actual.c_str(), static_cast<int>(n),
        name.c_str(), static_cast<int>(name.size()), TRUE) == CSTR_EQUAL;
}

std::string Decode(std::string bytes) {
    if (bytes.size() >= 2 && (bytes.compare(0, 2, "\xff\xfe") == 0 || bytes.compare(0, 2, "\xfe\xff") == 0)) {
        if (bytes.size() % 2) return {};
        const bool little = static_cast<unsigned char>(bytes.front()) == 0xff;
        std::wstring text;
        text.reserve(bytes.size() / 2);
        for (std::size_t i = 2; i < bytes.size(); i += 2) {
            const unsigned a = static_cast<unsigned char>(bytes[i]);
            const unsigned b = static_cast<unsigned char>(bytes[i + 1]);
            text.push_back(static_cast<wchar_t>(little ? a | (b << 8) : b | (a << 8)));
        }
        return lume::text::Utf8(text);
    }
    if (music::ValidLyricText(bytes)) return bytes;
    const auto length = static_cast<int>(bytes.size());
    const int n = MultiByteToWideChar(54936, MB_ERR_INVALID_CHARS, bytes.data(), length, nullptr, 0);
    if (!n) return {};
    std::wstring decoded(static_cast<std::size_t>(n), L'\0');
    if (MultiByteToWideChar(54936, MB_ERR_INVALID_CHARS, bytes.data(), length, decoded.data(), n) != n) return {};
    return lume::text::Utf8(decoded);
}

struct Result {
    std::wstring name;
    ULONGLONG stamp = 0, id = 0;
    DWORD size = 0;
    Cues cues;
};
struct Task {
    fs::path directory;
    std::wstring title, artist;
    double duration = 0;
    Result previous, result;
    std::atomic<bool> done{false}, cancel{false};
};

Result ReadCandidate(const Task& task, const std::wstring& stem) {
    if (task.cancel.load() || stem.empty() || stem.size() > 251) return {};
    // Extended paths keep device aliases such as "NUL" from being interpreted.
    const auto path = task.directory / (stem + L".lrc");
    const auto name = L"\\\\?\\" + path.wstring();
    const auto attributes = GetFileAttributesW(name.c_str());
    constexpr DWORD ignored = FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_REPARSE_POINT;
    if (attributes == INVALID_FILE_ATTRIBUTES || (attributes & ignored)) return {};
    File file(CreateFileW(name.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE, nullptr,
        OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_SEQUENTIAL_SCAN, nullptr));
    BY_HANDLE_FILE_INFORMATION info{};
    if (file.handle == INVALID_HANDLE_VALUE || GetFileType(file.handle) != FILE_TYPE_DISK ||
        !GetFileInformationByHandle(file.handle, &info) || (info.dwFileAttributes & ignored) ||
        info.nNumberOfLinks != 1 || info.nFileSizeHigh || !info.nFileSizeLow ||
        info.nFileSizeLow > music::kLyricsMaxFileBytes || !ExactFile(file.handle, name)) return {};
    Result out;
    out.name = name;
    out.size = info.nFileSizeLow;
    out.stamp = (static_cast<ULONGLONG>(info.ftLastWriteTime.dwHighDateTime) << 32) | info.ftLastWriteTime.dwLowDateTime;
    out.id = (static_cast<ULONGLONG>(info.nFileIndexHigh) << 32) | info.nFileIndexLow;
    const auto& last = task.previous;
    if (last.cues && last.name == name && last.stamp == out.stamp && last.size == out.size && last.id == out.id)
        return last;
    std::string bytes(out.size, '\0');
    DWORD read = 0;
    if (!ReadFile(file.handle, bytes.data(), out.size, &read, nullptr) || read != out.size ||
        task.cancel.load() || !ExactFile(file.handle, name)) return {};
    const auto content=Decode(std::move(bytes));
    if(!music::ValidLyricText(content))return {};
    const auto parsed=platform::windows::InvokeBrim({{"op","parse"},{"text",content},{"durationMs",task.duration*1000.}});
    if(auto cues=LyricCuesOf(BrimLines(parsed,task.duration))){
        out.cues=std::move(cues);
        return out;
    }
    const auto lines = music::ParseLrc(content, task.duration);
    if (!lines.error.empty() || lines.lines.empty() || !music::ValidateLyrics(lines.lines)) return {};
    out.cues = LyricCuesOf(lines.lines);
    return out;
}

Result Load(const Task& task) {
    if (task.cancel.load() || !LocalDirectory(task.directory)) return {};
    const auto title = FilePart(task.title);
    const auto artist = FilePart(task.artist);
    if (title.empty()) return {};
    if (!artist.empty()) {
        auto first = ReadCandidate(task, artist + L" - " + title);
        if (first.cues) return first;
        auto second = ReadCandidate(task, title + L" - " + artist);
        if (second.cues) return second;
    }
    return ReadCandidate(task, title);
}

// The pool callback owns its task only, never the session or a window pointer.
// A slow disk cannot block the UI. A changed track discards its predecessor.
void CALLBACK ReadTask(PTP_CALLBACK_INSTANCE, void* context) noexcept {
    const std::unique_ptr<std::shared_ptr<Task>> holder(static_cast<std::shared_ptr<Task>*>(context));
    auto& task = **holder;
    try { task.result = Load(task); } catch (...) {}
    task.done.store(true, std::memory_order_release);
}
}  // namespace

struct NeteaseLocalLyrics::Impl {
    explicit Impl(const std::string& path) {
        if (!path.empty() && path.find('\0') == path.npos)
            directory = fs::path(text::Wide(path)).make_preferred();
    }
    fs::path directory;
    std::string app;
    std::wstring title, artist;
    double duration = 0;
    ULONGLONG nextRead = 0;
    std::shared_ptr<Task> task;
    Result current;
    bool checked=false;
    void Clear() {
        if (task) task->cancel.store(true);
        task.reset();
        current = {};
        app.clear(); title.clear(); artist.clear();
        duration = 0;
        nextRead = 0;checked=false;
    }
    void Refresh(const dynamic_island::Media& media) {
        const ULONGLONG now = GetTickCount64();
        if (app != media.app || title != media.title || artist != media.artist ||
            (media.duration>0 && std::abs(duration - media.duration) > .5)) {
            Clear();
            app = media.app; title = media.title; artist = media.artist; duration = media.duration;
        }
        if (task && task->done.load(std::memory_order_acquire)) {
            current = std::move(task->result);checked=true;
            task.reset();
        }
        if (task || now < nextRead) return;
        nextRead = now + RefreshMs;
        auto job = std::make_shared<Task>();
        job->directory = directory; job->title = title; job->artist = artist; job->duration = duration;
        job->previous = current;
        auto* holder = new std::shared_ptr<Task>(job);
        if (!TrySubmitThreadpoolCallback(ReadTask, holder, nullptr)) { delete holder; return; }
        task = std::move(job);
    }
};

NeteaseLocalLyrics::NeteaseLocalLyrics(std::string directory) : impl_(std::make_unique<Impl>(directory)) {}
NeteaseLocalLyrics::~NeteaseLocalLyrics() { Clear(); }
void NeteaseLocalLyrics::Clear() { impl_->Clear(); }
bool NeteaseLocalLyrics::Pending()const{return impl_->task&&!impl_->current.cues&&impl_->current.name.empty()&&!impl_->checked;}
dynamic_island::LyricCues NeteaseLocalLyrics::Lookup(const dynamic_island::Media& media) {
    // Matching a file needs a track identity, not a playback clock. The
    // island chooses separately between timed rendering and an untimed view.
    if(impl_->directory.empty()||!media.available||media.title.empty()) {Clear();return {};}
    impl_->Refresh(media);
    return impl_->current.cues;
}
std::optional<dynamic_island::Media> NeteaseLocalLyrics::Snapshot(platform::windows::SystemMediaSession& sessions) {
    if (impl_->directory.empty()) return {};
    auto media = sessions.NeteaseSnapshot();
    if (!media || !media->available || !media->positionKnown || media->title.empty()) {
        Clear();
        return {};
    }
    impl_->Refresh(*media);
    if (!impl_->current.cues) return {};
    media->lyrics = impl_->current.cues;
    return media;
}
}  // namespace lume::shell

