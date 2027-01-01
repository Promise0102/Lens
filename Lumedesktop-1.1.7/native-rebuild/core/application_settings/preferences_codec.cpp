#include "core/application_settings/bridge.h"
#include <stdexcept>

namespace lume::application_settings {
using namespace bridge;
bool IsValidPerformanceSettings(const Preferences::PerformanceSettings& settings) noexcept {
    const auto value = View(settings);
    return lens_settings_valid(&value);
}
DecodedPreferences DecodePreferences(std::string_view bytes) noexcept {
    DecodedPreferences decoded;
    if (!lens_settings_decode(Text(bytes), &decoded, [](void* ctx,const State* s) noexcept {
        try {
            *static_cast<DecodedPreferences*>(ctx) = {s->preferences.Copy(),s->error.Copy()};
            return true;
        } catch (...) { return false; }
    })) return {{}, "preferences-invalid"};
    return decoded;
}
std::string EncodePreferences(const Preferences& preferences) {
    std::vector<Str> paths;
    const auto value = View(preferences,paths);
    std::string bytes;
    if (!lens_settings_encode(&value,To(bytes))) throw std::runtime_error("preferences-invalid");
    return bytes;
}
std::wstring SerializeSnapshot(const Snapshot& s, bool page) {
    std::vector<Str> games;
    const State state{View(s.preferences,games),s.revision,Text(s.error),View(s.update),s.busy};
    const Str paths[]{Text(s.dataDirectory),Text(s.wallpaperDirectory),Text(s.pendingDataDirectory),Text(s.dataDirectoryError)};
    std::wstring text;
    lens_settings_snapshot(&state,paths,page,To(&text));
    return text;
}
std::optional<std::wstring> StartupCommand(std::wstring_view executable) noexcept {
    std::wstring command;
    if (!lens_settings_command(Borrow(executable),&command,[](void* ctx,Wide value) noexcept {
        try { *static_cast<std::wstring*>(ctx)=value.Copy(); return true; }
        catch (...) { return false; }
    })) return {};
    return command;
}
StartupEntry EnabledStartupEntry(std::wstring_view command) {
    StartupEntry entry;
    if (!lens_settings_enabled(Borrow(command),&entry,[](void* ctx,const Registration* value) noexcept {
        try { *static_cast<StartupEntry*>(ctx)=value->Copy(); return true; }
        catch (...) { return false; }
    })) throw std::runtime_error("autostart-command");
    return entry;
}
bool SameStartupEntry(const StartupEntry& left, const StartupEntry& right) noexcept {
    const auto a=View(left), b=View(right);
    return lens_settings_same(&a,&b);
}
StartupEntryKind ClassifyStartupEntry(const StartupEntry& entry, std::wstring_view executable) noexcept {
    const auto value=View(entry);
    return lens_settings_classify(&value,Borrow(executable));
}
}
