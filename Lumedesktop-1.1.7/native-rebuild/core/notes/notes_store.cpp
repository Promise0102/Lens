#include "core/notes/notes_store.h"
#include "core/todo/file_port.h"
#include <algorithm>

namespace lume::notes {
namespace {
using storage::Text;
using storage::Slice;
struct Row {
    Text id, title, body;
    Millis created, updated;
};
bool AppendNote(NotesState* state, const Row* note, bool pinned) {
    try {
        state->notes.push_back({note->id.Copy(), note->title.Copy(), note->body.Copy(), note->created, note->updated});
        if (pinned) state->pinnedId = state->notes.back().id;
        return true;
    } catch (...) { return false; }
}
bool AppendDesktop(NotesState* state, Text id, Text encoded) {
    try {
        NotesState::DesktopNote entry;
        entry.id = id.Copy();
        if (!widget::Decode(encoded.Copy(), entry.preferences, DesktopLimits)) return false;
        state->desktopNotes.push_back(std::move(entry));
        return true;
    } catch (...) { return false; }
}
struct Widget { Text id, preferences; };
struct Input {
    Slice<Row> notes;
    Text pinned;
    Slice<Widget> desktop;
    bool layoutKnown;
};
static_assert(sizeof(Row) == 64 && sizeof(Widget) == 32 && sizeof(Input) == 56);
struct Buffer {
    std::vector<Row> rows;
    std::vector<std::string> preferences;
    std::vector<Widget> desktop;
    std::optional<Input> Borrow(const NotesState& state) {
        rows.reserve(state.notes.size());
        for (const auto& note : state.notes)
            rows.push_back({Text(note.id), Text(note.title), Text(note.body), note.createdAt, note.updatedAt});
        if (state.desktopLayoutKnown) {
            preferences.resize(state.desktopNotes.size());
            for (const auto& entry : state.desktopNotes) {
                auto& encoded = preferences[desktop.size()];
                if (!widget::Encode(entry.preferences, encoded, DesktopLimits)) return {};
                desktop.push_back({Text(entry.id), Text(encoded)});
            }
        }
        return Input{Slice<Row>(rows), Text(state.pinnedId), Slice<Widget>(desktop), state.desktopLayoutKnown};
    }
};
extern "C" {
bool lens_notes_encode(const Input*, std::string*, decltype(&storage::Output));
LoadStatus lens_notes_load(storage::Files*, Text, NotesState*, decltype(&AppendNote), decltype(&AppendDesktop), bool*);
bool lens_notes_save(const storage::Files*, Text, const Input*);
bool lens_note_utf8(Text);
bool lens_note_id(Text);
bool lens_note_valid(const Row*);
std::size_t lens_note_count(Text);
std::size_t lens_note_preview(Text, std::size_t, char*);
bool lens_notes_decode(Text, NotesState*, decltype(&AppendNote), decltype(&AppendDesktop), bool*);
}
} // namespace
bool ValidUtf8(const std::string &text) noexcept { return lens_note_utf8(Text(text)); }
bool ValidId(const std::string &id) noexcept { return lens_note_id(Text(id)); }
bool ValidNote(const Note &note) noexcept {
    const Row row{Text(note.id), Text(note.title), Text(note.body), note.createdAt, note.updatedAt};
    return lens_note_valid(&row);
}
std::size_t CharacterCount(const std::string &text) noexcept { return lens_note_count(Text(text)); }
std::string Preview(const std::string &text, std::size_t maxCodePoints) {
    const auto capacity = maxCodePoints < text.size() / 4 ? maxCodePoints * 4 : text.size();
    std::string result(capacity, '\0');
    result.resize(lens_note_preview(Text(text), maxCodePoints, result.data()));
    return result;
}
std::string Encode(const NotesState& state) {
    Buffer buffer;
    std::string output;
    if (const auto input = buffer.Borrow(state))
        lens_notes_encode(&*input, &output, storage::Output);
    return output;
}
bool Decode(const std::string& text, NotesState& out) {
    NotesState candidate;
    if (!lens_notes_decode(Text(text), &candidate, AppendNote, AppendDesktop, &candidate.desktopLayoutKnown))
        return false;
    out = std::move(candidate);
    return true;
}
const Note *Find(const NotesState &state, const std::string &id) noexcept {
    for (const auto &note : state.notes)
        if (note.id == id)
            return &note;
    return nullptr;
}
const Note *Shown(const NotesState &state) noexcept {
    if (const auto pinned = Find(state, state.pinnedId))
        return pinned;
    return state.notes.empty() ? nullptr : &state.notes.front();
}
void SortByRecent(NotesState &state) {
    std::stable_sort(state.notes.begin(), state.notes.end(),
                     [](const Note &a, const Note &b) { return a.updatedAt > b.updatedAt; });
}
LoadStatus NotesStore::Load(NotesState& out) const {
    storage::FileBuffer buffer{files_, {}};
    storage::Files files{&buffer};
    NotesState candidate;
    const auto status = lens_notes_load(&files, Text(path_), &candidate, AppendNote, AppendDesktop,
                                        &candidate.desktopLayoutKnown);
    if (status != LoadStatus::Failed) out = std::move(candidate);
    return status;
}
bool NotesStore::Save(const NotesState& state) {
    storage::FileBuffer fileBuffer{files_, {}};
    storage::Files files{&fileBuffer};
    Buffer buffer;
    const auto input = buffer.Borrow(state);
    return input && lens_notes_save(&files, Text(path_), &*input);
}
} // namespace lume::notes
