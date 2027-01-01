#include "apps/shell/desktop_ffi.h"
#include <algorithm>
#include <cstdlib>
#include <iostream>
#include <stdexcept>
#include <vector>

namespace {
void Check(bool value,const char* why) {
    if (!value) { std::cerr << "FAIL: " << why << '\n'; std::exit(1); }
}
using S=LensService;
using O=LensOperation;

// Exercise the real composition root using only local callbacks. No windows,
// files, services, application singleton or desktop integrations are created.
struct Fixture {
    std::vector<S> restored,stopped,queries;
    bool recovery=false, fail=false, reenter=false;
    int pumps=0;
    LensDesktop* session;
    Fixture() {
        LensDesktopConfig options{};
        options.verification=true;
        session=lens_desktop_new(BindLensDesktop(this),options);
    }
    ~Fixture(){lens_desktop_free(session);}
    int Service(S service,O op) {
        if(op==O::Restore)restored.push_back(service);
        if(op==O::Active){
            queries.push_back(service);
            return service==S::Icons&&recovery;
        }
        if(op==O::Stop){
            stopped.push_back(service);
            if(reenter&&service==S::Material)
                Check(!lens_desktop_shutdown(session),"reentrant stop rejected");
            if(fail&&service==S::Taskbar)return false;
            if(fail&&service==S::Dock)throw std::runtime_error("fixture");
        }
        return true;
    }
    int Command(LensCommand action,std::uintptr_t,std::size_t) {
        if(action==LensCommand::CreateTray)return recovery;
        if(action==LensCommand::RunManager&&recovery)PostQuitMessage(0);
        return 0;
    }
    void Slow(const MSG&,double,double) noexcept {++pumps;}
};
}

int main() {
    for(bool recovery:{false,true}){
        Fixture f;
        f.recovery=recovery;
        Check(lens_desktop_run(f.session)==0,"session completes");
        Check(f.restored.size()==20 && f.restored.front()==S::Clock &&
            f.restored[1]==S::Calendar && f.restored.back()==S::Settings,"startup order and gates");
        Check(f.queries.back()==(recovery?S::Icons:S::Reminders),"only active services retain the loop");
        Check(f.stopped.front()==S::Material&&f.stopped.back()==S::SystemGlass,"producer-first shutdown");
        Check(std::find(f.stopped.begin(),f.stopped.end(),S::Link) <
            std::find(f.stopped.begin(),f.stopped.end(),S::Island),"link stopped before island");
        const auto stops=f.stopped.size();
        Check(lens_desktop_shutdown(f.session)&&f.stopped.size()==stops,"destructor stop idempotent");
        Check(lens_desktop_run(f.session)==1&&f.restored.size()==20,"no restart");
        Check(!f.pumps,"no window dispatch");
    }
    Fixture f;
    f.fail=true;f.reenter=true;
    Check(!lens_desktop_shutdown(f.session),"failed and throwing callbacks reported");
    Check(f.stopped.back()==S::SystemGlass,"later stops still run");
    f.stopped.clear();
    f.fail=false;
    Check(lens_desktop_shutdown(f.session) && f.stopped==std::vector<S>{S::Dock,S::Taskbar},
        "only failed owners retried, in original order");
    Check(lens_desktop_run(f.session)==1&&f.restored.empty(),"shutdown before Run prevents startup");
    std::cout<<"PASS desktop production startup, work ownership, shutdown and retry\n";
}
