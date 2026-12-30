#pragma once
#include <windows.h>
#include <filesystem>
#include <memory>
#include <string>
namespace lume::platform::windows {
std::filesystem::path SelectedEngineWallpaper(unsigned monitor);
class DesktopStill final {
public:
    DesktopStill();
    void Request(HWND owner,UINT complete);
    std::wstring Take();
private:
    struct State;
    std::shared_ptr<State> state_;
};
}
