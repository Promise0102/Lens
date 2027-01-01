#include "apps/shell/home_backdrop_session.h"
#include "apps/shell/desktop_ffi.h"
#include "vendor/nlohmann/json.hpp"
#include <windows.h>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <stdexcept>

using lume::shell::HomeBackdropSession;
// A settings fixture must never launch the desktop or access its singleton.
extern "C" LensOwnedDesktop lens_native_create_desktop(HINSTANCE,LensStartup) noexcept { std::abort(); }
using Json=nlohmann::json;
namespace fs=std::filesystem;
namespace {
int checks=0;
void Check(bool ok) {
    ++checks;
    if(!ok)throw std::runtime_error("Unexpected result at check "+std::to_string(checks));
}
const std::wstring snapshot=LR"({"version":1,"scope":"homeBackdrop","action":"snapshot"})";
std::wstring Set(std::wstring value) {
    return LR"({"version":1,"scope":"homeBackdrop","action":"set","value":)"+value+L"}";
}
std::wstring Choose(int value,const std::wstring& material) {
    return LR"({"version":1,"scope":"homeBackdrop","action":"set","value":)"+std::to_wstring(value)+
           LR"(,"material":")"+material+LR"("})";
}
void Expect(HomeBackdropSession& session,int value,bool failed=false,std::string_view material="liquid-glass") {
    const auto wire=session.State();
    const Json json=Json::parse(wire.begin(),wire.end());
    Check(json==Json{{"version",1},{"type","home-backdrop-state"},{"transparency",value},{"material",material},{"error",failed?"save":""}});
    Check(session.VisibleMaterial()==(value?material:"none"));
    Check(session.HandleMessage(snapshot)==wire);
}
}
int main() {
    try {
        const auto directory=fs::current_path();
        if(directory.filename().wstring().find(L"prefs-")!=0)throw std::runtime_error("Only run in an isolated folder");
        const auto file=directory/L"测试设置.json";
        if(fs::exists(file))throw std::runtime_error("Use a new test folder");
        HomeBackdropSession session(file.u8string());
        session.Restore();
        Expect(session,100);
        for(const auto value:{L"-1",L"101",L"1.5",L"0.0",L"true",L"false",L"null",L"\"50\"",
                              L"{}",L"[]",L"18446744073709551615",L"1e999",L"5,\"value\":42",L"50,\"extra\":0"})
            Check(!session.HandleMessage(Set(value)));
        Check(!session.HandleMessage(LR"({"version":1,"action":"snapshot","scope":"other","value":"homeBackdrop"})"));
        Check(!session.HandleMessage(LR"({"version":1,"action":"snapshot","scope":"homeBackdrop","extra":true})"));
        Check(!session.HandleMessage(LR"({"version":2,"action":"snapshot","scope":"homeBackdrop"})"));
        Check(!session.HandleMessage(std::wstring(300,L' ')+Set(L"1")));
        Check(!session.HandleMessage(Set(L"1").substr(0,35)));
        Check(!fs::exists(file));
        for(const auto oldValue:{100,62,0}) {
            std::ofstream(file,std::ios::binary|std::ios::trunc)<<Json{{"version",1},{"transparency",oldValue}};
            HomeBackdropSession legacy(file.u8string());legacy.Restore();
            Expect(legacy,100-oldValue);
        }
        Check(!session.HandleMessage(Choose(55,L"unknown")));
        Check(!session.HandleMessage(LR"({"version":1,"scope":"homeBackdrop","action":"set","value":89,"material":3})"));
        for(const std::string name:{"acrylic","none","frosted-glass","liquid-glass"}){
            Check(session.HandleMessage(Choose(45,{name.begin(),name.end()})).has_value());
            Expect(session,45,false,name);
            HomeBackdropSession restored(file.u8string());restored.Restore();
            Expect(restored,45,false,name);
            Check(session.HandleMessage(Set(L"0")).has_value());
            Expect(session,0,false,name);
        }
        for(int v:{41,100,0,37}) {
            Check(session.HandleMessage(Set(std::to_wstring(v))).has_value());
            Expect(session,v);
            HomeBackdropSession restored(file.u8string());restored.Restore();
            Expect(restored,v);
        }
        // Block WRITE_THROUGH replacement of this test file, exercising rollback.
        HANDLE guard=CreateFileW(file.c_str(),GENERIC_READ,FILE_SHARE_READ,nullptr,OPEN_EXISTING,FILE_ATTRIBUTE_NORMAL,nullptr);
        Check(guard!=INVALID_HANDLE_VALUE);
        Check(session.HandleMessage(Set(L"37")).has_value());
        Expect(session,37);
        Check(session.HandleMessage(Set(L"85")).has_value());
        Expect(session,37,true);
        Check(session.HandleMessage(Choose(37,L"acrylic")).has_value());
        Expect(session,37,true);
        CloseHandle(guard);
        HomeBackdropSession recover(file.u8string());recover.Restore();Expect(recover,37);
        Check(session.HandleMessage(Set(L"85")).has_value());Expect(session,85);
        for(const std::string& body:std::vector<std::string>{
             std::string(300,' ')+R"({"version":1,"transparency":64})",
             R"({"version":1,"transparency":20,"transparency":87})",
             R"({"version":1,"transparency":42,"material":"invalid"})",
             R"({"version":1,"transparency":101})",R"({"version":1,"transparency":10.5})",
             R"({"version":1,"transparency":99,"image":"x"})","broken"}) {
            std::ofstream(file,std::ios::binary|std::ios::trunc)<<body;
            HomeBackdropSession invalid(file.u8string());invalid.Restore();Expect(invalid,100);
        }
        HomeBackdropSession missing("");missing.Restore();Check(missing.HandleMessage(Set(L"24")).has_value());Expect(missing,100,true);
        for(const auto& entry:fs::directory_iterator(directory))Check(entry.path().filename().wstring().find(L".tmp-")==std::wstring::npos);
        fs::remove(file);
        std::cout<<"PASS "<<checks<<" checks. Isolated settings, protocol bounds, restart, failed replacement, cleanup.\n";
        return 0;
    } catch(const std::exception& ex) {std::cerr<<ex.what()<<'\n';return 1;}
}
