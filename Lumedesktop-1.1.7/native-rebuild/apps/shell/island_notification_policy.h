#pragma once
#include "apps/shell/island_settings_ffi.h"
#include "platform/windows/dynamic_island/notification_ffi.h"

namespace lume::shell::inbox {
using namespace platform::windows::notice_policy;
using platform::windows::NotificationReceiverState;
struct Sources {bool qq,wechat,ai,tasks,preview,summaries;};
struct Forget {bool qq,wechat,ai;};
struct Transition {
    Sources sources;
    Forget forget;
    bool drain,stopTasks,wake,clearReminders;
};
struct Style {Bytes icon;unsigned duration;bool immediate;};
struct Lease {unsigned viewers;bool played;};
enum class Visibility : unsigned {None,Start,Stop};
inline Status Snapshot(const NotificationReceiverState& r){
    return {Borrow(r.qq),Borrow(r.wechat),Borrow(r.ai),r.contentEpoch};
}
struct Runtime {
    Status status;
    std::uint64_t age;
    Options options;
    bool care,weather,available,failed,codexReady,realtime,summary;
};
struct History;
struct Prepared;
struct Input {Bytes kind,task,key;Text title,body,thread,app;};
struct Row {
    Bytes kind;
    Text name,title,body,thread,app;
    std::uint64_t id;
    std::int64_t time;
};
struct Change {std::uint64_t id;bool save;};
enum class Action : unsigned {None,App,Task,Calendar,Pomodoro,Battery,Countdown,Weather,Reminder};
struct Destination {Action action;Bytes key;};
extern "C" {
    unsigned lens_notice_battery_text(Text,int,bool,bool,Output);
    void lens_notice_countdown_text(Bytes,bool,Output);
    Style lens_notice_reminder(unsigned,Bytes);
    Visibility lens_notice_lease(Lease*,bool);
    unsigned lens_notice_position(unsigned,unsigned,std::uint64_t,bool,bool,unsigned,bool);
    bool lens_notice_is_message(Bytes);
    bool lens_notice_active(Sources,Bytes);
    Transition lens_notice_sync(Sources,const Options*,bool,bool,bool,bool);
    Forget lens_notice_privacy(Sources,const Status*,const Status*,bool);
    void lens_notice_runtime(const Runtime*,Text,island_settings::Writer);
    History* lens_inbox_create();
    void lens_inbox_drop(History*);
    bool lens_inbox_load(History*,Bytes,bool (*)(std::int64_t) noexcept);
    void lens_inbox_encode(const History*,island_settings::Writer);
    bool lens_inbox_delete(History*,std::uint64_t,void*,bool (*)(void*,Bytes) noexcept);
    Destination lens_inbox_open(const History*,std::uint64_t,bool);
    bool lens_inbox_forget(History*,Forget);
    void lens_inbox_view(History*,const int*,bool,void*,void (*)(void*,std::uint64_t) noexcept,
                         void (*)(void*,const Row*) noexcept);
    Prepared* lens_inbox_prepare(const History*,const Input*);
    void lens_inbox_release(Prepared*);
    Change lens_inbox_shown(History*,Prepared*,Sources,std::int64_t);
}
using Owner=std::unique_ptr<History,decltype(&lens_inbox_drop)>;
}
