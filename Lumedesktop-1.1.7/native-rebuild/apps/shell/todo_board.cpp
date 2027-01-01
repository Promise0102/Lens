#include "apps/shell/todo_board.h"
#include "core/todo/task_port.h"
#include "platform/windows/text_util.h"

namespace lume::shell {
namespace {
using namespace todo::bridge;
struct Board {
    Slice<View> views;
    const Port* port;
    todo::Millis now;
    bool writable;
};
struct Reply {
    Text result, error;
    std::uint32_t requestId;
};
static_assert(sizeof(Board) == 40 && sizeof(Reply) == 40);
struct Snapshot {
    todo::RepositorySnapshot state;
    Port port;
    std::vector<std::vector<Step>> steps;
    std::vector<View> views;

    explicit Snapshot(TodoSession* session)
        : state(session ? session->Read() : todo::RepositorySnapshot{}),
          port{session ? &session->Time() : nullptr}, steps(state.tasks.size()) {
        views.reserve(state.tasks.size());
        for (const auto& task : state.tasks) views.emplace_back(task, steps[views.size()]);
    }
    Board Borrow() const {
        return {Slice<View>(views), port.context ? &port : nullptr,
                platform::windows::WindowsLocalTime::NowMillis(), state.writable};
    }
};
struct Host {
    TodoSession* todos;
    const TodoBoard::Open& open;
    const todo::Scope& scope;
};
bool OpenEditor(Host* host, Text id, calendar::Date day) {
    try {
        if (!host->open) return false;
        host->open(id.Copy(), day);
        return true;
    } catch (...) { return false; }
}
todo::Error Dispatch(Host* host, todo::CommandType type, Text id, const Edit* patch) {
    try {
        todo::Command command{host->scope, type, id.Copy(), {}};
        patch->Apply(command.patch);
        return host->todos->Dispatch(command).error;
    } catch (...) { return todo::Error::WriteFailed; }
}
extern "C" {
bool lens_board_state(const Board*, Text, Text, std::uint32_t, std::string*, decltype(&storage::Output));
bool lens_board_command(const Board*, Text, Host*, decltype(&OpenEditor), decltype(&Dispatch), Reply*);
}
} // namespace
std::wstring TodoBoard::State(std::string_view result, std::string_view error, std::uint32_t requestId) const {
    const Snapshot snapshot(todos_);
    const auto board = snapshot.Borrow();
    std::string output;
    if (!lens_board_state(&board, Text(result), Text(error), requestId, &output, storage::Output)) return {};
    return text::Wide(output);
}
std::optional<std::wstring> TodoBoard::Handle(std::wstring_view raw) {
    if (raw.find(L"todo-board") == std::wstring_view::npos) return std::nullopt;
    const auto input = text::Utf8(raw);
    const Snapshot snapshot(todos_);
    const auto board = snapshot.Borrow();
    Host host{todos_, open_, snapshot.state.scope};
    Reply reply{};
    if (!lens_board_command(&board, Text(input), &host, OpenEditor, Dispatch, &reply)) return std::nullopt;
    return State(reply.result.Copy(), reply.error.Copy(), reply.requestId);
}
} // namespace lume::shell
