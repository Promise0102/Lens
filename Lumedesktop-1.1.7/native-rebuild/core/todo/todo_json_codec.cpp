#include "core/todo/todo_json_codec.h"
#include "core/todo/task_port.h"

namespace lume::todo {
namespace {
using namespace bridge;
bool Begin(TodoState* state, std::int64_t revision, bool inlined, Text metadata) {
    try {
        state->revision = revision;
        state->inlineOutbox = inlined;
        state->preservedJson = metadata.Copy();
        return true;
    } catch (...) { return false; }
}
bool Append(TodoState* state, const Record* record) {
    try { state->tasks.push_back(record->Copy()); return true; } catch (...) { return false; }
}
bool OperationRow(TodoState* state, Text value, Text id) {
    try {
        state->outbox.push_back(value.Copy());
        if (id.data) state->outboxIds.push_back(id.Copy());
        return true;
    } catch (...) { return false; }
}
extern "C" {
Error lens_todo_decode(Text, Port, TodoState*, decltype(&Begin), decltype(&Append), decltype(&OperationRow));
Error lens_todo_sidecar(Text, TodoState*, decltype(&OperationRow));
Error lens_todo_encode(std::int64_t, Text, Slice<Record>, Slice<Text>, std::string*, decltype(&storage::Output));
Error lens_todo_operation(const Record*, Text, bool, Millis, std::string*, decltype(&storage::Output));
}
} // namespace
Error TodoJsonCodec::Decode(const std::string& text, TodoState& out, const ILocalTimePort& port) const {
    TodoState candidate;
    const auto error = lens_todo_decode(Text(text), {&port}, &candidate, Begin, Append, OperationRow);
    if (error == Error::None) out = std::move(candidate);
    return error;
}
Error TodoJsonCodec::Encode(const TodoState& state, std::string& out) const {
    std::vector<Buffer> buffers(state.tasks.size());
    std::vector<Record> records;
    records.reserve(state.tasks.size());
    for (const auto& task : state.tasks) records.emplace_back(task, buffers[records.size()]);
    std::vector<Text> operations;
    for (const auto& op : state.outbox) operations.emplace_back(op);
    return lens_todo_encode(state.revision, Text(state.preservedJson), Slice<Record>(records),
                            Slice<Text>(operations), &out, storage::Output);
}
Error TodoJsonCodec::DecodeSidecar(const std::string& text, std::vector<std::string>& out,
                                   std::vector<std::string>& ids) const {
    TodoState candidate;
    const auto error = lens_todo_sidecar(Text(text), &candidate, OperationRow);
    if (error == Error::None) {
        out = std::move(candidate.outbox);
        ids = std::move(candidate.outboxIds);
    }
    return error;
}
Error TodoJsonCodec::Operation(const TaskRecord& task, const std::string& id, bool deleted, Millis now,
                               std::string& out) const {
    Buffer buffer;
    const Record record(task, buffer);
    return lens_todo_operation(&record, Text(id), deleted, now, &out, storage::Output);
}
} // namespace lume::todo
