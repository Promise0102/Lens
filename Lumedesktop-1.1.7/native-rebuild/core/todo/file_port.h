#pragma once
#include "core/settings/file_store.h"
#include <limits>
#include <string_view>
#include <vector>

namespace lume::storage {
struct Text {
    const char* data = nullptr;
    std::size_t size = 0;
    Text() = default;
    explicit Text(std::string_view value) : data(value.data()), size(value.size()) {}
    std::string Copy() const { return size ? std::string(data, size) : std::string{}; }
};
template <class T> struct Slice {
    const T* data = nullptr;
    std::size_t count = 0;
    Slice() = default;
    explicit Slice(const std::vector<T>& v) : data(v.data()), count(v.size()) {}
};
inline bool Output(std::string* out, Text text) {
    try { *out = text.Copy(); return true; } catch (...) { return false; }
}
// Each call borrows the host's file store. The read buffer stays alive until
// the next read or the end of the call. No exception may unwind through Rust.
struct FileBuffer {
    settings::IFileStore& files;
    std::string bytes;
};
struct Files {
    FileBuffer* ctx;
    int (*exists)(FileBuffer*, Text) = [](FileBuffer* p, Text path) {
        try { return int(p->files.Exists(path.Copy())); } catch (...) { return -1; }
    };
    bool (*read)(FileBuffer*, Text, std::size_t, Text*) = [](FileBuffer* p, Text path, std::size_t limit, Text* out) {
        try {
            if (limit == std::numeric_limits<std::size_t>::max()) {
                if (!p->files.Read(path.Copy(), p->bytes)) return false;
            } else if (!p->files.ReadBounded(path.Copy(), limit, p->bytes)) return false;
            *out = Text(p->bytes);
            return true;
        } catch (...) { return false; }
    };
    bool (*write)(FileBuffer*, Text, Text) = [](FileBuffer* p, Text path, Text value) {
        try { return p->files.Write(path.Copy(), value.Copy()); } catch (...) { return false; }
    };
    bool (*rename)(FileBuffer*, Text, Text) = [](FileBuffer* p, Text from, Text to) {
        try { return p->files.Rename(from.Copy(), to.Copy()); } catch (...) { return false; }
    };
    bool (*remove)(FileBuffer*, Text) = [](FileBuffer* p, Text path) {
        try { return p->files.Remove(path.Copy()); } catch (...) { return false; }
    };
};
static_assert(sizeof(Text) == 16 && sizeof(Slice<Text>) == 16 && sizeof(Files) == 48);
} // namespace lume::storage
