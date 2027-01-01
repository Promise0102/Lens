#pragma once
#include <windows.h>
#include <mutex>
#include <utility>

namespace lume::platform::windows {
// Workers can outlive the desktop on a blocked OS call. Keep only a thread
// message address, and combine simultaneous changes into a single UI read.
class PlaybackWake final {
    std::mutex mutex;
    unsigned thread=0,message=0;
    bool posted=false;
public:
    void Enable(unsigned target,unsigned wake) {
        std::lock_guard lock(mutex);
        if(thread!=target||message!=wake)posted=false;
        thread=target;message=wake;
    }
    bool Enabled() {
        std::lock_guard lock(mutex);
        return thread&&message;
    }
    void Changed() {
        std::lock_guard lock(mutex);
        if(thread&&message&&!posted)posted=PostThreadMessageW(thread,message,0,0)!=FALSE;
    }
    bool Take() {
        std::lock_guard lock(mutex);
        return std::exchange(posted,false);
    }
};
}
