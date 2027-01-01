#include "core/taskbar/taskbar_controller.h"
#include "core/taskbar/taskbar_journal.h"
#include <type_traits>
#include <utility>

namespace lume::taskbar {
namespace {
struct Context {
    RecordStore& store;
    const std::string& path;
    Record& record;
    ITaskbarPort& port;
};

template<class T, class Fn> T Checked(T failure, Fn action) noexcept {
    try { return action(); } catch (...) { return failure; }
}
LoadState Load(Context* self, JournalData* journal) noexcept {
    return Checked(LoadState::Failed,[&] {
        auto loaded = self->store.Load(self->path);
        if (loaded.state == LoadState::Failed || !journal->Copy(loaded.record)) return LoadState::Failed;
        self->record = std::move(loaded.record);
        return loaded.state;
    });
}
bool Save(Context* self, const JournalData* journal) noexcept {
    return Checked(false,[&] {
        if (journal->appearances.count > MaxTaskbars || journal->hidden.count > MaxTaskbars) return false;
        auto next=journal->Export();
        if (!self->store.Save(self->path, next)) return false;
        self->record = std::move(next);
        return true;
    });
}
template<class T> Error Read(Context* self, Items<T>* result, Error (ITaskbarPort::*read)(std::vector<T>&)) noexcept {
    return Checked(Error::Discover,[&] {
        std::vector<T> windows;
        const auto error = (self->port.*read)(windows);
        if (error != Error::None) return error;
        return result->Copy(windows) ? Error::None : Error::Save;
    });
}
struct Host {
    Context* context;
    LoadState (*load)(Context*,JournalData*);
    bool (*save)(Context*,const JournalData*);
    Error (*acquire)(Context*,bool,Mode*);
    void (*release)(Context*);
    Error (*readHide)(Context*,bool*);
    Error (*setHide)(Context*,bool);
    Error (*readVisibility)(Context*,Items<Visibility>*);
    Error (*hide)(Context*,const Visibility*);
    bool (*restoreVisibility)(Context*,const Visibility*);
    void (*repair)(Context*);
    Error (*readClassic)(Context*,Items<Appearance>*);
    Error (*transparent)(Context*,const Appearance*);
    bool (*restoreAppearance)(Context*,const Appearance*);
    Error (*start)(Context*);
    void (*reset)(Context*);
    bool (*alive)(Context*);
    Error (*stop)(Context*,bool);
};
static_assert(MaxTaskbars == 32 && sizeof(Appearance) == 40 && sizeof(Visibility) == 56);
static_assert(std::is_trivially_copyable_v<Visibility> && sizeof(Preferences) == 8);
static_assert(sizeof(JournalData) == 3104 && sizeof(Status) == 40 && sizeof(ControllerState) == 24);
static_assert(int(Error::None)==0 && int(Error::Load)==1 && int(Error::Save)==2 && int(Error::Recovery)==17);
static_assert(int(LoadState::Loaded)==1 && int(LoadState::Failed)==2 && int(Mode::Classic)==1 &&
              int(HideBehavior::FullyHidden)==1);
extern "C" bool lens_taskbar_step(ControllerState*, const JournalData*, const Host*, ControllerRequest, Preferences);
extern "C" Status lens_taskbar_status(const ControllerState*, Preferences, bool, std::size_t);
}

Controller::Controller(RecordStore& store, std::string path, ITaskbarPort& port)
    : store_(store), path_(std::move(path)), port_(port) {
    auto loaded = store_.Load(path_);
    record_ = std::move(loaded.record);
    state_.loaded = loaded.state;
    state_.initialRecovery = HasRecovery(record_);
    if (state_.loaded == LoadState::Failed) state_.error = Error::Load;
}

bool Controller::Step(ControllerRequest request, Preferences preferences) {
    Context context{store_, path_, record_, port_};
    const Host host{
        &context, Load, Save,
        [](Context* c, bool t, Mode* m) { return Checked(Error::Busy,[&]{return c->port.Acquire(t,*m);}); },
        [](Context* c) noexcept { c->port.Release(); },
        [](Context* c, bool* value) { return Checked(Error::ReadAutoHide,[&]{return c->port.ReadAutoHide(*value);}); },
        [](Context* c, bool value) { return Checked(Error::ApplyAutoHide,[&]{return c->port.SetAutoHide(value);}); },
        [](Context* c, Items<Visibility>* v) { return Read(c,v,&ITaskbarPort::ReadVisibility); },
        [](Context* c, const Visibility* v) { return Checked(Error::ApplyVisibility,[&]{return c->port.Hide(*v);}); },
        [](Context* c, const Visibility* v) { return Checked(false,[&]{return c->port.RestoreVisibility(*v)!=RestoreResult::Failed;}); },
        [](Context* c) noexcept { c->port.RepairHidden(); },
        [](Context* c, Items<Appearance>* v) { return Read(c,v,&ITaskbarPort::ReadClassic); },
        [](Context* c, const Appearance* v) { return Checked(Error::ApplyAppearance,[&]{return c->port.MakeTransparent(*v);}); },
        [](Context* c, const Appearance* v) { return Checked(false,[&]{return c->port.RestoreAppearance(*v)!=RestoreResult::Failed;}); },
        [](Context* c) { return Checked(Error::CoreStart,[&]{return c->port.StartCore();}); },
        [](Context* c) noexcept { c->port.ResetCoreFailure(); },
        [](Context* c) { return Checked(false,[&]{return c->port.CoreAlive();}); },
        [](Context* c, bool previous) { return Checked(Error::CoreStop,[&]{return c->port.StopCore(previous);}); },
    };
    JournalData journal{};
    if (!journal.Copy(record_)) return false;
    return lens_taskbar_step(&state_, &journal, &host, request, preferences);
}
bool Controller::Apply(Preferences next) { return Step(ControllerRequest::Apply,next); }
bool Controller::Tick() { return Step(ControllerRequest::Tick); }
bool Controller::MaintainHiding() { return Step(ControllerRequest::Maintain); }
void Controller::RepairOrphans() { Step(ControllerRequest::Repair); }
bool Controller::Shutdown(std::optional<Preferences> pending) {
    return pending ? Step(ControllerRequest::ShutdownPending,*pending) : Step(ControllerRequest::Shutdown);
}
Status Controller::Snapshot() const {
    return lens_taskbar_status(&state_,record_.preferences,HasRecovery(record_),record_.appearances.size());
}
}  // namespace lume::taskbar
