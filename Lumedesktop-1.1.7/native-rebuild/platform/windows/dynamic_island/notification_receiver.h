#pragma once
#include <windows.h>
#include <memory>
#include <cstdint>
#include <deque>
#include <string>
#include <string_view>
#include <thread>
#include <vector>
#include <unordered_set>
#include <unordered_map>
#include <utility>

namespace lume::platform::windows {
namespace notice_policy {struct Seen;}
struct NotificationReceiverOptions {
    bool enabled = false, qq = false, wechat = false, preview = false;
    // Additional, separately consented source. Never enables accessibility
    // in another app and never opens a chat window.
    bool wechatSummaries = false;
    bool ai = false;
};
struct NotificationReceiverState {
    // QQ: disabled, package-required, access-required, requesting, denied,
    // connected, attention or error. attention is a content-free Shell fallback
    // when notification access or source metadata is unavailable. With
    // previews on, an identified, already-visible banner can supply text.
    // WeChat: disabled, starting, listening or error.
    std::string qq = "disabled", wechat = "disabled";
    bool qqRealtime = false;
    // True only while the separately enabled WeChat list is readable.
    bool summaryAvailable = false;
    // A missed intermediate revocation must invalidate cached message text
    // even if access has returned by the next UI poll. Never persisted.
    std::uint64_t contentEpoch = 0;
    // Status of Windows notification access, independent of local AI tasks.
    std::string ai = "disabled";
};
struct ReceivedIslandNotification {
    std::string source, id;
    std::wstring title, body;
    std::wstring conversation{}, app{};
};
// Exact identities only. Matching a display name, a substring, or a window
// title could mistake another program for a messaging application.
bool IsWeChatNotificationSource(std::wstring_view appUserModelId);
bool IsQQNotificationSource(std::wstring_view appUserModelId);
bool IsQQExecutablePath(std::wstring_view path);
bool IsWeChatExecutablePath(std::wstring_view path);
bool MatchesInstalledNotificationApp(std::string_view source, std::wstring_view identity, std::wstring_view target);
enum class QQNotificationAccess { Unspecified, Allowed, Denied, Unavailable };
enum class QQNotificationChannel { Disabled, System, Attention, AccessRequired, Denied, Unavailable };
enum class NotificationOpenOrigin { Popup, History };
// Only existing Windows access can expose notification content. Every other
// state uses content-free Shell attention without requesting permission.
QQNotificationChannel SelectQQNotificationChannel(bool enabled, bool packaged,
                                                   QQNotificationAccess access, bool systemUsable);
// Shared event/snapshot deduplication. Only stable numeric identity metadata is
// retained. At capacity, older creations are dropped rather than replayed.
class QQNotificationDeduplicator final {
public:
    static constexpr std::size_t Capacity = 2048;
    QQNotificationDeduplicator();
    ~QQNotificationDeduplicator();
    QQNotificationDeduplicator(const QQNotificationDeduplicator&) = delete;
    QQNotificationDeduplicator& operator=(const QQNotificationDeduplicator&) = delete;
    void Reset(std::int64_t listeningSince);
    bool CanAccept(std::uint32_t id, std::int64_t creationTime) const;
    bool Accept(std::uint32_t id, std::int64_t creationTime);
    bool CanRefresh(std::uint32_t id,std::int64_t creationTime) const;
    bool AcceptVersion(std::uint32_t id,std::int64_t creationTime,std::size_t fingerprint);
private:
    notice_policy::Seen* seen_;
};

class IslandNotificationReceiver final {
public:
    IslandNotificationReceiver();
    ~IslandNotificationReceiver();
    IslandNotificationReceiver(const IslandNotificationReceiver&) = delete;
    IslandNotificationReceiver& operator=(const IslandNotificationReceiver&) = delete;
    void Configure(NotificationReceiverOptions);
    // Optional UI-thread dispatcher. Posts only the cookie (wParam) and zero
    // lParam when notices become pending; never passes notice text or a pointer.
    // Clear the target before destroying its HWND. Drain acknowledges the wake.
    void SetWakeTarget(HWND, UINT message, WPARAM cookie);
    // Only an explicit settings button may request system notification access.
    bool RequestAccess(bool userInitiated=false);
    NotificationReceiverState Snapshot() const;
    std::vector<ReceivedIslandNotification> Drain();
    // Restores an existing application window. A history click can also open
    // its verified Windows Start entry using locally discovered metadata.
    bool OpenApp(std::string_view source, NotificationOpenOrigin origin = NotificationOpenOrigin::Popup);
    void Shutdown();
private:
    struct Impl;
    std::shared_ptr<Impl> impl_;
    std::thread worker_;
};
}
