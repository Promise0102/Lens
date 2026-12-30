#include "apps/shell/control_center_appearance.h"
#include "platform/windows/control_center/control_center_window.h"
#include "platform/windows/local_settings_file_store.h"
#include "vendor/nlohmann/json.hpp"
#include <filesystem>

namespace lume::shell {
namespace {
using Json = nlohmann::json;
using Center = platform::windows::ControlCenterWindow;
using Material = Center::Material;
std::optional<Material> CustomMaterial(std::string_view key) {
    if (key == "liquid-glass") return Material::Liquid;
    if (key == "frosted-glass") return Material::Frosted;
    if (key == "acrylic") return Material::Acrylic;
    if (key == "none") return Material::None;
    return std::nullopt;
}
bool ValidChoice(std::string_view key) {
    return key == "follow" || CustomMaterial(key).has_value();
}
bool VersionOne(const Json& data) {
    return data.is_object() && data.contains("version") && data["version"].is_number_integer() &&
           data["version"] == 1;
}
}

ControlCenterAppearance::ControlCenterAppearance(const std::string& dockPreferencesPath) {
    if (!dockPreferencesPath.empty()) {
        path_ = (std::filesystem::u8path(dockPreferencesPath).parent_path() /
                 L"control-center-appearance.json").u8string();
        platform::windows::LocalSettingsFileStore files;
        std::string text;
        if (files.ReadBounded(path_,4096,text)) {
            const auto data = Json::parse(text,nullptr,false);
            if (VersionOne(data) && data.contains("material") && data["material"].is_string()) {
                const auto& value = data["material"].get_ref<const std::string&>();
                if (ValidChoice(value)) material_ = value;
            }
        }
    }
    Apply();
}

void ControlCenterAppearance::Apply() const {
    Center::SetMaterialOverride(CustomMaterial(material_));
}

bool ControlCenterAppearance::Save(const std::string& value) const {
    if (path_.empty()) return false;
    platform::windows::LocalSettingsFileStore files;
    const std::string temporary = path_ + ".tmp";
    const Json data{{"version",1},{"material",value}};
    if (files.Write(temporary,data.dump()) && files.Rename(temporary,path_)) return true;
    files.Remove(temporary);
    return false;
}

std::wstring ControlCenterAppearance::State() const {
    const auto data = Json{{"version",1},{"type","controlCenter-state"},{"material",material_},
                           {"error",saveFailed_ ? "save" : ""}}.dump();
    return std::wstring(data.begin(),data.end());
}

std::optional<std::wstring> ControlCenterAppearance::HandleMessage(std::wstring_view message) {
    if (message.size()>512 || message.find(L"\"controlCenter\"")==std::wstring_view::npos) return {};
    const auto data=Json::parse(message.begin(),message.end(),nullptr,false);
    if (!VersionOne(data) || data.size()!=3 || !data.contains("scope") || data["scope"]!="controlCenter" ||
        !data.contains("action") || !data["action"].is_string()) return {};
    const auto& action = data["action"].get_ref<const std::string&>();
    if (action=="snapshot") return State();
    if (!ValidChoice(action)) return {};
    saveFailed_ = !Save(action);
    if (!saveFailed_) {
        material_ = action;
        Apply();
    }
    return State();
}
}

