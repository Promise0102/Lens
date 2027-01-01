#pragma once
#include "core/settings/file_store.h"
#include <cstddef>
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>

namespace lume::shell {
// The scalar prefix is borrowed by Rust. The string buffers remain native.
struct IslandNotificationValues {
    bool waterEnabled = false;
    bool standEnabled = false;
    bool sleepEnabled = false;
    bool offWorkEnabled = false;
    bool weatherSevere = false;
    bool weatherRain = false;
    bool weatherTemperatureDrop = false;
    bool messagesQQ = false;
    bool messagesWeChat = false;
    bool messagePreview = false;
    bool updateEnabled = false;
    bool wechatSummaries = false;
    bool messagesAI = false;
    bool codexTasks = false;
    int waterIntervalMinutes = 60;
    int waterGoal = 8;
    int standIntervalMinutes = 60;
    int sleepLeadMinutes = 30;
    int temperatureDropDegrees = 5;
    int historyWeChatLimit = 5;
    int historyQQLimit = 5;
    int historyAILimit = 5;
};
static_assert(sizeof(IslandNotificationValues)==48&&offsetof(IslandNotificationValues,waterIntervalMinutes)==16);
struct IslandNotificationSettings : IslandNotificationValues {
    std::string sleepTime = "23:30";
    std::string offWorkTime = "18:00";
    std::string offWorkStyle = "default";
};
struct IslandNotificationChange {
    enum class Op:unsigned {Ignore,Invalid,Snapshot,Apply,Acknowledge,Authorize,Settings};
    Op op=Op::Ignore;
    bool cancel=false,trim=false,sync=false;
};

// Page preferences only. Reading or saving these settings never grants access,
// starts a scheduler, or subscribes to notifications from another application.
class IslandNotificationPreferences final {
public:
    IslandNotificationPreferences(settings::IFileStore&, const std::string& islandPreferencesPath);
    std::optional<std::wstring> Handle(std::wstring_view,IslandNotificationChange* effect=nullptr,bool enabled=false);
    std::wstring State() const;
    const IslandNotificationSettings& Snapshot() const { return preferences_; }
private:
    void Load();
    bool Commit(const IslandNotificationSettings&);
    std::wstring State(bool applied, bool saved) const;
    settings::IFileStore& files_;
    std::string path_;
    IslandNotificationSettings preferences_;
    std::uint64_t revision_ = 0;
    std::string loaded_ = "fresh";
    std::string error_;
};
}  // namespace lume::shell
