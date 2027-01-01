#pragma once
#include "core/dynamic_island/island_ffi.h"
#include "platform/windows/diagnostics/runtime_log.h"
#include <cstdint>
#include <string>
#include <string_view>
#include <vector>

namespace lume::platform::windows {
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
enum class NotificationOpenOrigin { Popup, History };

namespace notice_policy {
using dynamic_island::ffi::Text;
using dynamic_island::ffi::View;
using Options = NotificationReceiverOptions;
static_assert(sizeof(Options)==6 && offsetof(Options,ai)==5);
struct Bytes {
    const char* data;
    std::size_t size;
    std::string String() const {return {data,size};}
};
inline Bytes Borrow(std::string_view value){return {value.data(),value.size()};}
inline std::wstring Copy(Text value){return {value.ptr,value.size};}

struct Listener;
struct ReceiverSnapshot {Bytes qq, wechat, ai; std::uint64_t epoch; bool realtime, summary;};
struct Message {Bytes source, id; Text title, body, conversation, app;};
static_assert(sizeof(ReceiverSnapshot)==64 && offsetof(ReceiverSnapshot,epoch)==48 && sizeof(Message)==96);
extern "C" {
    Listener* lens_receiver_new(void (*)(Bytes) noexcept);
    void lens_receiver_free(Listener*);
    void lens_receiver_configure(Listener*,const Options*);
    void lens_receiver_target(Listener*,std::uintptr_t,UINT,WPARAM);
    bool lens_receiver_request(Listener*,bool);
    ReceiverSnapshot lens_receiver_state(const Listener*);
    void lens_receiver_drain(Listener*,void*,void (*)(void*,const Message*) noexcept);
    bool lens_receiver_open(Listener*,Bytes,bool);
    void lens_receiver_stop(Listener*);
}
}

// Windows callbacks and the bounded shutdown are owned by the Rust receiver.
// This boundary only copies the borrowed fields used by DynamicIslandSession.
class IslandNotificationReceiver final {
    notice_policy::Listener* receiver_=notice_policy::lens_receiver_new([](notice_policy::Bytes detail) noexcept {
        diag::Log("island-receiver",{detail.data,detail.size});
    });
public:
    IslandNotificationReceiver() = default;
    IslandNotificationReceiver(const IslandNotificationReceiver&) = delete;
    IslandNotificationReceiver& operator=(const IslandNotificationReceiver&) = delete;
    ~IslandNotificationReceiver(){notice_policy::lens_receiver_free(receiver_);}
    void Configure(NotificationReceiverOptions next){notice_policy::lens_receiver_configure(receiver_,&next);}
    void SetWakeTarget(HWND target,UINT message,WPARAM cookie){
        notice_policy::lens_receiver_target(receiver_,reinterpret_cast<std::uintptr_t>(target),message,cookie);
    }
    bool RequestAccess(bool userInitiated=false){return notice_policy::lens_receiver_request(receiver_,userInitiated);}
    NotificationReceiverState Snapshot() const {
        const auto v=notice_policy::lens_receiver_state(receiver_);
        return {v.qq.String(),v.wechat.String(),v.realtime,v.summary,v.epoch,v.ai.String()};
    }
    std::vector<ReceivedIslandNotification> Drain(){
        std::vector<ReceivedIslandNotification> result;
        notice_policy::lens_receiver_drain(receiver_,&result,[](void* output,const notice_policy::Message* row) noexcept {
            using notice_policy::Copy;
            static_cast<std::vector<ReceivedIslandNotification>*>(output)->push_back({
                row->source.String(),row->id.String(),Copy(row->title),Copy(row->body),
                Copy(row->conversation),Copy(row->app)});
        });
        return result;
    }
    bool OpenApp(std::string_view source,NotificationOpenOrigin origin=NotificationOpenOrigin::Popup){
        return notice_policy::lens_receiver_open(receiver_,notice_policy::Borrow(source),origin==NotificationOpenOrigin::History);
    }
    void Shutdown(){notice_policy::lens_receiver_stop(receiver_);}
};
}
