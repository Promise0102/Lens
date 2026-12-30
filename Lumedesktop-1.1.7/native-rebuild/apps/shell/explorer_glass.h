#pragma once
#include <memory>
#include <string>
#include <functional>

namespace lume::shell {
// Controls only the bundled, isolated Windhawk installation via its public CLI.
// All process waits and digest validation are off the desktop message loop.
class ExplorerGlass final {
public:
    explicit ExplorerGlass(std::function<void()> wake = {});
    ~ExplorerGlass();
    ExplorerGlass(const ExplorerGlass&)=delete;
    ExplorerGlass& operator=(const ExplorerGlass&)=delete;
    void Set(unsigned mask, const std::string& mode, int transparency, const std::string& shellStyle, bool retry=false);
    void Shutdown();
    std::string Status() const;
    bool Changed();
private:
    struct Worker;
    std::unique_ptr<Worker> worker_;
};
}
