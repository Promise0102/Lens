#pragma once

#include "platform/windows/local_settings_file_store.h"
#include "core/application_settings/bridge.h"
#include <windows.h>
#include <algorithm>
#include <cwchar>
#include <filesystem>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace lume::shell {
namespace pet {
using namespace application_settings::bridge;
using widget::bridge::Files;
struct Flags { bool enabled=false,verification=false,stopped=true; };
struct Process {
    void* context;
    bool (*available)(void*);
    bool (*running)(void*);
    bool (*start)(void*);
    bool (*stop)(void*);
};
extern "C" {
void lens_pet_restore(Flags*,const Process*,const Files*,Str,bool);
void lens_pet_state(const Flags*,const Process*,Writer);
bool lens_pet_message(Flags*,const Process*,const Files*,Str,Wide,Writer);
bool lens_pet_shutdown(Flags*,const Process*);
}
}

// Only a process created by this session can receive an exit request.
class BongoCatSession final {
public:
    BongoCatSession() = default;
    BongoCatSession(const BongoCatSession&) = delete;
    BongoCatSession& operator=(const BongoCatSession&) = delete;
    ~BongoCatSession() { Shutdown(); Release(); }

    void Restore(const std::filesystem::path& exeDir, const std::filesystem::path& dataDir, bool verification) {
        if (!flags_.stopped && flags_.verification == verification && directory_ == exeDir/L"BongoCat" && data_ == dataDir)
            return;
        Shutdown();
        if (child_) return; // A previous child is still shutting down.
        directory_ = exeDir/L"BongoCat";
        data_ = dataDir;
        preference_ = dataDir.is_absolute() ? (dataDir/L"bongo-cat.json").u8string() : std::string{};
        const auto files = widget::bridge::Port(files_);
        pet::lens_pet_restore(&flags_,&process_,&files,pet::Text(preference_),verification);
    }
    std::wstring State() {
        std::wstring text;
        pet::lens_pet_state(&flags_,&process_,pet::To(&text));
        return text;
    }
    std::optional<std::wstring> HandleMessage(std::wstring_view message) {
        std::wstring text;
        const auto files = widget::bridge::Port(files_);
        if (!pet::lens_pet_message(&flags_,&process_,&files,pet::Text(preference_),
                                   pet::Borrow(message),pet::To(&text))) return {};
        return text;
    }
    bool Running() const { return child_ && WaitForSingleObject(child_,0)==WAIT_TIMEOUT; }
    bool Shutdown() { return pet::lens_pet_shutdown(&flags_,&process_); }

private:
    static bool Ordinary(const std::filesystem::path& path, bool directory) {
        const auto attr = GetFileAttributesW(path.c_str());
        return attr!=INVALID_FILE_ATTRIBUTES && !(attr&FILE_ATTRIBUTE_REPARSE_POINT) &&
               static_cast<bool>(attr&FILE_ATTRIBUTE_DIRECTORY)==directory;
    }
    bool Available() const {
        return directory_.is_absolute() && Ordinary(directory_,true) && Ordinary(directory_/L"BongoCat.exe",false);
    }
    // Keep the adapted app's temporary files beside it without changing Lens's environment.
    static std::wstring Environment(const std::wstring& temp) {
        const auto block = GetEnvironmentStringsW();
        if (!block) return {};
        std::vector<std::wstring> entries;
        for (auto p=block; *p; p+=std::wcslen(p)+1)
            if (_wcsnicmp(p,L"TEMP=",5) && _wcsnicmp(p,L"TMP=",4) && _wcsnicmp(p,L"TMPDIR=",7))
                entries.emplace_back(p);
        FreeEnvironmentStringsW(block);
        for (const auto key : {L"TEMP=",L"TMP=",L"TMPDIR="}) entries.emplace_back(key+temp);
        std::sort(entries.begin(),entries.end(),[](const auto& a,const auto& b){return _wcsicmp(a.c_str(),b.c_str())<0;});
        std::wstring result;
        for (const auto& entry:entries) {result+=entry; result+=L'\0';}
        return result; // data() supplies the final extra NUL.
    }

    bool Start() {
        if (Running()) return true;
        Release();
        if (!Available()) return false;
        const auto temp = directory_/L"Data"/L"Temp";
        std::error_code ec;
        for (const auto& folder : {temp.parent_path(),temp}) {
            std::filesystem::create_directory(folder,ec);
            if (ec || !Ordinary(folder,true)) return false;
        }
        auto env = Environment(temp.wstring());
        if (env.empty()) return false;
        const auto exe = directory_/L"BongoCat.exe";
        auto line = L"\""+exe.wstring()+L"\"";
        STARTUPINFOW si{sizeof(si)};
        PROCESS_INFORMATION pi{};
        if (!CreateProcessW(exe.c_str(),line.data(),nullptr,nullptr,FALSE,CREATE_UNICODE_ENVIRONMENT|CREATE_NO_WINDOW,
                            env.data(),directory_.c_str(),&si,&pi)) return false;
        CloseHandle(pi.hThread);
        child_=pi.hProcess;
        WaitForExitEvent();
        return Running();
    }
    void WaitForExitEvent() {
        if (exit_ || !Running()) return;
        const auto name = L"Local\\Lens.BongoCat.Exit."+std::to_wstring(GetProcessId(child_));
        // The child creates its event during startup, before the desktop window.
        for (unsigned i=0;i<60 && Running();++i) {
            exit_=OpenEventW(EVENT_MODIFY_STATE,FALSE,name.c_str());
            if (exit_ || WaitForSingleObject(child_,20)!=WAIT_TIMEOUT) break;
        }
    }
    bool Stop() {
        WaitForExitEvent();
        if (Running()) {
            if (!exit_ || !SetEvent(exit_)) return false;
            if (WaitForSingleObject(child_,1500)!=WAIT_OBJECT_0) return false;
        }
        Release();
        return true;
    }
    void Release() {
        if (exit_) { CloseHandle(exit_); exit_=nullptr; }
        if (child_) { CloseHandle(child_); child_=nullptr; }
    }

    platform::windows::LocalSettingsFileStore files_;
    std::filesystem::path directory_, data_;
    HANDLE child_=nullptr, exit_=nullptr;
    std::string preference_;
    pet::Flags flags_;
    const pet::Process process_{this,
        [](void* ctx) noexcept {
            try { return static_cast<BongoCatSession*>(ctx)->Available(); } catch (...) { return false; }
        },
        [](void* ctx) noexcept { return static_cast<BongoCatSession*>(ctx)->Running(); },
        [](void* ctx) noexcept {
            try { return static_cast<BongoCatSession*>(ctx)->Start(); } catch (...) { return false; }
        },
        [](void* ctx) noexcept {
            try { return static_cast<BongoCatSession*>(ctx)->Stop(); } catch (...) { return false; }
        }};
};
}  // namespace lume::shell
