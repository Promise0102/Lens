#include "apps/shell/codex_notices.h"
#include "vendor/nlohmann/json.hpp"
#include <algorithm>
#include <atomic>
#include <cstdio>
#include <cctype>
#include <filesystem>
#include <mutex>
#include <regex>
#include <unordered_map>

namespace lume::shell {
namespace {
// Lens LumaDrop/codex_windows.go watcher, with completion and question notices
// adapted from BrimDeck 3c2494d BrimDeck.Protocol/AgentHook.cs (Apache-2.0).
// Read only newly appended Codex events. No hooks or network listener.
// Schemas: openai/codex codex-rs/{protocol/src/{protocol,items,request_user_input},
// rollout/src/{recorder,policy,rollout_file_name}}.
using Notice = platform::windows::ReceivedIslandNotification;
using Json = nlohmann::json;
namespace fs = std::filesystem;
constexpr DWORD Unsafe = FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE;
constexpr std::size_t RecordLimit = 256 * 1024;
struct Handle {
    HANDLE value;
    explicit Handle(HANDLE h) : value(h) {}
    ~Handle() { if (value && value != INVALID_HANDLE_VALUE) CloseHandle(value); }
    Handle(const Handle&) = delete;
    Handle& operator=(const Handle&) = delete;
};
std::uint64_t Millis(FILETIME value) {
    return ((std::uint64_t(value.dwHighDateTime) << 32) | value.dwLowDateTime) / 10000;
}
std::uint64_t Now() {
    FILETIME time{};
    GetSystemTimeAsFileTime(&time);
    return Millis(time);
}
bool Fresh(const std::string& stamp, std::uint64_t since) {
    // Codex stores UTC timestamps with exactly three fractional digits.
    SYSTEMTIME time{};
    if (stamp.size() != 24 || stamp.back() != 'Z' ||
        sscanf_s(stamp.c_str(), "%4hu-%2hu-%2huT%2hu:%2hu:%2hu.%3huZ", &time.wYear, &time.wMonth,
                 &time.wDay, &time.wHour, &time.wMinute, &time.wSecond, &time.wMilliseconds) != 7) return false;
    FILETIME ft{};
    if (!SystemTimeToFileTime(&time, &ft)) return false;
    const auto at = Millis(ft), now = Now();
    return at >= since && at + 180000 >= now && at <= now + 2000;
}
std::wstring Env(const wchar_t* key) {
    const auto size = GetEnvironmentVariableW(key, nullptr, 0);
    if (!size || size > 32768) return {};
    std::wstring result(size, L'\0');
    const auto count = GetEnvironmentVariableW(key, result.data(), size);
    if (!count || count >= size) return {};
    result.resize(count);
    return result;
}
bool LocalDirectory(const fs::path& dir) {
    const auto& s = dir.native();
    if (s.size() < 4 || s[1] != L':' || s[2] != L'\\' || s.find(L':', 2) != s.npos) return false;
    auto cursor = dir.root_path();
    if (GetDriveTypeW(cursor.c_str()) != DRIVE_FIXED) return false;
    for (const auto& part : dir.relative_path()) {
        if (part == L"." || part == L"..") return false;
        cursor /= part;
        const auto attrs = GetFileAttributesW(cursor.c_str());
        if ((attrs & Unsafe) || !(attrs & FILE_ATTRIBUTE_DIRECTORY)) return false;
    }
    return true;
}
Json Fields(std::string_view line, bool preview = false) {
    // Project only event metadata while previews are off. With previews on,
    // allow the terminal reply and structured questions, never tool results.
    return Json::parse(line.begin(), line.end(), [preview](int depth, Json::parse_event_t ev, Json& item) {
        if (depth > 6) return false;
        if (ev != Json::parse_event_t::key) return true;
        const auto& key = item.get_ref<const std::string&>();
        if (depth == 1) return key == "type" || key == "timestamp" || key == "payload";
        if (depth == 2) return key == "type" || key == "name" || key == "source" || key == "thread_source" ||
                               key == "turn_id" || key == "call_id" || key == "error" || key == "parent_thread_id" ||
                               key == "delivery" || key == "item" || key == "namespace" || key == "questions" ||
                               (preview && (key == "arguments" || key == "last_agent_message" || key == "last_assistant_message"));
        if (depth == 3) return key == "subagent" || key == "internal" || key == "type" || key == "id" ||
                               key == "delivery" || key == "questions";
        return preview && (key == "title" || key == "question" || key == "isSecret" || key == "is_secret");
    }, false);
}
std::string Field(const Json& record, const char* name) {
    const auto it = record.find(name);
    if (it == record.end() || !it->is_string() || it->get_ref<const std::string&>().size() > 256) return {};
    return it->get<std::string>();
}
// The stable thread UUID precedes the optional replacement rollout suffix.
// This opaque local grouping key contains neither a session path nor a title.
std::size_t ThreadKey(std::wstring_view path) {
    const auto suffix = path.find_last_of(L'_');
    const auto end = suffix != path.npos && suffix > path.find_last_of(L'\\') ? suffix : path.size() - 6; // .jsonl
    return std::hash<std::wstring_view>{}(path.substr(end - 36, 36));
}
std::string Text(const Json& object, const char* name) {
    const auto it = object.find(name);
    return it != object.end() && it->is_string() ? it->get<std::string>() : std::string{};
}
// Do not project structured metadata, marked secrets, or an obvious credential
// from an otherwise public reply into a popup. Use the status alone instead.
std::wstring Preview(std::string text) {
    if (const auto at = text.find("<oai-mem-citation>"); at != text.npos) text.resize(at);
    if (text.empty() || text.size() > RecordLimit) return {};
    auto lower = text;
    for (auto& c : lower) if (c >= 'A' && c <= 'Z') c = static_cast<char>(c + ('a' - 'A'));
    for (const auto* marker : {"<think>", "<analysis>", "<reasoning>", "<|", "<system>", "<developer>",
        "bearer ", "private key-----", "ghp_", "github_pat_", "sk-proj-", "access_token", "refresh_token"})
        if (lower.find(marker) != lower.npos) return {};
    for (std::string_view label : {"password", "passwd", "secret", "api_key", "api-key", "api key", "apikey",
        "authorization", "token", "cookie", "密码", "口令", "验证码", "密钥", "令牌"}) {
        for (auto at = lower.find(label); at != lower.npos; at = lower.find(label, at + label.size())) {
            const auto sep = lower.find_first_not_of(" \t`*\"'", at + label.size());
            if (sep != lower.npos && (lower[sep] == '=' || lower[sep] == ':' || !lower.compare(sep, 3, "：") ||
                !lower.compare(sep, 3, "是") || !lower.compare(sep, 3, "为"))) return {};
        }
    }
    for (const auto* marker : {"sk-", "eyJ"}) {
        for (auto at = text.find(marker); at != text.npos; at = text.find(marker, at + 3))
            if (text.size() - at >= 18 && (!at || !std::isalnum(static_cast<unsigned char>(text[at - 1])))) return {};
    }
    const auto bytes = static_cast<int>(text.size());
    const int size = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, text.data(), bytes, nullptr, 0);
    if (size < 1) return {};
    std::wstring result(static_cast<std::size_t>(size), L'\0');
    if (!MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, text.data(), bytes, result.data(), size)) return {};
    for (auto& c : result)
        if ((c < 32 && c != '\n' && c != '\r') || c == 127 || (c >= 0x202a && c <= 0x202e) || (c >= 0x2066 && c <= 0x2069)) c = L' ';
    const auto end = result.find_last_not_of(L" \r\n");
    if (end == result.npos) return {};
    result.resize(end + 1);
    if (result.size() > 8192) {
        result.resize(8191);
        if (result.back() >= 0xd800 && result.back() <= 0xdbff) result.pop_back();
        result += L'…';
    }
    return result;
}
std::wstring Questions(const Json& entry) {
    const auto list = entry.find("questions");
    if (list == entry.end() || !list->is_array()) return {};
    std::string body;
    for (const auto& item : *list) {
        if (!item.is_object() || (item.contains("isSecret") && item["isSecret"] != false) ||
            (item.contains("is_secret") && item["is_secret"] != false)) continue;
        auto value = Text(item, "question");
        if (value.empty()) value = Text(item, "title");
        if (value.empty()) continue;
        if (!body.empty()) body += '\n';
        body += value;
    }
    return Preview(std::move(body));
}
std::wstring QuestionBody(const Json& payload) {
    const auto args = payload.find("arguments");
    if (args == payload.end()) return Questions(payload);
    if (args->is_object()) return Questions(*args);
    if (!args->is_string()) return {};
    const auto& value = args->get_ref<const std::string&>();
    // Only the questions list from the specific request_user_input tool. Never
    // render arbitrary arguments, answer data, option values or descriptions.
    const auto input = Json::parse(value, [](int depth, Json::parse_event_t ev, Json& item) {
        if (depth > 3) return false;
        if (ev != Json::parse_event_t::key) return true;
        const auto& key = item.get_ref<const std::string&>();
        return depth == 1 ? key == "questions" :
            key == "question" || key == "title" || key == "isSecret" || key == "is_secret";
    }, false);
    return Questions(input);
}
bool MainThread(const Json& record) {
    if (Field(record, "type") != "session_meta" || !record.contains("payload")) return false;
    const auto& meta = record["payload"];
    if (!meta.contains("source") || (meta.contains("parent_thread_id") && !meta["parent_thread_id"].is_null())) return false;
    const auto& source = meta["source"];
    const auto thread = Field(meta, "thread_source");
    return (source.is_string() || source.is_object()) && !source.contains("subagent") && !source.contains("internal") &&
           source != "subagent" && source != "internal" && (thread.empty() || thread == "user");
}
struct Position {
    std::uint64_t size = 0, created = 0;
    bool checked = false, ignored = false, skip = false;
};
bool Read(HANDLE file, std::uint64_t offset, std::size_t size, std::string& buffer) {
    LARGE_INTEGER start{};
    start.QuadPart = static_cast<LONGLONG>(offset);
    if (!SetFilePointerEx(file, start, nullptr, FILE_BEGIN)) return false;
    const auto begin = buffer.size();
    buffer.resize(begin + size);
    DWORD read = 0;
    return ReadFile(file, buffer.data() + begin, static_cast<DWORD>(size), &read, nullptr) && read == size;
}
} // namespace

struct CodexNotices::Impl {
    Handle wake{CreateEventW(nullptr, FALSE, FALSE, nullptr)};
    std::thread worker;
    std::mutex mutex;
    std::vector<Notice> queue;
    std::atomic_uint64_t generation{0}; // Bit 0: enabled. Bit 1: may read visible text.
    std::atomic_bool stopping{false};
    std::atomic_uint64_t watching{0};

    // State below belongs to the background thread only.
    std::uint64_t epoch = 0, since = 0, serial = 0;
    std::unordered_map<std::wstring, Position> positions;
    std::vector<std::pair<std::uint64_t, std::wstring>> recent;
    std::deque<std::size_t> seen;
    bool Active() const { return !stopping && epoch == generation.load(); }

    // Codex can persist the same question first as a function call, then as
    // an async assistant delivery without its call id. Keep only a short-lived
    // fingerprint to correlate the two, never a second copy of either body.
    struct Question { std::size_t thread, text; ULONGLONG at; bool delivery; };
    std::deque<Question> recentQuestions;

    void Accept(std::string_view line, const std::wstring& path) {
        if (line.size() > RecordLimit || (line.find("task_complete") == line.npos &&
            line.find("turn_complete") == line.npos && line.find("request_user_input") == line.npos &&
            line.find("\"questions\"") == line.npos)) return;
        const bool preview = (epoch & 2u) != 0;
        const auto rec = Fields(line, preview);
        if (!rec.contains("payload") || !Fresh(Field(rec, "timestamp"), since)) return;
        const auto& payload = rec["payload"];
        const auto type = Field(payload, "type"), kind = Field(rec, "type");
        if (payload.contains("error") && !payload["error"].is_null()) return;
        const bool done = kind == "event_msg" && (type == "task_complete" || type == "turn_complete");
        std::wstring body;
        std::string id;
        bool delivery = false;
        if (done) {
            id = Field(payload, "turn_id");
            if (preview) {
                auto last = Text(payload, "last_agent_message");
                if (last.empty()) last = Text(payload, "last_assistant_message");
                body = Preview(std::move(last));
            }
        } else if (kind == "event_msg" && (type == "agent_message" || type == "item_completed")) {
            // Both legacy and paginated histories support public async questions.
            const auto& item = type == "item_completed" && payload.contains("item") ? payload["item"] : payload;
            if ((type == "item_completed" && Field(item, "type") != "AgentMessage") ||
                Field(item, "delivery") != "async" || !item.contains("questions") ||
                !item["questions"].is_array() || item["questions"].empty()) return;
            delivery = true;
            id = Field(item, "id");
            if (id.empty()) id = Field(rec, "timestamp");
            if (preview) body = Questions(item);
        } else {
            std::string name;
            if (kind == "event_msg") name = type;
            else if (kind == "response_item" && type == "function_call") {
                if (payload.contains("namespace") && !payload["namespace"].is_null() &&
                    Field(payload, "namespace") != "functions") return;
                name = Field(payload, "name");
            }
            if (name != "request_user_input_async" && name != "request_user_input" &&
                name != "functions.request_user_input" && name != "functions.request_user_input_async") return;
            id = Field(payload, "call_id");
            if (preview) body = QuestionBody(payload);
        }
        if (id.empty()) return;
        const auto thread = ThreadKey(path);
        const auto key = thread ^ std::hash<std::string>{}((done ? "d:" : "q:") + id);
        if (std::find(seen.begin(), seen.end(), key) != seen.end()) return;
        if (seen.size() == 512) seen.pop_front();
        seen.push_back(key);
        if (!done) {
            const auto now = GetTickCount64();
            const auto signature = std::hash<std::wstring>{}(body);
            while (!recentQuestions.empty() && now - recentQuestions.front().at > 5000) recentQuestions.pop_front();
            const auto twin = std::find_if(recentQuestions.begin(), recentQuestions.end(), [&](const Question& q) {
                return q.thread == thread && q.delivery != delivery && q.text == signature;
            });
            if (twin != recentQuestions.end()) { recentQuestions.erase(twin); return; }
            if (recentQuestions.size() == 32) recentQuestions.pop_front();
            recentQuestions.push_back({thread, signature, now, delivery});
        }
        std::wstring title = L"Codex";
        if (!body.empty()) title += done ? L" · 任务已完成" : L" · 需要你选择";
        else body = done ? L"任务已完成" : L"需要你选择，请在 Codex 中查看";
        std::lock_guard guard(mutex);
        if (!Active()) return;
        if (queue.size() == 32) queue.erase(queue.begin());
        queue.push_back({"ai", "codex-local:" + std::to_string(since) + "-" + std::to_string(++serial),
                         std::move(title), std::move(body), L"codex:" + std::to_wstring(thread), L"Codex"});
    }

    void Update(const fs::path& file) {
        if (!Active() || !LocalDirectory(file.parent_path())) return;
        const auto name = L"\\\\?\\" + file.native();
        Handle h(CreateFileW(name.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                             nullptr, OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT, nullptr));
        BY_HANDLE_FILE_INFORMATION info{};
        std::wstring actual(name.size() + 1, L'\0');
        if (h.value == INVALID_HANDLE_VALUE || !GetFileInformationByHandle(h.value, &info) ||
            info.nNumberOfLinks != 1 || (info.dwFileAttributes & (Unsafe | FILE_ATTRIBUTE_DIRECTORY)) ||
            GetFinalPathNameByHandleW(h.value, actual.data(), static_cast<DWORD>(actual.size()), 0) != name.size() ||
            CompareStringOrdinal(name.c_str(), -1, actual.c_str(), -1, TRUE) != CSTR_EQUAL) return;
        const auto size = (std::uint64_t(info.nFileSizeHigh) << 32) | info.nFileSizeLow;
        const auto created = Millis(info.ftCreationTime);
        auto [it, inserted] = positions.try_emplace(file.native(), Position{0, created});
        auto& pos = it->second;
        if ((inserted && created < since) || pos.created != created || size < pos.size) {
            pos = Position{size, created}; // Replaced/truncated files establish a new baseline.
            return;
        }
        if (pos.ignored || size == pos.size) return;
        std::string bytes;
        if (!pos.checked) {
            // Only on a new append, verify the canonical first session_meta,
            // including for sessions first opened before the user opted in.
            const auto limit = std::min<std::uint64_t>(size, RecordLimit);
            auto end = std::string::npos;
            while (bytes.size() < limit && end == std::string::npos) {
                const auto offset = bytes.size();
                if (!Active() || !Read(h.value, offset, std::min<std::size_t>(4096, limit - offset), bytes)) return;
                end = bytes.find('\n', offset);
            }
            if (end == bytes.npos && size < RecordLimit) return;
            pos.checked = true;
            pos.ignored = end == bytes.npos || !MainThread(Fields(std::string_view(bytes).substr(0, end)));
            if (pos.ignored) return;
            bytes.clear();
            pos.size = std::max<std::uint64_t>(pos.size, end + 1);
            if (pos.size == size) return;
        }
        constexpr std::uint64_t MaxRead = 1024 * 1024;
        if (size - pos.size > MaxRead) { pos.size = size - MaxRead; pos.skip = true; }
        if (!Active() || !Read(h.value, pos.size, size - pos.size, bytes)) return;
        std::string_view tail(bytes);
        while (!tail.empty() && Active()) {
            const auto end = tail.find('\n');
            if (end == tail.npos) {
                // An incomplete event stays on disk until its newline arrives.
                if (tail.size() > RecordLimit) { pos.size = size; pos.skip = true; }
                break;
            }
            if (!pos.skip) Accept(tail.substr(0, end), file.native());
            pos.skip = false;
            pos.size += end + 1;
            tail.remove_prefix(end + 1);
        }
    }

    // A writer can keep its log open for a whole session. Windows may defer
    // change notifications until close, although the file size already grew.
    void Remember(const std::wstring& path, std::uint64_t stamp) {
        constexpr std::size_t Limit = 12;
        if (recent.size() == Limit && stamp <= recent.back().first) return;
        const auto old = std::find_if(recent.begin(), recent.end(), [&](const auto& r){ return r.second == path; });
        if (old != recent.end()) recent.erase(old);
        const auto at = std::find_if(recent.begin(), recent.end(), [&](const auto& r){ return r.first <= stamp; });
        recent.emplace(at, stamp, path);
        if (recent.size() > Limit) recent.pop_back();
    }
    void Poll(const fs::path& root, const std::wregex& rollout) noexcept {
        try {
            for (const auto& entry : recent) {
                if (!Active()) return;
                const auto& path = entry.second;
                const auto it = positions.find(path);
                WIN32_FILE_ATTRIBUTE_DATA attrs{};
                if (it == positions.end() || it->second.ignored ||
                    !GetFileAttributesExW(path.c_str(), GetFileExInfoStandard, &attrs) ||
                    (attrs.dwFileAttributes & (Unsafe | FILE_ATTRIBUTE_DIRECTORY))) continue;
                const auto size = (std::uint64_t(attrs.nFileSizeHigh) << 32) | attrs.nFileSizeLow;
                if (it->second.size != size && std::regex_match(path.substr(root.native().size() + 1), rollout))
                    Update(path);
            }
        } catch (...) {} // Keep the outstanding directory request alive.
    }
    // Record only sizes and creation times during startup, never replay history.
    void Baseline(const fs::path& dir, unsigned depth = 0) {
        if (!Active() || !LocalDirectory(dir)) return;
        WIN32_FIND_DATAW data{};
        const auto filter = dir / (depth == 3 ? L"rollout-*.jsonl" : L"*");
        const HANDLE search = FindFirstFileExW(filter.c_str(), FindExInfoBasic, &data,
                                               FindExSearchNameMatch, nullptr, 0);
        if (search == INVALID_HANDLE_VALUE) return;
        struct Close { HANDLE handle; ~Close() { FindClose(handle); } } close{search};
        do {
            if (!Active()) break;
            if (data.dwFileAttributes & Unsafe) continue;
            const std::wstring_view name(data.cFileName);
            if (depth < 3) {
                if ((data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) && name.size() == (depth ? 2u : 4u) &&
                    name.find_first_not_of(L"0123456789") == name.npos) Baseline(dir / data.cFileName, depth + 1);
            } else if (!(data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY)) {
                const auto size = (std::uint64_t(data.nFileSizeHigh) << 32) | data.nFileSizeLow;
                auto file = dir / data.cFileName;
                positions[file.native()] = Position{size, Millis(data.ftCreationTime)};
                Remember(file.native(), Millis(data.ftLastWriteTime));
            }
        } while (FindNextFileW(search, &data));
    }

    void Watch() {
        auto home = Env(L"CODEX_HOME");
        if (home.empty()) {
            home = Env(L"USERPROFILE");
            if (home.empty()) return;
            home += L"\\.codex";
        }
        const auto root = fs::path(home).make_preferred() / L"sessions";
        if (!LocalDirectory(root)) return;
        Handle dir(CreateFileW(root.c_str(), FILE_LIST_DIRECTORY, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                   nullptr, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OVERLAPPED, nullptr));
        Handle ready(CreateEventW(nullptr, TRUE, FALSE, nullptr));
        if (dir.value == INVALID_HANDLE_VALUE || !ready.value) return;
        const std::wregex rollout(LR"(\d{4}\\\d{2}\\\d{2}\\rollout-\d{4}-\d{2}-\d{2}T\d{2}-\d{2}-\d{2}(\.\d+)?-[\da-f]{8}-[\da-f]{4}-[\da-f]{4}-[\da-f]{4}-[\da-f]{12}(_[\da-f]{8}-[\da-f]{4}-[\da-f]{4}-[\da-f]{4}-[\da-f]{12})?\.jsonl)",std::regex::icase);
        positions.clear();
        since = Now();
        Baseline(root);
        const HANDLE events[] = {wake.value, ready.value};
        alignas(DWORD) unsigned char buffer[32768]{};
        auto nextPoll = GetTickCount64() + 850;
        while (Active()) {
            OVERLAPPED io{};
            io.hEvent = ready.value;
            ResetEvent(ready.value);
            constexpr DWORD changes = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;
            if (!ReadDirectoryChangesW(dir.value, buffer, sizeof(buffer), TRUE, changes, nullptr, &io, nullptr)) return;
            watching.store(epoch);
            DWORD count = 0;
            DWORD signal = 0;
            for (;;) {
                const auto now = GetTickCount64();
                if (now < nextPoll) {
                    signal = WaitForMultipleObjects(2, events, FALSE, static_cast<DWORD>(nextPoll - now));
                    if (signal != WAIT_TIMEOUT) break;
                }
                Poll(root, rollout);
                nextPoll = GetTickCount64() + 850;
            }
            if (signal != WAIT_OBJECT_0 + 1) {
                CancelIoEx(dir.value, &io);
                GetOverlappedResult(dir.value, &io, &count, TRUE);
                continue;
            }
            if (!GetOverlappedResult(dir.value, &io, &count, FALSE)) return;
            if (!count) { Baseline(root); continue; }
            for (DWORD at = 0; Active() && count - at >= 12;) {
                const auto* record = reinterpret_cast<const FILE_NOTIFY_INFORMATION*>(buffer + at);
                if (record->FileNameLength > count - at - 12) break;
                if (record->Action == FILE_ACTION_ADDED || record->Action == FILE_ACTION_MODIFIED ||
                    record->Action == FILE_ACTION_RENAMED_NEW_NAME) {
                    std::wstring relative(record->FileName, record->FileNameLength / sizeof(wchar_t));
                    if (relative.size() < 160 && std::regex_match(relative, rollout)) {
                        const auto path = root / relative;
                        Remember(path.native(), Now());
                        Update(path);
                    }
                }
                if (record->NextEntryOffset < 12 || record->NextEntryOffset > count - at) break;
                at += record->NextEntryOffset;
            }
        }
    }
    void Run() {
        while (!stopping) {
            epoch = generation.load();
            if (epoch % 2) {
                WaitForSingleObject(wake.value, 0);
                if (!Active()) continue;
                try { Watch(); } catch (...) {}
                watching.store(0);
                positions.clear();
                recent.clear();
                seen.clear();
                recentQuestions.clear();
                if (Active()) WaitForSingleObject(wake.value, 5000);
            } else WaitForSingleObject(wake.value, INFINITE);
        }
    }
};

CodexNotices::CodexNotices() : impl_(std::make_unique<Impl>()) {}
CodexNotices::~CodexNotices() { Shutdown(); }
void CodexNotices::Configure(bool enabled, bool preview) {
    auto& state = *impl_;
    std::lock_guard guard(state.mutex);
    const auto mode = enabled ? (preview ? 3u : 1u) : 0u;
    const auto previous = state.generation.load();
    if (!state.wake.value || state.stopping || (previous & 3u) == mode) return;
    if (enabled && !state.worker.joinable()) {
        try { state.worker = std::thread([&state] { state.Run(); }); } catch (...) { return; }
    }
    // Every mode change invalidates queued content and re-establishes a
    // baseline. Enabling previews never replays older private messages.
    state.generation = ((previous + 4) & ~std::uint64_t{3}) | mode;
    state.queue.clear();
    SetEvent(state.wake.value);
}
bool CodexNotices::Ready() const {
    const auto current=impl_->generation.load();
    return !impl_->stopping&&(current%2)!=0&&impl_->watching.load()==current;
}
void CodexNotices::Shutdown() {
    auto& state = *impl_;
    if (state.stopping.exchange(true)) return;
    if (state.wake.value) SetEvent(state.wake.value);
    if (state.worker.joinable()) state.worker.join();
    state.queue.clear();
}
std::vector<platform::windows::ReceivedIslandNotification> CodexNotices::Drain() {
    std::vector<Notice> result;
    std::lock_guard guard(impl_->mutex);
    result.swap(impl_->queue);
    return result;
}
} // namespace lume::shell
