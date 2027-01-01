#include "core/diagnostics/diagnostics.h"
#include "core/diagnostics/diagnostic_wire.h"

#include <filesystem>
#include <fstream>
#include <system_error>
#include <utility>

namespace lume::diagnostics {
namespace {
using wire::Text;
using wire::Copy;
struct EventInput {
    std::uint64_t at, firstAt;
    std::uint32_t repeatCount;
    Text operationId, module, kind, action, status, error, expected, actual;
};
static_assert(sizeof(EventInput) == 152);
static_assert(Collector::kSchemaVersion == 1 && Collector::kMaxEvents == 80 &&
              Collector::kMaxHealthEntries == 64 && Collector::kMaxFieldLength == 240 &&
              Collector::kMaxPersistedBytes == 256 * 1024);

// Serializing an in-memory JSON object erases the difference between
// signed and unsigned positive numbers. Only the latter are health counters.
bool IsUnsigned(const Json* message, const char* key, std::size_t length) noexcept {
    try {
        const auto it = message->find(std::string(key, length));
        return it != message->end() && it->is_number_unsigned();
    } catch (...) { return false; }
}

extern "C" {
int lens_diagnostic_command(Text) noexcept;
void lens_diagnostic_bound(Text, void*, decltype(&Copy)) noexcept;
DiagnosticState* lens_diagnostic_new() noexcept;
void lens_diagnostic_free(DiagnosticState*) noexcept;
bool lens_diagnostic_restore(DiagnosticState*, Text) noexcept;
void lens_diagnostic_clear(DiagnosticState*) noexcept;
std::uint64_t lens_diagnostic_revision(const DiagnosticState*) noexcept;
void lens_diagnostic_snapshot(const DiagnosticState*, void*, decltype(&Copy)) noexcept;
void lens_diagnostic_start(DiagnosticState*, Text, Text, void*, decltype(&Copy)) noexcept;
bool lens_diagnostic_event(DiagnosticState*, const EventInput*, bool) noexcept;
void lens_diagnostic_begin(DiagnosticState*, Text, std::uint64_t) noexcept;
bool lens_diagnostic_observe(DiagnosticState*, Text, bool, const Json*, decltype(&IsUnsigned), bool*) noexcept;
}

void RemoveIfExists(const std::filesystem::path& path) {
    std::error_code error;
    std::filesystem::remove(path, error);
}
}  // namespace

std::optional<Action> ParseCommand(std::wstring_view input) noexcept {
    if (input.empty() || input.size() > 512) return {};
    char ascii[512];
    for (std::size_t i = 0; i < input.size(); ++i) {
        if (input[i] > 127) return {};
        ascii[i] = static_cast<char>(input[i]);
    }
    switch (lens_diagnostic_command(std::string_view(ascii, input.size()))) {
        case 0: return Action::Snapshot;
        case 1: return Action::Clear;
        default: return {};
    }
}

Collector::Collector(std::string path)
    : path_(std::move(path)), state_(lens_diagnostic_new(), lens_diagnostic_free) {
    storageAvailable_ = LoadLocked();
}

void Collector::SetPath(std::string path) {
    std::lock_guard<std::mutex> lock(mutex_);
    path_ = std::move(path);
    state_.reset(lens_diagnostic_new());
    storageAvailable_ = LoadLocked();
}

std::string Collector::BoundedText(std::string_view value) {
    std::string result;
    lens_diagnostic_bound(value, &result, Copy);
    return result;
}

std::string Collector::StartOperation(std::string_view module, std::string_view action) {
    std::lock_guard<std::mutex> lock(mutex_);
    std::string id;
    lens_diagnostic_start(state_.get(), module, action, &id, Copy);
    return id;
}

void Collector::BeginConfiguration(std::string_view module, std::uint64_t revision) {
    std::lock_guard<std::mutex> lock(mutex_);
    lens_diagnostic_begin(state_.get(), module, revision);
}

bool Collector::CompleteOperation(std::string_view operationId, std::string_view status,
                                  std::string_view module, std::string_view action,
                                  std::string_view expected, std::string_view actual,
                                  std::string_view error) {
    const EventInput event{0, 0, 1, operationId, module, std::string_view{}, action, status, error, expected, actual};
    std::lock_guard<std::mutex> lock(mutex_);
    if (lens_diagnostic_event(state_.get(), &event, true)) storageAvailable_ = PersistLocked();
    return true;
}

bool Collector::RecordEvent(Event event) {
    const EventInput input{event.at, event.firstAt, event.repeatCount, event.operationId, event.module,
                           event.kind, event.action, event.status, event.error, event.expected, event.actual};
    std::lock_guard<std::mutex> lock(mutex_);
    if (!lens_diagnostic_event(state_.get(), &input, false)) return false;
    storageAvailable_ = PersistLocked();
    return true;
}

bool Collector::RecordMessage(std::string_view message) {
    if (message.empty() || message.size() > kMaxMessageBytes) return false;
    return Observe(message, false);
}

bool Collector::RecordMessage(const Json& message) {
    if (!message.is_object()) return false;
    return Observe(message.dump(-1, ' ', false, Json::error_handler_t::replace), false, &message);
}

bool Collector::Observe(std::string_view message, bool configure, const Json* native) {
    std::lock_guard<std::mutex> lock(mutex_);
    bool changed = false;
    if (!lens_diagnostic_observe(state_.get(), message, configure, native, IsUnsigned, &changed)) return false;
    if (changed) storageAvailable_ = PersistLocked();
    return true;
}

std::string Collector::SnapshotLocked() const {
    std::string bytes;
    lens_diagnostic_snapshot(state_.get(), &bytes, Copy);
    return bytes;
}

Json Collector::Snapshot() const {
    std::lock_guard<std::mutex> lock(mutex_);
    auto result = Json::parse(SnapshotLocked());
    result["available"] = true;
    result["storage"] = path_.empty() ? "unavailable" : (storageAvailable_ ? "ready" : "failed");
    return result;
}

std::string Collector::SnapshotText() const {
    return Snapshot().dump(-1, ' ', false, Json::error_handler_t::replace);
}

bool Collector::Clear() {
    std::lock_guard<std::mutex> lock(mutex_);
    lens_diagnostic_clear(state_.get());
    storageAvailable_ = PersistLocked();
    return storageAvailable_;
}

std::string Collector::StorageStatus() const {
    std::lock_guard<std::mutex> lock(mutex_);
    if (path_.empty()) return "unavailable";
    return storageAvailable_ ? "ready" : "failed";
}

std::uint64_t Collector::Revision() const {
    std::lock_guard<std::mutex> lock(mutex_);
    return lens_diagnostic_revision(state_.get());
}

bool Collector::LoadLocked() {
    if (path_.empty()) return true;
    const auto target = std::filesystem::u8path(path_);
    std::error_code existsError;
    const bool exists = std::filesystem::exists(target, existsError);
    if (existsError) return false;
    if (!exists) return true;
    std::ifstream input(target, std::ios::binary | std::ios::ate);
    if (!input) return false;
    const auto length = input.tellg();
    if (length < 0 || static_cast<std::uint64_t>(length) > kMaxPersistedBytes) return false;
    std::string bytes(static_cast<std::size_t>(length), '\0');
    input.seekg(0);
    if (!bytes.empty() && !input.read(bytes.data(), static_cast<std::streamsize>(bytes.size()))) return false;
    return lens_diagnostic_restore(state_.get(), bytes);
}

bool Collector::PersistLocked() const {
    if (path_.empty()) return true;
    const auto target = std::filesystem::u8path(path_);
    const auto temporary = std::filesystem::u8path(path_ + ".tmp");
    const auto backup = std::filesystem::u8path(path_ + ".bak");
    std::error_code error;
    if (!target.parent_path().empty()) {
        std::filesystem::create_directories(target.parent_path(), error);
        if (error) return false;
    }
    const auto bytes = SnapshotLocked();
    if (bytes.empty() || bytes.size() > kMaxPersistedBytes) return false;
    {
        std::ofstream output(temporary, std::ios::binary | std::ios::trunc);
        if (!output) return false;
        output.write(bytes.data(), static_cast<std::streamsize>(bytes.size()));
        output.flush();
        if (!output) {
            RemoveIfExists(temporary);
            return false;
        }
    }
    RemoveIfExists(backup);
    error.clear();
    const bool hasTarget = std::filesystem::exists(target, error);
    if (error) {
        RemoveIfExists(temporary);
        return false;
    }
    if (hasTarget) {
        std::filesystem::rename(target, backup, error);
        if (error) {
            RemoveIfExists(temporary);
            return false;
        }
    }
    std::filesystem::rename(temporary, target, error);
    if (error) {
        RemoveIfExists(temporary);
        std::error_code restoreError;
        if (std::filesystem::exists(backup, restoreError) && !restoreError)
            std::filesystem::rename(backup, target, restoreError);
        return false;
    }
    RemoveIfExists(backup);
    return true;
}

}  // namespace lume::diagnostics
