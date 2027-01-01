#pragma once
#include "platform/windows/dynamic_island/notification_receiver.h"
#include "core/dynamic_island/island_ffi.h"
#include <cwctype>

namespace lume::platform::windows::notice_policy {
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
inline bool Space(wchar_t c)noexcept{return std::iswspace(c)!=0;}
struct Output {void* ctx;void (*put)(void*,Text,Text) noexcept;};
inline Output Write(ReceivedIslandNotification& notice){
    return {&notice,[](void* ctx,Text title,Text body)noexcept{
        auto& item=*static_cast<ReceivedIslandNotification*>(ctx);
        // Materialize both views before releasing either source buffer.
        auto nextTitle=Copy(title),nextBody=Copy(body);
        item.title=std::move(nextTitle);
        item.body=std::move(nextBody);
    }};
}
struct Access {bool listening,preview,header,summary;};
struct Status {Bytes qq,wechat,ai;std::uint64_t epoch;};
struct Connection {Bytes qq,wechat,ai;bool system,realtime,attention,clearQQ;};
struct Stamp {std::size_t hash;std::uint64_t at;unsigned origins;};
struct Recent {Stamp rows[16];std::size_t count;};
struct Banner {std::size_t heading,body,length;std::uint64_t label;};
struct Version {
    std::size_t heading,body,length,prefix,empty;
    bool sameSource,hasTitle;
};
struct Events;
struct Batch;
struct Listener;
struct Poll {std::uint64_t next;unsigned channel;bool realtime,apartment;};
// The shell owns the worker and its mutex. Only the weak event port can
// escape the worker thread. All other pointers are borrowed synchronously.
struct ListenerHost {
    void* owner;
    std::uintptr_t weak;
    void (*signal)(std::uintptr_t,std::uint64_t,std::uint32_t,bool,bool);
    unsigned (*gate)(void*,std::uint64_t,std::uint32_t,Text);
    void (*status)(void*,std::uint64_t,unsigned);
    Batch* (*take)(void*,std::uint64_t);
    void (*publish)(void*,std::uint64_t,std::uint32_t,std::int64_t,Text,Seen*,const void*);
    bool (*log)(void*,std::uint64_t,unsigned);
    void (*failure)(void*,const char*,std::int32_t);
};
struct Key {Bytes source,id;};
inline Key Identify(const ReceivedIslandNotification& item){return {Borrow(item.source),Borrow(item.id)};}
struct Push {std::size_t slot;bool evict,wake;};
static_assert(sizeof(Key)==32 && sizeof(Push)==16 && sizeof(ListenerHost)==72 && sizeof(Poll)==16);
struct Attention {std::uint64_t due,lastRich,placeholderAt;};
enum class Merge : unsigned {Drop,Save,Reuse,Keep};
enum class Line : unsigned {Skip,Heading,Body,RowOnly};
extern "C" {
    Connection lens_notice_connection(const Options*,unsigned,bool,bool,bool,bool,bool,bool);
    Status lens_notice_starting(const Options*,bool);
    bool lens_notice_aumid(Bytes,Text);
    bool lens_notice_exe(Bytes,Text);
    bool lens_notice_path(Bytes,Text,Text,bool);
    Bytes lens_notice_ai(Text);
    Bytes lens_notice_visible(Text);
    bool lens_notice_selected(const Options*,Bytes);
    Access lens_notice_access(const Options*,bool,bool,bool);
    bool lens_notice_revoked(bool,bool,bool,bool);
    unsigned lens_notice_channel(bool,bool,bool);
    void lens_notice_clean(Text,std::size_t,bool (*)(wchar_t),Output);
    Line lens_notice_line(Text,bool,bool,bool,std::size_t);
    void lens_notice_label(Text,Text,Text,bool (*)(wchar_t),Output);
    void lens_notice_normalize(Bytes,Text,Text,bool (*)(wchar_t),Output);
    bool lens_notice_placeholder(Text,Text);
    bool lens_notice_format(Bytes,Bytes,Text,Text,bool,bool,Output);
    Events* lens_notice_events_new();
    void lens_notice_events_drop(Events*);
    void lens_notice_events_clear(Events*,bool);
    bool lens_notice_was_removed(const Events*,std::uint32_t);
    bool lens_notice_signal(Events*,std::uint32_t,std::uint64_t,bool);
    bool lens_notice_brim_event(Events*,std::uint32_t,std::uint64_t,Text);
    Batch* lens_notice_events_take(Events*,std::uint64_t);
    std::int64_t lens_toast_utc();
    Listener* lens_toast_new(ListenerHost);
    void lens_toast_reset(Listener*);
    void lens_toast_drop(Listener*);
    Poll lens_toast_poll(Listener*,std::uint64_t,std::int64_t,bool,bool,bool);
    bool lens_toast_lines(const void*,void*,bool(*)(void*,Text,bool));
    bool lens_toast_request(std::uintptr_t,void(*)(std::uintptr_t));
    Push lens_notice_push(const void*,std::size_t,Key (*)(const void*,std::size_t),Key);
    bool lens_notice_matches_event(Key,std::uint32_t);
    bool lens_notice_should_post(bool,std::size_t,bool,unsigned,bool);
    Seen* lens_notice_seen_new(std::size_t);
    void lens_notice_seen_drop(Seen*);
    void lens_notice_seen_reset(Seen*,std::int64_t);
    bool lens_notice_seen_can(const Seen*,std::uint32_t,std::int64_t,bool);
    bool lens_notice_seen_add(Seen*,std::uint32_t,std::int64_t,bool,std::size_t);
    bool lens_notice_recent(Recent*,std::size_t,unsigned,std::uint64_t);
    bool lens_notice_banner(Banner*,const Version*,std::uint64_t*);
    Merge lens_notice_merge(Attention*,std::uint64_t,bool);
    bool lens_notice_flash(Attention*,std::uint64_t*,std::uint64_t,const Options*,bool,bool,bool);
    std::uint64_t lens_notice_next_summary(std::uint64_t,std::uint64_t,bool);
}
}
