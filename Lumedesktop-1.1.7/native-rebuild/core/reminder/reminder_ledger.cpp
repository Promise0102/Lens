#include "core/reminder/reminder_ledger.h"

namespace lume::reminder {
namespace {
struct Entry {
    const char* data;
    std::size_t length;
    todo::Millis at;
    std::size_t index;
    Entry(const std::string& id, todo::Millis time, std::size_t source = 0)
        : data(id.data()), length(id.size()), at(time), index(source) {}
};
struct Forecast {
    std::size_t expired = 0, count = 0;
    todo::Millis next = 0;
    bool hasNext = false;
};
struct Store {
    settings::IFileStore& files;
    const std::string& path;
    static ErrorCode Save(Store* store, const char* data, std::size_t len) {
        auto& files = store->files;
        const auto& path = store->path;
        bool committed = false;
        try {
            const std::string encoded(data, len);
            if (!files.Write(path + ".tmp", encoded)) {
                files.Remove(path + ".tmp");
                return ErrorCode::WriteFailed;
            }
            if (!files.Rename(path + ".tmp", path)) {
                files.Remove(path + ".tmp");
                return ErrorCode::ReplaceFailed;
            }
            committed = true;
            if (!files.Write(path + ".bak.tmp", encoded)) {
                files.Remove(path + ".bak.tmp");
                return ErrorCode::BackupWriteFailed;
            }
            if (!files.Rename(path + ".bak.tmp", path + ".bak")) {
                files.Remove(path + ".bak.tmp");
                return ErrorCode::BackupReplaceFailed;
            }
            return ErrorCode::None;
        } catch (...) {
            return committed ? ErrorCode::BackupWriteFailed : ErrorCode::WriteFailed;
        }
    }
};
static_assert(sizeof(Entry) == 32 && sizeof(Forecast) == 32);
extern "C" {
History* lens_history_new();
void lens_history_drop(History*);
ErrorCode lens_history_decode(History*, const char*, std::size_t);
bool lens_history_has(const History*, Entry);
void lens_history_plan(const History*, Entry*, std::size_t, todo::Millis, Forecast*);
bool lens_history_mark(History*, const Entry*, std::size_t, Store*, decltype(&Store::Save), ErrorCode*);
}
ErrorCode Read(settings::IFileStore& files, const std::string& path, History* out) {
    std::string text;
    if (!files.Read(path, text)) return ErrorCode::ReadFailed;
    return lens_history_decode(out, text.data(), text.size());
}
} // namespace
ReminderLedger::ReminderLedger(settings::IFileStore& files, std::string path)
    : files_(files), path_(std::move(path)), handled_(lens_history_new(), lens_history_drop) {}
bool ReminderLedger::Load() {
    ready_ = false;
    if (path_.empty()) {
        error_ = ErrorCode::InvalidPath;
        return false;
    }
    decltype(handled_) candidate(lens_history_new(), lens_history_drop);
    const bool primary = files_.Exists(path_);
    const bool backup = files_.Exists(path_ + ".bak");
    error_ = primary ? Read(files_, path_, candidate.get()) : ErrorCode::None;
    if (error_ == ErrorCode::UnsupportedVersion || error_ == ErrorCode::ReadFailed)
        return false;
    if ((!primary || error_ != ErrorCode::None) && backup) {
        error_ = Read(files_, path_ + ".bak", candidate.get());
        if (error_ != ErrorCode::None)
            return false;
        error_ = ErrorCode::BackupRecovered;
    } else if (error_ != ErrorCode::None) {
        return false;
    }
    handled_ = std::move(candidate);
    ready_ = true;
    return true;
}
bool ReminderLedger::Ready() const { return ready_; }
ErrorCode ReminderLedger::Error() const { return error_; }
bool ReminderLedger::Handled(const Key& key) const {
    return ready_ && lens_history_has(handled_.get(), {key.taskId, key.at});
}
Plan ReminderLedger::Evaluate(const todo::RepositorySnapshot& snapshot, todo::Millis now) const {
    Plan plan;
    if (!ready_) return plan;
    std::vector<Entry> rows;
    for (std::size_t i = 0; i < snapshot.tasks.size(); ++i) {
        const auto& task = snapshot.tasks[i];
        if (!task.completed && !task.deletedAt && task.reminderAt && !task.id.empty())
            rows.emplace_back(task.id, *task.reminderAt, i);
    }
    Forecast result;
    lens_history_plan(handled_.get(), rows.data(), rows.size(), now, &result);
    if (result.hasNext) plan.nextAt = result.next;
    for (std::size_t i = 0; i < result.count; ++i) {
        const auto& task = snapshot.tasks[rows[i].index];
        if (i < result.expired) plan.expired.push_back({task.id, rows[i].at});
        else plan.due.push_back(task);
    }
    return plan;
}
bool ReminderLedger::MarkHandled(const std::vector<Key>& keys) {
    if (!ready_) return false;
    std::vector<Entry> rows;
    rows.reserve(keys.size());
    for (const auto& key : keys) rows.emplace_back(key.taskId, key.at);
    Store store{files_, path_};
    return lens_history_mark(handled_.get(), rows.data(), rows.size(), &store, Store::Save, &error_);
}
} // namespace lume::reminder
