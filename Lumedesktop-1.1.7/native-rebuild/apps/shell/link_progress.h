#pragma once
#include <functional>
#include <memory>
#include <string>
#include <vector>

namespace lume::shell {
// This projection is the only information exposed to the settings WebView.
// Window handles, process IDs and UIA runtime IDs never leave the native host.
struct LinkProgressItem {
    std::string id,name;
    int percent=0;
};
struct LinkProgressView {
    std::vector<LinkProgressItem> items;
    std::string watching,status;
};
class LinkProgress final {
public:
    explicit LinkProgress(std::function<void()> wake);
    ~LinkProgress();
    LinkProgress(const LinkProgress&)=delete;
    LinkProgress& operator=(const LinkProgress&)=delete;
    void Scan();
    void Watch(const std::string& id);
    void Stop();
    const LinkProgressView& View()const;
    // Nonempty only on the first confirmed maximum of the selected bar.
    bool Drain(std::string& completedApp);
private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};
bool LinkProgramName(const std::string& app);
} // namespace lume::shell
