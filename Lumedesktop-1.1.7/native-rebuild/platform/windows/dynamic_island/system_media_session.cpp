#include "platform/windows/dynamic_island/system_media_session.h"
#include "platform/windows/dynamic_island/playback_wake.h"
#include <new>

namespace lume::platform::windows {
namespace {
using Media = dynamic_island::Media;
using Action = dynamic_island::Action;
using Caps = system_media::Capabilities;
using Port = std::shared_ptr<PlaybackWake>;
template<class T> struct Slice { const T* data; std::size_t count; };
struct SnapshotView {
    std::uint64_t session;
    Slice<char> id, app, artwork;
    Slice<wchar_t> title, artist;
    double position, duration;
    Caps caps;
    bool playing, known, canToggle;
};
static_assert(sizeof(Caps)==16 && sizeof(SnapshotView)==128);
using Emit = void (*)(void*, const SnapshotView*);
extern "C" {
    void* lens_smtc_new();
    void lens_smtc_free(void*);
    void lens_smtc_wake(void*, std::uintptr_t, bool(*)(std::uintptr_t, unsigned));
    void lens_smtc_snapshot(void*, bool, void*, Emit);
    bool lens_smtc_control(void*, unsigned, std::uint64_t, const char*, std::size_t, double, void*, Emit);
    Caps lens_smtc_caps(void*, std::uint64_t, const char*, std::size_t);
}

bool Notify(std::uintptr_t owner, unsigned op) noexcept {
    const auto port = reinterpret_cast<Port*>(owner);
    if (op == 2) { delete port; return false; }
    if (op == 0) return (*port)->Enabled();
    (*port)->Changed();
    return true;
}

// Borrowed buffers are valid only during this synchronous call, never across
// a window callback or after the worker publishes its next record.
void Copy(void* output, const SnapshotView* v) noexcept {
    if (!output) return;
    try {
        Media m;
        m.session = v->session;
        m.id.assign(v->id.data, v->id.count);
        m.app.assign(v->app.data, v->app.count);
        m.artwork.assign(v->artwork.data, v->artwork.count);
        m.title.assign(v->title.data, v->title.count);
        m.artist.assign(v->artist.data, v->artist.count);
        m.position = v->position; m.duration = v->duration; m.positionKnown = v->known;
        m.playing = v->playing; m.available = true;
        m.canSeek = v->caps.canSeek; m.canRepeat = v->caps.canRepeat; m.repeatMode = v->caps.repeatMode;
        m.canPrevious = v->caps.previous; m.canNext = v->caps.next; m.canToggle = v->canToggle;
        m.canControl = m.canPrevious || m.canNext || m.canToggle;
        *static_cast<std::optional<Media>*>(output) = std::move(m);
    } catch (...) {}
}
}

SystemMediaSession::SystemMediaSession() : impl_(static_cast<Impl*>(lens_smtc_new())) {}
SystemMediaSession::~SystemMediaSession() { lens_smtc_free(impl_); }
void SystemMediaSession::SetWake(Port changes) {
    auto port = changes ? new (std::nothrow) Port(std::move(changes)) : nullptr;
    lens_smtc_wake(impl_, reinterpret_cast<std::uintptr_t>(port), Notify);
}
bool SystemMediaSession::IsNetease(const std::string& app) {
    return (system_media::lens_smtc_source(app.data(), app.size()) & 1u) != 0;
}
std::optional<Media> SystemMediaSession::Snapshot() {
    std::optional<Media> media;
    lens_smtc_snapshot(impl_, false, &media, Copy);
    return media;
}
std::optional<Media> SystemMediaSession::NeteaseSnapshot() {
    std::optional<Media> media;
    lens_smtc_snapshot(impl_, true, &media, Copy);
    return media;
}
void SystemMediaSession::Control(Action action) {
    if (action == Action::Previous || action == Action::Next)
        lens_smtc_control(impl_, action == Action::Previous ? 6u : 7u, 0, nullptr, 0, 0, nullptr, Copy);
}
bool SystemMediaSession::Control(Action action, std::uint64_t session, std::string_view id) {
    return (action == Action::Previous || action == Action::Next) &&
        lens_smtc_control(impl_, action == Action::Previous ? 2u : 3u, session, id.data(), id.size(), 0, nullptr, Copy);
}
bool SystemMediaSession::Seek(std::uint64_t session, std::string_view id, double seconds) {
    return lens_smtc_control(impl_, 4, session, id.data(), id.size(), seconds, nullptr, Copy);
}
bool SystemMediaSession::Repeat(std::uint64_t session, std::string_view id, int mode) {
    return lens_smtc_control(impl_, 5, session, id.data(), id.size(), mode, nullptr, Copy);
}
Caps SystemMediaSession::Capabilities(std::uint64_t session, std::string_view id) const {
    return lens_smtc_caps(impl_, session, id.data(), id.size());
}
std::optional<Media> SystemMediaSession::SetPlaying(std::uint64_t session, std::string_view id, bool playing) {
    std::optional<Media> media;
    lens_smtc_control(impl_, playing ? 0u : 1u, session, id.data(), id.size(), 0, &media, Copy);
    return media;
}
}
