#pragma once
#include "apps/shell/material_selection_request.h"
#include "core/ui/page_bridge.h"
#include "core/widget/widget_bridge.h"
#include "platform/windows/material/glass_scope.h"
#include "platform/windows/widget_ui/widget_paint.h"
#include <array>
#include <functional>
#include <memory>
#include <optional>
#include <string>
#include <utility>
#include <windows.h>

namespace lume::shell {
namespace widget_instances {
using platform::windows::widget_paint::Wide;
using platform::windows::widget_paint::Writer;
using platform::windows::widget_paint::Borrow;
using platform::windows::widget_paint::To;
using widget::bridge::Str;
struct Group;
struct Slot { HWND window; bool present, enabled; };
enum class Action { Create, Release, Restore, ResetScope, Changed };
enum class Read { State, Page, NewWidget };
struct Host {
    void* ctx;
    Slot (*slot)(void*,std::size_t);
    bool (*act)(void*,std::size_t,Action,Str);
    bool (*read)(void*,std::size_t,Read,int,Writer);
    void (*notify)(void*,Wide,bool);
};
static_assert(sizeof(Host)==5*sizeof(void*) && sizeof(Slot)==2*sizeof(void*));

extern "C" {
Group* lens_instances_new(Host,Str,int,int);
void lens_instances_drop(Group*);
std::size_t lens_instances_shown(const Group*);
bool lens_instances_restore(const Group*);
void lens_instances_create(const Group*);
void lens_instances_show(const Group*,Str);
void lens_instances_notify(const Group*,std::size_t,Wide,bool);
void lens_instances_state(const Group*,Writer);
bool lens_instances_page(const Group*,int,HWND,Writer);
}
}

// The C++ session types have different constructors, owners and page
// signatures. Rust owns the group policy, paths, pause records and numbering.
// Host callbacks can publish a fresh state before the outer call returns.
template<class Session> class WidgetInstances final {
    using Group = widget_instances::Group;
    using Slot = widget_instances::Slot;
    using Action = widget_instances::Action;
    using Read = widget_instances::Read;
    using Writer = widget_instances::Writer;
    using Wide = widget_instances::Wide;
    using Str = widget_instances::Str;
public:
    using Notify = std::function<void(const std::wstring&, bool)>;
    using Make = std::function<std::unique_ptr<Session>(std::string, Notify)>;
    using Enabled = std::function<bool(const Session&)>;
    static constexpr std::size_t Limit = 16;
    WidgetInstances(std::string path, ui::PageCommand first, ui::PageCommand enable, Notify notify, Make make, Enabled enabled)
        : notify_(std::move(notify)), make_(std::move(make)), enabled_(std::move(enabled)),
          group_(widget_instances::lens_instances_new({this, Query, Act, ReadItem, Publish},
              widget::bridge::Text(path),static_cast<int>(first),static_cast<int>(enable)),
              widget_instances::lens_instances_drop) {
        items_[0] = Created(0,std::move(path));
    }
    WidgetInstances(const WidgetInstances&) = delete;
    WidgetInstances& operator=(const WidgetInstances&) = delete;

    Session* operator->() { return items_[0].get(); }
    const Session* operator->() const { return items_[0].get(); }
    Session& Selected() { return *items_[lens_instances_shown(group_.get())]; }
    const Session& Selected() const { return *items_[lens_instances_shown(group_.get())]; }
    HWND Handle() const { return items_[0]->Handle(); }
    void SetGlassKind(uint32_t kind, std::function<void(uint32_t)> reset, std::function<void()> changed) {
        glassKind_ = kind; resetScope_ = std::move(reset); changed_ = std::move(changed);
        for (std::size_t i=0;i<Limit;++i) if(items_[i]) items_[i]->SetGlassScope(Scope(i));
    }
    uint32_t SelectedGlassScope() const { return Scope(lens_instances_shown(group_.get())); }
    void SetOwner(std::function<HWND()> owner) { owner_ = std::move(owner); }
    template<class Visit> void ForEach(Visit&& visit) { for (auto& item : items_) if (item) visit(*item); }
    bool Restore() { return lens_instances_restore(group_.get()); }
    void Shutdown() { ForEach([](Session& item){item.Shutdown();}); }
    void SetMaterialSelectionHandler(MaterialSelectionHandler handler) {
        material_ = std::move(handler);
        ForEach([this](Session& item){item.SetMaterialSelectionHandler(material_);});
    }
    std::wstring State() const {
        std::wstring result;
        lens_instances_state(group_.get(),widget_instances::To(&result));
        return result;
    }
    std::optional<std::wstring> HandlePage(ui::PageCommand command,HWND source=nullptr) {
        std::wstring result;
        if(!lens_instances_page(group_.get(),static_cast<int>(command),source,widget_instances::To(&result))) return {};
        return result;
    }
    void Show(const std::string& path) { lens_instances_show(group_.get(),widget::bridge::Text(path)); }
    void Create() { lens_instances_create(group_.get()); }
private:
    uint32_t Scope(std::size_t i) const {
        return platform::windows::glass_scope::ForInstance(glassKind_,static_cast<uint32_t>(i));
    }
    std::unique_ptr<Session> Created(std::size_t i,std::string path) {
        auto session=make_(std::move(path),[this,i](const std::wstring& state,bool attention){
            if(notify_) lens_instances_notify(group_.get(),i,widget_instances::Borrow(state),attention);
        });
        session->SetCreateHandler([this]{Create();});
        if(glassKind_) session->SetGlassScope(Scope(i));
        if(material_) session->SetMaterialSelectionHandler(material_);
        return session;
    }
    static Slot Query(void* ctx,std::size_t i) noexcept {
        try {
            const auto& self=*static_cast<WidgetInstances*>(ctx);
            const auto& item=self.items_.at(i);
            return item ? Slot{item->Handle(),true,self.enabled_(*item)} : Slot{};
        } catch(...) {return {};}
    }
    static bool Act(void* ctx,std::size_t i,Action op,Str path) noexcept {
        try {
            auto& self=*static_cast<WidgetInstances*>(ctx);
            auto& item=self.items_.at(i);
            switch(op) {
            case Action::Create: item=self.Created(i,path.Copy()); return item!=nullptr;
            case Action::Release: item.reset(); return true;
            case Action::Restore: return item&&item->Restore();
            case Action::ResetScope: if(self.resetScope_&&self.glassKind_) self.resetScope_(self.Scope(i)); return true;
            case Action::Changed: if(self.changed_) self.changed_(); return true;
            }
        } catch(...) {}
        return false;
    }
    template<class S> static auto Page(S& s,ui::PageCommand cmd,HWND owner,int)
        -> decltype(s.HandlePage(cmd,owner)) { return s.HandlePage(cmd,owner); }
    template<class S> static auto Page(S& s,ui::PageCommand cmd,HWND,long)
        -> decltype(s.HandlePage(cmd)) { return s.HandlePage(cmd); }
    static bool ReadItem(void* ctx,std::size_t i,Read mode,int value,Writer out) noexcept {
        try {
            auto& self=*static_cast<WidgetInstances*>(ctx);
            auto& item=self.items_.at(i);
            if(!item) return false;
            if(mode==Read::State) {
                out.put(out.ctx,widget_instances::Borrow(item->State()));
                return true;
            }
            auto command=static_cast<ui::PageCommand>(value);
            auto reply=Page(*item,command,mode==Read::Page&&self.owner_?self.owner_():nullptr,0);
            if(!reply) return false;
            out.put(out.ctx,widget_instances::Borrow(*reply));
            return true;
        } catch(...) {return false;}
    }
    static void Publish(void* ctx,Wide text,bool attention) noexcept {
        try {
            const auto& self=*static_cast<WidgetInstances*>(ctx);
            if(self.notify_) self.notify_(text.Copy(),attention);
        } catch(...) {}
    }

    Notify notify_;
    Make make_;
    Enabled enabled_;
    MaterialSelectionHandler material_;
    std::function<HWND()> owner_;
    uint32_t glassKind_ = 0;
    std::function<void(uint32_t)> resetScope_;
    std::function<void()> changed_;
    std::unique_ptr<Group,decltype(&widget_instances::lens_instances_drop)> group_;
    std::array<std::unique_ptr<Session>, Limit> items_;
};
}  // namespace lume::shell
