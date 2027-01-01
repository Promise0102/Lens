#include "apps/shell/desktop_ffi.h"
#include "platform/windows/application_tray.h"
#include "platform/windows/lume_window_ids.h"
#include <iostream>

namespace {
bool passed=true;
void Check(bool value,const char* name) {
    if(!value){passed=false;std::cerr<<"FAIL: "<<name<<'\n';}
}
enum class Failure { None, Status, Show, Dispatch, Shutdown, Restore };
struct Fake {
    LensDesktop* session=nullptr;
    int shown=0,stopped=0;
    bool tray=true,quit=false;
    Failure failure=Failure::None;

    int Service(LensService service,LensOperation op) {
        if(op==LensOperation::Restore&&failure==Failure::Restore)throw failure;
        if(op==LensOperation::Active&&failure==Failure::Status)throw failure;
        if(op==LensOperation::Stop&&service==LensService::Material){
            ++stopped;
            if(failure==Failure::Shutdown)throw failure;
        }
        return op!=LensOperation::Active;
    }
    int Command(LensCommand action,std::uintptr_t,std::size_t) {
        using C=LensCommand;
        switch(action){
        case C::CreateTray:
            if(tray&&!PostThreadMessageW(GetCurrentThreadId(),lume::window_ids::ShellWakeMessage,0,0))throw 1;
            return tray;
        case C::GlassChanged:
            if(failure==Failure::Dispatch)throw failure;
            lens_desktop_tray(session,0);
            break;
        case C::RunManager:
            ++shown;
            if(failure==Failure::Show)throw failure;
            if(tray)lens_desktop_exit(session);
            return 7;
        case C::Detach:quit=lens_desktop_view(session).exiting;break;
        default:break;
        }
        return 0;
    }
    void Slow(const MSG&,double,double) noexcept {}
    int Run(bool hidden){
        LensDesktopConfig config{};
        config.hidden=hidden;
        config.verification=true;
        session=lens_desktop_new(BindLensDesktop(this),config);
        const auto result=lens_desktop_run(session);
        lens_desktop_free(session);
        return result;
    }
};
}

int main() {
    using namespace lume::platform::windows;
    Check(MapTrayCommand(1).value_or(TrayAction::Exit)==TrayAction::Open,"tray open command");
    Check(MapTrayCommand(2).value_or(TrayAction::Open)==TrayAction::Exit,"tray exit command");
    Check(!MapTrayCommand(3).has_value(),"retired diagnostics command is ignored");
    Check(!MapTrayCommand(4).has_value(),"unknown tray commands are ignored");

    Fake fake;
    Check(fake.Run(true)==7,"tray-only activation opens the manager later");
    Check(fake.shown==1&&fake.stopped==1&&fake.quit,"drain WM_QUIT and stop once");
    fake={};fake.tray=false;
    Check(fake.Run(true)==0&&fake.stopped==1&&!fake.quit,"clean exit with no tray");
    for(auto failure:{Failure::Status,Failure::Show,Failure::Dispatch,Failure::Shutdown,Failure::Restore}){
        fake={};fake.failure=failure;fake.tray=failure==Failure::Dispatch;
        Check(fake.Run(failure!=Failure::Show&&failure!=Failure::Status)==1,"callback failure returns error");
        Check(fake.stopped==1&&fake.quit==(failure!=Failure::Shutdown),"callback failure still cleans up once");
    }
    return passed ? 0 : 1;
}
