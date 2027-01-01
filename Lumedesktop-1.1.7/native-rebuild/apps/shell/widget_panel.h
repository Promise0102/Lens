#pragma once
#include "apps/shell/material_selection_request.h"
#include "core/widget/widget_bridge.h"
#include "platform/windows/local_settings_file_store.h"
#include "platform/windows/widget_ui/native_widget_window.h"
#include "platform/windows/widget_ui/widget_paint.h"
#include <utility>

namespace lume::shell::widget_panel {
using namespace platform::windows;
using widget_paint::Writer;
using Notify=std::function<void(const std::wstring&,bool)>;
using Date=bool (*)(void*,SYSTEMTIME*);
using Input=int (*)(void*,int,int,float,float);
struct Panel;
struct Callbacks {
    void* context;
    void (*notify)(void*,const wchar_t*,std::size_t,bool);
    bool (*request)(void*,WidgetAction,ui::PageCommand,HWND);
    Date date;
    Input input;
};
static_assert(static_cast<int>(ui::PageCommand::Ready)==1);
extern "C" {
const Panel* lens_panel_new(const void*,Callbacks,widget::bridge::Str,widget::bridge::Files);
void lens_panel_drop(const Panel*);
void lens_panel_shutdown(const Panel*);
bool lens_panel_running(const Panel*);
bool lens_panel_restore(const Panel*);
widget::Preferences lens_panel_snapshot(const Panel*);
void lens_panel_state(const Panel*,Writer);
bool lens_panel_page(const Panel*,ui::PageCommand,Writer);
void lens_panel_action(const Panel*,WidgetAction,const widget::Preferences*);
void lens_panel_changed(const Panel*);
}

// Keep std::function targets and the local store alive until the derived
// destructor releases the Rust controller, before its window and view die.
struct Owner {
    Notify notify;
    std::function<void()> openSettings,create;
    MaterialSelectionHandler materialSelection;
    LocalSettingsFileStore localFiles;
    const Panel* handle=nullptr;
    mutable widget::Preferences prefs;
    Owner(Notify callback,std::function<void()> settings)
        :notify(std::move(callback)),openSettings(std::move(settings)){}
    void Bind(NativeWidgetWindow& window,const std::string& path,settings::IFileStore* files,
              Date date=nullptr,Input input=nullptr){
        const Callbacks callbacks{
            this,
            [](void* ctx,const wchar_t* data,std::size_t len,bool alert) noexcept {
                try {
                    if(const auto send=static_cast<Owner*>(ctx)->notify)send(std::wstring(data,len),alert);
                }catch(...){}
            },
            [](void* ctx,WidgetAction action,ui::PageCommand material,HWND owner) noexcept {
                try {
                    auto& self=*static_cast<Owner*>(ctx);
                    if(action==WidgetAction::Create){if(const auto call=self.create)call();}
                    else if(action==WidgetAction::Settings){if(const auto call=self.openSettings)call();}
                    else if(const auto call=self.materialSelection)call(material,owner);
                    else return false;
                }catch(...){}
                return true;
            },date,input
        };
        handle=lens_panel_new(window.Controller(),callbacks,widget::bridge::Text(path),
                              widget::bridge::Port(files?*files:localFiles));
    }
    void Release(){lens_panel_drop(std::exchange(handle,nullptr));}
    WidgetWindowPorts Common(){
        WidgetWindowPorts ports{};
        ports.action=[this](WidgetAction a,const widget::Preferences& p){if(handle)lens_panel_action(handle,a,&p);};
        ports.materialChanged=[this]{if(handle)lens_panel_changed(handle);};
        return ports;
    }
    std::wstring State()const{
        std::wstring result;
        lens_panel_state(handle,widget_paint::To(&result));
        return result;
    }
    std::optional<std::wstring> HandlePage(ui::PageCommand command){
        std::wstring result;
        if(!lens_panel_page(handle,command,widget_paint::To(&result)))return {};
        return result;
    }
    const widget::Preferences& Snapshot()const{prefs=lens_panel_snapshot(handle);return prefs;}
    bool Restore(){return lens_panel_restore(handle);}
    bool Running()const{return lens_panel_running(handle);}
    void Shutdown(){lens_panel_shutdown(handle);}
};
}
