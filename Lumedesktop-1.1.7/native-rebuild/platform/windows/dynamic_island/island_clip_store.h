#pragma once
#include "platform/windows/dynamic_island/island_tools_data.h"

// Borrow only immutable buffers through each Rust call. C++ still owns the
// shared image loaders, Direct2D bitmaps and encrypted I/O worker.
namespace lume::platform::windows::clip_store {
using Entries=std::deque<std::shared_ptr<const IslandClip>>;
struct Text {const wchar_t* ptr;std::size_t size;};
struct Bytes {const unsigned char* ptr;std::size_t size;};
struct Paths {const void* ctx;std::size_t size;Text (*read)(const void*,std::size_t) noexcept;};
struct Clip {
    std::uint64_t id;
    Text text;
    Paths files;
    Bytes image;
    std::size_t storedSize;
    std::uint64_t hash;
    unsigned kind,effect,imageType;
    bool external,thumbnail;
};
struct History {const void* ctx;std::size_t size;Clip (*read)(const void*,std::size_t) noexcept;};
struct Plan {std::uint64_t id;std::size_t keep;bool capture,admitted,externalize;};
struct Preferences {std::size_t limit,keep;};
struct Metadata {unsigned width,height,thumbWidth,thumbHeight;std::size_t thumbBytes;};
enum class Restore : unsigned {Skip,Stop,Inline,Decode,Sidecar};
struct Decision {Restore action;unsigned effect;std::size_t bytes;bool fits;};
enum class File : unsigned {Other,Temporary,Image};
struct Save {bool image,stored,metadata,migrate;};
struct Record {Clip clip;Metadata metadata;Bytes thumbnail;};
struct Archive {const void* ctx;std::size_t count;Record (*read)(const void*,std::size_t) noexcept;};
struct Target {
    void* ctx;
    bool (*admit)(void*,const Record*,Restore,bool) noexcept;
    bool (*stash)(void*,Text) noexcept;
};
static_assert(sizeof(Record)==136&&sizeof(Archive)==24&&sizeof(Target)==24);
static_assert(sizeof(Clip)==96&&sizeof(History)==24&&sizeof(Plan)==24&&sizeof(Decision)==24&&sizeof(Save)==4);
extern "C" {
extern const std::size_t lens_clip_max_image,lens_clip_max_path,lens_clip_max_files,lens_clip_disk_limit;
extern const std::size_t lens_clip_max_rows,lens_clip_stash_limit;
extern const unsigned lens_clip_schema;
bool lens_clip_encode(const Archive*,Paths,const void*,bool (*)(const void*,Bytes) noexcept) noexcept;
bool lens_clip_decode(Bytes,const Target*) noexcept;
bool lens_clip_files_valid(Paths) noexcept;
bool lens_clip_stash(Paths,Text) noexcept;
std::uint64_t lens_clip_hash(Bytes) noexcept;
bool lens_clip_same(const Clip*,const Clip*) noexcept;
std::size_t lens_clip_find(const History*,std::uint64_t) noexcept;
std::uint64_t lens_clip_migrate(const History*,std::uint64_t*) noexcept;
Plan lens_clip_remember(const History*,const Clip*,bool,std::size_t,std::uint64_t*,std::size_t*) noexcept;
Preferences lens_clip_preferences(const History*,bool,bool,std::size_t,std::size_t) noexcept;
Decision lens_clip_restore(const Clip*,const Metadata*,std::size_t,std::size_t) noexcept;
Save lens_clip_save(const Clip*) noexcept;
bool lens_clip_pending(std::size_t,std::size_t) noexcept;
File lens_clip_file(Text,std::uint64_t*) noexcept;
}

inline Text View(const std::wstring& text) noexcept {return {text.data(),text.size()};}
inline Paths View(const std::vector<std::wstring>& files) noexcept {
    return {files.data(),files.size(),[](const void* ctx,std::size_t i) noexcept {
        return View(static_cast<const std::wstring*>(ctx)[i]);
    }};
}
inline Clip View(const IslandClip& c) noexcept {
    return {c.id,View(c.text),View(c.files),{c.image.data(),c.image.size()},c.imageBytes,c.imageHash,
        static_cast<unsigned>(c.kind),c.effect,static_cast<unsigned>(c.imageType),!!c.loadImage,!!c.thumbnail};
}
inline History View(const Entries& entries) noexcept {
    return {&entries,entries.size(),[](const void* ctx,std::size_t i) noexcept {
        return View(*(*static_cast<const Entries*>(ctx))[i]);
    }};
}
inline Save Storage(const IslandClip& clip) noexcept {
    const auto row=View(clip);
    return lens_clip_save(&row);
}
} // namespace lume::platform::windows::clip_store
