#include "apps/shell/control_center_appearance.h"
#include "core/application_settings/bridge.h"
#include "platform/windows/control_center/control_center_window.h"
#include "platform/windows/local_settings_file_store.h"
#include <filesystem>

namespace lume::shell {
namespace {
using namespace application_settings::bridge;
using widget::bridge::Files;
using Center=platform::windows::ControlCenterWindow;
thread_local bool useLensTrayPanel=true;
extern "C" {
void lens_center_appearance_load(CenterChoice*,const Files*,Str);
void lens_center_appearance_state(const CenterChoice*,Writer);
int lens_center_appearance_change(CenterChoice*,const Files*,Str,Wide);
}
}

bool UseLensTrayPanel() noexcept { return useLensTrayPanel; }

ControlCenterAppearance::ControlCenterAppearance(const std::string& dockPreferencesPath) {
    if (!dockPreferencesPath.empty()) {
        path_=(std::filesystem::u8path(dockPreferencesPath).parent_path()/L"control-center-appearance.json").u8string();
    }
    platform::windows::LocalSettingsFileStore files;
    const auto port=widget::bridge::Port(files);
    lens_center_appearance_load(&choice_,&port,Text(path_));
    Apply();
}
void ControlCenterAppearance::Apply() const {
    useLensTrayPanel=choice_.trayPanel;
    std::optional<Center::Material> material;
    if (choice_.id>=0) material=static_cast<Center::Material>(choice_.id);
    Center::SetMaterialOverride(material);
}
std::wstring ControlCenterAppearance::State() const {
    std::wstring text;
    lens_center_appearance_state(&choice_,To(&text));
    return text;
}
std::optional<std::wstring> ControlCenterAppearance::HandleMessage(std::wstring_view message) {
    platform::windows::LocalSettingsFileStore files;
    const auto port=widget::bridge::Port(files);
    const int result=lens_center_appearance_change(&choice_,&port,Text(path_),Borrow(message));
    if (!result) return {};
    if (result==2) Apply();
    return State();
}
}
