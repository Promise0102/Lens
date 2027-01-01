#pragma once
#include "core/widget/widget_preferences_store.h"
#include <cstddef>
#include <string_view>

namespace lume::widget::bridge {
static_assert(sizeof(Preferences)==32 && offsetof(Preferences,panelColor)==8 &&
              offsetof(Preferences,acrylic)==28 && sizeof(Limits)==28);
// All byte spans are borrowed for the synchronous call only. A callback copies
// the result into its caller's allocator before returning across the ABI.
struct Str {
    const char* data;
    std::size_t size;
    std::string_view View() const { return size ? std::string_view(data, size) : std::string_view{}; }
    std::string Copy() const { return std::string(View()); }
};
inline Str Text(std::string_view s) { return {s.data(), s.size()}; }
struct Sink {
    void* context;
    bool (*write)(void*, Str);
    bool Send(std::string_view value) const { return write(context, Text(value)); }
};
inline Sink To(std::string& result) {
    return {&result, [](void* context, Str s) noexcept {
        try { *static_cast<std::string*>(context) = s.View(); return true; }
        catch (...) { return false; }
    }};
}
using Store=settings::IFileStore;
struct Files {
    Store* ctx;
    bool (*exists)(Store*,Str);
    bool (*read)(Store*,Str,std::size_t,Sink);
    bool (*write)(Store*,Str,Str);
    bool (*rename)(Store*,Str,Str);
    void (*remove)(Store*,Str);
};
inline Files Port(Store& store) {
    return {&store,
        [](Store* s,Str p) noexcept {
            try {return s->Exists(p.Copy());} catch (...) {return false;}
        },
        [](Store* s,Str p,std::size_t limit,Sink out) noexcept {
            try {
                std::string text;
                if(!s->ReadBounded(p.Copy(),limit,text))return false;
                // Undecodable bytes are corrupt, but still isolatable via Rename.
                return out.Send(text)||out.Send({});
            } catch (...) {return false;}
        },
        [](Store* s,Str p,Str text) noexcept {
            try {return s->Write(p.Copy(),text.Copy());} catch (...) {return false;}
        },
        [](Store* s,Str a,Str b) noexcept {
            try {return s->Rename(a.Copy(),b.Copy());} catch (...) {return false;}
        },
        [](Store* s,Str p) noexcept {
            try {s->Remove(p.Copy());} catch (...) {}
        }};
}
}
