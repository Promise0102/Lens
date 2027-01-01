#pragma once
#include <functional>
#include <memory>
#include <string>

namespace lume::shell {
namespace link {struct Progress;}
class LinkProgress final {
public:
    explicit LinkProgress(std::function<void()> wake);
    ~LinkProgress();
    LinkProgress(const LinkProgress&)=delete;
    LinkProgress& operator=(const LinkProgress&)=delete;
    void Scan();
    void Watch(const std::string& id);
    void Stop();
    const link::Progress* View()const;
    // Nonempty only on the first confirmed maximum of the selected bar.
    bool Drain(std::string& completedApp);
private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};
bool LinkProgramName(const std::string& app);
} // namespace lume::shell
