#include "core/todo/todo_sheet.h"
#include "core/todo/task_port.h"

namespace lume::todo {
namespace {
using namespace bridge;
bool Apply(TaskPatch* patch, const Edit* edit) {
    try { edit->Apply(*patch); return true; } catch (...) { return false; }
}
extern "C" {
const char* lens_sheet_error(Error);
bool lens_sheet_date(calendar::Date, std::string*, decltype(&storage::Output));
bool lens_sheet_row(const View*, Port, std::string*, decltype(&storage::Output));
const char* lens_sheet_patch(Text, const Schedule*, bool, Port, Millis, TaskPatch*, decltype(&Apply));
}
} // namespace

const char* SheetErrorName(Error error) { return lens_sheet_error(error); }
std::string SheetDate(calendar::Date day) {
    std::string text;
    lens_sheet_date(day, &text, storage::Output);
    return text;
}
nlohmann::json SheetRow(const TaskView& task, const ILocalTimePort& time) {
    std::vector<Step> steps;
    const View view(task, steps);
    std::string text;
    if (!lens_sheet_row(&view, {&time}, &text, storage::Output)) return nullptr;
    return nlohmann::json::parse(text);
}
std::string ReadSheetPatch(const nlohmann::json& fields, const TaskView* existing, bool creating,
                           const ILocalTimePort& time, Millis now, TaskPatch& out) {
    const auto text = fields.dump(-1, ' ', false, nlohmann::json::error_handler_t::strict);
    return lens_sheet_patch(Text(text), existing ? Ptr(existing->schedule) : nullptr, creating, {&time}, now,
                            &out, Apply);
}
} // namespace lume::todo
