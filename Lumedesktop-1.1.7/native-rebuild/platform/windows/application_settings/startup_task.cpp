#include "platform/windows/application_settings/startup_task.h"
#include "platform/windows/application_settings/application_settings_ports.h"
#include <windows.h>
#include <comdef.h>
#include <sddl.h>
#include <taskschd.h>
#include <wrl/client.h>

namespace lume::platform::windows {
namespace {
using Microsoft::WRL::ComPtr;
struct ComScope {
    HRESULT result;
    ComScope() : result(CoInitializeEx(nullptr, COINIT_MULTITHREADED)) {}
    ~ComScope() { if (SUCCEEDED(result)) CoUninitialize(); }
    // RPC_E_CHANGED_MODE: the thread already has COM in another apartment.
    bool Usable() const { return SUCCEEDED(result) || result == RPC_E_CHANGED_MODE; }
};
std::wstring UserName() {
    wchar_t name[257]{};
    DWORD size = 257;
    return GetUserNameW(name, &size) ? std::wstring(name) : std::wstring{};
}
std::wstring QualifiedUser() {
    wchar_t domain[256]{};
    const auto length = GetEnvironmentVariableW(L"USERDOMAIN", domain, 256);
    const auto user = UserName();
    if (user.empty()) return {};
    return length && length < 256 ? std::wstring(domain) + L"\\" + user : user;
}
bool Equal(const std::wstring& left, const std::wstring& right) {
    return left.size() == right.size() && left.size() < 32768 &&
        CompareStringOrdinal(left.c_str(), static_cast<int>(left.size()),
                             right.c_str(), static_cast<int>(right.size()), TRUE) == CSTR_EQUAL;
}
struct StringResult {
    BSTR raw = nullptr;
    ~StringResult() { SysFreeString(raw); }
    std::wstring Get() const { return raw ? std::wstring(raw, SysStringLen(raw)) : std::wstring{}; }
};
bool CurrentAccount(const std::wstring& id, const std::wstring& user) {
    if (id.empty() || id.find(L'\0') != std::wstring::npos) return false;
    if (Equal(id, user) || Equal(id, UserName())) return true;
    // Scheduler may return a SID instead of the name supplied on creation.
    if (id.rfind(L"S-1-", 0) != 0) return false;
    alignas(TOKEN_USER) BYTE buffer[sizeof(TOKEN_USER) + SECURITY_MAX_SID_SIZE]{};
    DWORD size = 0;
    if (!GetTokenInformation(GetCurrentProcessToken(), TokenUser, buffer, sizeof(buffer), &size)) return false;
    LPWSTR sid = nullptr;
    if (!ConvertSidToStringSidW(reinterpret_cast<const TOKEN_USER*>(buffer)->User.Sid, &sid)) return false;
    const bool match = id == sid;
    LocalFree(sid);
    return match;
}

bool Connect(ComPtr<ITaskService>& service, ComPtr<ITaskFolder>& root) {
    if (FAILED(CoCreateInstance(CLSID_TaskScheduler, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&service))))
        return false;
    if (FAILED(service->Connect(_variant_t(), _variant_t(), _variant_t(), _variant_t()))) return false;
    return SUCCEEDED(service->GetFolder(_bstr_t(L"\\"), &root));
}
}

std::wstring StartupTaskName() {
    // One task per Windows user: the task namespace is shared by the machine.
    const auto user = UserName();
    return user.empty() ? std::wstring{} : L"LumaDesk Startup (" + user + L")";
}

startup_detail::Intent startup_detail::ExistingTaskIntent(
    const std::wstring& executable, const std::wstring& path, const std::wstring& arguments,
    const std::wstring& directory, bool enabled, bool requested) {
    using namespace application_settings;
    const auto slash = executable.find_last_of(L"\\/");
    if (slash == std::wstring::npos || !StartupCommand(executable) ||
        (!directory.empty() && !Equal(directory, executable.substr(0, slash))) ||
        path.empty() || path.find_first_of(L"\"\r\n") != std::wstring::npos ||
        path.find(L'\0') != std::wstring::npos ||
        (arguments != L"--tray-only" && arguments != L"-tray-only")) return Intent::Refuse;
    const auto kind = ClassifyStartupEntry(EnabledStartupEntry(L"\"" + path + L"\" " + arguments), executable);
    if (kind != StartupEntryKind::Current && kind != StartupEntryKind::Legacy) return Intent::Refuse;
    if (!enabled) return Intent::Keep;
    if (!requested) return Intent::Remove;
    return kind == StartupEntryKind::Current ? Intent::Keep : Intent::UpdateLegacy;
}

namespace {
using startup_detail::Intent;
Intent InspectTask(IRegisteredTask* existing, const std::wstring& executable,
                   const std::wstring& user, bool requested, ComPtr<ITaskDefinition>& task,
                   ComPtr<IExecAction>& exec) {
    ComPtr<IPrincipal> principal;
    ComPtr<ITriggerCollection> triggers;
    ComPtr<ITrigger> trigger;
    ComPtr<ILogonTrigger> logon;
    ComPtr<IActionCollection> actions;
    ComPtr<IAction> action;
    TASK_LOGON_TYPE login{};
    TASK_RUNLEVEL_TYPE level{};
    LONG count = 0;
    VARIANT_BOOL enabled = VARIANT_FALSE, triggerEnabled = VARIANT_FALSE;
    StringResult account, triggerUser, path, arguments, directory;
    if (!existing || FAILED(existing->get_Definition(&task)) || !task ||
        FAILED(existing->get_Enabled(&enabled)) ||
        FAILED(task->get_Principal(&principal)) || !principal ||
        FAILED(principal->get_LogonType(&login)) || login != TASK_LOGON_INTERACTIVE_TOKEN ||
        FAILED(principal->get_RunLevel(&level)) || level != TASK_RUNLEVEL_LUA ||
        FAILED(principal->get_UserId(&account.raw)) || !CurrentAccount(account.Get(), user) ||
        FAILED(task->get_Triggers(&triggers)) || !triggers ||
        FAILED(triggers->get_Count(&count)) || count != 1 ||
        FAILED(triggers->get_Item(1, &trigger)) || !trigger || FAILED(trigger.As(&logon)) ||
        FAILED(trigger->get_Enabled(&triggerEnabled)) ||
        FAILED(logon->get_UserId(&triggerUser.raw)) || !CurrentAccount(triggerUser.Get(), user) ||
        FAILED(task->get_Actions(&actions)) || !actions ||
        FAILED(actions->get_Count(&count)) || count != 1 ||
        FAILED(actions->get_Item(1, &action)) || !action || FAILED(action.As(&exec)) ||
        FAILED(exec->get_Path(&path.raw)) || FAILED(exec->get_Arguments(&arguments.raw)) ||
        FAILED(exec->get_WorkingDirectory(&directory.raw))) return Intent::Refuse;
    return startup_detail::ExistingTaskIntent(executable, path.Get(), arguments.Get(), directory.Get(),
        enabled == VARIANT_TRUE && triggerEnabled == VARIANT_TRUE, requested);
}

bool SyncStartupTask(const std::wstring& executable, bool requested) {
    try {
        const auto name = StartupTaskName(), user = QualifiedUser();
        if (name.empty() || user.empty() || executable.empty()) return false;
        ComScope com;
        if (!com.Usable()) return false;
        ComPtr<ITaskService> service;
        ComPtr<ITaskFolder> root;
        if (!Connect(service, root)) return false;
        const _bstr_t key(name.c_str());
        ComPtr<IRegisteredTask> existing;
        const auto found = root->GetTask(key, &existing);
        const bool missing = found == HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND);
        if (FAILED(found) && !missing) return false;
        ComPtr<ITaskDefinition> task;
        ComPtr<IExecAction> exec;
        if (!missing) {
            switch (InspectTask(existing.Get(), executable, user, requested, task, exec)) {
            case Intent::Keep: return true;
            case Intent::Refuse: return false;
            case Intent::Remove: {
                const auto deleted = root->DeleteTask(key, 0);
                return SUCCEEDED(deleted) || deleted == HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND);
            }
            case Intent::UpdateLegacy: break;
            }
        } else {
            if (!requested) return true;
            if (FAILED(service->NewTask(0, &task))) return false;

            ComPtr<IRegistrationInfo> info;
            if (SUCCEEDED(task->get_RegistrationInfo(&info))) {
                info->put_Author(_bstr_t(L"Lens"));
                info->put_Description(_bstr_t(L"登录后启动 Lens。"));
            }
            ComPtr<IPrincipal> principal;
            if (FAILED(task->get_Principal(&principal)) ||
                FAILED(principal->put_UserId(_bstr_t(user.c_str()))) ||
                FAILED(principal->put_LogonType(TASK_LOGON_INTERACTIVE_TOKEN)) ||
                FAILED(principal->put_RunLevel(TASK_RUNLEVEL_LUA))) return false;

            ComPtr<ITaskSettings> settings;
            if (FAILED(task->get_Settings(&settings))) return false;
            settings->put_StartWhenAvailable(VARIANT_TRUE);
            settings->put_DisallowStartIfOnBatteries(VARIANT_FALSE);
            settings->put_StopIfGoingOnBatteries(VARIANT_FALSE);
            // The default limit (72 hours) would end Lume; PT0S means none.
            settings->put_ExecutionTimeLimit(_bstr_t(L"PT0S"));
            // Task Scheduler starts programs below normal priority by default (7).
            settings->put_Priority(4);
            settings->put_MultipleInstances(TASK_INSTANCES_IGNORE_NEW);
            settings->put_AllowHardTerminate(VARIANT_TRUE);
            ComPtr<IIdleSettings> idle;
            if (SUCCEEDED(settings->get_IdleSettings(&idle))) idle->put_StopOnIdleEnd(VARIANT_FALSE);

            ComPtr<ITriggerCollection> triggers;
            ComPtr<ITrigger> trigger;
            ComPtr<ILogonTrigger> logon;
            if (FAILED(task->get_Triggers(&triggers)) || FAILED(triggers->Create(TASK_TRIGGER_LOGON, &trigger)) ||
                FAILED(trigger.As(&logon)) || FAILED(logon->put_UserId(_bstr_t(user.c_str())))) return false;

            ComPtr<IActionCollection> actions;
            ComPtr<IAction> action;
            if (FAILED(task->get_Actions(&actions)) || FAILED(actions->Create(TASK_ACTION_EXEC, &action)) ||
                FAILED(action.As(&exec))) return false;
        }
        // Reuse the existing definition on migration so delays, battery
        // settings and other user choices are preserved.
        const auto slash = executable.find_last_of(L"\\/");
        if (slash == std::wstring::npos || FAILED(exec->put_Path(_bstr_t(executable.c_str()))) ||
            FAILED(exec->put_Arguments(_bstr_t(L"--tray-only"))) ||
            FAILED(exec->put_WorkingDirectory(_bstr_t(executable.substr(0, slash).c_str())))) return false;
        ComPtr<IRegisteredTask> registered;
        return SUCCEEDED(root->RegisterTaskDefinition(key, task.Get(), missing ? TASK_CREATE : TASK_UPDATE,
            _variant_t(user.c_str()), _variant_t(), TASK_LOGON_INTERACTIVE_TOKEN, _variant_t(L""), &registered));
    } catch (...) { return false; }
}
}

bool EnsureStartupTask(const std::wstring& executable, const std::wstring& arguments) {
    return arguments == L"--tray-only" && Equal(executable, ApplicationSettingsExecutablePath()) &&
           SyncStartupTask(executable, true);
}
bool RemoveStartupTask() {
    return SyncStartupTask(ApplicationSettingsExecutablePath(), false);
}

bool RunEntryDisabledByUser() {
    // Explorer records the Startup tab's switch here: the first byte is even
    // (02) when enabled and odd (03) when turned off.
    HKEY key = nullptr;
    if (RegOpenKeyExW(HKEY_CURRENT_USER,
            L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run",
            0, KEY_QUERY_VALUE, &key) != ERROR_SUCCESS) return false;
    BYTE data[16]{};
    DWORD size = sizeof(data), type = 0;
    const bool read = RegQueryValueExW(key, L"LumaDesk", nullptr, &type, data, &size) == ERROR_SUCCESS &&
                      type == REG_BINARY && size >= 1;
    RegCloseKey(key);
    return read && (data[0] & 1) != 0;
}
}
