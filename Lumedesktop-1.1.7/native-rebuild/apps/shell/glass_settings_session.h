#pragma once
#include "platform/windows/material/acrylic_background.h"
#include "platform/windows/material/material_api.h"
#include <cstdint>
#include <functional>
#include <memory>
#include <optional>
#include <string>
#include <string_view>

namespace lume::shell {

// Every component's surface settings (glass_scope.h): kept in
// glass-settings.json, handed to the material engine, and edited by the
// settings pages through the "glass-settings" page scope.
struct StudioModel;
class GlassSettingsSession {
public:
    // Loads the file (Restore). An empty path keeps the settings in memory only.
    explicit GlassSettingsSession(std::string path);
    // Reads the file again and hands every set to the material engine.
    void Restore();
    // A reply for the page, or nothing when the message is not for this scope
    // or needs no answer (a value still being dragged).
    std::optional<std::wstring> Handle(std::wstring_view raw);
    std::wstring State() const;
    // Back to the defaults; false for a key that names no component.
    bool Reset(std::string_view component);
    // The page names a component; with several widgets of that kind it means
    // the one its settings page shows. resolve maps a kind's scope to that
    // widget's (glass_scope::ForInstance); without one the kind's own is used.
    void SetResolver(std::function<uint32_t(uint32_t)> resolve) { resolve_=std::move(resolve); }
    // Forgets one widget's glass settings and corner radius (a reused slot).
    void ResetScope(uint32_t scope);
    // Gives one widget the glass settings and corner radius of another.
    void CopyScope(uint32_t from,uint32_t to);
    // Writes pending changes. False when the file could not be written.
    bool Flush();

private:
    std::string path_;
    std::function<uint32_t(uint32_t)> resolve_;
    std::unique_ptr<StudioModel,void(*)(StudioModel*)> model_;
};
}  // namespace lume::shell