#include "core/todo/todo_repository.h"
#include "core/todo/task_port.h"
#include <mutex>

namespace lume::todo {
namespace {
using namespace bridge;
struct Repository;
struct Header {
    Text key;
    std::uint64_t generation;
    std::int64_t revision;
    std::size_t outbox, count;
    Warning warning;
    bool writable;
};
struct Request {
    Text key;
    std::uint64_t generation;
    CommandType type;
    Text id;
    Edit patch;
};
static_assert(sizeof(Header) == 56 && sizeof(Request) == 136);
struct IdBuffer {
    TodoRepository::IdFactory& factory;
    std::string value;
};
bool Generate(IdBuffer* buffer, Text* out) {
    try {
        if (!buffer->factory) return false;
        buffer->value = buffer->factory();
        *out = Text(buffer->value);
        return true;
    } catch (...) { return false; }
}
bool Begin(RepositorySnapshot* s, const Header* h) {
    try {
        s->scope = {h->key.Copy(), h->generation};
        s->writable = h->writable;
        s->revision = h->revision;
        s->outboxCount = h->outbox;
        s->warning = h->warning;
        s->tasks.reserve(h->count);
        return true;
    } catch (...) { return false; }
}
bool Append(RepositorySnapshot* s, const View* view) {
    try { s->tasks.push_back(view->Copy()); return true; } catch (...) { return false; }
}
extern "C" {
bool lens_todo_account(Text);
Repository* lens_todo_new(Text, bool);
void lens_todo_free(Repository*);
bool lens_todo_snapshot(const Repository*, RepositorySnapshot*, decltype(&Begin), decltype(&Append));
Error lens_todo_switch(Repository*, Text, storage::Files*, Port, LoadSource*);
Error lens_todo_dispatch(Repository*, const Request*, Millis, Port, const storage::Files*, IdBuffer*,
                         decltype(&Generate), bool*);
}
} // namespace

struct TodoRepository::Impl {
    settings::IFileStore& files;
    Port port;
    IdFactory ids;
    std::unique_ptr<Repository, decltype(&lens_todo_free)> repo;
    // A single lock spans both the Rust operation and its UI snapshot.
    std::mutex mutex;

    Impl(settings::IFileStore& f, const ILocalTimePort& t, const std::string& base, IdFactory i, bool sync)
        : files(f), port{&t}, ids(std::move(i)), repo(lens_todo_new(Text(base), sync), lens_todo_free) {}
    RepositorySnapshot Snapshot() const {
        RepositorySnapshot out;
        if (!lens_todo_snapshot(repo.get(), &out, Begin, Append)) throw std::bad_alloc();
        return out;
    }
};
TodoRepository::TodoRepository(settings::IFileStore& files, const ILocalTimePort& time, std::string base,
                               IdFactory ids, bool enqueueSync)
    : impl_(std::make_unique<Impl>(files, time, base, std::move(ids), enqueueSync)) {}
TodoRepository::~TodoRepository() = default;
bool TodoRepository::ValidAccountKey(const std::string& key) noexcept { return lens_todo_account(Text(key)); }
RepositorySnapshot TodoRepository::Read() const {
    std::lock_guard<std::mutex> guard(impl_->mutex);
    return impl_->Snapshot();
}
LoadResult TodoRepository::SwitchAccount(const std::string& key) {
    auto& p = *impl_;
    std::lock_guard<std::mutex> guard(p.mutex);
    storage::FileBuffer buffer{p.files, {}};
    storage::Files files{&buffer};
    LoadResult result;
    result.error = lens_todo_switch(p.repo.get(), Text(key), &files, p.port, &result.source);
    result.snapshot = p.Snapshot();
    return result;
}
CommandResult TodoRepository::Dispatch(const Command& command, Millis now) {
    auto& p = *impl_;
    std::lock_guard<std::mutex> guard(p.mutex);
    storage::FileBuffer buffer{p.files, {}};
    storage::Files files{&buffer};
    IdBuffer ids{p.ids, {}};
    std::vector<Step> steps;
    const Request request{Text(command.scope.accountKey), command.scope.generation, command.type, Text(command.id),
                          Edit(command.patch, steps)};
    CommandResult result;
    result.error = lens_todo_dispatch(p.repo.get(), &request, now, p.port, &files, &ids, Generate, &result.committed);
    result.ok = result.error == Error::None;
    result.changed = result.committed;
    result.snapshot = p.Snapshot();
    result.warning = result.snapshot.warning;
    return result;
}
} // namespace lume::todo
