// No listener, UIA object, worker, user window, profile or access request.
// Typed content, source and sequencing assertions run in Rust alongside this
// ABI fixture. --brim-native exercises only the synthetic DLL operations.
#include "platform/windows/dynamic_island/notification_receiver.h"
#include "platform/windows/brim_bridge.h"
#include <cstdio>
#include <cassert>

namespace lume::platform::windows::diag {
void Log(std::string_view,std::string_view){}
}

int main(int argc,char** argv){
    using namespace lume::platform::windows;
    if(argc>1&&(std::string_view(argv[1])=="--brim"||std::string_view(argv[1])=="--brim-native")){
        const auto native=InvokeBrim({{"op","toast"},{"appId","Weixin"},{"lines",{"群","乙: [Photo]","第二行"}}});
        assert(native.at("source")=="wechat"&&native.at("title")=="群"&&native.at("body")=="乙: [图片]\n第二行");
        assert(InvokeBrim({{"op","toast"},{"appId","Chrome"},{"lines",{"QQ","Codex"}}}).empty());
        const auto log=InvokeBrim({{"op","toastTest"}});
        assert(log.value("reconcile",false)&&log.at("items").size()==2);
        assert(log.at("items").at(0).at("id")==12&&log.at("items").at(1).at("app")=="QQ");
        assert(!GetModuleHandleW(L"hostfxr.dll")&&!GetModuleHandleW(L"coreclr.dll"));
        assert(InvokeBrim({{"op","chatTest"}}).value("ok",false));
        const auto media=InvokeBrim({{"op","toast"},{"appId","Weixin"},{"name","微信"},
                                    {"lines",{"测试群","小林：[Photo]","第二行"}}});
        assert(media.at("source")=="wechat"&&media.at("title")=="测试群"&&media.at("body")=="小林：[图片]\n第二行");
        const auto qq=InvokeBrim({{"op","toast"},{"appId","QQ"},{"name","QQ"},{"lines",{"示例群","第一行","第二行"}}});
        assert(qq.at("source")=="qq"&&qq.at("title")=="示例群");
        const auto body=qq.at("body").get<std::string>();
        assert(body.find("第一行")!=std::string::npos&&body.find("第二行")!=std::string::npos);
        assert(!GetModuleHandleW(L"hostfxr.dll")&&!GetModuleHandleW(L"coreclr.dll"));
        std::puts("PASS: native Brim event batch, labels and multiline synthetic messages");
    }
    IslandNotificationReceiver receiver;
    const auto disabled=[&](){
        const auto state=receiver.Snapshot();
        assert(state.qq=="disabled"&&state.wechat=="disabled"&&state.ai=="disabled");
        assert(!state.qqRealtime&&!state.summaryAvailable&&!state.contentEpoch);
        assert(!receiver.RequestAccess());
        assert(!receiver.OpenApp("wechat")&&!receiver.OpenApp("qq")&&!receiver.OpenApp("other"));
        assert(receiver.Drain().empty());
    };
    disabled();
    receiver.Configure({false,true,true,true,true,true});
    receiver.SetWakeTarget(nullptr,WM_APP,12);
    disabled();
    receiver.Shutdown();
    // A stopped receiver must never spawn a listener or retain a target.
    receiver.Configure({false,true,true,true,true,true});
    receiver.SetWakeTarget(nullptr,WM_APP,15);
    disabled();
    receiver.Shutdown();
    std::puts("PASS: Rust receiver ABI, disabled, stopped, target reset and no reactivation");
}
