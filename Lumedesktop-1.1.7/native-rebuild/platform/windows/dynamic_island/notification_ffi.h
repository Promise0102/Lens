#pragma once
#include "platform/windows/dynamic_island/notification_receiver.h"

namespace lume::platform::windows::notice_policy {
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
struct Status {Bytes qq,wechat,ai;std::uint64_t epoch;};
extern "C" {
    bool lens_notice_selected(const Options*,Bytes);
    bool lens_notice_format(Bytes,Bytes,Text,Text,bool,bool,Output);
}
}
