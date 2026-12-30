// This test uses a private temporary directory. It never starts a desktop
// widget or calls the router, system network controls, hooks or wallpaper player.
#include "apps/shell/mifi_session.h"
#include "apps/shell/glass_settings_session.h"
#include "apps/shell/control_center_appearance.h"
#include "vendor/nlohmann/json.hpp"
#include <string>
#include <iostream>
#include <filesystem>
#include <windows.h>
#include <stdexcept>
using namespace lume::shell;
using J=nlohmann::json;
void Check(bool ok,const char* msg){if(!ok)throw std::runtime_error(msg);}
J ToJson(const std::wstring& json){return J::parse(json);}
int main(){
    try {
        const auto root=std::filesystem::current_path()/("style-fixture-"+std::to_string(GetCurrentProcessId())+"-"+std::to_string(GetTickCount64()));
        std::filesystem::create_directory(root);
        const auto file=[&](auto leaf){return (root/leaf).u8string();};
        auto wifiPath=file("mifi-preferences.json"),dockPath=file("dock.json"),glassFile=file("glass.json");
        const auto silent=[](std::wstring){throw std::runtime_error("Unexpected real device action");};
        {
            GlassSettingsSession glass(glassFile);glass.Restore();
            MifiSession wifi(GetModuleHandleW(nullptr),wifiPath,nullptr,silent);
            ControlCenterAppearance center(dockPath);
            Check(!ToJson(wifi.State()).at("enabled").get<bool>(),"auto enable");
            Check(ToJson(center.State())["material"]=="follow","default follow");
            for(const auto& mat:{L"none",L"liquid-glass",L"frosted-glass",L"acrylic"}){
                const std::wstring name=mat;
                const auto reply=wifi.HandleMessage(std::wstring(L"{\"version\":1,\"scope\":\"mifi\",\"action\":\"material\",\"value\":\"")+name+L"\"}");
                std::string ascii;
                for(wchar_t ch:name)ascii.push_back(static_cast<char>(ch));
                Check(reply&&ToJson(*reply)["material"]==ascii,"wifi material");
                Check(ToJson(*reply)["error"]=="","wifi storage error");
            }
            Check(center.HandleMessage(LR"({"version":1,"scope":"controlCenter","action":"frosted-glass"})").has_value(),"cc material");
            Check(!wifi.HandleMessage(LR"({"version":1,"scope":"controlCenter","action":"none"})"),"scope leak");
            glass.Handle(LR"({"version":1,"scope":"glass-settings","action":"set","component":"mifi","key":"cornerRadius","value":35,"final":true})");
            glass.Handle(LR"({"version":1,"scope":"glass-settings","action":"set","component":"mifi","key":"refThickness","value":44,"final":true})");
            glass.Handle(LR"({"version":1,"scope":"glass-settings","action":"set","component":"controlCenter","key":"cornerRadius","value":13,"final":true})");
            Check(glass.Flush(),"glass flush");
        }
        {
            GlassSettingsSession glass(glassFile);glass.Restore();
            MifiSession wifi(GetModuleHandleW(nullptr),wifiPath,nullptr,silent);
            ControlCenterAppearance center(dockPath);
            Check(ToJson(wifi.State())["material"]=="acrylic","wifi persistence");
            Check(ToJson(center.State())["material"]=="frosted-glass","cc persistence");
            auto css=ToJson(glass.State())["components"];
            Check(css["mifi"]["cornerRadius"]==35 && css["mifi"]["refThickness"]==44 &&
                css["controlCenter"]["cornerRadius"]==13 && css["dock"]["cornerRadius"]==22,"independent knobs");
            wifi.SetGlassResetHandler([&]{return glass.Reset("mifi")&&glass.Flush();});
            wifi.HandleMessage(LR"({"version":1,"scope":"mifi","action":"resetMaterial"})");
            css=ToJson(glass.State())["components"];
            Check(ToJson(wifi.State())["material"]=="liquid-glass" && css["mifi"]["cornerRadius"]==22 &&
                  css["controlCenter"]["cornerRadius"]==13,"isolated reset");
        }
        std::cout<<"PASS native materials, no auto-open, 2 independent scopes, persisted settings, selective reset\n";
    }catch(const std::exception& e){std::cerr<<"FAIL: "<<e.what()<<"\n";return 1;}
}

