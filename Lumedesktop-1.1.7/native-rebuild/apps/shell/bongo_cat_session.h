#pragma once

#include "platform/windows/local_settings_file_store.h"
#include "vendor/nlohmann/json.hpp"
#include <windows.h>
#include <algorithm>
#include <cwchar>
#include <filesystem>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace lume::shell {

// Only a process created by this session can receive an exit request.
class BongoCatSession final {
public:
    BongoCatSession() = default;
    BongoCatSession(const BongoCatSession&) = delete;
    BongoCatSession& operator=(const BongoCatSession&) = delete;
    ~BongoCatSession() { Shutdown(); Release(); }

    void Restore(const std::filesystem::path& exeDir, const std::filesystem::path& dataDir, bool verification) {
        if (!stopped_ && verification_ == verification && directory_ == exeDir/L"BongoCat" && data_ == dataDir)
            return;
        Shutdown();
        if (child_) return; // A previous child is still shutting down.
        stopped_ = false;
        verification_ = verification;
        directory_ = exeDir/L"BongoCat";
        data_ = dataDir;
        enabled_ = false;
        if (verification_ || !data_.is_absolute()) return;
        std::string raw;
        if (files_.ReadBounded(Preference(), 128, raw)) {
            const auto value = nlohmann::json::parse(raw, nullptr, false);
            enabled_ = value.is_object() && value.size()==1 && value.contains("enabled") && value["enabled"]==true;
        }
        if (enabled_) Start();
    }

    std::wstring State() { return Snapshot(); }

    std::optional<std::wstring> HandleMessage(std::wstring_view message) {
        if (stopped_ || message.size()>320 || message.find(L"\"bongoCat\"")==message.npos) return {};
        const auto cmd = nlohmann::json::parse(message.begin(), message.end(), nullptr, false);
        if (!cmd.is_object() || cmd.size()!=3 || !cmd.contains("version") || cmd["version"]!=1 ||
            !cmd.contains("scope") || cmd["scope"]!="bongoCat" || !cmd.contains("action")) return {};
        const auto& action = cmd["action"];
        if (action=="snapshot") return State();
        if (action!="enable" && action!="disable") return {};
        const bool enable = action=="enable";
        if (verification_) return enable ? Snapshot(L"runtime") : State();
        if (enable && !Start()) return Snapshot(Available() ? L"runtime" : L"missing");
        if (enabled_!=enable && !Save(enable)) {
            if (enable) Stop();
            return Snapshot(L"save");
        }
        if (!enable && !Stop()) {
            if (enabled_ && !Save(true)) { enabled_=false; return Snapshot(L"save"); }
            return Snapshot(L"runtime");
        }
        enabled_ = enable;
        return State();
    }

    bool Running() const { return child_ && WaitForSingleObject(child_,0)==WAIT_TIMEOUT; }
    bool Shutdown() {
        stopped_ = true;
        return Stop(); // Preserve the saved preference for the next Lens launch.
    }

private:
    std::string Preference() const { return (data_/L"bongo-cat.json").u8string(); }
    bool Save(bool enable) {
        if (!data_.is_absolute()) return false;
        const auto path = Preference(), temp = path+".tmp";
        if (!files_.Write(temp, enable ? "{\"enabled\":true}" : "{\"enabled\":false}")) return false;
        if (files_.Rename(temp, path)) return true;
        files_.Remove(temp);
        return false;
    }

    static bool Ordinary(const std::filesystem::path& path, bool directory) {
        const auto attr = GetFileAttributesW(path.c_str());
        return attr!=INVALID_FILE_ATTRIBUTES && !(attr&FILE_ATTRIBUTE_REPARSE_POINT) &&
               static_cast<bool>(attr&FILE_ATTRIBUTE_DIRECTORY)==directory;
    }
    bool Available() const {
        return directory_.is_absolute() && Ordinary(directory_,true) && Ordinary(directory_/L"BongoCat.exe",false);
    }
    std::wstring Snapshot(const wchar_t* error=L"") const {
        const bool running = Running();
        if (!*error && !verification_ && !stopped_) {
            if (!Available()) error=L"missing";
            else if (enabled_!=running) error=L"runtime";
        }
        return std::wstring(L"{\"version\":1,\"type\":\"bongoCat-state\",\"enabled\":") +
            (enabled_ ? L"true" : L"false") + L",\"running\":" + (running ? L"true" : L"false") +
            L",\"error\":\"" + error + L"\"}";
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
    bool enabled_=false, verification_=false, stopped_=true;
};
}  // namespace lume::shell
