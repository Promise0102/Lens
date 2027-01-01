#pragma once
#include "core/taskbar/taskbar_store.h"
#include <algorithm>
#include <array>

namespace lume::taskbar {
// Only bounded value types cross the Rust boundary. The adapter owns vectors,
// virtual interfaces, persistence paths and the caller's worker-thread affinity.
template<class T> struct Items {
    std::size_t count = 0;
    std::array<T,MaxTaskbars> items{};

    bool Copy(const std::vector<T>& input) {
        if (input.size() > items.size()) return false;
        count = input.size();
        std::copy(input.begin(), input.end(), items.begin());
        return true;
    }
    void Export(std::vector<T>& output) const {
        output.assign(items.data(), items.data()+count);
    }
};
struct JournalData {
    Preferences preferences;
    bool ownsAutoHide, originalAutoHide, ownsCore;
    Items<Appearance> appearances;
    Items<Visibility> hidden;

    Record Export() const {
        Record result;
        result.preferences=preferences;
        result.ownsAutoHide=ownsAutoHide;
        result.originalAutoHide=originalAutoHide;
        result.ownsCore=ownsCore;
        appearances.Export(result.appearances);
        hidden.Export(result.hiddenTaskbars);
        return result;
    }
    bool Copy(const Record& record) {
        preferences = record.preferences;
        ownsAutoHide = record.ownsAutoHide;
        originalAutoHide = record.originalAutoHide;
        ownsCore = record.ownsCore;
        return appearances.Copy(record.appearances) && hidden.Copy(record.hiddenTaskbars);
    }
};
static_assert(sizeof(JournalData)==3104 && MaxTaskbars==32 && MaxRecordBytes==16384);
} // namespace lume::taskbar
