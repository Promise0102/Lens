#pragma once
#include <memory>

namespace lume::platform::windows {
// A desktop preference independent of both the Dock window and its summon key.
class TaskbarMiddleClose final {
public:
    TaskbarMiddleClose();
    ~TaskbarMiddleClose();
    TaskbarMiddleClose(const TaskbarMiddleClose&) = delete;
    TaskbarMiddleClose& operator=(const TaskbarMiddleClose&) = delete;
    bool Start();
    void Stop();
    bool Running() const;
private:
    struct Worker;
    std::shared_ptr<Worker> worker_;
};
}
